//! A simulated STM32 DfuSe ROM bootloader, for tests (feature `sim`).
//!
//! It follows DFU 1.1 and the DfuSe commands as dfu-util and dfu-core use them:
//! DNLOAD with wValue 0 carries a command (0x21 set address pointer, 0x41
//! erase the page holding an address); wValue 2 and up writes a block at
//! `pointer + (wValue - 2) * transfer size`; a zero-length DNLOAD leaves DFU
//! mode. The first GETSTATUS after a request runs it. Flash behaves like real
//! flash: a write over bytes that are not erased (0xFF) fails with errPROG.
//!
//! Faults let tests unplug it, time it out, make it report errors, or leave in
//! the different ways real bootloaders do.

use std::cell::RefCell;
use std::collections::BTreeSet;

use crate::flash::state;
use crate::layout;
use crate::transport::{
    DFU_ABORT, DFU_CLRSTATUS, DFU_DNLOAD, DFU_GETSTATUS, DFUSE_VERSION, Functional, Transport,
    TransportError,
};

/// The byte the simulated flash holds before anything is erased ("old firmware").
pub const OLD_BYTE: u8 = 0xA5;
const DEFAULT_LAYOUT: &str = "@Internal Flash  /0x08000000/064*0002Kg";
const DFU_DNBUSY: u8 = 4;
const DFU_DNLOAD_SYNC: u8 = 3;
const DFU_MANIFEST_SYNC: u8 = 6;
const DFU_MANIFEST_WAIT_RESET: u8 = 8;
const ERR_ADDRESS: u8 = 0x08;
const ERR_PROG: u8 = 0x06;
const ERR_STALLEDPKT: u8 = 0x0F;

/// How the bootloader behaves after the zero-length download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Leave {
    /// Answers GETSTATUS with dfuMANIFEST, then is gone.
    #[default]
    Reports,
    /// Gone before answering.
    Silent,
    /// Answers with a stall, then is gone.
    Stalls,
    /// Answers dfuMANIFEST-WAIT-RESET, then is gone.
    WaitReset,
    /// Stays in DFU mode and answers dfuIDLE.
    Stays,
    /// Refuses the image: dfuERROR with this status.
    Rejects(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faults {
    /// State at power-up (dfuIDLE normally).
    pub initial_state: u8,
    /// Always reports this state and ignores ABORT and CLRSTATUS.
    pub stuck_state: Option<u8>,
    /// Data blocks accepted before the device disappears.
    pub disconnect_after_blocks: Option<u32>,
    /// The device disappears at this transfer (1-based, counting every request).
    pub disconnect_at_transfer: Option<u32>,
    /// This transfer times out (1-based).
    pub timeout_at_transfer: Option<u32>,
    /// The nth data block (1-based) fails with this status.
    pub error_on_block: Option<(u32, u8)>,
    /// GETSTATUS replies of dfuDNBUSY before a request completes.
    pub busy_polls: u32,
    /// bwPollTimeout reported while busy, in ms.
    pub poll_timeout_ms: u32,
    /// Erase commands succeed without erasing.
    pub ignore_erase: bool,
    pub leave: Leave,
}

impl Default for Faults {
    fn default() -> Self {
        Faults {
            initial_state: state::DFU_IDLE,
            stuck_state: None,
            disconnect_after_blocks: None,
            disconnect_at_transfer: None,
            timeout_at_transfer: None,
            error_on_block: None,
            busy_polls: 1,
            poll_timeout_ms: 0,
            ignore_erase: false,
            leave: Leave::Reports,
        }
    }
}

/// One request as the simulator saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub dir_in: bool,
    pub request: u8,
    pub value: u16,
    pub len: usize,
    pub first: Option<u8>,
}

#[derive(Debug, Clone)]
enum Pending {
    SetAddress(u32),
    Erase(u32),
    Write(u32, Vec<u8>),
    Fail(u8),
    Leave,
}

