//! Connection status shown in the toolbar (DPS-081) and the permission panel
//! trigger (DPS-090). Pure, so it is tested without a window.

use dp_device::ConnectionState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tone {
    Good,
    Busy,
    Warn,
    Bad,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub tone: Tone,
    /// Commands (read, save) can run now.
    pub can_use: bool,
    /// Saving is allowed (supported firmware).
    pub can_write: bool,
    /// macOS refused access: show the Input Monitoring panel.
    pub needs_permission: bool,
}

pub fn status(state: &ConnectionState) -> Status {
    match state {
        ConnectionState::Disconnected => Status {
            text: "Disconnected".into(),
            tone: Tone::Off,
            can_use: false,
            can_write: false,
            needs_permission: false,
        },
        ConnectionState::Ready { info, read_only } => Status {
            text: if *read_only {
                format!(
                    "duckyPad {} · firmware {} (read-only)",
                    info.serial(),
                    info.firmware
                )
            } else {
                format!("duckyPad {} · firmware {}", info.serial(), info.firmware)
            },
            tone: if *read_only { Tone::Warn } else { Tone::Good },
            can_use: true,
            can_write: !read_only,
            needs_permission: false,
        },
        ConnectionState::FileAccess { info } => Status {
            text: format!("duckyPad {} · busy, keys paused", info.serial()),
            tone: Tone::Busy,
            can_use: false,
            can_write: false,
            needs_permission: false,
        },
        ConnectionState::Resetting => Status {
            text: "duckyPad restarting".into(),
            tone: Tone::Busy,
            can_use: false,
            can_write: false,
            needs_permission: false,
        },
        ConnectionState::Error(msg) => {
            let needs_permission = msg.contains("Input Monitoring");
            Status {
                text: if needs_permission {
                    "No permission to open the duckyPad".into()
                } else {
                    format!("Error: {msg}")
                },
                tone: Tone::Bad,
                can_use: false,
                can_write: false,
                needs_permission,
            }
        }
    }
}

/// System Settings, Privacy & Security, Input Monitoring.
pub const INPUT_MONITORING_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";

#[cfg(test)]
mod tests {
    use super::*;
    use dp_device::DeviceError;

    #[test]
    fn disconnected_disables_commands() {
        let s = status(&ConnectionState::Disconnected);
        assert_eq!(s.text, "Disconnected");
        assert!(!s.can_use && !s.can_write);
    }

    #[test]
    fn permission_error_asks_for_input_monitoring() {
        let msg = DeviceError::PermissionDenied("0xE00002E2".into()).to_string();
        let s = status(&ConnectionState::Error(msg));
        assert!(s.needs_permission);
        assert!(!s.can_use);
        let other = status(&ConnectionState::Error("pipe broke".into()));
        assert!(!other.needs_permission);
    }
}
