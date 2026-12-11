//! In-memory duckyPad (2020) for tests (DPS-015).
//!
//! Behaviour follows firmware 3.0.4 `hid_task.c` and `profiles.c`:
//! profile slots come from `profile_info.txt` (`scan_profiles`), the SD walk
//! follows `sd_walk` and `make_file_walk_hid_packet`, file commands enter File
//! Access Mode, and everything except the global-variable commands gets BUSY
//! while a script runs.
//!
//! Faults can be injected: BUSY for the next N requests, disconnect after N
//! packets, and reset (the transport stays dead until reopened, like a device
//! that re-enumerates).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use md5::{Digest, Md5};

use crate::packet::Packet;
use crate::transport::{Transport, TransportError};
use crate::{CommandId, FirmwareVersion};

const MAX_PROFILES: usize = 32;
const PROFILE_NAME_MAX_LEN: usize = 16;
/// `HID_WALK_FILE_PAYLOAD_SIZE`.
const WALK_INLINE_MAX: usize = 59;
/// `MAX_FILENAME_LEN_IN_HID_PAYLOAD`.
const WALK_NAME_MAX: usize = 45;
const PGV_BYTES: usize = 32 * 4;

/// FatFs result codes used by the fake (FatFs R0.11 `FRESULT`).
pub mod fr {
    pub const OK: u8 = 0;
    pub const NO_FILE: u8 = 4;
    pub const NO_PATH: u8 = 5;
    pub const EXIST: u8 = 8;
    pub const INVALID_OBJECT: u8 = 9;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenMode {
    Read,
    Write,
}

#[derive(Debug, Clone)]
struct OpenFile {
    path: String,
    mode: OpenMode,
    pos: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    Idle,
    NewDir,
    Files,
}

/// Observable state of the fake device. Tests read and change it through
/// [`FakeDuckyPad::state`].
#[derive(Debug, Clone)]
pub struct FakeState {
    pub files: BTreeMap<String, Vec<u8>>,
    pub dirs: BTreeSet<String>,
    pub firmware: FirmwareVersion,
    pub model: u8,
    pub uuid: u32,
    pub current_profile: u8,
    pub is_sleeping: bool,
    pub is_rtc_valid: bool,
    pub utc_offset_minutes: i16,
    pub unix_time: u32,
    pub globals: [u8; PGV_BYTES],
    pub file_access_mode: bool,
    /// Slots filled by `scan_profiles` at boot.
    pub profile_slots: Vec<Option<String>>,
    /// Requests still to answer with BUSY (except globals commands).
    pub busy_for: u32,
    /// Packets accepted before the device "unplugs". `None` means never.
    pub disconnect_after: Option<u32>,
    /// Set by an unplug or reset. Every call fails until [`FakeDuckyPad::reconnect`].
    pub disconnected: bool,
    /// Physically unplugged: not listed by connectors until cleared.
    pub unplugged: bool,
    /// Number of software resets seen.
    pub resets: u32,
    /// Every command ID received, in order.
    pub log: Vec<u8>,
    open: Option<OpenFile>,
    walk: Walk,
    walk_slot: Option<usize>,
    walk_queue: VecDeque<String>,
}

/// Handle to one fake device. Clone it to open a second "transport" after a reset.
#[derive(Debug, Clone)]
pub struct FakeDuckyPad {
    inner: Arc<Mutex<FakeState>>,
    replies: Arc<Mutex<VecDeque<Packet>>>,
}

impl FakeDuckyPad {
    /// A device with firmware 3.0.4, serial `78426107` and the given card files.
    /// Paths are absolute (`/profile_info.txt`). Parent folders are created.
    pub fn with_files<I, P, C>(files: I) -> Self
    where
        I: IntoIterator<Item = (P, C)>,
        P: Into<String>,
        C: Into<Vec<u8>>,
    {
        let mut state = FakeState {
            files: BTreeMap::new(),
            dirs: BTreeSet::from(["/".to_string()]),
            firmware: FirmwareVersion {
                major: 3,
                minor: 0,
                patch: 4,
            },
            model: 20,
            uuid: 0x0761_4278,
            current_profile: 0,
            is_sleeping: false,
            is_rtc_valid: false,
            utc_offset_minutes: 0,
            unix_time: 0,
            globals: [0; PGV_BYTES],
            file_access_mode: false,
            profile_slots: vec![None; MAX_PROFILES],
            busy_for: 0,
            disconnect_after: None,
            disconnected: false,
            unplugged: false,
            resets: 0,
            log: Vec::new(),
            open: None,
            walk: Walk::Idle,
            walk_slot: None,
            walk_queue: VecDeque::new(),
        };
        for (p, c) in files {
            let p = p.into();
            add_parents(&mut state.dirs, &p);
            state.files.insert(p, c.into());
        }
        boot(&mut state);
        FakeDuckyPad {
            inner: Arc::new(Mutex::new(state)),
            replies: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// Locks the state for inspection or fault injection.
    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        lock(&self.inner)
    }

    /// True if a connector would list this device now.
    pub fn is_present(&self) -> bool {
        !lock(&self.inner).unplugged
    }

    /// Simulates pulling the cable.
    pub fn unplug(&self) {
        let mut s = lock(&self.inner);
        s.unplugged = true;
        s.disconnected = true;
        s.open = None;
    }

    /// Simulates plugging the cable back in (the device boots).
    pub fn plug_in(&self) {
        lock(&self.inner).unplugged = false;
        self.reconnect();
    }

    /// True while the device is rebooting after a reset or unplug and has not
    /// been opened again.
    pub fn needs_reconnect(&self) -> bool {
        lock(&self.inner).disconnected
    }

    /// Simulates the device coming back after an unplug or reset: rescans
    /// profiles and leaves File Access Mode.
    pub fn reconnect(&self) {
        let mut s = lock(&self.inner);
        s.disconnected = false;
        // Like the firmware, the SD walk restarts only after a reboot.
        boot(&mut s);
        lock(&self.replies).clear();
    }

    fn handle(&self, packet: &Packet) -> Result<(), TransportError> {
        let mut s = lock(&self.inner);
        if s.disconnected || s.unplugged {
            return Err(TransportError::Disconnected);
        }
        if let Some(n) = s.disconnect_after {
            if n == 0 {
                s.disconnected = true;
                s.open = None;
                return Err(TransportError::Disconnected);
            }
            s.disconnect_after = Some(n - 1);
        }
        let msg = &packet.0;
        if msg[0] != 5 {
            return Ok(()); // firmware ignores other report IDs here
        }
        s.log.push(msg[2]);
        let mut out = Packet::from_device();
        let reset = process(&mut s, msg, &mut out.0);
        lock(&self.replies).push_back(out);
        if reset {
            s.resets += 1;
            s.disconnected = true;
            s.open = None;
        }
        Ok(())
    }
}

impl Transport for FakeDuckyPad {
    fn write(&mut self, packet: &Packet) -> Result<(), TransportError> {
        self.handle(packet)
    }

