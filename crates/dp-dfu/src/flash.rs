//! Flashing a checked image through a DfuSe bootloader (DPS-132).
//!
//! The download itself is dfu-core's synchronous state machine (erase each
//! page with 0x41, set the address pointer with 0x21, write blocks from
//! wValue 2, then a zero-length download). This module checks the bootloader
//! and its memory layout first, brings it to dfuIDLE, and turns what happens at
//! the end into an [`Outcome`]: a DfuSe bootloader leaves for the new firmware
//! after the zero-length download, often without answering the last status
//! request.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

use dfu_core::State;
use dfu_core::synchronous::DfuSync;
use thiserror::Error;

use crate::image::FirmwareImage;
use crate::io::{Io, IoError, Seen};
use crate::layout::{self, LayoutError};
use crate::transport::{
    DFU_ABORT, DFU_CLRSTATUS, DFU_GETSTATUS, DFUSE_VERSION, Transport, TransportError,
};

/// DFU 1.1 state codes (GETSTATUS `bState`).
pub mod state {
    pub const DFU_IDLE: u8 = 2;
    pub const DFU_DNLOAD_IDLE: u8 = 5;
    pub const DFU_MANIFEST: u8 = 7;
    pub const DFU_ERROR: u8 = 10;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Checking the bootloader and bringing it to dfuIDLE.
    Preparing,
    Erasing {
        done: u32,
        total: u32,
    },
    Writing {
        done: usize,
        total: usize,
    },
    /// The zero-length download that ends the flash was sent.
    Leaving,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The bootloader left DFU mode; the duckyPad should restart on its own.
    Left,
    /// Every byte was written but the bootloader is still in DFU mode; press
    /// RESET on the board (or replug) to start the new firmware.
    StayedInBootloader,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FlashError {
    #[error("The connected device is not an STM32 DfuSe bootloader (DFU version {0:#06X}).")]
    NotDfuSe(u16),
    #[error("The bootloader does not accept downloads.")]
    CannotDownload,
    #[error("{0}")]
    Layout(#[from] LayoutError),
    #[error(
        "The bootloader is busy (state {0}) and would not return to idle. Unplug the duckyPad and put it in DFU mode again."
    )]
    NotIdle(u8),
    #[error(
        "The duckyPad disconnected after {written} bytes. It is still safe: put it in DFU mode again and retry."
    )]
    Disconnected { written: usize },
    #[error(
        "The bootloader stopped answering after {written} bytes. Put the duckyPad in DFU mode again and retry."
    )]
    Timeout { written: usize },
    #[error(
        "The bootloader reported an error: {text} (code {status}). Retry; if it happens again, unplug and put the duckyPad in DFU mode again."
    )]
    Device { status: u8, text: &'static str },
    #[error("Unexpected answer from the bootloader: {0}")]
    Protocol(String),
    #[error("Cancelled before anything was erased.")]
    Cancelled,
}

/// Short meaning of a DFU 1.1 `bStatus` code.
pub fn status_text(status: u8) -> &'static str {
    match status {
        0x00 => "no error",
        0x01 => "the file is not meant for this device",
        0x02 => "the file failed a device check",
        0x03 => "the device could not write memory",
        0x04 => "erasing memory failed",
        0x05 => "the erase check failed",
        0x06 => "programming memory failed",
        0x07 => "programmed memory failed verification",
        0x08 => "an address is out of range",
        0x09 => "the download ended before the device had all the data",
        0x0A => "the device's firmware is corrupt",
        0x0B => "vendor-specific error",
        0x0C => "unexpected USB reset",
        0x0D => "unexpected power-on reset",
        0x0E => "unknown error",
        0x0F => "the device refused an unexpected request",
        _ => "unrecognised status",
    }
}

fn bcd(v: (u8, u8)) -> u16 {
    (u16::from(v.0) << 8) | u16::from(v.1)
}

fn from_transport(e: TransportError, written: usize) -> FlashError {
    match e {
        TransportError::Disconnected => FlashError::Disconnected { written },
        TransportError::Timeout => FlashError::Timeout { written },
        other => FlashError::Protocol(other.to_string()),
    }
}

/// (bStatus, bState) from GETSTATUS.
fn get_status<T: Transport>(t: &T) -> Result<(u8, u8), FlashError> {
    let mut buf = [0u8; 6];
    let n = t
        .control_in(DFU_GETSTATUS, 0, &mut buf)
        .map_err(|e| from_transport(e, 0))?;
    if n < 6 {
        return Err(FlashError::Protocol(format!("status reply of {n} bytes")));
    }
    Ok((buf[0], buf[4]))
}

