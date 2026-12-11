//! Finding and opening devices.

use dp_proto::transport::Transport;

use crate::DeviceError;

/// A device interface that may be a duckyPad command interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Opaque, connector-specific identifier (the HID path for hidapi).
    pub id: String,
}

/// Lists and opens candidate interfaces. The session confirms each one with
/// query-info.
pub trait Connector: Send {
    fn list(&mut self) -> Result<Vec<Found>, DeviceError>;
    fn open(&mut self, found: &Found) -> Result<Box<dyn Transport>, DeviceError>;
}

#[cfg(feature = "hid")]
mod hid {
    use std::collections::HashMap;

    use dp_proto::hid::{Candidate, HidApi, HidTransport, list_candidates, new_api};
    use dp_proto::transport::Transport;

    use super::{Connector, Found};
    use crate::DeviceError;

    /// Real devices through hidapi, opened non-exclusively (DEC-001).
    pub struct HidConnector {
        api: Option<HidApi>,
        seen: HashMap<String, Candidate>,
    }

    impl std::fmt::Debug for HidConnector {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("HidConnector")
        }
    }

    impl HidConnector {
        pub fn new() -> Self {
            HidConnector {
                api: None,
                seen: HashMap::new(),
            }
        }

        fn api(&mut self) -> Result<&mut HidApi, DeviceError> {
            if self.api.is_none() {
                self.api = Some(new_api()?);
            }
            self.api
                .as_mut()
                .ok_or_else(|| DeviceError::Io("hidapi not initialised".into()))
        }
    }

    impl Default for HidConnector {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Connector for HidConnector {
        fn list(&mut self) -> Result<Vec<Found>, DeviceError> {
            let candidates = list_candidates(self.api()?)?;
            self.seen.clear();
            Ok(candidates
                .into_iter()
                .map(|c| {
                    let id = c.path.to_string_lossy().into_owned();
                    self.seen.insert(id.clone(), c);
                    Found { id }
                })
                .collect())
        }

        fn open(&mut self, found: &Found) -> Result<Box<dyn Transport>, DeviceError> {
            let candidate = self
                .seen
                .get(&found.id)
                .cloned()
                .ok_or(DeviceError::NotFound)?;
            let api = self.api()?;
            Ok(Box::new(HidTransport::open(api, &candidate)?))
        }
    }
}

#[cfg(feature = "hid")]
pub use hid::HidConnector;

#[cfg(any(test, feature = "fake"))]
mod fake {
    use dp_proto::fake::FakeDuckyPad;
    use dp_proto::transport::Transport;

    use super::{Connector, Found};
    use crate::DeviceError;

    /// Connector over one [`FakeDuckyPad`]. A device that was reset comes back
    /// on the next `list`, like a real device re-enumerating.
    #[derive(Debug, Clone)]
    pub struct FakeConnector {
        pub device: FakeDuckyPad,
    }

    impl FakeConnector {
        pub fn new(device: FakeDuckyPad) -> Self {
            FakeConnector { device }
        }
    }

    impl Connector for FakeConnector {
        fn list(&mut self) -> Result<Vec<Found>, DeviceError> {
            if !self.device.is_present() {
                return Ok(Vec::new());
            }
            if self.device.needs_reconnect() {
                self.device.reconnect();
            }
            Ok(vec![Found { id: "fake".into() }])
        }

        fn open(&mut self, _found: &Found) -> Result<Box<dyn Transport>, DeviceError> {
            if !self.device.is_present() {
                return Err(DeviceError::NotFound);
            }
            Ok(Box::new(self.device.clone()))
        }
    }
}

#[cfg(any(test, feature = "fake"))]
pub use fake::FakeConnector;
