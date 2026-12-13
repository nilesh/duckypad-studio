//! Checks after the duckyPad restarts on new firmware (DPS-133). dfu-core
//! cannot read flash back, so the duckyPad's own query-info reply confirms the
//! flash.

use std::time::Duration;

use dp_proto::DeviceInfo;

use crate::version::Version;

/// How long to wait for the duckyPad before showing the RESET hint.
pub const RECONNECT_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostCheck {
    /// Not back on USB yet.
    Pending,
    Ok,
    WrongVersion(Version),
    /// A different duckyPad (serial shown) is connected.
    OtherDevice(String),
}

/// Compares the duckyPad seen on HID with what was flashed.
pub fn verify(expected: Version, serial: &str, seen: Option<&DeviceInfo>) -> PostCheck {
    match seen {
        None => PostCheck::Pending,
        Some(info) if info.serial() != serial => PostCheck::OtherDevice(info.serial()),
        Some(info) if info.firmware == expected => PostCheck::Ok,
        Some(info) => PostCheck::WrongVersion(info.firmware),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recompile {
    NotNeeded,
    /// Upstream advises loading and saving profiles after a firmware update.
    Recommended,
}

/// Recompile after any version change, or when the old version is unknown.
pub fn recompile_advice(before: Option<Version>, after: Version) -> Recompile {
    match before {
        Some(b) if b == after => Recompile::NotNeeded,
        _ => Recompile::Recommended,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u8, minor: u8, patch: u8) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    fn info(serial: [u8; 4], firmware: Version) -> DeviceInfo {
        DeviceInfo {
            firmware,
            model: 20,
            serial_bytes: serial,
            current_profile: 1,
            is_sleeping: false,
            is_rtc_valid: true,
            utc_offset_minutes: 330,
            unix_time: 0,
        }
    }

    const SERIAL: [u8; 4] = [0x16, 0x60, 0x4A, 0x78];

    #[test]
    fn ok_when_same_serial_and_version() {
        let i = info(SERIAL, v(3, 0, 4));
        assert_eq!(verify(v(3, 0, 4), "16604A78", Some(&i)), PostCheck::Ok);
        assert_eq!(verify(v(3, 0, 4), "16604A78", None), PostCheck::Pending);
    }

    #[test]
    fn wrong_version() {
        let i = info(SERIAL, v(3, 0, 3));
        assert_eq!(
            verify(v(3, 0, 4), "16604A78", Some(&i)),
            PostCheck::WrongVersion(v(3, 0, 3))
        );
    }

    #[test]
    fn other_device() {
        let i = info([1, 2, 3, 4], v(3, 0, 4));
        assert_eq!(
            verify(v(3, 0, 4), "16604A78", Some(&i)),
            PostCheck::OtherDevice("01020304".into())
        );
    }

    #[test]
    fn recompile_only_after_change() {
        assert_eq!(
            recompile_advice(Some(v(3, 0, 3)), v(3, 0, 4)),
            Recompile::Recommended
        );
        assert_eq!(
            recompile_advice(Some(v(3, 0, 4)), v(3, 0, 4)),
            Recompile::NotNeeded
        );
        assert_eq!(
            recompile_advice(Some(v(3, 1, 0)), v(3, 0, 4)),
            Recompile::Recommended
        );
        assert_eq!(recompile_advice(None, v(3, 0, 4)), Recompile::Recommended);
    }
}
