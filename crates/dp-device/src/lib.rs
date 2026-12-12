//! One safe connection to a duckyPad (2020).
//!
//! - [`Session`]: a synchronous, open connection with BUSY backoff, file
//!   transfer, SD walk, reset and re-enumeration by serial.
//! - [`DeviceHandle`]: an actor thread that owns the session, polls for
//!   hot-plug, serialises every request and hands out file-access leases.
//! - [`Connector`]: finds and opens devices (hidapi, or the fake for tests).

mod actor;
mod config;
mod connector;
mod error;
mod session;

pub use actor::{ConnectionState, DeviceEvent, DeviceHandle, FileLease};
pub use config::{SUPPORTED_FIRMWARE, Timing};
pub use connector::{Connector, Found};
pub use error::DeviceError;
pub use session::{GotoOutcome, Session, WalkEntry};

#[cfg(feature = "hid")]
pub use connector::HidConnector;

#[cfg(any(test, feature = "fake"))]
pub use connector::FakeConnector;

pub use dp_proto::{DeviceInfo, FirmwareVersion, ProfileName, SdPath};
