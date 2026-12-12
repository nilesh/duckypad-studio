//! Read the whole card from the device and keep a backup of it (DPS-061,
//! DPS-081). Shared by `dp-cli dump` and the app.

use std::path::PathBuf;

use dp_device::{DeviceError, DeviceHandle};
use dp_model::Card;

use crate::{BackupStore, DumpProgress, SyncError, dump_card};

/// A card as read from a device.
#[derive(Debug, Clone)]
pub struct ReadCard {
    pub card: Card,
    pub serial: String,
    pub firmware: String,
    pub read_only: bool,
    /// Backup folder holding this read.
    pub backup: PathBuf,
    /// Files fetched one by one (not inline, not from the cache).
    pub fetched: usize,
}

/// Leases the device, dumps the card using the MD5 cache, resets the device and
/// saves a backup labelled `reason`. `progress` runs on the device thread.
pub fn read_card(
    handle: &DeviceHandle,
    store: &BackupStore,
    reason: &str,
    mut progress: impl FnMut(DumpProgress) + Send + 'static,
) -> Result<ReadCard, SyncError> {
    let lease = handle.lease()?;
    let (serial, firmware, read_only) = lease.run(|s| {
        s.refresh_info()?;
        Ok((s.serial(), s.info().firmware.to_string(), s.is_read_only()))
    })?;
    let cache = store.md5_cache(&serial)?;
    let (card, fetched) = lease.run(move |s| {
        let mut fetched = 0usize;
        let card = dump_card(s, &cache, &mut |p| {
            if matches!(p, DumpProgress::Fetching { .. }) {
                fetched += 1;
            }
            progress(p);
        })
        .map_err(|e| DeviceError::Protocol(e.to_string()))?;
        Ok((card, fetched))
    })?;
    lease.finish()?;
    let backup = store.create(&serial, &firmware, reason, &card)?;
    Ok(ReadCard {
        card,
        serial,
        firmware,
        read_only,
        backup: backup.dir,
        fetched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_device::{FakeConnector, Timing};
    use dp_proto::fake::FakeDuckyPad;

    #[test]
    fn read_card_dumps_backs_up_and_resets() {
        let d = FakeDuckyPad::with_files([
            ("/profile_info.txt", b"1 A\n".as_slice()),
            ("/profile_A/config.txt", b"z1 hi\n".as_slice()),
            ("/profile_A/key1.txt", b"STRING hi\n".as_slice()),
        ]);
        let handle = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
        let tmp = tempfile::tempdir().unwrap();
        let store = BackupStore::new(tmp.path());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(0usize));
        let s2 = seen.clone();
        let r = read_card(&handle, &store, "read", move |_| *s2.lock().unwrap() += 1).unwrap();
        assert_eq!(
            r.card.file("/profile_A/key1.txt"),
            Some(b"STRING hi\n".as_slice())
        );
        assert!(r.backup.join("manifest.json").exists());
        assert!(*seen.lock().unwrap() > 0);
        assert_eq!(store.list(&r.serial).unwrap().len(), 1);
        assert!(d.state().resets >= 1);
    }
}
