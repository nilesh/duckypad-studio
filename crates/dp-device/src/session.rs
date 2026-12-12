//! A synchronous, open connection to one duckyPad (2020).

use std::thread::sleep;
use std::time::{Duration, Instant};

use dp_proto::transport::{Transport, transact};
use dp_proto::{
    DeviceInfo, DumpSdStep, MODEL_DUCKYPAD_2020, ProfileName, Reply, Request, SdPath, Status,
    WRITE_CHUNK_LEN, WriteChunk,
};

use crate::{Connector, DeviceError, SUPPORTED_FIRMWARE, Timing};

/// FatFs results meaning "no such file" (`FR_NO_FILE`) or "no such path" (`FR_NO_PATH`).
const FR_NO_FILE: u8 = 4;
const FR_NO_PATH: u8 = 5;
/// Upper bound for one file read, to stop a misbehaving device looping forever.
/// The largest card file is a script under 64 KB.
const MAX_READ_BYTES: usize = 4 * 1024 * 1024;
/// Upper bound for walk steps (31 profiles x 34 files plus acks, with margin).
const MAX_WALK_STEPS: usize = 100_000;

/// Result of [`Session::goto_profile_name_once`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GotoOutcome {
    /// The device switched (or was already on that profile).
    Switched,
    /// A script is running or a menu is open; try again later.
    Busy,
    /// No profile on the card has that name.
    NotFound,
}

/// One file reported by the SD walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalkEntry {
    /// Small file with its content.
    Inline { path: String, content: Vec<u8> },
    /// Larger file: only the MD5 is known; fetch with [`Session::read_file`].
    Md5 { path: String, md5: [u8; 16] },
}

impl WalkEntry {
    pub fn path(&self) -> &str {
        match self {
            WalkEntry::Inline { path, .. } | WalkEntry::Md5 { path, .. } => path,
        }
    }
}

/// An open connection. Not thread-safe; the actor owns it.
pub struct Session {
    transport: Box<dyn Transport>,
    info: DeviceInfo,
    timing: Timing,
    file_access: bool,
    read_only: bool,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("serial", &self.info.serial())
            .field("firmware", &self.info.firmware)
            .field("file_access", &self.file_access)
            .field("read_only", &self.read_only)
            .finish()
    }
}

