//! macOS permission checks for duckyPad Studio (DPS-100).
//!
//! Talking to the duckyPad can need the Input Monitoring permission, because
//! the device includes a keyboard interface. The app asks only when a check
//! says it is missing, explains why, and keeps folder editing working without
//! it (DPS-090).

pub mod app;
pub mod color_panel;
pub mod frontmost;
pub mod login_item;
pub mod status_item;

/// Whether the app may receive input from HID devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Granted,
    Denied,
    /// Not asked yet (or not macOS).
    Unknown,
}

/// System Settings, Privacy & Security, Input Monitoring.
pub const INPUT_MONITORING_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";

/// `IOHIDCheckAccess(kIOHIDRequestTypeListenEvent)`.
pub fn input_monitoring() -> Access {
    imp::check()
}

/// `IOHIDRequestAccess(kIOHIDRequestTypeListenEvent)`: shows the system
/// prompt the first time; returns true when access is granted.
pub fn request_input_monitoring() -> bool {
    imp::request()
}

/// Maps an `IOHIDAccessType` value. Values from `IOHIDLib.h` in the macOS
/// SDK (`hidsystem/IOHIDLib.h`): Granted 0, Denied 1, Unknown 2.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn access_from(raw: u32) -> Access {
    match raw {
        0 => Access::Granted,
        1 => Access::Denied,
        _ => Access::Unknown,
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod imp {
    use super::{Access, access_from};

    /// `kIOHIDRequestTypeListenEvent`: second value of `IOHIDRequestType`
    /// (`kIOHIDRequestTypePostEvent` is 0) in `hidsystem/IOHIDLib.h`.
    const LISTEN_EVENT: u32 = 1;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDCheckAccess(request_type: u32) -> u32;
        fn IOHIDRequestAccess(request_type: u32) -> bool;
    }

    pub fn check() -> Access {
        // SAFETY: IOHIDCheckAccess takes an enum by value, has no pointer
        // arguments and is documented as safe to call from any thread.
        access_from(unsafe { IOHIDCheckAccess(LISTEN_EVENT) })
    }

    pub fn request() -> bool {
        // SAFETY: same as above; it may show a system prompt and returns a bool.
        unsafe { IOHIDRequestAccess(LISTEN_EVENT) }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::Access;

    pub fn check() -> Access {
        Access::Unknown
    }

    pub fn request() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_access_values_from_the_sdk() {
        assert_eq!(access_from(0), Access::Granted);
        assert_eq!(access_from(1), Access::Denied);
        assert_eq!(access_from(2), Access::Unknown);
        assert_eq!(access_from(77), Access::Unknown);
    }

    #[test]
    fn check_returns_without_prompting() {
        let _ = input_monitoring();
    }
}
