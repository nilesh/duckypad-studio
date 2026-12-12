//! Start at login (DPS-122, DEC-015).
//!
//! The app bundle ships a launchd property list in
//! `Contents/Library/LaunchAgents/<bundle id>.login.plist` whose
//! `BundleProgram` is the app's own executable and whose
//! `ProgramArguments` add [`LAUNCHED_AT_LOGIN`]. Registering it with
//! `SMAppService.agent(plistName:)` makes macOS start the app at login with
//! that argument, so the app can start without a window.

/// The argument the login agent passes (see `assets/launchd/`).
pub const LAUNCHED_AT_LOGIN: &str = "--launched-at-login";

/// True when this process was started by the login agent.
pub fn launched_at_login() -> bool {
    std::env::args().any(|a| a == LAUNCHED_AT_LOGIN)
}

/// `SMAppServiceStatus`, as the menu shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginItemStatus {
    Enabled,
    NotRegistered,
    /// macOS asks the user to allow it in System Settings › General › Login Items.
    RequiresApproval,
    /// No agent plist in the bundle (for example a plain `cargo run`).
    NotFound,
}

/// Maps `SMAppServiceStatus` raw values (ServiceManagement `SMAppService.h`:
/// NotRegistered 0, Enabled 1, RequiresApproval 2, NotFound 3).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn status_from(raw: isize) -> LoginItemStatus {
    match raw {
        0 => LoginItemStatus::NotRegistered,
        1 => LoginItemStatus::Enabled,
        2 => LoginItemStatus::RequiresApproval,
        _ => LoginItemStatus::NotFound,
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod imp {
    use objc2::rc::Retained;
    use objc2_foundation::{NSBundle, NSString};
    use objc2_service_management::SMAppService;

    use super::{LoginItemStatus, status_from};

    fn service() -> Option<Retained<SMAppService>> {
        let bundle_id = NSBundle::mainBundle().bundleIdentifier()?;
        let plist = NSString::from_str(&format!("{bundle_id}.login.plist"));
        // SAFETY: a valid NSString; macOS 13 or later is the app's minimum
        // (Info.plist LSMinimumSystemVersion), where this API exists.
        Some(unsafe { SMAppService::agentServiceWithPlistName(&plist) })
    }

    pub fn status() -> LoginItemStatus {
        match service() {
            // SAFETY: reading a property of a valid service object.
            Some(s) => status_from(unsafe { s.status() }.0),
            None => LoginItemStatus::NotFound,
        }
    }

    pub fn register() -> Result<(), String> {
        let s = service().ok_or("this copy of the app has no bundle identifier")?;
        // SAFETY: a valid service object; errors come back as NSError.
        unsafe { s.registerAndReturnError() }.map_err(|e| e.localizedDescription().to_string())
    }

    pub fn unregister() -> Result<(), String> {
        let s = service().ok_or("this copy of the app has no bundle identifier")?;
        // SAFETY: as for register.
        unsafe { s.unregisterAndReturnError() }.map_err(|e| e.localizedDescription().to_string())
    }

    pub fn open_settings() {
        // SAFETY: a class method with no arguments (macOS 13 or later).
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::LoginItemStatus;

    pub fn status() -> LoginItemStatus {
        LoginItemStatus::NotFound
    }
    pub fn register() -> Result<(), String> {
        Err("Start at login needs macOS".into())
    }
    pub fn unregister() -> Result<(), String> {
        Err("Start at login needs macOS".into())
    }
    pub fn open_settings() {}
}

/// The login agent's registration status.
pub fn status() -> LoginItemStatus {
    imp::status()
}

/// Registers the login agent. Err holds macOS's message.
pub fn register() -> Result<(), String> {
    imp::register()
}

pub fn unregister() -> Result<(), String> {
    imp::unregister()
}

/// System Settings › General › Login Items.
pub fn open_settings() {
    imp::open_settings()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(status_from(0), LoginItemStatus::NotRegistered);
        assert_eq!(status_from(1), LoginItemStatus::Enabled);
        assert_eq!(status_from(2), LoginItemStatus::RequiresApproval);
        assert_eq!(status_from(3), LoginItemStatus::NotFound);
        assert_eq!(status_from(-7), LoginItemStatus::NotFound);
    }
}
