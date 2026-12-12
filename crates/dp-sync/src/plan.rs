//! Diff a draft card against the device into file operations (DPS-063).

use std::collections::BTreeSet;

use dp_model::{Card, PROFILE_INFO_PATH};
use serde::{Deserialize, Serialize};

use crate::{is_managed, md5_hex, profile_folder};

/// One step of a save. File contents are not stored here; they come from the
/// target card (kept in the backup folder so an interrupted save can resume).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum Op {
    MkDir {
        path: String,
    },
    Write {
        path: String,
        md5: String,
        len: usize,
    },
    Delete {
        path: String,
    },
    /// Recursive on the device. A bulk delete: needs explicit confirmation.
    RmDir {
        path: String,
    },
}

impl Op {
    pub fn path(&self) -> &str {
        match self {
            Op::MkDir { path }
            | Op::Write { path, .. }
            | Op::Delete { path }
            | Op::RmDir { path } => path,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub ops: Vec<Op>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// True if the plan removes whole profile folders. CLAUDE.md: bulk deletes
    /// need an explicit confirmation step.
    pub fn deletes_folders(&self) -> bool {
        self.ops.iter().any(|o| matches!(o, Op::RmDir { .. }))
    }

    /// Bytes written over HID, for progress and time estimates.
    pub fn bytes_to_write(&self) -> usize {
        self.ops
            .iter()
            .map(|o| match o {
                Op::Write { len, .. } => *len,
                _ => 0,
            })
            .sum()
    }
}

/// Plans the operations that turn `device` into `target`, limited to managed
/// files (see [`crate::is_managed`]).
///
/// Order: create folders; write files with `profile_info.txt` last, so the
/// list never names a profile whose files are not there yet; delete files;
/// delete the per-profile state of every touched profile (as the official
/// configurator does, using the 2020 firmware's file name `state_dpp.sps`);
/// remove deleted profile folders.
pub fn plan(device: &Card, target: &Card) -> Plan {
    let mut ops = Vec::new();
    let dev = device.files();
    let tgt = target.files();

    let dirs_of = |card: &Card| -> BTreeSet<String> {
        card.files()
            .keys()
            .filter_map(|p| profile_folder(p).map(str::to_string))
            .collect()
    };
    let dev_dirs = dirs_of(device);
    let tgt_dirs = dirs_of(target);

    for d in tgt_dirs.difference(&dev_dirs) {
        ops.push(Op::MkDir { path: d.clone() });
    }

    let mut touched: BTreeSet<String> = BTreeSet::new();
    let mut writes: Vec<Op> = Vec::new();
    let mut info_write = None;
    for (path, bytes) in tgt.iter().filter(|(p, _)| is_managed(p)) {
        if dev.get(path) == Some(bytes) {
            continue;
        }
        let op = Op::Write {
            path: path.clone(),
            md5: md5_hex(bytes),
            len: bytes.len(),
        };
        if let Some(d) = profile_folder(path) {
            touched.insert(d.to_string());
        }
        if path == PROFILE_INFO_PATH {
            info_write = Some(op);
        } else {
            writes.push(op);
        }
    }
    ops.extend(writes);
    ops.extend(info_write);

    let removed_dirs: BTreeSet<&String> = dev_dirs.difference(&tgt_dirs).collect();
    for path in dev
        .keys()
        .filter(|p| is_managed(p) && !tgt.contains_key(*p))
    {
        let dir = profile_folder(path).map(str::to_string);
        if dir.as_ref().is_some_and(|d| removed_dirs.contains(d)) {
            continue; // goes with the folder
        }
        if let Some(d) = dir {
            touched.insert(d);
        }
        ops.push(Op::Delete { path: path.clone() });
    }
    for d in &touched {
        if removed_dirs.contains(d) {
            continue;
        }
        let state = format!("{d}/state_dpp.sps");
        if dev.contains_key(&state) {
            ops.push(Op::Delete { path: state });
        }
    }
    for d in removed_dirs {
        ops.push(Op::RmDir { path: d.clone() });
    }
    Plan { ops }
}

/// Managed files that differ between what was saved and what the device has
/// now. Empty means the save is verified (DPS-065).
pub fn verify(saved: &Card, device: &Card) -> Vec<String> {
    let paths: BTreeSet<&String> = saved
        .files()
        .keys()
        .chain(device.files().keys())
        .filter(|p| is_managed(p))
        .collect();
    paths
        .into_iter()
        .filter(|p| saved.file(p) != device.file(p))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Card {
        Card::from_files([
            ("/profile_info.txt", b"1 A\n2 B\n".to_vec()),
            ("/profile_A/config.txt", b"z1 X\n".to_vec()),
            ("/profile_A/key1.txt", b"STRING a".to_vec()),
            ("/profile_A/state_dpp.sps", vec![1]),
            ("/profile_B/config.txt", b"".to_vec()),
            ("/profile_B/state_dpp.sps", vec![2]),
            ("/dpp_config.txt", b"sleep_index 0\n".to_vec()),
        ])
    }

    #[test]
    fn unchanged_card_has_empty_plan() {
        assert!(plan(&base(), &base()).is_empty());
        assert!(verify(&base(), &base()).is_empty());
    }

    #[test]
    fn one_key_name_change_writes_one_file() {
        let mut t = base();
        t.set_file("/profile_A/config.txt", b"z1 Y\n".to_vec());
        let p = plan(&base(), &t);
        assert_eq!(
            p.ops,
            vec![
                Op::Write {
                    path: "/profile_A/config.txt".into(),
                    md5: md5_hex(b"z1 Y\n"),
                    len: 5
                },
                Op::Delete {
                    path: "/profile_A/state_dpp.sps".into()
                },
            ]
        );
        assert!(!p.deletes_folders());
    }

    #[test]
    fn new_and_deleted_profiles() {
        let mut t = base();
        t.set_file("/profile_info.txt", b"1 A\n2 C\n".to_vec());
        t.set_file("/profile_C/config.txt", b"".to_vec());
        t.remove_file("/profile_B/config.txt");
        t.remove_file("/profile_B/state_dpp.sps");
        let p = plan(&base(), &t);
        let kinds: Vec<String> = p.ops.iter().map(|o| format!("{o:?}")).collect();
        assert!(matches!(&p.ops[0], Op::MkDir { path } if path == "/profile_C"));
        assert!(matches!(&p.ops[1], Op::Write { path, .. } if path == "/profile_C/config.txt"));
        assert!(
            matches!(&p.ops[2], Op::Write { path, .. } if path == "/profile_info.txt"),
            "{kinds:?}"
        );
        assert!(matches!(p.ops.last(), Some(Op::RmDir { path }) if path == "/profile_B"));
        assert!(p.deletes_folders());
        assert!(!p.ops.iter().any(|o| o.path() == "/profile_B/config.txt"));
    }

    #[test]
    fn firmware_owned_files_are_never_touched() {
        let mut t = base();
        t.set_file("/dpp_config.txt", b"sleep_index 6\n".to_vec());
        t.set_file("/gv.sps", vec![9]);
        t.remove_file("/profile_A/state_dpp.sps");
        t.set_file("/keymaps/dpkm_X.txt", b"0x41 0x0004\n".to_vec());
        assert!(plan(&base(), &t).is_empty());
    }

    #[test]
    fn deleted_script_is_deleted() {
        let mut t = base();
        t.remove_file("/profile_A/key1.txt");
        let p = plan(&base(), &t);
        assert!(p.ops.contains(&Op::Delete {
            path: "/profile_A/key1.txt".into()
        }));
    }

    #[test]
    fn verify_reports_differences() {
        let mut d = base();
        d.set_file("/profile_A/key1.txt", b"other".to_vec());
        d.set_file("/profile_A/state_dpp.sps", vec![7]);
        assert_eq!(verify(&base(), &d), ["/profile_A/key1.txt"]);
    }
}
