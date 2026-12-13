//! Adapter from a [`Transport`] to dfu-core's `DfuIo`, which also watches the
//! requests going past: it counts erases and data bytes for progress, notes the
//! final zero-length download, remembers the last status the bootloader
//! reported, and honours Cancel until the first erase.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use dfu_core::memory_layout::MemoryLayout;
use dfu_core::{DfuIo, DfuProtocol};
use thiserror::Error;

use crate::flash::Progress;
use crate::transport::{DFU_DNLOAD, DFU_GETSTATUS, Functional, Transport, TransportError};

/// Errors dfu-core can see. It needs `From<std::io::Error>` and
/// `From<dfu_core::Error>`.
#[derive(Debug, Error)]
pub(crate) enum IoError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Dfu(#[from] dfu_core::Error),
    #[error(transparent)]
    Std(#[from] std::io::Error),
    #[error("cancelled")]
    Cancelled,
}

/// What the adapter saw.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Seen {
    pub erases: u32,
    pub written: usize,
    pub blocks: u32,
    pub leaving: bool,
    /// (status, state) from the last GETSTATUS reply.
    pub last_status: Option<(u8, u8)>,
}

pub(crate) struct Io<'a, T: Transport> {
    t: &'a T,
    protocol: DfuProtocol<MemoryLayout>,
    functional: Functional,
    cancel: &'a AtomicBool,
    seen: &'a Cell<Seen>,
    erase_total: u32,
    write_total: usize,
    progress: RefCell<&'a mut dyn FnMut(Progress)>,
}

impl<'a, T: Transport> Io<'a, T> {
    pub(crate) fn new(
        t: &'a T,
        address: u32,
        pages: Vec<u32>,
        cancel: &'a AtomicBool,
        seen: &'a Cell<Seen>,
        write_total: usize,
        progress: &'a mut dyn FnMut(Progress),
    ) -> Self {
        let erase_total = u32::try_from(pages.len()).unwrap_or(u32::MAX);
        Io {
            t,
            protocol: DfuProtocol::Dfuse {
                address,
                memory_layout: MemoryLayout::from(pages),
            },
            functional: t.functional(),
            cancel,
            seen,
            erase_total,
            write_total,
            progress: RefCell::new(progress),
        }
    }

    fn report(&self, p: Progress) {
        if let Ok(mut f) = self.progress.try_borrow_mut() {
            (*f)(p);
        }
    }
}

impl<T: Transport> DfuIo for Io<'_, T> {
    type Read = usize;
    type Write = usize;
    type Reset = ();
    type Error = IoError;
    type MemoryLayout = MemoryLayout;

    fn read_control(
        &self,
        _rt: u8,
        request: u8,
        value: u16,
        buffer: &mut [u8],
    ) -> Result<usize, IoError> {
        let n = self.t.control_in(request, value, buffer)?;
        if request == DFU_GETSTATUS && n >= 6 {
            let mut s = self.seen.get();
            s.last_status = Some((
                buffer.first().copied().unwrap_or(0),
                buffer.get(4).copied().unwrap_or(0),
            ));
            self.seen.set(s);
        }
        Ok(n)
    }

    fn write_control(
        &self,
        _rt: u8,
        request: u8,
        value: u16,
        buffer: &[u8],
    ) -> Result<usize, IoError> {
        let mut s = self.seen.get();
        if request == DFU_DNLOAD {
            let is_erase = value == 0 && buffer.len() == 5 && buffer.first() == Some(&0x41);
            if is_erase && s.erases == 0 && self.cancel.load(Ordering::SeqCst) {
                return Err(IoError::Cancelled);
            }
            if buffer.is_empty() {
                s.leaving = true;
                self.seen.set(s);
                self.report(Progress::Leaving);
            }
            let n = self.t.control_out(request, value, buffer)?;
            if is_erase {
                s.erases += 1;
                self.report(Progress::Erasing {
                    done: s.erases,
                    total: self.erase_total,
                });
            } else if value >= 2 && !buffer.is_empty() {
                s.blocks += 1;
                s.written += n;
                self.report(Progress::Writing {
                    done: s.written,
                    total: self.write_total,
                });
            }
            self.seen.set(s);
            return Ok(n);
        }
        Ok(self.t.control_out(request, value, buffer)?)
    }

    fn usb_reset(self) -> Result<(), IoError> {
        Ok(self.t.usb_reset()?)
    }

    fn protocol(&self) -> &DfuProtocol<MemoryLayout> {
        &self.protocol
    }

    fn functional_descriptor(&self) -> &Functional {
        &self.functional
    }
}
