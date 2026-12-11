//! Timestamped backups (DPS-062) and the save journal (DPS-064).
//!
//! Layout under the store root:
//!
//! ```text
//! <root>/<serial>/<YYYY-MM-DDTHH-MM-SS>/manifest.json
//! <root>/<serial>/<YYYY-MM-DDTHH-MM-SS>/card/...        full copy of the device
//! <root>/<serial>/<YYYY-MM-DDTHH-MM-SS>/target/...      what a save writes (save backups only)
//! <root>/<serial>/<YYYY-MM-DDTHH-MM-SS>/journal.json    save progress (save backups only)
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dp_model::Card;
use serde::{Deserialize, Serialize};

use crate::error::io;
use crate::{Op, SyncError, md5_hex};

/// How many recent backups the dump's MD5 cache looks at (the official app uses 5).
pub const MD5_CACHE_BACKUPS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub serial: String,
    pub firmware: String,
    /// Local time, ISO 8601.
    pub created: String,
    /// `dump`, `before-save`, `before-restore`.
    pub reason: String,
    /// SD path to MD5 hex of every file in `card/`.
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JournalStatus {
    Planned,
    Applying,
    Applied,
    Verified,
    Failed,
}

/// Save progress, rewritten after every step so an unplug leaves a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    pub status: JournalStatus,
    pub ops: Vec<Op>,
    /// Number of ops completed.
    pub done: usize,
    pub error: Option<String>,
}

/// One backup folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl Backup {
    pub fn card(&self) -> Result<Card, SyncError> {
        Ok(Card::from_dir(&self.dir.join("card"))?)
    }

    pub fn target(&self) -> Result<Option<Card>, SyncError> {
        let t = self.dir.join("target");
        if t.is_dir() {
            Ok(Some(Card::from_dir(&t)?))
        } else {
            Ok(None)
        }
    }

    pub fn write_target(&self, target: &Card) -> Result<(), SyncError> {
        target.write_dir(&self.dir.join("target"))?;
        Ok(())
    }

    pub fn journal(&self) -> Result<Option<Journal>, SyncError> {
        let p = self.dir.join("journal.json");
        if !p.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&p).map_err(|e| io(&p, &e))?;
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| SyncError::Json {
                path: p.display().to_string(),
                msg: e.to_string(),
            })
    }

    /// Writes the journal atomically (write to a temp file, then rename).
    pub fn write_journal(&self, journal: &Journal) -> Result<(), SyncError> {
        let p = self.dir.join("journal.json");
        let tmp = self.dir.join("journal.json.tmp");
        let text = serde_json::to_string_pretty(journal).map_err(|e| SyncError::Json {
            path: p.display().to_string(),
            msg: e.to_string(),
        })?;
        std::fs::write(&tmp, text).map_err(|e| io(&tmp, &e))?;
        std::fs::rename(&tmp, &p).map_err(|e| io(&p, &e))
    }
}

/// Backups for all devices under one root folder.
#[derive(Debug, Clone)]
pub struct BackupStore {
    root: PathBuf,
}

