//! Firmware versions as `major.minor.patch`, the same type the duckyPad reports
//! in its query-info reply.

pub use dp_proto::FirmwareVersion as Version;

/// Parses `3.0.4` (numbers only, each 0 to 255). A leading `v` is not accepted
/// here; file names are handled by [`from_file_name`].
pub fn parse(text: &str) -> Option<Version> {
    let mut parts = text.split('.');
    let mut next = || -> Option<u8> {
        let p = parts.next()?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse().ok()
    };
    let v = Version {
        major: next()?,
        minor: next()?,
        patch: next()?,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(v)
}

/// Version from an upstream firmware file name, `duckypad_v<version>.dfu`
/// (official configurator `src/check_update.py`, `get_firmware_update_status_dp20`).
pub fn from_file_name(name: &str) -> Option<Version> {
    parse(name.strip_prefix("duckypad_v")?.strip_suffix(".dfu")?)
}

/// The file name upstream uses for a version.
pub fn file_name(v: Version) -> String {
    format!("duckypad_v{v}.dfu")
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

    #[test]
    fn parses_plain_versions() {
        assert_eq!(parse("3.0.4"), Some(v(3, 0, 4)));
        assert_eq!(parse("3.10.0"), Some(v(3, 10, 0)));
        assert_eq!(parse("0.0.0"), Some(v(0, 0, 0)));
    }

    #[test]
    fn rejects_anything_else() {
        for bad in [
            "", "3", "3.0", "3.0.4.1", "v3.0.4", "3.0.x", "3..4", "3.0.-1", "3.0.256", " 3.0.4",
            "3.0.4 ", "+3.0.4",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn file_names() {
        assert_eq!(from_file_name("duckypad_v3.0.4.dfu"), Some(v(3, 0, 4)));
        assert_eq!(from_file_name("duckypad_v3.0.4.bin"), None);
        assert_eq!(from_file_name("DPP_FW_3.0.4.bin"), None);
        assert_eq!(from_file_name("duckypad_vX.dfu"), None);
        assert_eq!(file_name(v(3, 0, 4)), "duckypad_v3.0.4.dfu");
    }

    #[test]
    fn orders_numerically() {
        assert!(v(3, 10, 0) > v(3, 9, 0));
        assert!(v(3, 0, 10) > v(3, 0, 4));
        assert!(v(4, 0, 0) > v(3, 255, 255));
    }
}