#[derive(Debug)]
struct Inner {
    flash: Vec<u8>,
    base: u32,
    page_size: u32,
    erasable: bool,
    writable: bool,
    state: u8,
    status: u8,
    pointer: u32,
    pending: Option<Pending>,
    busy_left: u32,
    blocks: u32,
    transfers: u32,
    gone: bool,
    left: bool,
    resets: u32,
    erased: BTreeSet<u32>,
    log: Vec<Request>,
}

/// The simulator. Its methods take `&self` like a real device handle.
#[derive(Debug)]
pub struct SimBootloader {
    inner: RefCell<Inner>,
    functional: Functional,
    alt_name: String,
    faults: Faults,
}

impl Default for SimBootloader {
    fn default() -> Self {
        SimBootloader::new()
    }
}

impl SimBootloader {
    /// 128 KB of 2 KB pages at 0x08000000, transfer size 2048, will-detach.
    pub fn new() -> Self {
        let mut s = SimBootloader {
            inner: RefCell::new(Inner {
                flash: Vec::new(),
                base: 0,
                page_size: 1,
                erasable: true,
                writable: true,
                state: state::DFU_IDLE,
                status: 0,
                pointer: 0,
                pending: None,
                busy_left: 0,
                blocks: 0,
                transfers: 0,
                gone: false,
                left: false,
                resets: 0,
                erased: BTreeSet::new(),
                log: Vec::new(),
            }),
            functional: Self::default_functional(),
            alt_name: String::new(),
            faults: Faults::default(),
        };
        s.set_layout(DEFAULT_LAYOUT);
        s
    }

    /// bmAttributes 0x0B (download, upload, will detach), transfer size 2048,
    /// DfuSe 1.1a.
    pub fn default_functional() -> Functional {
        Functional {
            can_download: true,
            can_upload: true,
            manifestation_tolerant: false,
            will_detach: true,
            detach_timeout: 255,
            transfer_size: 2048,
            dfu_version: DFUSE_VERSION,
        }
    }

    fn set_layout(&mut self, text: &str) {
        self.alt_name = text.to_string();
        let i = self.inner.get_mut();
        if let Ok(l) = layout::parse(text)
            && let Some(seg) = l.segments.first()
        {
            i.base = seg.start;
            i.page_size = seg.page_size;
            i.erasable = seg.erasable;
            i.writable = seg.writable;
            let size = usize::try_from(seg.end() - u64::from(seg.start)).unwrap_or(0);
            i.flash = vec![OLD_BYTE; size];
        }
    }

    /// Reports `text` as its alternate-setting name and sizes its flash from
    /// the first segment.
    pub fn with_layout(mut self, text: &str) -> Self {
        self.set_layout(text);
        self
    }

    pub fn with_transfer_size(mut self, n: u16) -> Self {
        self.functional.transfer_size = n;
        self
    }

    pub fn with_functional(mut self, f: Functional) -> Self {
        self.functional = f;
        self
    }

    pub fn with_faults(mut self, faults: Faults) -> Self {
        self.inner.get_mut().state = faults.initial_state;
        self.faults = faults;
        self
    }

    /// `len` bytes of simulated flash at `address`.
    pub fn flash(&self, address: u32, len: usize) -> Vec<u8> {
        let i = self.inner.borrow();
        let start = address.wrapping_sub(i.base) as usize;
        i.flash
            .get(start..start + len)
            .map(<[u8]>::to_vec)
            .unwrap_or_default()
    }

    /// Start addresses of the pages erased so far.
    pub fn erased_pages(&self) -> Vec<u32> {
        self.inner.borrow().erased.iter().copied().collect()
    }

