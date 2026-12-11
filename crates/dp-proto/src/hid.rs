//! Real USB transport through hidapi (DPS-013).
//!
//! macOS: hidapi opens devices exclusively by default, which needs root for a
//! keyboard-class device. We build hidapi with `macos-shared-device` and also call
//! `set_open_exclusive(false)`, so the app can open the command interface without
//! sudo. Whether Input Monitoring is still required is checked in spike DPS-004.

use std::ffi::CString;
use std::time::Duration;

pub use hidapi::HidApi;
use hidapi::HidDevice;

use crate::packet::{PACKET_LEN, Packet};
use crate::transport::{Transport, TransportError};
use crate::{COMMAND_USAGE, PID_DUCKYPAD_2020, VID};

/// One HID interface of a connected duckyPad (2020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: CString,
    pub usb_serial: Option<String>,
    pub product: Option<String>,
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: i32,
}

/// Creates the hidapi context with non-exclusive opening on macOS.
pub fn new_api() -> Result<HidApi, TransportError> {
    let api = HidApi::new().map_err(io)?;
    #[cfg(target_os = "macos")]
    api.set_open_exclusive(false);
    Ok(api)
}

/// Lists the duckyPad (2020) command interfaces.
///
/// Matches VID/PID, then prefers interfaces whose usage is `0x3A`. If the backend
/// does not report usages (some Linux backends report 0), returns every
/// interface of the device, like the official client does outside Windows; the
/// caller then keeps the ones that answer query-info.
pub fn list_candidates(api: &mut HidApi) -> Result<Vec<Candidate>, TransportError> {
    api.refresh_devices().map_err(io)?;
    let all: Vec<Candidate> = api
        .device_list()
        .filter(|d| d.vendor_id() == VID && d.product_id() == PID_DUCKYPAD_2020)
        .map(|d| Candidate {
            path: d.path().to_owned(),
            usb_serial: d.serial_number().map(str::to_owned),
            product: d.product_string().map(str::to_owned),
            usage_page: d.usage_page(),
            usage: d.usage(),
            interface_number: d.interface_number(),
        })
        .collect();
    let command: Vec<Candidate> = all
        .iter()
        .filter(|c| c.usage == COMMAND_USAGE)
        .cloned()
        .collect();
    let mut out = if command.is_empty() { all } else { command };
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    tracing::debug!(count = out.len(), "duckyPad HID candidates");
    Ok(out)
}

/// An open HID interface.
pub struct HidTransport {
    device: HidDevice,
}

impl std::fmt::Debug for HidTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HidTransport")
    }
}

impl HidTransport {
    pub fn open(api: &HidApi, candidate: &Candidate) -> Result<Self, TransportError> {
        let device = api.open_path(&candidate.path).map_err(io)?;
        Ok(HidTransport { device })
    }
}

impl HidTransport {
    /// macOS only: whether hidapi opened the device in exclusive (seize) mode.
    #[cfg(target_os = "macos")]
    pub fn is_open_exclusive(&self) -> Result<bool, TransportError> {
        self.device.is_open_exclusive().map_err(io)
    }
}

impl Transport for HidTransport {
    fn write(&mut self, packet: &Packet) -> Result<(), TransportError> {
        let n = self.device.write(packet.as_bytes()).map_err(io)?;
        if n == 0 {
            return Err(TransportError::Disconnected);
        }
        Ok(())
    }

    fn read(&mut self, timeout: Duration) -> Result<Packet, TransportError> {
        let mut buf = [0u8; PACKET_LEN];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        let n = self.device.read_timeout(&mut buf, ms).map_err(io)?;
        if n == 0 {
            return Err(TransportError::Timeout(timeout));
        }
        Ok(Packet::parse_reply(buf.get(..n).unwrap_or(&[]))?)
    }
}

fn io(e: hidapi::HidError) -> TransportError {
    TransportError::Io(e.to_string())
}
