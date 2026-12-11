use std::ops::RangeInclusive;
use std::time::Duration;

use dp_proto::FirmwareVersion;

/// Firmware versions the official configurator accepts on this model
/// (`MIN_/MAX_DUCKYPAD_2020_FIRMWARE_VERSION` in `duckypad_config.py`).
/// Outside this range the session is read-only (DPS-025).
pub const SUPPORTED_FIRMWARE: RangeInclusive<FirmwareVersion> = FirmwareVersion {
    major: 3,
    minor: 0,
    patch: 0,
}..=FirmwareVersion {
    major: 3,
    minor: 10,
    patch: 0,
};

/// Timing used by the session and the actor. Tests shrink these.
#[derive(Debug, Clone)]
pub struct Timing {
    /// Wait for one reply.
    pub reply_timeout: Duration,
    /// First wait after BUSY; doubles up to `busy_max_delay`.
    pub busy_initial_delay: Duration,
    pub busy_max_delay: Duration,
    /// Give up after waiting this long in total.
    pub busy_total: Duration,
    /// Wait after a software reset before looking for the device again
    /// (the project context says at least 5 s).
    pub reset_wait: Duration,
    /// How long to look for the same serial after a reset.
    pub reenumerate_timeout: Duration,
    /// How often the actor checks for plug and unplug.
    pub poll_interval: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            reply_timeout: Duration::from_millis(2000),
            busy_initial_delay: Duration::from_millis(100),
            busy_max_delay: Duration::from_secs(2),
            busy_total: Duration::from_secs(30),
            reset_wait: Duration::from_secs(5),
            reenumerate_timeout: Duration::from_secs(15),
            poll_interval: Duration::from_secs(1),
        }
    }
}

impl Timing {
    /// Short timings for tests against the fake device.
    pub fn fast() -> Self {
        Timing {
            reply_timeout: Duration::from_millis(20),
            busy_initial_delay: Duration::from_millis(1),
            busy_max_delay: Duration::from_millis(4),
            busy_total: Duration::from_millis(60),
            reset_wait: Duration::from_millis(1),
            reenumerate_timeout: Duration::from_millis(100),
            poll_interval: Duration::from_millis(5),
        }
    }
}