    /// Every request received, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.inner.borrow().log.clone()
    }

    pub fn data_blocks(&self) -> u32 {
        self.inner.borrow().blocks
    }

    /// True once the bootloader has left DFU mode for the new firmware.
    pub fn left(&self) -> bool {
        self.inner.borrow().left
    }

    pub fn resets(&self) -> u32 {
        self.inner.borrow().resets
    }

    /// Counts a transfer and applies transfer-level faults.
    fn enter(&self, i: &mut Inner, req: Request) -> Result<(), TransportError> {
        if i.gone {
            return Err(TransportError::Disconnected);
        }
        i.transfers += 1;
        i.log.push(req);
        if self.faults.disconnect_at_transfer == Some(i.transfers) {
            i.gone = true;
            return Err(TransportError::Disconnected);
        }
        if self.faults.timeout_at_transfer == Some(i.transfers) {
            return Err(TransportError::Timeout);
        }
        Ok(())
    }

    fn fail(i: &mut Inner, status: u8) {
        i.state = state::DFU_ERROR;
        i.status = status;
        i.pending = None;
    }

    fn offset(i: &Inner, addr: u32, len: usize) -> Option<usize> {
        let start = addr.checked_sub(i.base)? as usize;
        (start + len <= i.flash.len()).then_some(start)
    }

    /// Runs a pending request (on the GETSTATUS that completes it).
    fn execute(&self, i: &mut Inner, p: Pending) {
        match p {
            Pending::SetAddress(a) => match Self::offset(i, a, 0) {
                Some(_) => {
                    i.pointer = a;
                    i.state = state::DFU_DNLOAD_IDLE;
                }
                None => Self::fail(i, ERR_ADDRESS),
            },
            Pending::Erase(a) => {
                let page = a - (a.wrapping_sub(i.base) % i.page_size.max(1));
                match Self::offset(i, page, i.page_size as usize) {
                    Some(start) if i.erasable => {
                        if !self.faults.ignore_erase {
                            let end = start + i.page_size as usize;
                            if let Some(s) = i.flash.get_mut(start..end) {
                                s.fill(0xFF);
                            }
                            i.erased.insert(page);
                        }
                        i.pointer = a;
                        i.state = state::DFU_DNLOAD_IDLE;
                    }
                    _ => Self::fail(i, ERR_ADDRESS),
                }
            }
            Pending::Write(a, data) => match Self::offset(i, a, data.len()) {
                Some(start) if i.writable => {
                    let end = start + data.len();
                    let erased = i
                        .flash
                        .get(start..end)
                        .is_some_and(|s| s.iter().all(|&b| b == 0xFF));
                    if !erased {
                        Self::fail(i, ERR_PROG);
                    } else {
                        if let Some(s) = i.flash.get_mut(start..end) {
                            s.copy_from_slice(&data);
                        }
                        i.state = state::DFU_DNLOAD_IDLE;
                    }
                }
                _ => Self::fail(i, ERR_ADDRESS),
            },
            Pending::Fail(st) => Self::fail(i, st),
            Pending::Leave => {}
        }
    }

    fn status_reply(i: &Inner, poll: u32, buf: &mut [u8]) -> usize {
        let p = poll.to_le_bytes();
        let reply = [i.status, p[0], p[1], p[2], i.state, 0];
        let n = reply.len().min(buf.len());
        if let (Some(d), Some(s)) = (buf.get_mut(..n), reply.get(..n)) {
            d.copy_from_slice(s);
        }
        n
    }
}

