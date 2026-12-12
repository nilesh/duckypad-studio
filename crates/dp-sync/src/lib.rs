//! Dump, back up, plan, apply and verify (E5).
//!
//! The save flow, end to end (see [`save`]):
//!
//! 1. Take a file lease on the device (blocks the auto-switcher).
//! 2. Dump the card, reusing files whose MD5 is in a recent backup.
//! 3. Store the dump as a full timestamped backup.
//! 4. Diff the edited card against the dump into a [`Plan`].
//! 5. Ask for confirmation, stronger if the plan deletes folders.
//! 6. Write a journal, then apply the plan step by step.
//! 7. Reset, reconnect by serial, dump again and verify.

mod backup;
mod compile;
mod dump;
mod error;
mod plan;
mod read;
mod save;

pub use backup::{Backup, BackupStore, Journal, JournalStatus, Manifest};
pub use compile::{CompileProblem, compile_card};
pub use dump::{DumpProgress, dump_card};
pub use error::SyncError;
pub use plan::{Op, Plan, plan, verify};
pub use read::{ReadCard, read_card};
pub use save::{SaveOutcome, SaveProgress, apply_op, resume, save};

/// MD5 of some bytes as lowercase hex.
pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    hex::encode(Md5::digest(bytes))
}

/// Files the firmware writes itself. The app never writes or deletes them.
pub fn is_firmware_owned(path: &str) -> bool {
    path == dp_model::DEVICE_SETTINGS_PATH
        || path == dp_model::GLOBALS_PATH
        || path.ends_with(".sps")
}

/// Files a save may write or delete: `profile_info.txt`, `user_header.txt` and
/// files inside `profile_*` folders, except firmware-owned state.
pub fn is_managed(path: &str) -> bool {
    if is_firmware_owned(path) {
        return false;
    }
    path == dp_model::PROFILE_INFO_PATH
        || path == dp_model::USER_HEADER_PATH
        || profile_folder(path).is_some()
}

/// `/profile_X` for a path directly inside a profile folder.
pub fn profile_folder(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/profile_")?;
    let slash = rest.find('/')?;
    let name_rest = rest.get(slash + 1..)?;
    if name_rest.contains('/') || name_rest.is_empty() {
        return None;
    }
    path.get(..slash + "/profile_".len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope() {
        assert!(is_managed("/profile_info.txt"));
        assert!(is_managed("/profile_A/key1.dsb"));
        assert!(!is_managed("/profile_A/state_dpp.sps"));
        assert!(!is_managed("/dpp_config.txt"));
        assert!(!is_managed("/keymaps/dpkm_German.txt"));
        assert!(!is_managed("/profile_A/sub/x.txt"));
        assert_eq!(
            profile_folder("/profile_My Apps/config.txt"),
            Some("/profile_My Apps")
        );
        assert_eq!(profile_folder("/profile_info.txt"), None);
    }

    #[test]
    fn md5() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    }
}