    fn read(&mut self, timeout: Duration) -> Result<Packet, TransportError> {
        if let Some(p) = lock(&self.replies).pop_front() {
            return Ok(p);
        }
        let s = lock(&self.inner);
        if s.disconnected || s.unplugged {
            return Err(TransportError::Disconnected);
        }
        Err(TransportError::Timeout(timeout))
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only happens if a test panicked while holding it.
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn add_parents(dirs: &mut BTreeSet<String>, path: &str) {
    let mut cur = String::new();
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        cur.push('/');
        cur.push_str(part);
        dirs.insert(cur.clone());
    }
}

fn parent(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(i) => path.get(..i).unwrap_or("/").to_string(),
    }
}

/// `scan_profiles` and the start-up state.
fn boot(s: &mut FakeState) {
    s.file_access_mode = false;
    s.open = None;
    s.walk = Walk::Idle;
    s.profile_slots = vec![None; MAX_PROFILES];
    if let Some(info) = s.files.get("/profile_info.txt") {
        let text = String::from_utf8_lossy(info).into_owned();
        for line in text.lines() {
            let number = atoi(line);
            let Ok(slot) = usize::try_from(number) else {
                continue;
            };
            if slot >= MAX_PROFILES {
                continue;
            }
            let rest = line.trim_start_matches(|c: char| c != ' ');
            let name: String = rest
                .trim_start()
                .trim_end_matches(['\r', '\n'])
                .chars()
                .take(PROFILE_NAME_MAX_LEN - 1)
                .collect();
            if s.files.contains_key(&format!("/profile_{name}/config.txt"))
                && let Some(entry) = s.profile_slots.get_mut(slot)
            {
                *entry = Some(name);
            }
        }
    }
    let first = s
        .profile_slots
        .iter()
        .position(Option::is_some)
        .unwrap_or(0);
    s.current_profile = u8::try_from(first).unwrap_or(0);
}

/// C `atoi` on the leading digits.
fn atoi(s: &str) -> i64 {
    let t = s.trim_start();
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(0)
}

fn cstr(msg: &[u8; 64], start: usize) -> String {
    let tail = msg.get(start..).unwrap_or(&[]);
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    String::from_utf8_lossy(tail.get(..end).unwrap_or(&[])).into_owned()
}

/// `parse_hid_msg`. Returns true if the device resets after replying.
fn process(s: &mut FakeState, msg: &[u8; 64], tx: &mut [u8; 64]) -> bool {
    let cmd = msg[2];
    tx[2] = 0;
    if cmd == CommandId::DumpGlobals as u8 {
        let start = usize::from(msg[3]) * 4;
        let n = 60.min(PGV_BYTES.saturating_sub(start));
        if let (Some(dst), Some(src)) = (tx.get_mut(3..3 + n), s.globals.get(start..start + n)) {
            dst.copy_from_slice(src);
        }
        return false;
    }
    if cmd == CommandId::WriteGlobals as u8 {
        // Groups of 5 bytes from byte 3; the firmware loops while i < 64.
        for group in msg.get(3..).unwrap_or(&[]).chunks_exact(5) {
            let [flag, value @ ..] = group else { continue };
            if flag & 0x80 == 0 {
                continue;
            }
            let idx = usize::from(flag & 0x7F);
            if idx < 32
                && let Some(dst) = s.globals.get_mut(idx * 4..idx * 4 + 4)
            {
                dst.copy_from_slice(value);
            }
        }
        return false;
    }
    if s.busy_for > 0 {
        s.busy_for -= 1;
        tx[2] = 2;
        return false;
    }
    let enter_fam = |s: &mut FakeState| s.file_access_mode = true;
    match cmd {
        0 => {
            tx[3] = s.firmware.major;
            tx[4] = s.firmware.minor;
            tx[5] = s.firmware.patch;
            tx[6] = s.model;
            tx[7..11].copy_from_slice(&s.uuid.to_le_bytes());
            tx[11] = s.current_profile;
            tx[12] = u8::from(s.is_sleeping);
            tx[13] = u8::from(s.is_rtc_valid);
            tx[14..16].copy_from_slice(&s.utc_offset_minutes.to_le_bytes());
            tx[16..20].copy_from_slice(&s.unix_time.to_le_bytes());
        }
        1 => {
            let n = usize::from(msg[3]);
            if s.profile_slots.get(n).is_some_and(Option::is_some) {
                s.current_profile = msg[3];
                s.is_sleeping = false;
            } else {
                tx[2] = 5;
            }
        }
        2 | 3 => {
            s.is_sleeping = false;
            let filled: Vec<usize> = s
                .profile_slots
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.as_ref().map(|_| i))
                .collect();
            let cur = usize::from(s.current_profile);
            let next = if cmd == 3 {
                filled.iter().find(|&&i| i > cur).or(filled.first())
            } else {
                filled.iter().rev().find(|&&i| i < cur).or(filled.last())
            };
            if let Some(&n) = next {
                s.current_profile = u8::try_from(n).unwrap_or(0);
            }
        }
        23 => {
            let name = cstr(msg, 3);
            match s
                .profile_slots
                .iter()
                .position(|p| p.as_deref() == Some(name.as_str()))
            {
                Some(i) => {
                    s.current_profile = u8::try_from(i).unwrap_or(0);
                    s.is_sleeping = false;
                }
                None => tx[2] = 5,
            }
        }
        20 => return true,
        21 => s.is_sleeping = true,
        22 => s.is_sleeping = false,
        0x1A => {
            s.unix_time = u32::from_le_bytes([msg[3], msg[4], msg[5], msg[6]]);
            s.utc_offset_minutes = i16::from_le_bytes([msg[7], msg[8]]);
            s.is_rtc_valid = true;
        }
        32 => {
            enter_fam(s);
            walk(s, tx);
        }
        33 => {
            enter_fam(s);
            let path: String = cstr(msg, 3).chars().take(55).collect();
            s.open = None;
            tx[2] = if s.files.contains_key(&path) {
                s.open = Some(OpenFile {
                    path,
                    mode: OpenMode::Read,
                    pos: 0,
                });
                fr::OK
            } else if s.dirs.contains(&parent(&path)) {
                fr::NO_FILE
            } else {
                fr::NO_PATH
            };
        }
        11 => {
            enter_fam(s);
            let mut close = false;
            match &mut s.open {
                Some(f) if f.mode == OpenMode::Read => {
                    let data = s.files.get(&f.path).cloned().unwrap_or_default();
                    let chunk = data.get(f.pos..).unwrap_or(&[]);
                    let n = chunk.len().min(61);
                    if let (Some(dst), Some(src)) = (tx.get_mut(3..3 + n), chunk.get(..n)) {
                        dst.copy_from_slice(src);
                    }
                    f.pos += n;
                    tx[1] = fr::OK;
                    tx[2] = u8::try_from(n).unwrap_or(0);
                    close = n == 0;
                }
                _ => {
                    tx[1] = fr::INVALID_OBJECT;
                    tx[2] = 0;
                }
            }
            if close {
                s.open = None;
            }
        }
        14 => {
            enter_fam(s);
            let path = cstr(msg, 3);
            if s.dirs.contains(&parent(&path)) && !s.dirs.contains(&path) {
                s.files.insert(path.clone(), Vec::new());
                s.open = Some(OpenFile {
                    path,
                    mode: OpenMode::Write,
                    pos: 0,
                });
            } else {
                tx[2] = 1;
            }
        }
        15 => {
            enter_fam(s);
            let len = usize::from(msg[1]).min(61);
            match &s.open {
                Some(f) if f.mode == OpenMode::Write => {
                    let path = f.path.clone();
                    if let (Some(file), Some(data)) = (s.files.get_mut(&path), msg.get(3..3 + len))
                    {
                        file.extend_from_slice(data);
                    }
                }
                _ => tx[2] = 1,
            }
        }
        16 => {
            enter_fam(s);
            s.open = None;
        }
        17 => {
            enter_fam(s);
            s.open = None;
            let path = cstr(msg, 3);
            // f_unlink result is not reported by the firmware.
            s.files.remove(&path);
        }
        18 => {
            enter_fam(s);
            let path = cstr(msg, 3);
            if s.dirs.contains(&parent(&path))
                && !s.dirs.contains(&path)
                && !s.files.contains_key(&path)
            {
                s.dirs.insert(path);
            } else {
                tx[2] = 1;
            }
        }
        19 => {
            enter_fam(s);
            let path = cstr(msg, 3);
            if s.dirs.contains(&path) && path != "/" {
                let prefix = format!("{path}/");
                s.files.retain(|k, _| !k.starts_with(&prefix));
                s.dirs.retain(|k| k != &path && !k.starts_with(&prefix));
            } else {
                tx[2] = 1;
            }
        }
        _ => tx[2] = 6,
    }
    false
}

/// `sd_walk` + `make_file_walk_hid_packet`.
fn walk(s: &mut FakeState, tx: &mut [u8; 64]) {
    tx[1] = 0;
    match s.walk {
        Walk::Idle => {
            s.walk = Walk::NewDir;
            s.walk_slot = s.profile_slots.iter().position(Option::is_some);
        }
        Walk::NewDir => {
            let Some(slot) = s.walk_slot else {
                s.walk = Walk::Idle;
                tx[1] = 4;
                return;
            };
            let name = s
                .profile_slots
                .get(slot)
                .cloned()
                .flatten()
                .unwrap_or_default();
            let dir = format!("/profile_{name}");
            let prefix = format!("{dir}/");
            s.walk_queue = s
                .files
                .keys()
                .filter(|k| k.starts_with(&prefix) && !k[prefix.len()..].contains('/'))
                .cloned()
                .collect();
            s.walk = Walk::Files;
            tx[1] = 1;
            let bytes = dir.as_bytes();
            let n = bytes.len().min(WALK_NAME_MAX);
            if let (Some(dst), Some(src)) = (tx.get_mut(2..2 + n), bytes.get(..n)) {
                dst.copy_from_slice(src);
            }
        }
        Walk::Files => match s.walk_queue.pop_front() {
            None => {
                s.walk = Walk::NewDir;
                let cur = s.walk_slot.unwrap_or(MAX_PROFILES);
                s.walk_slot = s
                    .profile_slots
                    .iter()
                    .enumerate()
                    .skip(cur + 1)
                    .find(|(_, p)| p.is_some())
                    .map(|(i, _)| i);
            }
            Some(path) => {
                let content = s.files.get(&path).cloned().unwrap_or_default();
                let name = path.rsplit('/').next().unwrap_or_default().to_string();
                let nb = name.as_bytes();
                // packet_len = strlen(name) + 1 + size + 1 <= HID_WALK_FILE_PAYLOAD_SIZE
                if nb.len() + content.len() + 2 <= WALK_INLINE_MAX {
                    tx[1] = 2;
                    let name_end = 4 + nb.len();
                    tx[2] = u8::try_from(name_end).unwrap_or(0);
                    tx[3] = u8::try_from(name_end + content.len()).unwrap_or(0);
                    if let Some(dst) = tx.get_mut(4..name_end) {
                        dst.copy_from_slice(nb);
                    }
                    if let Some(dst) = tx.get_mut(name_end + 1..name_end + 1 + content.len()) {
                        dst.copy_from_slice(&content);
                    }
                } else {
                    tx[1] = 3;
                    let digest = Md5::digest(&content);
                    tx[2..18].copy_from_slice(&digest);
                    let n = nb.len().min(WALK_NAME_MAX);
                    if let (Some(dst), Some(src)) = (tx.get_mut(18..18 + n), nb.get(..n)) {
                        dst.copy_from_slice(src);
                    }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::transact;
    use crate::{DumpSdStep, Request, SdPath, Status, WriteChunk};

    const T: Duration = Duration::from_millis(10);

    fn sample() -> FakeDuckyPad {
        FakeDuckyPad::with_files([
            (
                "/profile_info.txt",
                &b"1 Welcome\n2 Media\n40 Ignored\n"[..],
            ),
            ("/profile_Welcome/config.txt", b"z1 Hi\nBG_COLOR 1 2 3\n"),
            ("/profile_Welcome/key1.txt", b"STRING hello\n"),
            ("/profile_Welcome/key1.dsb", &[0u8; 80]),
            ("/profile_Media/config.txt", b"z1 Play\n"),
        ])
    }

    fn tx(d: &mut FakeDuckyPad, r: Request) -> crate::Reply {
        transact(d, &r, T).unwrap()
    }

    #[test]
    fn boot_reads_profile_info_like_scan_profiles() {
        let d = sample();
        let s = d.state();
        assert_eq!(s.profile_slots[1].as_deref(), Some("Welcome"));
        assert_eq!(s.profile_slots[2].as_deref(), Some("Media"));
        assert!(s.profile_slots.iter().flatten().count() == 2);
        assert_eq!(s.current_profile, 1);
    }

    #[test]
    fn info_and_profile_switching() {
        let mut d = sample();
        let info = tx(&mut d, Request::GetInfo).device_info().unwrap();
        assert_eq!(info.serial(), "78426107");
        assert_eq!(info.current_profile, 1);
        assert_eq!(tx(&mut d, Request::NextProfile).status(), Status::Ok);
        assert_eq!(d.state().current_profile, 2);
        tx(&mut d, Request::NextProfile);
        assert_eq!(d.state().current_profile, 1, "wraps to first");
        let r = tx(&mut d, Request::GotoProfileByNumber(9));
        assert_eq!(r.status(), Status::InvalidArg);
        let name = crate::ProfileName::new("Media").unwrap();
        assert_eq!(
            tx(&mut d, Request::GotoProfileByName(name)).status(),
            Status::Ok
        );
        assert_eq!(d.state().current_profile, 2);
        let wrong_case = crate::ProfileName::new("media").unwrap();
        assert_eq!(
            tx(&mut d, Request::GotoProfileByName(wrong_case)).status(),
            Status::InvalidArg
        );
    }

    #[test]
    fn busy_applies_to_everything_but_globals() {
        let mut d = sample();
        d.state().busy_for = 2;
        assert_eq!(
            tx(&mut d, Request::DumpGlobals { start: 0 }).status(),
            Status::Ok
        );
        assert_eq!(tx(&mut d, Request::GetInfo).status(), Status::Busy);
        assert_eq!(tx(&mut d, Request::DumpSd).status(), Status::Busy);
        assert_eq!(tx(&mut d, Request::GetInfo).status(), Status::Ok);
    }

    #[test]
    fn walk_inline_and_md5() {
        let mut d = sample();
        let mut steps = Vec::new();
        loop {
            let step = tx(&mut d, Request::DumpSd).dump_step().unwrap();
            if step == DumpSdStep::End {
                break;
            }
            steps.push(step);
            assert!(steps.len() < 50);
        }
        assert!(d.state().file_access_mode);
        let names: Vec<String> = steps
            .iter()
            .filter_map(|s| match s {
                DumpSdStep::EnterDir(p) => Some(p.clone()),
                DumpSdStep::InlineFile { name, .. } | DumpSdStep::Md5File { name, .. } => {
                    Some(name.clone())
                }
                DumpSdStep::Ack | DumpSdStep::End => None,
            })
            .collect();
        assert_eq!(
            names,
            [
                "/profile_Welcome",
                "config.txt",
                "key1.dsb",
                "key1.txt",
                "/profile_Media",
                "config.txt"
            ]
        );
        let md5 = steps
            .iter()
            .find_map(|s| match s {
                DumpSdStep::Md5File { md5, .. } => Some(*md5),
                _ => None,
            })
            .unwrap();
        assert_eq!(md5, <[u8; 16]>::from(Md5::digest([0u8; 80])));
    }

    #[test]
    fn read_write_delete_files() {
        let mut d = sample();
        let p = SdPath::new("/profile_Media/key2.txt").unwrap();
        assert_eq!(
            tx(&mut d, Request::OpenFileForWriting(p.clone())).status(),
            Status::Ok
        );
        let body = vec![b'x'; 130];
        for c in body.chunks(60) {
            tx(&mut d, Request::WriteFileChunk(WriteChunk::new(c).unwrap()));
        }
        tx(&mut d, Request::CloseFile);
        assert_eq!(d.state().files[p.as_str()], body);

        assert_eq!(
            tx(&mut d, Request::OpenFileForReading(p.clone())).fatfs_result(),
            0
        );
        let mut got = Vec::new();
        loop {
            let r = tx(&mut d, Request::ReadFileChunk);
            let c = r.read_chunk().unwrap();
            if c.is_empty() {
                break;
            }
            got.extend_from_slice(c);
        }
        assert_eq!(got, body);

        let missing = SdPath::new("/profile_Media/nope.txt").unwrap();
        assert_eq!(
            tx(&mut d, Request::OpenFileForReading(missing)).fatfs_result(),
            fr::NO_FILE
        );
        let no_dir = SdPath::new("/nodir/x.txt").unwrap();
        assert_eq!(
            tx(&mut d, Request::OpenFileForWriting(no_dir)).status(),
            Status::GenericError
        );
        tx(&mut d, Request::DeleteFile(p.clone()));
        assert!(!d.state().files.contains_key(p.as_str()));
    }

    #[test]
    fn dirs_and_recursive_delete() {
        let mut d = sample();
        let dir = SdPath::new("/profile_New").unwrap();
        assert_eq!(
            tx(&mut d, Request::CreateDir(dir.clone())).status(),
            Status::Ok
        );
        assert_eq!(
            tx(&mut d, Request::CreateDir(dir.clone())).status(),
            Status::GenericError
        );
        let w = SdPath::new("/profile_Welcome").unwrap();
        assert_eq!(tx(&mut d, Request::DeleteDir(w)).status(), Status::Ok);
        assert!(
            !d.state()
                .files
                .keys()
                .any(|k| k.starts_with("/profile_Welcome/"))
        );
    }

    #[test]
    fn reset_disconnects_until_reconnect() {
        let mut d = sample();
        tx(&mut d, Request::DumpSd);
        assert!(d.state().file_access_mode);
        d.write(&Request::SoftwareReset.encode().unwrap()).unwrap();
        // The reply is still delivered, then the device is gone.
        assert!(d.read(T).is_ok());
        assert!(matches!(d.read(T), Err(TransportError::Disconnected)));
        assert!(matches!(
            transact(&mut d, &Request::GetInfo, T),
            Err(TransportError::Disconnected)
        ));
        d.reconnect();
        assert!(!d.state().file_access_mode);
        assert_eq!(tx(&mut d, Request::GetInfo).status(), Status::Ok);
        assert_eq!(d.state().resets, 1);
    }

    #[test]
    fn disconnect_injection() {
        let mut d = sample();
        d.state().disconnect_after = Some(1);
        assert!(transact(&mut d, &Request::GetInfo, T).is_ok());
        assert!(matches!(
            transact(&mut d, &Request::GetInfo, T),
            Err(TransportError::Disconnected)
        ));
    }

    #[test]
    fn globals_round_trip() {
        let mut d = sample();
        let w = vec![crate::GlobalWrite::new(31, -42).unwrap()];
        tx(&mut d, Request::WriteGlobals(w));
        let g = tx(&mut d, Request::DumpGlobals { start: 30 }).globals();
        assert_eq!(g[1], -42);
        assert_eq!(g[2], 0, "past the end reads as zero");
    }

    #[test]
    fn unknown_command_and_set_led() {
        let mut d = sample();
        let mut p = Request::GetInfo.encode().unwrap();
        p.0[2] = 4; // set LED: not handled by 2020 firmware
        d.write(&p).unwrap();
        assert_eq!(
            crate::Reply(d.read(T).unwrap()).status(),
            Status::UnknownCommand
        );
    }
}
