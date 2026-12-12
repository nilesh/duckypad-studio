//! duckyPad (2020) SD card model.
//!
//! The [`Card`] is a map of SD path to file bytes, the same shape as a dump or a
//! backup folder. Typed views parse files on demand, and edits rewrite only the
//! lines they change, so a card that is loaded and saved without edits is
//! byte-identical.
//!
//! Sources: firmware 3.0.4 `profiles.c` (what the device reads) and the official
//! configurator's `duck_objs.py` and `save_everything` (what it writes).

mod card;
mod config;
mod device_settings;
mod error;
mod keymap;
mod limits;
mod profile_info;
mod types;

pub use card::{Card, ProfileRef, ScriptKind};
pub use config::{ConfigLine, ProfileConfig};
pub use device_settings::DeviceSettings;
pub use error::ModelError;
pub use keymap::{DeadKey, Keymap};
pub use limits::{KEY_NAME_SHOWN, MAX_BYTECODE_LEN, MAX_PROFILES, Problem, Severity};
pub use profile_info::{ProfileEntry, ProfileInfo};
pub use types::{KeyId, Rgb};

pub use dp_proto::ProfileName;

/// Path of the profile list.
pub const PROFILE_INFO_PATH: &str = "/profile_info.txt";
/// Path of the optional user header (`USE_UH`).
pub const USER_HEADER_PATH: &str = "/user_header.txt";
/// Path of the device settings written by the firmware.
pub const DEVICE_SETTINGS_PATH: &str = "/dpp_config.txt";
/// Persistent globals written by the firmware.
pub const GLOBALS_PATH: &str = "/gv.sps";
/// Folder of keyboard layout files.
pub const KEYMAPS_DIR: &str = "/keymaps";

/// Folder of a profile: `/profile_<name>`.
pub fn profile_dir(name: &str) -> String {
    format!("/profile_{name}")
}
