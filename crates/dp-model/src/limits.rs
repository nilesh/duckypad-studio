//! duckyPad (2020) limits, checked across a whole card (DPS-034).
//!
//! Sources: firmware 3.0.4 `profiles.h` (`MAX_PROFILES 32`, `PROFILE_NAME_MAX_LEN 16`,
//! `KEYNAME_SIZE 8`) and `ds_vm.h` (`EXE_BIN_END_ADDRESS_INCLUSIVE 0xDFFF`).
//! The shared compiler allows larger scripts (`MAX_BIN_SIZE` = 60,911 in
//! `dsvm_common.py`) because it also targets the Pro; the 2020 VM only fetches
//! code from addresses up to 0xDFFF, so the 2020 limit is 57,344 bytes.

use crate::{KeyId, ScriptKind};

/// Usable profile slots: numbers 1 to 31 (slot 0 exists in firmware, but the
/// official tools number from 1).
pub const MAX_PROFILES: usize = 31;
/// Characters of a key name that fit in the firmware buffer and on the OLED.
pub const KEY_NAME_SHOWN: usize = 7;
/// Largest compiled script the 2020 VM can address: 0x0000 to 0xDFFF.
pub const MAX_BYTECODE_LEN: usize = 0xE000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    NoProfileInfo,
    TooManyProfiles {
        count: usize,
        max: usize,
    },
    InvalidProfileName {
        name: String,
        reason: String,
    },
    /// Listed in `profile_info.txt` but `config.txt` is missing: the firmware skips it.
    ProfileFolderMissing {
        name: String,
    },
    /// Number 32 or above: the firmware skips it.
    ProfileNumberOutOfRange {
        number: u32,
        name: String,
    },
    DuplicateProfileNumber {
        number: u32,
    },
    /// A `profile_*` folder not listed in `profile_info.txt`.
    UnlistedProfileFolder {
        dir: String,
    },
    KeyNameTooLong {
        profile: String,
        key: KeyId,
        name: String,
    },
    ScriptTooLarge {
        profile: String,
        key: KeyId,
        kind: ScriptKind,
        len: usize,
    },
    /// Source exists but no compiled `.dsb`: the key does nothing on the device.
    MissingBytecode {
        profile: String,
        key: KeyId,
        kind: ScriptKind,
    },
    /// Pro-only lines are present; they are kept but have no effect.
    ProLines {
        profile: String,
    },
    FileNotUtf8 {
        path: String,
    },
}

impl Problem {
    pub fn severity(&self) -> Severity {
        match self {
            Problem::NoProfileInfo
            | Problem::TooManyProfiles { .. }
            | Problem::InvalidProfileName { .. }
            | Problem::ScriptTooLarge { .. } => Severity::Error,
            Problem::ProfileFolderMissing { .. }
            | Problem::ProfileNumberOutOfRange { .. }
            | Problem::DuplicateProfileNumber { .. }
            | Problem::KeyNameTooLong { .. }
            | Problem::MissingBytecode { .. }
            | Problem::FileNotUtf8 { .. } => Severity::Warning,
            Problem::UnlistedProfileFolder { .. } | Problem::ProLines { .. } => Severity::Info,
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::NoProfileInfo => write!(f, "profile_info.txt is missing"),
            Problem::TooManyProfiles { count, max } => {
                write!(
                    f,
                    "{count} profiles; the duckyPad (2020) uses at most {max}"
                )
            }
            Problem::InvalidProfileName { name, reason } => {
                write!(f, "profile name {name:?}: {reason}")
            }
            Problem::ProfileFolderMissing { name } => write!(
                f,
                "profile {name:?} is listed but its config.txt is missing, so the device skips it"
            ),
            Problem::ProfileNumberOutOfRange { number, name } => write!(
                f,
                "profile {name:?} has number {number}; the device skips numbers 32 and above"
            ),
            Problem::DuplicateProfileNumber { number } => {
                write!(
                    f,
                    "profile number {number} is used more than once; the last one wins"
                )
            }
            Problem::UnlistedProfileFolder { dir } => {
                write!(f, "{dir} is not listed in profile_info.txt and is ignored")
            }
            Problem::KeyNameTooLong { profile, key, name } => {
                let shown: String = name.chars().take(KEY_NAME_SHOWN).collect();
                write!(
                    f,
                    "{profile} key {key}: name {name:?} is longer than 7 characters; the screen shows {shown:?}"
                )
            }
            Problem::ScriptTooLarge {
                profile,
                key,
                kind,
                len,
            } => write!(
                f,
                "{profile} key {key} {kind}: compiled script is {len} bytes; the duckyPad (2020) runs at most {MAX_BYTECODE_LEN}"
            ),
            Problem::MissingBytecode { profile, key, kind } => write!(
                f,
                "{profile} key {key} {kind}: script has no compiled .dsb, so the key does nothing until saved"
            ),
            Problem::ProLines { profile } => write!(
                f,
                "{profile}: config.txt has duckyPad Pro settings, which are kept but have no effect"
            ),
            Problem::FileNotUtf8 { path } => write!(f, "{path} is not valid UTF-8"),
        }
    }
}