impl Session {
    /// Opens every candidate the connector lists and keeps the first that
    /// answers query-info as a duckyPad (2020). With `serial`, only that device.
    pub fn connect(
        connector: &mut dyn Connector,
        timing: &Timing,
        serial: Option<&str>,
    ) -> Result<Session, DeviceError> {
        let mut last_err = DeviceError::NotFound;
        for found in connector.list()? {
            let mut transport = match connector.open(&found) {
                Ok(t) => t,
                Err(e) => {
                    tracing::debug!(id = %found.id, error = %e, "open failed");
                    last_err = e;
                    continue;
                }
            };
            let info = match query_info(transport.as_mut(), timing) {
                Ok(i) => i,
                Err(e) => {
                    tracing::debug!(id = %found.id, error = %e, "query-info failed");
                    last_err = e;
                    continue;
                }
            };
            if info.model != MODEL_DUCKYPAD_2020 {
                last_err = DeviceError::WrongModel(info.model);
                continue;
            }
            if serial.is_some_and(|s| s != info.serial()) {
                continue;
            }
            let read_only = !SUPPORTED_FIRMWARE.contains(&info.firmware);
            tracing::info!(serial = %info.serial(), firmware = %info.firmware, read_only, "connected");
            return Ok(Session {
                transport,
                info,
                timing: timing.clone(),
                file_access: false,
                read_only,
            });
        }
        Err(last_err)
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    pub fn serial(&self) -> String {
        self.info.serial()
    }

    /// True after any file command, until a reset.
    pub fn in_file_access_mode(&self) -> bool {
        self.file_access
    }

    /// True if the firmware is outside the supported range: writes are refused.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Sends a request. Retries BUSY with exponential backoff where the reply
    /// carries a status. Never forces anything.
    pub fn request(&mut self, request: &Request) -> Result<Reply, DeviceError> {
        let start = Instant::now();
        let mut delay = self.timing.busy_initial_delay;
        loop {
            let reply = transact(self.transport.as_mut(), request, self.timing.reply_timeout)?;
            if request.enters_file_access_mode() {
                self.file_access = true;
            }
            let busy = request.reply_has_status()
                && !request.ignores_busy()
                && reply.status() == Status::Busy;
            if !busy {
                return Ok(reply);
            }
            let waited = start.elapsed();
            if waited + delay > self.timing.busy_total {
                tracing::warn!(?request, ?waited, "device busy, giving up");
                return Err(DeviceError::Busy(waited));
            }
            tracing::debug!(?request, ?delay, "device busy, retrying");
            sleep(delay);
            delay = (delay * 2).min(self.timing.busy_max_delay);
        }
    }

    /// Sends a request and requires status OK.
    fn request_ok(&mut self, request: &Request) -> Result<Reply, DeviceError> {
        let reply = self.request(request)?;
        match reply.status() {
            Status::Ok => Ok(reply),
            status => Err(DeviceError::Status {
                command: request.command_id(),
                status,
            }),
        }
    }

    /// Refreshes and returns device info (current profile, sleep, clock).
    pub fn refresh_info(&mut self) -> Result<&DeviceInfo, DeviceError> {
        let reply = self.request_ok(&Request::GetInfo)?;
        self.info = reply.device_info()?;
        self.read_only = !SUPPORTED_FIRMWARE.contains(&self.info.firmware);
        Ok(&self.info)
    }

    pub fn goto_profile_number(&mut self, number: u8) -> Result<(), DeviceError> {
        self.request_ok(&Request::GotoProfileByNumber(number))
            .map(drop)
    }

    pub fn goto_profile_name(&mut self, name: &ProfileName) -> Result<(), DeviceError> {
        self.request_ok(&Request::GotoProfileByName(name.clone()))
            .map(drop)
    }

    /// One get-info attempt with no BUSY loop, for the auto-switcher's
    /// already-on-it check (DPS-112). `None` when the device replied BUSY.
    pub fn refresh_info_once(&mut self) -> Result<Option<&DeviceInfo>, DeviceError> {
        let reply = transact(
            self.transport.as_mut(),
            &Request::GetInfo,
            self.timing.reply_timeout,
        )?;
        match reply.status() {
            Status::Ok => {
                self.info = reply.device_info()?;
                Ok(Some(&self.info))
            }
            Status::Busy => Ok(None),
            status => Err(DeviceError::Status {
                command: Request::GetInfo.command_id(),
                status,
            }),
        }
    }

    /// One goto-by-name attempt with no BUSY loop, for the auto-switcher
    /// (DPS-112): it schedules its own retries so a newer switch can replace
    /// a waiting one. Firmware 3.0.4 `hid_task.c` replies `INVALID_ARG` when
    /// no profile has the name (exact `strcmp`), and wakes a sleeping device.
    pub fn goto_profile_name_once(
        &mut self,
        name: &ProfileName,
    ) -> Result<GotoOutcome, DeviceError> {
        let request = Request::GotoProfileByName(name.clone());
        let reply = transact(self.transport.as_mut(), &request, self.timing.reply_timeout)?;
        match reply.status() {
            Status::Ok => Ok(GotoOutcome::Switched),
            Status::Busy => Ok(GotoOutcome::Busy),
            Status::InvalidArg => Ok(GotoOutcome::NotFound),
            status => Err(DeviceError::Status {
                command: request.command_id(),
                status,
            }),
        }
    }

    pub fn next_profile(&mut self) -> Result<(), DeviceError> {
        self.request_ok(&Request::NextProfile).map(drop)
    }

    pub fn prev_profile(&mut self) -> Result<(), DeviceError> {
        self.request_ok(&Request::PrevProfile).map(drop)
    }

    pub fn sleep_device(&mut self) -> Result<(), DeviceError> {
        self.request_ok(&Request::Sleep).map(drop)
    }

    pub fn wake(&mut self) -> Result<(), DeviceError> {
        self.request_ok(&Request::Wakeup).map(drop)
    }

    /// Sets the device clock (DPS-116).
    pub fn set_rtc(&mut self, unix_time: u32, utc_offset_minutes: i16) -> Result<(), DeviceError> {
        self.request_ok(&Request::SetRtc {
            unix_time,
            utc_offset_minutes,
        })
        .map(drop)
    }

    /// Reads all 32 persistent globals.
    pub fn read_globals(&mut self) -> Result<Vec<i32>, DeviceError> {
        let mut out = Vec::with_capacity(32);
        let mut start = 0u8;
        while out.len() < 32 {
            let reply = self.request(&Request::DumpGlobals { start })?;
            let got = reply.globals();
            let take = got.len().min(32 - out.len());
            out.extend(got.into_iter().take(take));
            start = u8::try_from(out.len()).unwrap_or(32);
        }
        Ok(out)
    }

    /// Makes sure no macro is running before entering File Access Mode, where
    /// BUSY replies cannot be recognised (see [`Request::reply_has_status`]).
    fn ensure_idle(&mut self) -> Result<(), DeviceError> {
        if !self.file_access {
            self.refresh_info()?;
        }
        Ok(())
    }

    /// Walks the profile folders listed in `profile_info.txt` (command 0x20).
    /// Small files arrive with content, others as MD5.
    ///
    /// The firmware keeps the walk position between calls and only resets it
    /// at the end of a walk or on reboot. A walk that does not start with
    /// Ack then EnterDir/End was interrupted earlier; the caller must reset.
    pub fn walk_sd(&mut self) -> Result<Vec<WalkEntry>, DeviceError> {
        self.ensure_idle()?;
        let mut entries = Vec::new();
        let mut dir: Option<String> = None;
        for step_no in 0..MAX_WALK_STEPS {
            let step = self.request(&Request::DumpSd)?.dump_step()?;
            match (step_no, &step) {
                (0, DumpSdStep::Ack) => continue,
                (0, _) => {
                    return Err(DeviceError::Protocol(
                        "the SD walk resumed mid-way from an earlier session; reset the device and retry"
                            .into(),
                    ));
                }
                (1, DumpSdStep::EnterDir(_) | DumpSdStep::End) => {}
                (1, _) => {
                    return Err(DeviceError::Protocol(
                        "unexpected first SD walk step; reset the device and retry".into(),
                    ));
                }
                _ => {}
            }
            match step {
                DumpSdStep::Ack => {}
                DumpSdStep::End => return Ok(entries),
                DumpSdStep::EnterDir(d) => dir = Some(d),
                DumpSdStep::InlineFile { name, content } => entries.push(WalkEntry::Inline {
                    path: join(dir.as_deref(), &name)?,
                    content,
                }),
                DumpSdStep::Md5File { name, md5 } => entries.push(WalkEntry::Md5 {
                    path: join(dir.as_deref(), &name)?,
                    md5,
                }),
            }
        }
        Err(DeviceError::Protocol(
            "SD walk did not finish within the step limit".into(),
        ))
    }

    /// Reads a whole file. `Ok(None)` if it does not exist.
    pub fn read_file(&mut self, path: &SdPath) -> Result<Option<Vec<u8>>, DeviceError> {
        self.ensure_idle()?;
        let reply = self.request(&Request::OpenFileForReading(path.clone()))?;
        match reply.fatfs_result() {
            0 => {}
            FR_NO_FILE | FR_NO_PATH => return Ok(None),
            code => {
                return Err(DeviceError::FatFs {
                    path: path.to_string(),
                    code,
                });
            }
        }
        let mut data = Vec::new();
        loop {
            let reply = self.request(&Request::ReadFileChunk)?;
            let fr = reply.bytes()[1];
            if fr != 0 {
                return Err(DeviceError::FatFs {
                    path: path.to_string(),
                    code: fr,
                });
            }
            let chunk = reply.read_chunk()?;
            if chunk.is_empty() {
                return Ok(Some(data));
            }
            data.extend_from_slice(chunk);
            if data.len() > MAX_READ_BYTES {
                return Err(DeviceError::Protocol(format!(
                    "{path} is larger than {MAX_READ_BYTES} bytes"
                )));
            }
        }
    }

    fn check_writable(&self) -> Result<(), DeviceError> {
        if self.read_only {
            Err(DeviceError::ReadOnly(self.info.firmware))
        } else {
            Ok(())
        }
    }

    /// Creates or replaces a file. The caller must hold a backup (dp-sync).
    pub fn write_file(&mut self, path: &SdPath, data: &[u8]) -> Result<(), DeviceError> {
        self.check_writable()?;
        self.ensure_idle()?;
        self.request_ok(&Request::OpenFileForWriting(path.clone()))?;
        let result = data.chunks(WRITE_CHUNK_LEN).try_for_each(|c| {
            self.request_ok(&Request::WriteFileChunk(WriteChunk::new(c)?))
                .map(drop)
        });
        // Close even after an error so the FatFs handle is released.
        let closed = self.request_ok(&Request::CloseFile).map(drop);
        result.and(closed)
    }

    /// Deletes a file. The firmware does not report whether it existed.
    pub fn delete_file(&mut self, path: &SdPath) -> Result<(), DeviceError> {
        self.check_writable()?;
        self.ensure_idle()?;
        self.request_ok(&Request::DeleteFile(path.clone()))
            .map(drop)
    }

    pub fn create_dir(&mut self, path: &SdPath) -> Result<(), DeviceError> {
        self.check_writable()?;
        self.ensure_idle()?;
        self.request_ok(&Request::CreateDir(path.clone())).map(drop)
    }

    /// Deletes a folder and everything in it. Bulk delete: callers must have
    /// confirmation from the user (CLAUDE.md device safety).
    pub fn delete_dir(&mut self, path: &SdPath) -> Result<(), DeviceError> {
        self.check_writable()?;
        self.ensure_idle()?;
        self.request_ok(&Request::DeleteDir(path.clone())).map(drop)
    }

    /// Software reset (leaves File Access Mode), waits, then finds the same
    /// device again by serial. Consumes the session; returns the new one.
    pub fn reset(mut self, connector: &mut dyn Connector) -> Result<Session, DeviceError> {
        let serial = self.serial();
        tracing::info!(%serial, "software reset");
        let packet = Request::SoftwareReset.encode()?;
        self.transport.write(&packet)?;
        // The firmware replies, then resets 250 ms later. The reply may be lost.
        let _ = self.transport.read(self.timing.reply_timeout);
        drop(self.transport);
        sleep(self.timing.reset_wait);
        let start = Instant::now();
        loop {
            match Session::connect(connector, &self.timing, Some(&serial)) {
                Ok(s) => return Ok(s),
                Err(e) if start.elapsed() < self.timing.reenumerate_timeout => {
                    tracing::debug!(error = %e, "waiting for the device to come back");
                    sleep(self.timing.poll_interval.min(Duration::from_millis(500)));
                }
                Err(_) => {
                    return Err(DeviceError::NotBackAfterReset {
                        serial,
                        waited: start.elapsed(),
                    });
                }
            }
        }
    }
}

fn query_info(transport: &mut dyn Transport, timing: &Timing) -> Result<DeviceInfo, DeviceError> {
    let start = Instant::now();
    let mut delay = timing.busy_initial_delay;
    loop {
        let reply = transact(transport, &Request::GetInfo, timing.reply_timeout)?;
        match reply.status() {
            Status::Ok => return Ok(reply.device_info()?),
            Status::Busy if start.elapsed() + delay <= timing.busy_total => {
                sleep(delay);
                delay = (delay * 2).min(timing.busy_max_delay);
            }
            Status::Busy => return Err(DeviceError::Busy(start.elapsed())),
            status => {
                return Err(DeviceError::Status {
                    command: dp_proto::CommandId::GetInfo,
                    status,
                });
            }
        }
    }
}

fn join(dir: Option<&str>, name: &str) -> Result<String, DeviceError> {
    let dir = dir.ok_or_else(|| DeviceError::Protocol("file reported before a folder".into()))?;
    Ok(format!("{dir}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeConnector;
    use dp_proto::fake::FakeDuckyPad;

    fn fake() -> FakeDuckyPad {
        FakeDuckyPad::with_files([
            ("/profile_info.txt", &b"1 Welcome\n2 Media\n"[..]),
            ("/profile_Welcome/config.txt", b"z1 Hi\n"),
            ("/profile_Welcome/key1.txt", b"STRING hello\n"),
            ("/profile_Welcome/key1.dsb", &[7u8; 100]),
            ("/profile_Media/config.txt", b"z1 Play\n"),
        ])
    }

    fn connect(d: &FakeDuckyPad) -> (Session, FakeConnector) {
        let mut c = FakeConnector::new(d.clone());
        let s = Session::connect(&mut c, &Timing::fast(), None).unwrap();
        (s, c)
    }

    fn p(s: &str) -> SdPath {
        SdPath::new(s).unwrap()
    }

    #[test]
    fn connect_reads_info() {
        let d = fake();
        let (s, _) = connect(&d);
        assert_eq!(s.serial(), "78426107");
        assert!(!s.is_read_only());
        assert!(!s.in_file_access_mode());
    }

    #[test]
    fn goto_once_reports_busy_and_unknown_names() {
        let d = fake();
        let (mut s, _) = connect(&d);
        let media = ProfileName::new("Media").unwrap();
        d.state().busy_for = 1;
        assert_eq!(s.goto_profile_name_once(&media).unwrap(), GotoOutcome::Busy);
        assert_eq!(d.state().current_profile, 1, "one attempt, no retry");
        assert_eq!(
            s.goto_profile_name_once(&media).unwrap(),
            GotoOutcome::Switched
        );
        assert_eq!(d.state().current_profile, 2);
        let wrong_case = ProfileName::new("media").unwrap();
        assert_eq!(
            s.goto_profile_name_once(&wrong_case).unwrap(),
            GotoOutcome::NotFound
        );
        assert_eq!(d.state().current_profile, 2);
        d.state().busy_for = 1;
        assert!(s.refresh_info_once().unwrap().is_none());
        assert_eq!(
            s.refresh_info_once().unwrap().map(|i| i.current_profile),
            Some(2)
        );
    }

    #[test]
    fn busy_backoff_then_ok() {
        let d = fake();
        let (mut s, _) = connect(&d);
        d.state().busy_for = 3;
        s.next_profile().unwrap();
        assert_eq!(d.state().current_profile, 2);
    }

    #[test]
    fn busy_too_long_gives_up_without_forcing() {
        let d = fake();
        let (mut s, _) = connect(&d);
        d.state().busy_for = 10_000;
        let before = d.state().log.len();
        assert!(matches!(s.next_profile(), Err(DeviceError::Busy(_))));
        let sent: Vec<u8> = d.state().log[before..].to_vec();
        assert!(
            sent.iter().all(|&c| c == 3),
            "only the same request was retried"
        );
        assert_eq!(d.state().current_profile, 1);
    }

    #[test]
    fn walk_and_read_files() {
        let d = fake();
        let (mut s, _) = connect(&d);
        let entries = s.walk_sd().unwrap();
        assert!(s.in_file_access_mode());
        let paths: Vec<&str> = entries.iter().map(WalkEntry::path).collect();
        assert_eq!(
            paths,
            [
                "/profile_Welcome/config.txt",
                "/profile_Welcome/key1.dsb",
                "/profile_Welcome/key1.txt",
                "/profile_Media/config.txt"
            ]
        );
        assert!(matches!(entries[1], WalkEntry::Md5 { .. }));
        let dsb = s.read_file(&p("/profile_Welcome/key1.dsb")).unwrap();
        assert_eq!(dsb, Some(vec![7u8; 100]));
        assert_eq!(s.read_file(&p("/user_header.txt")).unwrap(), None);
        assert_eq!(
            s.read_file(&p("/profile_Welcome/config.txt"))
                .unwrap()
                .unwrap(),
            b"z1 Hi\n"
        );
    }

    #[test]
    fn interrupted_walk_is_detected() {
        let d = fake();
        let (mut s, c) = connect(&d);
        // Two steps of a walk, then a new walk starts mid-way.
        s.request(&Request::DumpSd).unwrap();
        s.request(&Request::DumpSd).unwrap();
        let err = s.walk_sd().unwrap_err();
        assert!(err.to_string().contains("reset"), "{err}");
        let mut c2 = c;
        let mut s = s.reset(&mut c2).unwrap();
        assert_eq!(s.walk_sd().unwrap().len(), 4);
    }

    #[test]
    fn write_file_in_60_byte_chunks_and_reset() {
        let d = fake();
        let (mut s, mut c) = connect(&d);
        let body = vec![b'a'; 125];
        s.write_file(&p("/profile_Media/key2.txt"), &body).unwrap();
        assert_eq!(d.state().files["/profile_Media/key2.txt"], body);
        let writes = d.state().log.iter().filter(|&&c| c == 15).count();
        assert_eq!(writes, 3, "125 bytes = 60 + 60 + 5");
        let s = s.reset(&mut c).unwrap();
        assert!(!s.in_file_access_mode());
        assert!(!d.state().file_access_mode);
        assert_eq!(d.state().resets, 1);
    }

    #[test]
    fn write_to_missing_folder_fails_and_closes() {
        let d = fake();
        let (mut s, _) = connect(&d);
        let err = s.write_file(&p("/nope/x.txt"), b"x").unwrap_err();
        assert!(matches!(err, DeviceError::Status { .. }));
    }

    #[test]
    fn unsupported_firmware_is_read_only() {
        let d = fake();
        d.state().firmware = dp_proto::FirmwareVersion {
            major: 2,
            minor: 4,
            patch: 0,
        };
        let (mut s, _) = connect(&d);
        assert!(s.is_read_only());
        assert!(matches!(
            s.write_file(&p("/x.txt"), b"x"),
            Err(DeviceError::ReadOnly(_))
        ));
        assert!(matches!(
            s.delete_dir(&p("/profile_Media")),
            Err(DeviceError::ReadOnly(_))
        ));
        // Reading still works.
        assert!(s.walk_sd().is_ok());
    }

    #[test]
    fn wrong_model_and_wrong_serial_are_skipped() {
        let d = fake();
        d.state().model = 24;
        let mut c = FakeConnector::new(d.clone());
        assert!(matches!(
            Session::connect(&mut c, &Timing::fast(), None),
            Err(DeviceError::WrongModel(24))
        ));
        d.state().model = 20;
        assert!(matches!(
            Session::connect(&mut c, &Timing::fast(), Some("00000000")),
            Err(DeviceError::NotFound)
        ));
    }

    #[test]
    fn unplug_mid_write_reports_disconnect() {
        let d = fake();
        let (mut s, _) = connect(&d);
        d.state().disconnect_after = Some(3);
        let err = s
            .write_file(&p("/profile_Media/big.txt"), &[0u8; 600])
            .unwrap_err();
        assert!(err.is_disconnect(), "{err}");
    }

    #[test]
    fn device_not_back_after_reset() {
        let d = fake();
        let (s, mut c) = connect(&d);
        d.unplug();
        assert!(matches!(
            s.reset(&mut c),
            Err(DeviceError::Disconnected | DeviceError::NotBackAfterReset { .. })
        ));
    }

    #[test]
    fn globals_and_rtc() {
        let d = fake();
        let (mut s, _) = connect(&d);
        d.state().busy_for = 5; // globals ignore busy
        let g = s.read_globals().unwrap();
        assert_eq!(g.len(), 32);
        d.state().busy_for = 0;
        s.set_rtc(1_765_500_000, 330).unwrap();
        assert!(d.state().is_rtc_valid);
        assert_eq!(d.state().utc_offset_minutes, 330);
    }
}
