//! Finding the STM32 ROM bootloader (USB 0483:DF11) the duckyPad shows up as in
//! DFU mode.

use nusb::MaybeFuture;
use thiserror::Error;

use crate::{BOOTLOADER_PID, BOOTLOADER_VID};

/// A bootloader found on USB.
#[derive(Debug, Clone)]
pub struct BootloaderInfo {
    pub(crate) info: nusb::DeviceInfo,
    /// Opaque location, for logs and for telling two bootloaders apart.
    pub location: String,
    pub product: Option<String>,
    pub serial: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DetectError {
    #[error("No duckyPad in DFU mode was found (USB 0483:DF11).")]
    NoBootloader,
    #[error("{0} devices in DFU mode are connected. Unplug all but the duckyPad and try again.")]
    SeveralBootloaders(usize),
    #[error("USB error: {0}")]
    Usb(String),
}

/// Every connected device with the STM32 bootloader's USB ID.
pub fn bootloaders() -> Result<Vec<BootloaderInfo>, DetectError> {
    let list = nusb::list_devices()
        .wait()
        .map_err(|e| DetectError::Usb(e.to_string()))?;
    Ok(list
        .filter(|d| d.vendor_id() == BOOTLOADER_VID && d.product_id() == BOOTLOADER_PID)
        .map(|d| BootloaderInfo {
            location: format!("{:?}", d.id()),
            product: d.product_string().map(str::to_string),
            serial: d.serial_number().map(str::to_string),
            info: d,
        })
        .collect())
}

/// The one connected bootloader.
pub fn single() -> Result<BootloaderInfo, DetectError> {
    let found = bootloaders()?;
    let b = choose(found)?;
    tracing::info!(target: "dfu.bootloader.found", location = %b.location, product = ?b.product);
    Ok(b)
}

/// Exactly one, or why not.
pub fn choose<T>(mut found: Vec<T>) -> Result<T, DetectError> {
    match found.len() {
        0 => Err(DetectError::NoBootloader),
        1 => found.pop().ok_or(DetectError::NoBootloader),
        n => Err(DetectError::SeveralBootloaders(n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one() {
        assert_eq!(choose::<u8>(vec![]), Err(DetectError::NoBootloader));
        assert_eq!(choose(vec![7]), Ok(7));
        assert_eq!(choose(vec![1, 2]), Err(DetectError::SeveralBootloaders(2)));
    }

    #[test]
    fn listing_does_not_fail_without_devices() {
        // On CI there is no bootloader; listing must still work (or report a
        // USB error on machines without USB access), never panic.
        match bootloaders() {
            Ok(list) => assert!(list.iter().all(|b| !b.location.is_empty())),
            Err(DetectError::Usb(_)) => {}
            Err(e) => assert!(matches!(e, DetectError::Usb(_)), "{e}"),
        }
    }
}
