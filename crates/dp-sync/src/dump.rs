//! Reading the whole card (DPS-060, DPS-061).

use std::collections::BTreeMap;

use dp_device::{Session, WalkEntry};
use dp_model::{
    Card, DEVICE_SETTINGS_PATH, DeviceSettings, GLOBALS_PATH, KEYMAPS_DIR, PROFILE_INFO_PATH,
    USER_HEADER_PATH,
};

use crate::error::sd;
use crate::{SyncError, md5_hex};

/// Progress of a dump, for the UI and CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DumpProgress {
    Walking,
    /// File arrived inline or from the MD5 cache.
    Have {
        path: String,
        cached: bool,
    },
    /// Fetching a file over HID (slow: 61 bytes per packet).
    Fetching {
        path: String,
        /// Counts from 0.
        index: usize,
        /// Files to fetch, known so far.
        total: usize,
    },
}

/// Dumps the card through an open session.
///
/// - Profile folders come from the SD walk. Files sent as MD5 are taken from
///   `cache` (MD5 hex to bytes, from recent backups) when present, else read.
/// - Root files the walk skips are read directly: `profile_info.txt`,
///   `user_header.txt`, `dpp_config.txt`, `gv.sps`, and the active keymap.
///   Other keymaps cannot be listed over HID.
pub fn dump_card(
    session: &mut Session,
    cache: &BTreeMap<String, Vec<u8>>,
    progress: &mut dyn FnMut(DumpProgress),
) -> Result<Card, SyncError> {
    progress(DumpProgress::Walking);
    let entries = session.walk_sd()?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut to_fetch: Vec<(String, Option<String>)> = Vec::new();
    for e in entries {
        match e {
            WalkEntry::Inline { path, content } => {
                progress(DumpProgress::Have {
                    path: path.clone(),
                    cached: false,
                });
                files.insert(path, content);
            }
            WalkEntry::Md5 { path, md5 } => {
                let md5 = hex::encode(md5);
                if let Some(bytes) = cache.get(&md5) {
                    progress(DumpProgress::Have {
                        path: path.clone(),
                        cached: true,
                    });
                    files.insert(path, bytes.clone());
                } else {
                    to_fetch.push((path, Some(md5)));
                }
            }
        }
    }
    for root in [
        PROFILE_INFO_PATH,
        USER_HEADER_PATH,
        DEVICE_SETTINGS_PATH,
        GLOBALS_PATH,
    ] {
        to_fetch.push((root.to_string(), None));
    }
    let mut i = 0;
    while i < to_fetch.len() {
        let (path, md5) = to_fetch.get(i).cloned().unwrap_or_default();
        // `index` counts from 0. The total can grow by one at the end: the
        // active keymap is only known once dpp_config.txt is read.
        progress(DumpProgress::Fetching {
            path: path.clone(),
            index: i,
            total: to_fetch.len(),
        });
        i += 1;
        let Some(bytes) = session.read_file(&sd(&path)?)? else {
            continue;
        };
        if let Some(expected) = md5
            && md5_hex(&bytes) != expected
        {
            tracing::warn!(%path, "file changed between walk and read; keeping what was read");
        }
        if path == DEVICE_SETTINGS_PATH
            && let Ok(text) = std::str::from_utf8(&bytes)
            && let Some(layout) = DeviceSettings::parse(text).kb_layout
        {
            to_fetch.push((format!("{KEYMAPS_DIR}/{layout}"), None));
        }
        files.insert(path, bytes);
    }
    Ok(Card::from_files(files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_device::{FakeConnector, Timing};
    use dp_proto::fake::FakeDuckyPad;

    fn device() -> FakeDuckyPad {
        FakeDuckyPad::with_files([
            ("/profile_info.txt", &b"1 Welcome\n"[..]),
            ("/profile_Welcome/config.txt", b"z1 Hi\n"),
            ("/profile_Welcome/key1.dsb", &[5u8; 200]),
            (
                "/dpp_config.txt",
                b"sleep_index 0\nbrightness_index 0\nlast_profile 1\nfw_ver 3.0.4\nkb_layout dpkm_German.txt\n",
            ),
            ("/keymaps/dpkm_German.txt", b"0x41 0x0004\n"),
            ("/keymaps/dpkm_French.txt", b"0x41 0x0014\n"),
            ("/gv.sps", &[1u8, 2, 3]),
        ])
    }

    #[test]
    fn fetch_progress_never_passes_its_total() {
        let d = device();
        let mut c = FakeConnector::new(d.clone());
        let mut s = Session::connect(&mut c, &Timing::fast(), None).unwrap();
        let mut seen = Vec::new();
        dump_card(&mut s, &BTreeMap::new(), &mut |p| {
            if let DumpProgress::Fetching { index, total, .. } = p {
                seen.push((index, total));
            }
        })
        .unwrap();
        assert!(seen.iter().all(|(i, t)| i < t));
        let (last_i, last_t) = *seen.last().unwrap();
        assert_eq!(last_i + 1, last_t);
    }

    #[test]
    fn dump_fetches_md5_files_and_root_files() {
        let d = device();
        let mut c = FakeConnector::new(d.clone());
        let mut s = Session::connect(&mut c, &Timing::fast(), None).unwrap();
        let mut events = Vec::new();
        let card = dump_card(&mut s, &BTreeMap::new(), &mut |p| events.push(p)).unwrap();
        assert_eq!(card.file("/profile_Welcome/key1.dsb").unwrap(), &[5u8; 200]);
        assert_eq!(card.file("/profile_info.txt").unwrap(), b"1 Welcome\n");
        assert!(card.file("/user_header.txt").is_none());
        assert_eq!(card.file("/gv.sps").unwrap(), &[1, 2, 3]);
        assert!(
            card.file("/keymaps/dpkm_German.txt").is_some(),
            "active keymap"
        );
        assert!(
            card.file("/keymaps/dpkm_French.txt").is_none(),
            "cannot list others"
        );
        assert!(events.iter().any(
            |e| matches!(e, DumpProgress::Fetching { path, .. } if path.ends_with("key1.dsb"))
        ));
    }

    #[test]
    fn cache_avoids_reading_md5_files() {
        let d = device();
        let mut c = FakeConnector::new(d.clone());
        let mut s = Session::connect(&mut c, &Timing::fast(), None).unwrap();
        let cache = BTreeMap::from([(md5_hex(&[5u8; 200]), vec![5u8; 200])]);
        let before = d.state().log.iter().filter(|&&c| c == 33).count();
        let card = dump_card(&mut s, &cache, &mut |_| {}).unwrap();
        let opens = d.state().log.iter().filter(|&&c| c == 33).count() - before;
        assert_eq!(opens, 5, "only the 4 root files and the keymap are opened");
        assert_eq!(card.file("/profile_Welcome/key1.dsb").unwrap(), &[5u8; 200]);
    }
}