impl Transport for SimBootloader {
    fn control_in(&self, request: u8, value: u16, buf: &mut [u8]) -> Result<usize, TransportError> {
        let mut i = self.inner.borrow_mut();
        self.enter(
            &mut i,
            Request {
                dir_in: true,
                request,
                value,
                len: buf.len(),
                first: None,
            },
        )?;
        if request != DFU_GETSTATUS {
            return Err(TransportError::Stall);
        }
        if let Some(stuck) = self.faults.stuck_state {
            i.state = stuck;
            return Ok(Self::status_reply(&i, 0, buf));
        }
        if matches!(i.pending, Some(Pending::Leave)) {
            i.pending = None;
            return match self.faults.leave {
                Leave::Reports | Leave::WaitReset => {
                    i.state = if self.faults.leave == Leave::Reports {
                        state::DFU_MANIFEST
                    } else {
                        DFU_MANIFEST_WAIT_RESET
                    };
                    let n = Self::status_reply(&i, 0, buf);
                    i.gone = true;
                    i.left = true;
                    Ok(n)
                }
                Leave::Silent => {
                    i.gone = true;
                    i.left = true;
                    Err(TransportError::Disconnected)
                }
                Leave::Stalls => {
                    i.gone = true;
                    i.left = true;
                    Err(TransportError::Stall)
                }
                Leave::Stays => {
                    i.state = state::DFU_IDLE;
                    Ok(Self::status_reply(&i, 0, buf))
                }
                Leave::Rejects(st) => {
                    Self::fail(&mut i, st);
                    Ok(Self::status_reply(&i, 0, buf))
                }
            };
        }
        if let Some(p) = i.pending.clone() {
            if i.busy_left > 0 {
                i.busy_left -= 1;
                i.state = DFU_DNBUSY;
                return Ok(Self::status_reply(&i, self.faults.poll_timeout_ms, buf));
            }
            i.pending = None;
            self.execute(&mut i, p);
        }
        Ok(Self::status_reply(&i, 0, buf))
    }

    fn control_out(&self, request: u8, value: u16, data: &[u8]) -> Result<usize, TransportError> {
        let mut i = self.inner.borrow_mut();
        self.enter(
            &mut i,
            Request {
                dir_in: false,
                request,
                value,
                len: data.len(),
                first: data.first().copied(),
            },
        )?;
        if self.faults.stuck_state.is_some() {
            return Ok(data.len());
        }
        match request {
            DFU_CLRSTATUS => {
                if i.state == state::DFU_ERROR {
                    i.state = state::DFU_IDLE;
                    i.status = 0;
                }
                Ok(0)
            }
            DFU_ABORT => {
                if i.state != state::DFU_ERROR {
                    i.state = state::DFU_IDLE;
                    i.pending = None;
                }
                Ok(0)
            }
            DFU_DNLOAD => {
                if i.state != state::DFU_IDLE && i.state != state::DFU_DNLOAD_IDLE {
                    Self::fail(&mut i, ERR_STALLEDPKT);
                    return Err(TransportError::Stall);
                }
                if data.len() > usize::from(self.functional.transfer_size) {
                    Self::fail(&mut i, ERR_STALLEDPKT);
                    return Err(TransportError::Stall);
                }
                if data.is_empty() {
                    i.pending = Some(Pending::Leave);
                    i.state = DFU_MANIFEST_SYNC;
                    return Ok(0);
                }
                let pending = match value {
                    0 => match data {
                        [0x21, a, b, c, d] => {
                            Pending::SetAddress(u32::from_le_bytes([*a, *b, *c, *d]))
                        }
                        [0x41, a, b, c, d] => Pending::Erase(u32::from_le_bytes([*a, *b, *c, *d])),
                        _ => {
                            Self::fail(&mut i, ERR_STALLEDPKT);
                            return Err(TransportError::Stall);
                        }
                    },
                    1 => {
                        Self::fail(&mut i, ERR_STALLEDPKT);
                        return Err(TransportError::Stall);
                    }
                    block => {
                        i.blocks += 1;
                        if let Some(n) = self.faults.disconnect_after_blocks
                            && i.blocks > n
                        {
                            i.blocks -= 1;
                            i.gone = true;
                            return Err(TransportError::Disconnected);
                        }
                        let offset =
                            u32::from(block - 2) * u32::from(self.functional.transfer_size);
                        let addr = i.pointer.wrapping_add(offset);
                        match self.faults.error_on_block {
                            Some((n, st)) if n == i.blocks => Pending::Fail(st),
                            _ => Pending::Write(addr, data.to_vec()),
                        }
                    }
                };
                i.pending = Some(pending);
                i.busy_left = self.faults.busy_polls;
                i.state = DFU_DNLOAD_SYNC;
                Ok(data.len())
            }
            _ => Err(TransportError::Stall),
        }
    }