/// GETSTATUS; CLRSTATUS on dfuERROR, ABORT on any other state; then it must
/// read dfuIDLE (as dfu-util's `dfu_abort_to_idle` and start-up checks do).
fn prepare<T: Transport>(t: &T) -> Result<(), FlashError> {
    let (_, s) = get_status(t)?;
    match s {
        state::DFU_IDLE => return Ok(()),
        state::DFU_ERROR => {
            t.control_out(DFU_CLRSTATUS, 0, &[])
                .map_err(|e| from_transport(e, 0))?;
        }
        _ => {
            t.control_out(DFU_ABORT, 0, &[])
                .map_err(|e| from_transport(e, 0))?;
        }
    }
    let (_, s) = get_status(t)?;
    if s == state::DFU_IDLE {
        Ok(())
    } else {
        Err(FlashError::NotIdle(s))
    }
}

/// Flashes `image` through `t`. Cancel is honoured until the first erase.
pub fn flash<T: Transport>(
    t: &T,
    image: &FirmwareImage,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, FlashError> {
    let f = t.functional();
    if f.dfu_version != DFUSE_VERSION {
        return Err(FlashError::NotDfuSe(bcd(f.dfu_version)));
    }
    if !f.can_download {
        return Err(FlashError::CannotDownload);
    }
    if f.transfer_size == 0 {
        return Err(FlashError::Protocol("transfer size 0".into()));
    }
    let layout = layout::parse(t.alt_name())?;
    let seg = layout.fit(image.address, image.payload.len())?;
    let pages = layout::pages_for(image.payload.len(), seg.page_size);
    let page_sizes = vec![seg.page_size; pages as usize];
    if cancel.load(Ordering::SeqCst) {
        return Err(FlashError::Cancelled);
    }
    tracing::info!(target: "dfu.flash.start", version = %image.version, bytes = image.payload.len(),
        pages, transfer_size = f.transfer_size, layout = t.alt_name());
    progress(Progress::Preparing);
    prepare(t)?;

    let seen = Cell::new(Seen::default());
    let result = {
        let io = Io::new(
            t,
            image.address,
            page_sizes,
            cancel,
            &seen,
            image.payload.len(),
            progress,
        );
        DfuSync::new(io).download_from_slice(&image.payload)
    };
    let s = seen.get();
    let outcome = match result {
        Ok(Some(_)) => match s.last_status {
            _ if !s.leaving => Err(FlashError::Protocol("the download ended early".into())),
            Some((_, state::DFU_IDLE)) => Ok(Outcome::StayedInBootloader),
            Some((status, state::DFU_ERROR)) => Err(FlashError::Device {
                status,
                text: status_text(status),
            }),
            _ => Ok(Outcome::Left),
        },
        // dfu-core reset the device because it neither detaches nor survives
        // manifestation.
        Ok(None) => Ok(Outcome::Left),
        Err(e) => classify_io(e, s),
    };
    match &outcome {
        Ok(o) => tracing::info!(target: "dfu.flash.done", outcome = ?o, written = s.written),
        Err(e) => tracing::warn!(target: "dfu.flash.failed", error = %e, written = s.written),
    }
    outcome
}

/// Errors from the download, read together with what the adapter saw.
fn classify_io(e: IoError, s: Seen) -> Result<Outcome, FlashError> {
    let device = |status: u8| FlashError::Device {
        status,
        text: status_text(status),
    };
    let last_error = match s.last_status {
        Some((status, state::DFU_ERROR)) => Some(status),
        _ => None,
    };
    if s.leaving {
        // After the zero-length download a DfuSe bootloader jumps to the new
        // firmware; it may vanish before or after answering.
        return match e {
            IoError::Transport(_) | IoError::Std(_) => Ok(Outcome::Left),
            IoError::Dfu(dfu_core::Error::InvalidState { got, .. }) => match got {
                State::DfuIdle => Ok(Outcome::StayedInBootloader),
                State::DfuError => Err(device(last_error.unwrap_or(0x0E))),
                _ => Ok(Outcome::Left),
            },
            IoError::Dfu(other) => Err(FlashError::Protocol(other.to_string())),
            IoError::Cancelled => Ok(Outcome::Left),
        };
    }
    match e {
        IoError::Cancelled => Err(FlashError::Cancelled),
        IoError::Transport(t) => match (t, last_error) {
            (TransportError::Stall | TransportError::Other(_), Some(status)) => Err(device(status)),
            (t, _) => Err(from_transport(t, s.written)),
        },
        IoError::Dfu(dfu_core::Error::InvalidState {
            got: State::DfuError,
            ..
        }) => Err(device(last_error.unwrap_or(0x0E))),
        IoError::Dfu(other) => Err(FlashError::Protocol(other.to_string())),
        IoError::Std(other) => Err(FlashError::Protocol(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::image::tests::{RANGE, real_image, tiny_payload};
    use crate::sim::{Faults, Leave, SimBootloader};

    fn run(
        sim: &SimBootloader,
        image: &FirmwareImage,
    ) -> (Result<Outcome, FlashError>, Vec<Progress>) {
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let r = flash(sim, image, &cancel, &mut |p| events.push(p));
        (r, events)
    }

    #[test]
    fn flashes_3_0_4_into_simulator() {
        let img = real_image();
        let sim = SimBootloader::new();
        let (r, events) = run(&sim, &img);
        assert_eq!(r, Ok(Outcome::Left));
        assert_eq!(sim.flash(0x0800_0000, img.payload.len()), img.payload);
        // 62,488 bytes over 2 KB pages: 31 pages erased, the rest untouched.
        assert_eq!(sim.erased_pages().len(), 31);
        let after = sim.flash(0x0800_0000 + 31 * 2048, 2048);
        assert!(
            after.iter().all(|&b| b == crate::sim::OLD_BYTE),
            "page 32 untouched"
        );
        let tail = sim.flash(0x0800_0000 + 62_488, 31 * 2048 - 62_488);
        assert!(
            tail.iter().all(|&b| b == 0xFF),
            "erased remainder of page 31"
        );
        assert!(sim.left());
        // Progress: preparing, 31 erases, 31 blocks, leaving.
        assert_eq!(events.first(), Some(&Progress::Preparing));
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Progress::Erasing { .. }))
                .count(),
            31
        );
        assert_eq!(
            events
                .iter()
                .rev()
                .find(|e| matches!(e, Progress::Writing { .. })),
            Some(&Progress::Writing {
                done: 62_488,
                total: 62_488
            })
        );
        assert_eq!(events.last(), Some(&Progress::Leaving));
        // Order on the wire: all erases, then one set-address, then blocks 2.., then the zero-length download.
        let dn: Vec<_> = sim
            .requests()
            .into_iter()
            .filter(|r| !r.dir_in && r.request == 1)
            .collect();
        assert!(
            dn[..31]
                .iter()
                .all(|r| r.value == 0 && r.first == Some(0x41))
        );
        assert_eq!((dn[31].value, dn[31].first, dn[31].len), (0, Some(0x21), 5));
        assert!(
            dn[32..63]
                .iter()
                .enumerate()
                .all(|(i, r)| usize::from(r.value) == i + 2)
        );
        assert_eq!((dn[63].len, dn.len()), (0, 64));
    }

    #[test]
    fn transfer_size_and_poll_timeouts_are_honoured() {
        let img = real_image();
        let sim = SimBootloader::new()
            .with_transfer_size(1024)
            .with_faults(Faults {
                busy_polls: 3,
                ..Faults::default()
            });
        let (r, _) = run(&sim, &img);
        assert_eq!(r, Ok(Outcome::Left));
        assert_eq!(sim.flash(0x0800_0000, img.payload.len()), img.payload);
        assert_eq!(sim.data_blocks(), 62); // ceil(62,488 / 1024)
        assert!(
            sim.requests()
                .iter()
                .filter(|r| !r.dir_in && r.request == 1)
                .all(|r| r.len <= 1024)
        );
    }

    #[test]
    fn clears_error_and_aborts_stale_download() {
        let img = real_image();
        for initial in [
            state::DFU_ERROR,
            state::DFU_DNLOAD_IDLE,
            9, /* dfuUPLOAD-IDLE */
        ] {
            let sim = SimBootloader::new().with_faults(Faults {
                initial_state: initial,
                ..Faults::default()
            });
            let (r, _) = run(&sim, &img);
            assert_eq!(r, Ok(Outcome::Left), "initial state {initial}");
            assert_eq!(sim.flash(0x0800_0000, img.payload.len()), img.payload);
            let first_out = sim.requests().into_iter().find(|r| !r.dir_in).unwrap();
            let want = if initial == state::DFU_ERROR {
                DFU_CLRSTATUS
            } else {
                DFU_ABORT
            };
            assert_eq!(first_out.request, want);
        }
    }

    #[test]
    fn stuck_bootloader_is_not_idle() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            stuck_state: Some(4),
            ..Faults::default()
        });
        let (r, _) = run(&sim, &img);
        assert_eq!(r, Err(FlashError::NotIdle(4)));
        assert!(sim.erased_pages().is_empty());
    }

    #[test]
    fn unplugged_mid_write_then_retry() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            disconnect_after_blocks: Some(10),
            ..Faults::default()
        });
        let (r, _) = run(&sim, &img);
        assert_eq!(r, Err(FlashError::Disconnected { written: 10 * 2048 }));
        assert!(!sim.left());
        // The ROM bootloader is still there after replugging: a fresh attempt works.
        let again = SimBootloader::new();
        assert_eq!(run(&again, &img).0, Ok(Outcome::Left));
        assert_eq!(again.flash(0x0800_0000, img.payload.len()), img.payload);
    }

    #[test]
    fn unplugged_during_erase_or_before_start() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            disconnect_at_transfer: Some(12),
            ..Faults::default()
        });
        assert!(matches!(
            run(&sim, &img).0,
            Err(FlashError::Disconnected { written: 0 })
        ));
        let sim = SimBootloader::new().with_faults(Faults {
            disconnect_at_transfer: Some(1),
            ..Faults::default()
        });
        assert_eq!(
            run(&sim, &img).0,
            Err(FlashError::Disconnected { written: 0 })
        );
    }

    #[test]
    fn timeout_is_reported() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            timeout_at_transfer: Some(80),
            ..Faults::default()
        });
        assert!(matches!(run(&sim, &img).0, Err(FlashError::Timeout { .. })));
    }

    #[test]
    fn device_error_status_stops_flash() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            error_on_block: Some((5, 0x03)),
            ..Faults::default()
        });
        let (r, events) = run(&sim, &img);
        assert_eq!(
            r,
            Err(FlashError::Device {
                status: 0x03,
                text: "the device could not write memory"
            })
        );
        assert!(!events.contains(&Progress::Leaving));
        assert!(
            sim.requests()
                .iter()
                .all(|r| r.dir_in || r.request != 1 || r.len > 0),
            "no zero-length download"
        );
        assert!(!sim.left());
    }

    #[test]
    fn writing_unerased_flash_fails() {
        // A bootloader that ignores erase: programming over old bytes fails.
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            ignore_erase: true,
            ..Faults::default()
        });
        assert_eq!(
            run(&sim, &img).0,
            Err(FlashError::Device {
                status: 0x06,
                text: "programming memory failed"
            })
        );
    }

    #[test]
    fn image_must_fit_layout() {
        let img = real_image();
        for layout in [
            "@Internal Flash  /0x08000000/016*0002Kg",
            "@Internal Flash  /0x08000000/064*0002Ka",
            "@Internal Flash  /0x08004000/064*0002Kg",
        ] {
            let sim = SimBootloader::new().with_layout(layout);
            let (r, events) = run(&sim, &img);
            assert!(matches!(r, Err(FlashError::Layout(_))), "{layout}: {r:?}");
            assert!(events.is_empty());
            assert!(sim.requests().is_empty(), "nothing sent for {layout}");
        }
        let sim = SimBootloader::new().with_layout("garbage");
        assert!(matches!(
            run(&sim, &img).0,
            Err(FlashError::Layout(LayoutError::Unreadable(_)))
        ));
    }

    #[test]
    fn not_a_dfuse_bootloader() {
        let img = real_image();
        let mut f = SimBootloader::default_functional();
        f.dfu_version = (1, 0x10);
        let sim = SimBootloader::new().with_functional(f);
        assert_eq!(run(&sim, &img).0, Err(FlashError::NotDfuSe(0x0110)));
        let mut f = SimBootloader::default_functional();
        f.can_download = false;
        let sim = SimBootloader::new().with_functional(f);
        assert_eq!(run(&sim, &img).0, Err(FlashError::CannotDownload));
        assert!(sim.requests().is_empty());
    }

    #[test]
    fn stayed_in_bootloader() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            leave: Leave::Stays,
            ..Faults::default()
        });
        assert_eq!(run(&sim, &img).0, Ok(Outcome::StayedInBootloader));
        assert_eq!(sim.flash(0x0800_0000, img.payload.len()), img.payload);
    }

    #[test]
    fn every_way_of_leaving_counts_as_left() {
        let img = real_image();
        for leave in [
            Leave::Reports,
            Leave::Silent,
            Leave::WaitReset,
            Leave::Stalls,
        ] {
            let sim = SimBootloader::new().with_faults(Faults {
                leave,
                ..Faults::default()
            });
            assert_eq!(run(&sim, &img).0, Ok(Outcome::Left), "{leave:?}");
        }
        // A bootloader that is neither manifestation tolerant nor detaching is
        // reset by the host.
        let mut f = SimBootloader::default_functional();
        f.will_detach = false;
        let sim = SimBootloader::new().with_functional(f);
        assert_eq!(run(&sim, &img).0, Ok(Outcome::Left));
        assert_eq!(sim.resets(), 1);
    }

    #[test]
    fn firmware_rejected_at_manifest() {
        let img = real_image();
        let sim = SimBootloader::new().with_faults(Faults {
            leave: Leave::Rejects(0x0A),
            ..Faults::default()
        });
        assert_eq!(
            run(&sim, &img).0,
            Err(FlashError::Device {
                status: 0x0A,
                text: "the device's firmware is corrupt"
            })
        );
    }

    #[test]
    fn cancel_before_first_erase() {
        let img = real_image();
        let sim = SimBootloader::new();
        let cancel = AtomicBool::new(true);
        assert_eq!(
            flash(&sim, &img, &cancel, &mut |_| {}),
            Err(FlashError::Cancelled)
        );
        assert!(sim.erased_pages().is_empty());
    }

    #[test]
    fn cancel_after_erase_started_is_ignored() {
        let img = real_image();
        let sim = SimBootloader::new();
        let cancel = AtomicBool::new(false);
        let r = flash(&sim, &img, &cancel, &mut |p| {
            if matches!(p, Progress::Erasing { done: 1, .. }) {
                cancel.store(true, Ordering::SeqCst);
            }
        });
        assert_eq!(r, Ok(Outcome::Left));
        assert_eq!(sim.flash(0x0800_0000, img.payload.len()), img.payload);
    }

    #[test]
    fn small_image_one_page() {
        let mut payload = tiny_payload(100);
        payload[50] = 0x42;
        let img = FirmwareImage {
            version: *RANGE.start(),
            name: "duckypad_v3.0.0.dfu".into(),
            address: 0x0800_0000,
            payload: payload.clone(),
            file_len: 0,
            crc: 0,
        };
        let sim = SimBootloader::new();
        assert_eq!(run(&sim, &img).0, Ok(Outcome::Left));
        assert_eq!(sim.erased_pages().len(), 1);
        assert_eq!(sim.flash(0x0800_0000, 100), payload);
    }

    #[test]
    fn status_texts() {
        assert_eq!(status_text(0x08), "an address is out of range");
        assert_eq!(status_text(0x42), "unrecognised status");
    }
}

/// A real flash, run by Nilesh only (`needs-hardware`). Needs the duckyPad in
/// DFU mode, `DP_DFU_FILE` pointing at a `.dfu` file and
/// `DP_DFU_I_AM_SURE=flash` to confirm.
#[cfg(test)]
mod hw {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    #[ignore = "flashes the real duckyPad; run by hand with the device in DFU mode"]
    fn reflash_real_device() {
        if std::env::var("DP_DFU_I_AM_SURE").as_deref() != Ok("flash") {
            panic!("set DP_DFU_I_AM_SURE=flash to confirm");
        }
        let path = std::env::var("DP_DFU_FILE").expect("DP_DFU_FILE");
        let bytes = std::fs::read(&path).unwrap();
        let range = crate::image::tests::RANGE;
        let img = FirmwareImage::from_file(&path, &bytes, &range).unwrap();
        let info = crate::detect::single().unwrap();
        let t = crate::transport::NusbTransport::open(&info, 0).unwrap();
        let cancel = AtomicBool::new(false);
        let r = flash(&t, &img, &cancel, &mut |p| eprintln!("{p:?}"));
        eprintln!("{r:?}");
        assert!(r.is_ok());
    }
}
