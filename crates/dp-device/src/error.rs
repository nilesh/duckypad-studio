use std::time::Duration;

use dp_proto::transport::TransportError;
use dp_proto::{CommandId, FirmwareVersion, ProtoError, Status};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DeviceError {
    #[error("no duckyPad (2020) found")]
    NotFound,
    #[error("the duckyPad was disconnected")]
    Disconnected,
    #[error("the duckyPad did not reply within {0:?}")]
    Timeout(Duration),
    #[error("the duckyPad is busy (a macro is running or a menu is open); waited {0:?}")]
    Busy(Duration),
    #[error(
        "macOS refused access to the duckyPad ({0}). Check Input Monitoring in System Settings > Privacy & Security, then try again"
    )]
    PermissionDenied(String),
    #[error("{command:?} failed with status {status:?}")]
    Status { command: CommandId, status: Status },
    #[error("SD card error {code} on {path}")]
    FatFs { path: String, code: u8 },
    #[error("firmware {0} is outside the supported range 3.0.0 to 3.10.0; the device is read-only")]
    ReadOnly(FirmwareVersion),
    #[error("device model {0} is not a duckyPad (2020)")]
    WrongModel(u8),
    #[error("another operation holds the device for file access")]
    Leased,
    #[error("after the reset, duckyPad {serial} did not come back within {waited:?}")]
    NotBackAfterReset { serial: String, waited: Duration },
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("HID error: {0}")]
    Io(String),
}

impl DeviceError {
    /// True if the device is gone and the connection must be rebuilt.
    pub fn is_disconnect(&self) -> bool {
        matches!(self, DeviceError::Disconnected | DeviceError::Io(_))
    }
}

impl From<TransportError> for DeviceError {
    fn from(e: TransportError) -> Self {
        match e {
            TransportError::Disconnected => DeviceError::Disconnected,
            TransportError::Timeout(d) => DeviceError::Timeout(d),
            TransportError::Io(msg) => classify_io(msg),
            TransportError::Proto(p) => DeviceError::from(p),
        }
    }
}

impl From<ProtoError> for DeviceError {
    fn from(e: ProtoError) -> Self {
        DeviceError::Protocol(e.to_string())
    }
}

/// macOS IOKit codes seen in spike DPS-004: `0xE00002E2` (not permitted) on
/// write from a process without access, `0xE00002C1` (privilege violation) on
/// exclusive open without root.
fn classify_io(msg: String) -> DeviceError {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("not permitted")
        || lower.contains("privilege violation")
        || lower.contains("0xe00002e2")
        || lower.contains("0xe00002c1")
    {
        DeviceError::PermissionDenied(msg)
    } else {
        DeviceError::Io(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_errors_from_spike_are_classified() {
        let e: DeviceError = TransportError::Io(
            "hidapi error: IOHIDDeviceSetReport failed: (0xE00002E2) (iokit/common) not permitted"
                .into(),
        )
        .into();
        assert!(matches!(e, DeviceError::PermissionDenied(_)));
        assert!(e.to_string().contains("Input Monitoring"));
        let other: DeviceError = TransportError::Io("pipe broke".into()).into();
        assert!(matches!(other, DeviceError::Io(_)));
        assert!(other.is_disconnect());
    }
}
