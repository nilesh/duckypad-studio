//! Save, resume and restore (DPS-064, DPS-065, DPS-066).

use std::collections::BTreeMap;
use std::path::PathBuf;

use dp_device::{DeviceError, DeviceHandle, FileLease, Session};
use dp_model::Card;

use crate::error::sd;
use crate::{
    Backup, BackupStore, DumpProgress, Journal, JournalStatus, Op, Plan, SyncError, dump_card,
    md5_hex, plan, verify,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveProgress {
    Dumping(DumpProgress),
    BackedUp { dir: PathBuf },
    Planned { ops: usize, bytes: usize },
    Applying { index: usize, total: usize, op: Op },
    Resetting,
    Verifying,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The device already matches; only the backup was taken.
    NothingToDo {
        backup: PathBuf,
    },
    Cancelled {
        backup: PathBuf,
    },
    Saved {
        backup: PathBuf,
        ops: usize,
    },
}

/// Applies one operation. With `tolerant`, a folder that already exists or is
/// already gone is not an error (used when resuming).
pub fn apply_op(
    session: &mut Session,
    op: &Op,
    target: &Card,
    tolerant: bool,
) -> Result<(), SyncError> {
    let path = sd(op.path())?;
    let result = match op {
        Op::MkDir { .. } => session.create_dir(&path),
        Op::RmDir { .. } => session.delete_dir(&path),
        Op::Delete { .. } => session.delete_file(&path),
        Op::Write { md5, .. } => {
            let bytes = target.file(op.path()).ok_or_else(|| {
                SyncError::Invalid(format!("{} missing from the target", op.path()))
            })?;
            if md5_hex(bytes) != *md5 {
                return Err(SyncError::Invalid(format!(
                    "{} changed after planning",
                    op.path()
                )));
            }
            session.write_file(&path, bytes)
        }
    };
    match result {
        Err(DeviceError::Status { .. })
            if tolerant && matches!(op, Op::MkDir { .. } | Op::RmDir { .. }) =>
        {
            Ok(())
        }
        other => Ok(other?),
    }
}

/// Runs a dump inside a lease and replays its progress.
fn dump_in(
    lease: &FileLease,
    cache: BTreeMap<String, Vec<u8>>,
    progress: &mut dyn FnMut(SaveProgress),
) -> Result<Card, SyncError> {
    let (card, events) = lease.run(move |s| {
        let mut events = Vec::new();
        let card = dump_card(s, &cache, &mut |p| events.push(p))
            .map_err(|e| DeviceError::Protocol(e.to_string()))?;
        Ok((card, events))
    })?;
    for e in events {
        progress(SaveProgress::Dumping(e));
    }
    Ok(card)
}

fn apply_all(
    handle: &DeviceHandle,
    lease: FileLease,
    backup: &Backup,
    target: &Card,
    mut journal: Journal,
    tolerant: bool,
    progress: &mut dyn FnMut(SaveProgress),
) -> Result<SaveOutcome, SyncError> {
    journal.status = JournalStatus::Applying;
    backup.write_journal(&journal)?;
    let total = journal.ops.len();
    while journal.done < total {
        let Some(op) = journal.ops.get(journal.done).cloned() else {
            break;
        };
        progress(SaveProgress::Applying {
            index: journal.done + 1,
            total,
            op: op.clone(),
        });
        let t = target.clone();
        let r = lease.run(move |s| {
            apply_op(s, &op, &t, tolerant).map_err(|e| match e {
                SyncError::Device(d) => d,
                other => DeviceError::Protocol(other.to_string()),
            })
        });
        if let Err(e) = r {
            journal.status = JournalStatus::Failed;
            journal.error = Some(e.to_string());
            backup.write_journal(&journal)?;
            return Err(e.into());
        }
        journal.done += 1;
        backup.write_journal(&journal)?;
    }
    journal.status = JournalStatus::Applied;
    backup.write_journal(&journal)?;
    progress(SaveProgress::Resetting);
    lease.finish()?;

    progress(SaveProgress::Verifying);
    let lease = handle.lease()?;
    let cache: BTreeMap<String, Vec<u8>> = target
        .files()
        .values()
        .map(|b| (md5_hex(b), b.clone()))
        .collect();
    let after = dump_in(&lease, cache, progress)?;
    progress(SaveProgress::Resetting);
    lease.finish()?;
    let diffs = verify(target, &after);
    if !diffs.is_empty() {
        journal.status = JournalStatus::Failed;
        journal.error = Some(format!("verify: {}", diffs.join(", ")));
        backup.write_journal(&journal)?;
        return Err(SyncError::VerifyFailed(diffs));
    }
    journal.status = JournalStatus::Verified;
    backup.write_journal(&journal)?;
    Ok(SaveOutcome::Saved {
        backup: backup.dir.clone(),
        ops: total,
    })
}

/// Saves `target` to the device: dump, full backup, plan, `confirm`, journaled
/// apply, reset, re-dump and verify. `confirm` sees the plan and must check
/// [`Plan::deletes_folders`] for the stronger confirmation it needs.
pub fn save(
    handle: &DeviceHandle,
    store: &BackupStore,
    target: &Card,
    confirm: &mut dyn FnMut(&Plan) -> bool,
    progress: &mut dyn FnMut(SaveProgress),
) -> Result<SaveOutcome, SyncError> {
    let lease = handle.lease()?;
    let (serial, firmware, read_only) = lease.run(|s| {
        s.refresh_info()?;
        Ok((s.serial(), s.info().firmware.to_string(), s.is_read_only()))
    })?;
    if read_only {
        return Err(SyncError::Invalid(format!(
            "firmware {firmware} is outside the supported range; the device is read-only"
        )));
    }
    let device = dump_in(&lease, store.md5_cache(&serial)?, progress)?;
    let backup = store.create(&serial, &firmware, "before-save", &device)?;
    progress(SaveProgress::BackedUp {
        dir: backup.dir.clone(),
    });
    let plan = plan(&device, target);
    progress(SaveProgress::Planned {
        ops: plan.ops.len(),
        bytes: plan.bytes_to_write(),
    });
    if plan.is_empty() {
        lease.finish()?;
        return Ok(SaveOutcome::NothingToDo { backup: backup.dir });
    }
    if !confirm(&plan) {
        lease.finish()?;
        return Ok(SaveOutcome::Cancelled { backup: backup.dir });
    }
    backup.write_target(target)?;
    let journal = Journal {
        status: JournalStatus::Planned,
        ops: plan.ops,
        done: 0,
        error: None,
    };
    apply_all(handle, lease, &backup, target, journal, false, progress)
}

/// Finishes an interrupted save from its journal (DPS-066). Re-runs the step
/// that was in progress; writes are idempotent and folder steps are tolerant.
pub fn resume(
    handle: &DeviceHandle,
    backup: &Backup,
    journal: Journal,
    progress: &mut dyn FnMut(SaveProgress),
) -> Result<SaveOutcome, SyncError> {
    let target = backup
        .target()?
        .ok_or_else(|| SyncError::Invalid("this backup has no saved target to resume".into()))?;
    let lease = handle.lease()?;
    apply_all(handle, lease, backup, &target, journal, true, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_device::{FakeConnector, Timing};
    use dp_model::KeyId;
    use dp_proto::fake::FakeDuckyPad;

    fn device() -> FakeDuckyPad {
        FakeDuckyPad::with_files([
            ("/profile_info.txt", &b"1 A\n2 B\n"[..]),
            ("/profile_A/config.txt", b"z1 X\n"),
            ("/profile_A/key1.txt", b"STRING a\n"),
            ("/profile_A/key1.dsb", &[1u8; 90]),
            ("/profile_A/state_dpp.sps", &[3u8]),
            ("/profile_B/config.txt", b""),
            ("/dpp_config.txt", b"sleep_index 0\n"),
        ])
    }

    fn setup() -> (FakeDuckyPad, DeviceHandle, BackupStore, tempfile::TempDir) {
        let d = device();
        let h = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
        let tmp = tempfile::tempdir().unwrap();
        (d, h, BackupStore::new(tmp.path()), tmp)
    }

    fn current(h: &DeviceHandle, store: &BackupStore) -> Card {
        let lease = h.lease().unwrap();
        let c = dump_in(&lease, store.md5_cache("78426107").unwrap(), &mut |_| {}).unwrap();
        lease.finish().unwrap();
        c
    }

    #[test]
    fn save_one_key_name_end_to_end() {
        let (d, h, store, _tmp) = setup();
        let mut target = current(&h, &store);
        target
            .edit_config("A", |c| {
                c.set_key_name(KeyId::new(1).unwrap(), Some("Copy"))
            })
            .unwrap();
        let resets_before = d.state().resets;
        let log_before = d.state().log.len();
        let mut seen = Vec::new();
        let out = save(&h, &store, &target, &mut |p| p.ops.len() == 2, &mut |p| {
            seen.push(p)
        })
        .unwrap();
        assert!(matches!(out, SaveOutcome::Saved { ops: 2, .. }));
        assert_eq!(d.state().files["/profile_A/config.txt"], b"z1 Copy\n");
        assert!(!d.state().files.contains_key("/profile_A/state_dpp.sps"));
        assert_eq!(
            d.state().files["/profile_A/key1.dsb"],
            [1u8; 90],
            "untouched"
        );
        let writes = d.state().log[log_before..]
            .iter()
            .filter(|&&c| c == 14)
            .count();
        assert_eq!(writes, 1, "only config.txt was opened for writing");
        assert_eq!(
            d.state().resets - resets_before,
            2,
            "after writing and after verifying"
        );
        assert!(!d.state().file_access_mode);
        // Full backup of the device as it was, and a verified journal.
        let backups = store.list("78426107").unwrap();
        let b = &backups[0];
        assert_eq!(
            b.card().unwrap().file("/profile_A/config.txt").unwrap(),
            b"z1 X\n"
        );
        assert_eq!(
            b.journal().unwrap().unwrap().status,
            JournalStatus::Verified
        );
        assert!(seen.contains(&SaveProgress::Verifying));
    }

    #[test]
    fn cancel_writes_nothing_and_resets() {
        let (d, h, store, _tmp) = setup();
        let mut target = current(&h, &store);
        target.set_file("/profile_B/key2.txt", b"x".to_vec());
        let log_before = d.state().log.len();
        let out = save(&h, &store, &target, &mut |_| false, &mut |_| {}).unwrap();
        assert!(matches!(out, SaveOutcome::Cancelled { .. }));
        let sent: Vec<u8> = d.state().log[log_before..].to_vec();
        assert!(
            !sent.iter().any(|&c| (14..=19).contains(&c)),
            "no write commands"
        );
        assert!(!d.state().file_access_mode);
    }

    #[test]
    fn nothing_to_do() {
        let (_d, h, store, _tmp) = setup();
        let target = current(&h, &store);
        let out = save(
            &h,
            &store,
            &target,
            &mut |_| panic!("no confirm needed"),
            &mut |_| {},
        )
        .unwrap();
        assert!(matches!(out, SaveOutcome::NothingToDo { .. }));
    }

    #[test]
    fn busy_during_save_waits_then_succeeds() {
        let (d, h, store, _tmp) = setup();
        let mut target = current(&h, &store);
        target.set_file("/profile_B/key2.txt", b"x".to_vec());
        d.state().busy_for = 3;
        let out = save(&h, &store, &target, &mut |_| true, &mut |_| {}).unwrap();
        assert!(matches!(out, SaveOutcome::Saved { .. }));
    }

    #[test]
    fn unplug_mid_save_leaves_journal_and_resume_finishes() {
        let (d, h, store, _tmp) = setup();
        let mut target = current(&h, &store);
        target.set_file("/profile_B/key2.txt", vec![b'y'; 300]);
        target.set_file("/profile_B/key3.txt", vec![b'z'; 300]);
        let mut armed = false;
        let err = save(&h, &store, &target, &mut |_| true, &mut |p| {
            if let SaveProgress::Applying { index: 2, .. } = p
                && !armed
            {
                armed = true;
                d.state().disconnect_after = Some(2);
            }
        })
        .unwrap_err();
        assert!(
            matches!(err, SyncError::Device(ref e) if e.is_disconnect()),
            "{err}"
        );
        let (backup, journal) = store.unfinished_save("78426107").unwrap().unwrap();
        assert_eq!(journal.status, JournalStatus::Failed);
        assert_eq!(journal.done, 1);

        // Plug back in and resume.
        d.state().disconnect_after = None;
        d.plug_in();
        let out = resume(&h, &backup, journal, &mut |_| {}).unwrap();
        assert!(matches!(out, SaveOutcome::Saved { .. }));
        assert_eq!(d.state().files["/profile_B/key3.txt"], vec![b'z'; 300]);
        assert!(store.unfinished_save("78426107").unwrap().is_none());
    }

    #[test]
    fn restore_previous_backup() {
        let (d, h, store, _tmp) = setup();
        let original = current(&h, &store);
        let mut target = original.clone();
        target.set_file("/profile_A/config.txt", b"z1 New\n".to_vec());
        save(&h, &store, &target, &mut |_| true, &mut |_| {}).unwrap();
        let before_save = store.list("78426107").unwrap()[0].card().unwrap();
        save(&h, &store, &before_save, &mut |_| true, &mut |_| {}).unwrap();
        assert_eq!(d.state().files["/profile_A/config.txt"], b"z1 X\n");
    }

    #[test]
    fn read_only_firmware_refuses_to_save() {
        let (d, h, store, _tmp) = setup();
        d.state().firmware = dp_proto::FirmwareVersion {
            major: 2,
            minor: 0,
            patch: 0,
        };
        let r = save(&h, &store, &Card::default(), &mut |_| true, &mut |_| {});
        assert!(
            matches!(r, Err(SyncError::Invalid(ref m)) if m.contains("read-only")),
            "{r:?}"
        );
    }
}
