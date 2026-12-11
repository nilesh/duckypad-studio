//! duckyPad (2020) HID command protocol.
//!
//! Sources, in authority order:
//! 1. Firmware 3.0.4: `dekuNukem/duckyPad` `firmware/evo/Inc/hid_task.h` and `Src/hid_task.c`.
//! 2. Official configurator: `duckyPad/duckyPad-Configurator` `src/hid_common.py`,
//!    `src/hid_op.py`, `src/dp20_dumpsd.py`, `src/shared.py`.
//!
//! Packets are 64 bytes both ways. Byte 0 is the HID report ID (`0x05` to the
//! device, `0x04` from it), byte 1 is a command-specific field, byte 2 is the
//! command (to the device) or status (from it), bytes 3 to 63 are the payload.
//! Multi-byte numbers are little-endian.
//!
//! This crate has no UI and no threads. `dp-device` owns the connection.

mod command;
mod error;
mod packet;
mod reply;
mod types;

pub mod transport;

#[cfg(feature = "fake")]
pub mod fake;

#[cfg(feature = "hid")]
pub mod hid;

pub use command::{CommandId, Request};
pub use error::ProtoError;
pub use packet::{PACKET_LEN, PAYLOAD_OFFSET, Packet, REPORT_ID_FROM_DEVICE, REPORT_ID_TO_DEVICE};
pub use reply::{DeviceInfo, DumpSdStep, FirmwareVersion, Reply, Status};
pub use types::{GlobalWrite, ProfileName, SdPath, WriteChunk};

/// USB vendor ID (STMicroelectronics), from `hid_common.py`.
pub const VID: u16 = 0x0483;
/// USB product ID of the duckyPad (2020), `dp20_pid` in `hid_common.py`.
pub const PID_DUCKYPAD_2020: u16 = 0xD11C;
/// Usage page of the command ("counted buffer") interface. `hid_common.py` filters
/// on usage 58 on Windows; the page is from the device's HID descriptor as recorded
/// in `duckypad-project-context.md` section 2. **[verify]** on macOS in DPS-004.
pub const COMMAND_USAGE_PAGE: u16 = 0x0001;
/// Usage of the command interface (58), from `hid_common.py`.
pub const COMMAND_USAGE: u16 = 0x003A;
/// `model` byte in the query-info reply for this device (`hid_tx_buf[6] = 20`).
pub const MODEL_DUCKYPAD_2020: u8 = 20;

/// Longest SD path the firmware copies (`HID_READ_FILE_PATH_SIZE_MAX`, also
/// enforced by `make_hid_file_path` in `hid_op.py` for every file command).
pub const MAX_SD_PATH_LEN: usize = 55;
/// Bytes per read-file reply (`HID_FILE_READ_PAYLOAD_SIZE`).
pub const READ_CHUNK_MAX: usize = 61;
/// Bytes per write-file packet used by the official client (`split_file_to_chunks`).
/// The packet has room for 61; we match the official client.
pub const WRITE_CHUNK_LEN: usize = 60;
/// Persistent global variables (`PGV_COUNT` in `ds_vm.h`).
pub const PERSISTENT_GLOBAL_COUNT: u8 = 32;
/// Globals returned by one dump reply: 60 bytes (`DUMP_PGV_MAX_COPY_SIZE`) / 4.
pub const GLOBALS_PER_DUMP: usize = 15;
/// Globals per write packet: groups of 5 bytes from byte 3 to 63.
pub const GLOBALS_PER_WRITE: usize = 12;
/// Profile name buffer is 16 bytes (`PROFILE_NAME_MAX_LEN`), so 15 characters.
pub const MAX_PROFILE_NAME_LEN: usize = 15;
/// Profile numbers must be below `MAX_PROFILES` (32) in firmware.
pub const MAX_PROFILE_NUMBER: u8 = 31;
