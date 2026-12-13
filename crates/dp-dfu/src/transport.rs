//! Class requests to a DFU interface, as a small trait so the flash logic runs
//! the same against the real bootloader (nusb) and the simulator.
//!
//! Requests and descriptor fields are from the USB DFU 1.1 specification:
//! DNLOAD 1, UPLOAD 2, GETSTATUS 3, CLRSTATUS 4, GETSTATE 5, ABORT 6; the
//! functional descriptor has type 0x21.

use thiserror::Error;

pub const DFU_DNLOAD: u8 = 1;
pub const DFU_GETSTATUS: u8 = 3;
pub const DFU_CLRSTATUS: u8 = 4;
pub const DFU_ABORT: u8 = 6;
/// Interface class and subclass of a DFU interface (Application Specific, DFU).
pub const DFU_CLASS: u8 = 0xFE;
pub const DFU_SUBCLASS: u8 = 0x01;
/// bcdDFUVersion of a DfuSe bootloader, as (major, minor).
pub const DFUSE_VERSION: (u8, u8) = (0x01, 0x1A);

/// The DFU functional descriptor, as read by dfu-core.
pub use dfu_core::functional_descriptor::FunctionalDescriptor as Functional;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TransportError {
    #[error("the bootloader disconnected")]
    Disconnected,
    #[error("the bootloader refused the request (USB stall)")]
    Stall,
    #[error("the bootloader did not answer in time")]
    Timeout,
    #[error("USB error: {0}")]
    Other(String),
}

/// A claimed DFU interface with its alternate setting selected.
pub trait Transport {
    /// Class IN request to the interface. Returns the bytes read.
    fn control_in(&self, request: u8, value: u16, buf: &mut [u8]) -> Result<usize, TransportError>;
    /// Class OUT request to the interface. Returns the bytes written.
    fn control_out(&self, request: u8, value: u16, data: &[u8]) -> Result<usize, TransportError>;
    fn functional(&self) -> Functional;
    /// Name string of the selected alternate setting (the DfuSe memory layout).
    fn alt_name(&self) -> &str;
    /// USB port reset, for bootloaders that need the host to reset them after
    /// the download.
    fn usb_reset(&self) -> Result<(), TransportError>;
}

pub use real::NusbTransport;

mod real {
    use std::time::Duration;

    use nusb::MaybeFuture;
    use nusb::transfer::{ControlIn, ControlOut, ControlType, Recipient, TransferError};

    use super::{DFU_CLASS, DFU_SUBCLASS, Functional, Transport, TransportError};
    use crate::detect::BootloaderInfo;

    const TIMEOUT: Duration = Duration::from_secs(5);

    /// The STM32 ROM bootloader over nusb (DEC-017).
    pub struct NusbTransport {
        device: nusb::Device,
        interface: nusb::Interface,
        functional: Functional,
        alt_name: String,
    }