impl BackupStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        BackupStore { root: root.into() }
    }

    /// `~/Library/Application Support/duckyPad Studio/backups` on macOS.
    pub fn default_root() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/duckyPad Studio/backups"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Saves a full copy of `card` as a new backup.
    pub fn create(
        &self,
        serial: &str,
        firmware: &str,
        reason: &str,
        card: &Card,
    ) -> Result<Backup, SyncError> {
        let now = chrono::Local::now();
        let base = self.root.join(safe(serial));
        let stamp = now.format("%Y-%m-%dT%H-%M-%S").to_string();
        let mut dir = base.join(&stamp);
        let mut n = 1;
        while dir.exists() {
            n += 1;
            dir = base.join(format!("{stamp}-{n}"));
        }
        std::fs::create_dir_all(dir.join("card")).map_err(|e| io(&dir, &e))?;
        card.write_dir(&dir.join("card"))?;
        let manifest = Manifest {
            serial: serial.to_string(),
            firmware: firmware.to_string(),
            created: now.to_rfc3339(),
            reason: reason.to_string(),
            files: card
                .files()
                .iter()
                .map(|(p, b)| (p.clone(), md5_hex(b)))
                .collect(),
        };
        let mp = dir.join("manifest.json");
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| SyncError::Json {
            path: mp.display().to_string(),
            msg: e.to_string(),
        })?;
        std::fs::write(&mp, text).map_err(|e| io(&mp, &e))?;
        tracing::info!(dir = %dir.display(), files = manifest.files.len(), reason, "backup created");
        Ok(Backup { dir, manifest })
    }

    /// Backups of one device, newest first. Folders without a readable
    /// manifest are skipped.
    pub fn list(&self, serial: &str) -> Result<Vec<Backup>, SyncError> {
        let base = self.root.join(safe(serial));
        if !base.is_dir() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&base).map_err(|e| io(&base, &e))? {
            let dir = entry.map_err(|e| io(&base, &e))?.path();
            let mp = dir.join("manifest.json");
            let Ok(text) = std::fs::read_to_string(&mp) else {
                continue;
            };
            if let Ok(manifest) = serde_json::from_str::<Manifest>(&text) {
                out.push(Backup { dir, manifest });
            }
        }
        out.sort_by(|a, b| {
            b.manifest
                .created
                .cmp(&a.manifest.created)
                .then(b.dir.cmp(&a.dir))
        });
        Ok(out)
    }

    /// MD5 hex to file bytes from the most recent backups (DPS-060).
    pub fn md5_cache(&self, serial: &str) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
        let mut cache = BTreeMap::new();
        for b in self.list(serial)?.into_iter().take(MD5_CACHE_BACKUPS) {
            for (path, md5) in &b.manifest.files {
                if cache.contains_key(md5) {
                    continue;
                }
                let file = b.dir.join("card").join(path.trim_start_matches('/'));
                if let Ok(bytes) = std::fs::read(&file)
                    && md5_hex(&bytes) == *md5
                {
                    cache.insert(md5.clone(), bytes);
                }
            }
        }
        Ok(cache)
    }

    /// The newest save whose journal is not verified, if any (DPS-066).
    pub fn unfinished_save(&self, serial: &str) -> Result<Option<(Backup, Journal)>, SyncError> {
        for b in self.list(serial)? {
            if let Some(j) = b.journal()? {
                return Ok(match j.status {
                    JournalStatus::Verified => None,
                    _ => Some((b, j)),
                });
            }
        }
        Ok(None)
    }
}

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(text: &str) -> Card {
        Card::from_files([
            ("/profile_info.txt", b"1 A\n".to_vec()),
            ("/profile_A/config.txt", text.as_bytes().to_vec()),
        ])
    }

    #[test]
    fn create_list_and_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let store = BackupStore::new(tmp.path());
        let b1 = store
            .create("16604A78", "3.0.4", "dump", &card("z1 A\n"))
            .unwrap();
        let b2 = store
            .create("16604A78", "3.0.4", "dump", &card("z1 B\n"))
            .unwrap();
        assert_ne!(b1.dir, b2.dir, "same-second backups get distinct folders");
        let list = store.list("16604A78").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].card().unwrap(), card("z1 B\n"));
        let cache = store.md5_cache("16604A78").unwrap();
        assert_eq!(cache.get(&md5_hex(b"z1 A\n")).unwrap(), b"z1 A\n");
        assert!(store.list("other").unwrap().is_empty());
    }

    #[test]
    fn journal_round_trip_and_unfinished() {
        let tmp = tempfile::tempdir().unwrap();
        let store = BackupStore::new(tmp.path());
        let b = store
            .create("S", "3.0.4", "before-save", &card(""))
            .unwrap();
        assert!(store.unfinished_save("S").unwrap().is_none());
        let j = Journal {
            status: JournalStatus::Applying,
            ops: vec![Op::Delete {
                path: "/profile_A/key1.txt".into(),
            }],
            done: 0,
            error: None,
        };
        b.write_journal(&j).unwrap();
        let (found, fj) = store.unfinished_save("S").unwrap().unwrap();
        assert_eq!(found.dir, b.dir);
        assert_eq!(fj, j);
        b.write_journal(&Journal {
            status: JournalStatus::Verified,
            ..j
        })
        .unwrap();
        assert!(store.unfinished_save("S").unwrap().is_none());
    }

    #[test]
    fn corrupt_cache_file_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let store = BackupStore::new(tmp.path());
        let b = store.create("S", "3.0.4", "dump", &card("z1 A\n")).unwrap();
        std::fs::write(b.dir.join("card/profile_A/config.txt"), b"tampered").unwrap();
        let cache = store.md5_cache("S").unwrap();
        assert!(!cache.contains_key(&md5_hex(b"z1 A\n")));
    }
}