    fn functional(&self) -> Functional {
        self.functional
    }

    fn alt_name(&self) -> &str {
        &self.alt_name
    }

    fn usb_reset(&self) -> Result<(), TransportError> {
        let mut i = self.inner.borrow_mut();
        i.resets += 1;
        i.gone = true;
        i.left = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    fn status(sim: &SimBootloader) -> (u8, u8) {
        let mut b = [0u8; 6];
        sim.control_in(DFU_GETSTATUS, 0, &mut b).unwrap();
        (b[0], b[4])
    }

    #[test]
    fn behaves_like_a_dfuse_bootloader() {
        let sim = SimBootloader::new().with_faults(Faults {
            busy_polls: 1,
            ..Faults::default()
        });
        assert_eq!(status(&sim), (0, state::DFU_IDLE));
        // Erase the first page.
        sim.control_out(DFU_DNLOAD, 0, &[0x41, 0, 0, 0, 8]).unwrap();
        assert_eq!(status(&sim), (0, DFU_DNBUSY));
        assert_eq!(status(&sim), (0, state::DFU_DNLOAD_IDLE));
        assert_eq!(sim.erased_pages(), vec![0x0800_0000]);
        // Set the pointer and write block 2 there.
        sim.control_out(DFU_DNLOAD, 0, &[0x21, 0, 0, 0, 8]).unwrap();
        status(&sim);
        status(&sim);
        sim.control_out(DFU_DNLOAD, 2, &[1, 2, 3]).unwrap();
        status(&sim);
        assert_eq!(status(&sim), (0, state::DFU_DNLOAD_IDLE));
        assert_eq!(sim.flash(0x0800_0000, 4), vec![1, 2, 3, 0xFF]);
        // Writing over the same bytes again fails like real flash.
        sim.control_out(DFU_DNLOAD, 2, &[9]).unwrap();
        status(&sim);
        assert_eq!(status(&sim), (ERR_PROG, state::DFU_ERROR));
        // DNLOAD in dfuERROR stalls; CLRSTATUS recovers.
        assert_eq!(
            sim.control_out(DFU_DNLOAD, 0, &[0x21, 0, 0, 0, 8]),
            Err(TransportError::Stall)
        );
        sim.control_out(DFU_CLRSTATUS, 0, &[]).unwrap();
        assert_eq!(status(&sim), (0, state::DFU_IDLE));
        // Out-of-range address.
        sim.control_out(DFU_DNLOAD, 0, &[0x21, 0, 0, 0, 9]).unwrap();
        status(&sim);
        assert_eq!(status(&sim), (ERR_ADDRESS, state::DFU_ERROR));
    }

    #[test]
    fn leaves_after_zero_length_download() {
        let sim = SimBootloader::new();
        sim.control_out(DFU_DNLOAD, 0, &[]).unwrap();
        assert_eq!(status(&sim), (0, state::DFU_MANIFEST));
        assert!(sim.left());
        let mut b = [0u8; 6];
        assert_eq!(
            sim.control_in(DFU_GETSTATUS, 0, &mut b),
            Err(TransportError::Disconnected)
        );
    }

    #[test]
    fn oversized_and_unknown_requests_stall() {
        let sim = SimBootloader::new().with_transfer_size(16);
        assert_eq!(
            sim.control_out(DFU_DNLOAD, 2, &[0; 17]),
            Err(TransportError::Stall)
        );
        let sim = SimBootloader::new();
        assert_eq!(
            sim.control_out(DFU_DNLOAD, 1, &[0; 4]),
            Err(TransportError::Stall)
        );
        assert_eq!(
            sim.control_out(DFU_DNLOAD, 0, &[0x92]),
            Err(TransportError::Stall)
        );
        let mut b = [0u8; 1];
        assert_eq!(sim.control_in(2, 0, &mut b), Err(TransportError::Stall));
    }
}
