//! Firmware updates for the duckyPad (2020): DfuSe file checks, the firmware
//! catalogue on GitHub, and flashing through the STM32 ROM bootloader over USB
//! (epic E11, DEC-017).
//!
//! Nothing here talks to the duckyPad's HID interface. Flashing needs the board
//! in DFU mode (hold DFU while plugging in), where it enumerates as the STM32
//! ROM bootloader, USB `0483:DF11`.
//!
//! Layout of the crate:
//! - [`dfuse`]: the DfuSe container format (ST UM0391) as dfu-util reads it.
//! - [`image`]: checks that a file is a duckyPad (2020) firmware image.
//! - [`catalogue`] and [`fetch`]: the firmware folder on GitHub.
//! - [`layout`], [`transport`], [`flash`], [`detect`]: flashing.
//! - [`post`]: checks after the duckyPad restarts.
//! - [`flow`]: the guided update as a state machine for the app.
//! - `sim` (feature `sim`): a simulated STM32 DfuSe bootloader for tests.

pub mod catalogue;
mod crc;
pub mod detect;
pub mod dfuse;
pub mod fetch;
pub mod flash;
pub mod flow;
pub mod image;
mod io;
pub mod layout;
pub mod post;
#[cfg(any(test, feature = "sim"))]
pub mod sim;
pub mod transport;
pub mod version;

pub use catalogue::{Release, UpdateStatus};
pub use flash::{FlashError, Outcome, Progress, flash};
pub use image::{FirmwareImage, ImageError};
pub use version::Version;

/// USB vendor ID of the STM32 ROM bootloader (and of the duckyPad).
pub const BOOTLOADER_VID: u16 = 0x0483;
/// USB product ID of the STM32 ROM bootloader in DFU mode. The firmware files'
/// DFU suffix carries the same ID (`duckypad_v3.0.4.dfu`, checked 13 Dec 2026).
pub const BOOTLOADER_PID: u16 = 0xDF11;