    impl std::fmt::Debug for NusbTransport {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NusbTransport")
                .field("interface", &self.interface.interface_number())
                .field("alt_name", &self.alt_name)
                .finish()
        }
    }

    fn map(e: TransferError) -> TransportError {
        match e {
            TransferError::Disconnected => TransportError::Disconnected,
            TransferError::Stall => TransportError::Stall,
            TransferError::Cancelled => TransportError::Timeout,
            other => TransportError::Other(other.to_string()),
        }
    }

    fn other(e: impl std::fmt::Display) -> TransportError {
        TransportError::Other(e.to_string())
    }

    impl NusbTransport {
        /// Opens the bootloader, claims its DFU interface, selects alternate
        /// setting `alt` and reads the functional descriptor and layout name.
        pub fn open(info: &BootloaderInfo, alt: u8) -> Result<NusbTransport, TransportError> {
            let device = info.info.open().wait().map_err(other)?;
            let (number, functional, string_index) = {
                let config = device.active_configuration().map_err(other)?;
                let alt_desc = config
                    .interface_alt_settings()
                    .find(|i| {
                        i.class() == DFU_CLASS
                            && i.subclass() == DFU_SUBCLASS
                            && i.alternate_setting() == alt
                    })
                    .ok_or_else(|| {
                        TransportError::Other(format!(
                            "no DFU interface with alternate setting {alt}"
                        ))
                    })?;
                let number = alt_desc.interface_number();
                // The functional descriptor follows the interface descriptor
                // of each alternate setting of the DFU interface.
                let functional = config
                    .interface_alt_settings()
                    .filter(|i| i.interface_number() == number)
                    .flat_map(|i| i.descriptors())
                    .find_map(|d| Functional::from_bytes(&d))
                    .ok_or_else(|| TransportError::Other("no DFU functional descriptor".into()))?
                    .map_err(other)?;
                (number, functional, alt_desc.string_index())
            };
            let interface = device.claim_interface(number).wait().map_err(other)?;
            interface.set_alt_setting(alt).wait().map_err(other)?;
            let alt_name = match string_index {
                Some(index) => {
                    let lang = device
                        .get_string_descriptor_supported_languages(TIMEOUT)
                        .wait()
                        .map_err(other)?
                        .next()
                        .unwrap_or(0x0409);
                    device
                        .get_string_descriptor(index, lang, TIMEOUT)
                        .wait()
                        .map_err(other)?
                }
                None => String::new(),
            };
            tracing::info!(target: "dfu.bootloader.opened", interface = number, %alt_name,
                transfer_size = functional.transfer_size);
            Ok(NusbTransport {
                device,
                interface,
                functional,
                alt_name,
            })
        }
    }

    impl Transport for NusbTransport {
        fn control_in(
            &self,
            request: u8,
            value: u16,
            buf: &mut [u8],
        ) -> Result<usize, TransportError> {
            let req = ControlIn {
                control_type: ControlType::Class,
                recipient: Recipient::Interface,
                request,
                value,
                index: u16::from(self.interface.interface_number()),
                length: u16::try_from(buf.len()).unwrap_or(u16::MAX),
            };
            let data = self
                .interface
                .control_in(req, TIMEOUT)
                .wait()
                .map_err(map)?;
            let n = data.len().min(buf.len());
            if let (Some(dst), Some(src)) = (buf.get_mut(..n), data.get(..n)) {
                dst.copy_from_slice(src);
            }
            Ok(n)
        }

        fn control_out(
            &self,
            request: u8,
            value: u16,
            data: &[u8],
        ) -> Result<usize, TransportError> {
            let req = ControlOut {
                control_type: ControlType::Class,
                recipient: Recipient::Interface,
                request,
                value,
                index: u16::from(self.interface.interface_number()),
                data,
            };
            self.interface
                .control_out(req, TIMEOUT)
                .wait()
                .map_err(map)?;
            Ok(data.len())
        }

        fn functional(&self) -> Functional {
            self.functional
        }

        fn alt_name(&self) -> &str {
            &self.alt_name
        }

        fn usb_reset(&self) -> Result<(), TransportError> {
            self.device.reset().wait().map_err(other)
        }
    }
}

impl<T: Transport + ?Sized> Transport for &T {
    fn control_in(&self, request: u8, value: u16, buf: &mut [u8]) -> Result<usize, TransportError> {
        (**self).control_in(request, value, buf)
    }
    fn control_out(&self, request: u8, value: u16, data: &[u8]) -> Result<usize, TransportError> {
        (**self).control_out(request, value, data)
    }
    fn functional(&self) -> Functional {
        (**self).functional()
    }
    fn alt_name(&self) -> &str {
        (**self).alt_name()
    }
    fn usb_reset(&self) -> Result<(), TransportError> {
        (**self).usb_reset()
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn control_in(&self, request: u8, value: u16, buf: &mut [u8]) -> Result<usize, TransportError> {
        (**self).control_in(request, value, buf)
    }
    fn control_out(&self, request: u8, value: u16, data: &[u8]) -> Result<usize, TransportError> {
        (**self).control_out(request, value, data)
    }
    fn functional(&self) -> Functional {
        (**self).functional()
    }
    fn alt_name(&self) -> &str {
        (**self).alt_name()
    }
    fn usb_reset(&self) -> Result<(), TransportError> {
        (**self).usb_reset()
    }
}
