use crate::packet::Packet;
use crate::types::{GlobalWrite, ProfileName, SdPath, WriteChunk, check_globals};
use crate::{MAX_PROFILE_NUMBER, ProtoError};

/// Command IDs from `hid_task.h` (firmware 3.0.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CommandId {
    GetInfo = 0,
    GotoProfileByNumber = 1,
    PrevProfile = 2,
    NextProfile = 3,
    /// Defined in the header but not handled by the 2020 firmware: replies status 6.
    SetLedSingle = 4,
    ReadFile = 11,
    OpenFileForWriting = 14,
    WriteFile = 15,
    CloseFile = 16,
    DeleteFile = 17,
    CreateDir = 18,
    DeleteDir = 19,
    SoftwareReset = 20,
    Sleep = 21,
    Wakeup = 22,
    GotoProfileByName = 23,
    DumpGlobals = 24,
    WriteGlobals = 25,
    SetRtc = 0x1A,
    DumpSd = 32,
    OpenFileForReading = 33,
}

/// A typed request to the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    GetInfo,
    /// Profile number as written in `profile_info.txt`. The firmware uses it
    /// directly as the slot index (`scan_profiles`), so valid values are 0 to 31.
    GotoProfileByNumber(u8),
    PrevProfile,
    NextProfile,
    /// Exact, case-sensitive match against the names in `profile_info.txt`.
    GotoProfileByName(ProfileName),
    Sleep,
    Wakeup,
    /// The firmware sends a reply, waits 250 ms, then resets. The official client
    /// does not read the reply. Wait and re-enumerate afterwards.
    SoftwareReset,
    SetRtc {
        unix_time: u32,
        utc_offset_minutes: i16,
    },
    /// Returns up to 15 globals starting at `start`.
    DumpGlobals {
        start: u8,
    },
    WriteGlobals(Vec<GlobalWrite>),
    /// One step of the SD walk; send repeatedly until [`crate::DumpSdStep::End`].
    DumpSd,
    OpenFileForReading(SdPath),
    /// Next chunk of the file opened for reading; an empty chunk means end of file.
    ReadFileChunk,
    /// Creates or truncates the file.
    OpenFileForWriting(SdPath),
    WriteFileChunk(WriteChunk),
    CloseFile,
    DeleteFile(SdPath),
    CreateDir(SdPath),
    /// Recursive on the device (`delete_node`).
    DeleteDir(SdPath),
}

impl Request {
    pub fn command_id(&self) -> CommandId {
        match self {
            Request::GetInfo => CommandId::GetInfo,
            Request::GotoProfileByNumber(_) => CommandId::GotoProfileByNumber,
            Request::PrevProfile => CommandId::PrevProfile,
            Request::NextProfile => CommandId::NextProfile,
            Request::GotoProfileByName(_) => CommandId::GotoProfileByName,
            Request::Sleep => CommandId::Sleep,
            Request::Wakeup => CommandId::Wakeup,
            Request::SoftwareReset => CommandId::SoftwareReset,
            Request::SetRtc { .. } => CommandId::SetRtc,
            Request::DumpGlobals { .. } => CommandId::DumpGlobals,
            Request::WriteGlobals(_) => CommandId::WriteGlobals,
            Request::DumpSd => CommandId::DumpSd,
            Request::OpenFileForReading(_) => CommandId::OpenFileForReading,
            Request::ReadFileChunk => CommandId::ReadFile,
            Request::OpenFileForWriting(_) => CommandId::OpenFileForWriting,
            Request::WriteFileChunk(_) => CommandId::WriteFile,
            Request::CloseFile => CommandId::CloseFile,
            Request::DeleteFile(_) => CommandId::DeleteFile,
            Request::CreateDir(_) => CommandId::CreateDir,
            Request::DeleteDir(_) => CommandId::DeleteDir,
        }
    }

    /// True for commands that put the device into File Access Mode, which lasts
    /// until a software reset or power cycle (`enter_file_access_mode`).
    pub fn enters_file_access_mode(&self) -> bool {
        matches!(
            self.command_id(),
            CommandId::DumpSd
                | CommandId::OpenFileForReading
                | CommandId::ReadFile
                | CommandId::OpenFileForWriting
                | CommandId::WriteFile
                | CommandId::CloseFile
                | CommandId::DeleteFile
                | CommandId::CreateDir
                | CommandId::DeleteDir
        )
    }

    /// True for commands the firmware handles before its busy check, so they
    /// never get a BUSY reply (`parse_hid_msg`).
    pub fn ignores_busy(&self) -> bool {
        matches!(
            self.command_id(),
            CommandId::DumpGlobals | CommandId::WriteGlobals
        )
    }

    /// True if byte 2 of the reply is a status code. It is not for read-file
    /// (chunk length), open-for-reading (FatFs result) and SD dump (step data),
    /// so a BUSY reply cannot be told apart there; callers make sure the device
    /// is idle before starting file access (`dp-device`).
    pub fn reply_has_status(&self) -> bool {
        !matches!(
            self.command_id(),
            CommandId::ReadFile | CommandId::OpenFileForReading | CommandId::DumpSd
        )
    }

    /// True for commands that change data on the SD card.
    pub fn writes_card(&self) -> bool {
        matches!(
            self.command_id(),
            CommandId::OpenFileForWriting
                | CommandId::WriteFile
                | CommandId::DeleteFile
                | CommandId::CreateDir
                | CommandId::DeleteDir
        )
    }

    /// Encodes the request into a 64-byte packet.
    pub fn encode(&self) -> Result<Packet, ProtoError> {
        let mut p = Packet::to_device();
        p.0[2] = self.command_id() as u8;
        match self {
            Request::GetInfo
            | Request::PrevProfile
            | Request::NextProfile
            | Request::Sleep
            | Request::Wakeup
            | Request::SoftwareReset
            | Request::DumpSd
            | Request::ReadFileChunk
            | Request::CloseFile => {}
            Request::GotoProfileByNumber(n) => {
                if *n > MAX_PROFILE_NUMBER {
                    return Err(ProtoError::ProfileNumberOutOfRange(*n));
                }
                p.0[3] = *n;
            }
            Request::GotoProfileByName(name) => put_cstr(&mut p, name.as_str())?,
            Request::SetRtc {
                unix_time,
                utc_offset_minutes,
            } => {
                p.put_payload(&unix_time.to_le_bytes())?;
                let off = utc_offset_minutes.to_le_bytes();
                p.0[7] = off[0];
                p.0[8] = off[1];
            }
            Request::DumpGlobals { start } => p.0[3] = *start,
            Request::WriteGlobals(writes) => {
                check_globals(writes)?;
                let mut payload = Vec::with_capacity(writes.len() * 5);
                for w in writes {
                    payload.push(0x80 | w.index());
                    payload.extend_from_slice(&w.value.to_le_bytes());
                }
                p.put_payload(&payload)?;
            }
            Request::OpenFileForReading(path)
            | Request::OpenFileForWriting(path)
            | Request::DeleteFile(path)
            | Request::CreateDir(path)
            | Request::DeleteDir(path) => put_cstr(&mut p, path.as_str())?,
            Request::WriteFileChunk(chunk) => {
                let data = chunk.as_bytes();
                // Length fits in u8: WriteChunk caps it at 61.
                p.0[1] = u8::try_from(data.len()).map_err(|_| ProtoError::ChunkTooLong {
                    len: data.len(),
                    max: crate::READ_CHUNK_MAX,
                })?;
                p.put_payload(data)?;
            }
        }
        Ok(p)
    }
}

/// Writes a zero-terminated string at byte 3. The packet is zeroed, so the
/// terminator is already there as long as the string leaves one byte free.
fn put_cstr(p: &mut Packet, s: &str) -> Result<(), ProtoError> {
    let bytes = s.as_bytes();
    if bytes.len() > crate::READ_CHUNK_MAX - 1 {
        return Err(ProtoError::ChunkTooLong {
            len: bytes.len() + 1,
            max: crate::READ_CHUNK_MAX,
        });
    }
    p.put_payload(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(r: Request) -> [u8; 64] {
        r.encode().unwrap().0
    }

    #[test]
    fn header_bytes() {
        let b = enc(Request::GetInfo);
        assert_eq!(&b[..3], &[0x05, 0x00, 0x00]);
        assert!(b[3..].iter().all(|&x| x == 0));
        assert_eq!(enc(Request::DumpSd)[2], 32);
        assert_eq!(
            enc(Request::SetRtc {
                unix_time: 0,
                utc_offset_minutes: 0
            })[2],
            0x1A
        );
        assert_eq!(
            enc(Request::OpenFileForReading(SdPath::new("/a").unwrap()))[2],
            33
        );
    }

    #[test]
    fn goto_number() {
        assert_eq!(enc(Request::GotoProfileByNumber(3))[3], 3);
        assert_eq!(
            Request::GotoProfileByNumber(32).encode(),
            Err(ProtoError::ProfileNumberOutOfRange(32))
        );
    }

    #[test]
    fn path_is_zero_terminated() {
        let b = enc(Request::DeleteFile(
            SdPath::new("/profile_A/key1.dsb").unwrap(),
        ));
        assert_eq!(b[2], 17);
        assert_eq!(&b[3..22], b"/profile_A/key1.dsb");
        assert_eq!(b[22], 0);
    }

    #[test]
    fn set_rtc_layout_matches_hid_common_py() {
        // duckypad_sync_rtc: 3..6 unix LE, 7..8 offset signed LE.
        let b = enc(Request::SetRtc {
            unix_time: 0x6789_ABCD,
            utc_offset_minutes: 330, // India, UTC+05:30
        });
        assert_eq!(&b[3..7], &[0xCD, 0xAB, 0x89, 0x67]);
        assert_eq!(&b[7..9], &330i16.to_le_bytes());
        let neg = enc(Request::SetRtc {
            unix_time: 1,
            utc_offset_minutes: -300,
        });
        assert_eq!(&neg[7..9], &(-300i16).to_le_bytes());
    }

    #[test]
    fn write_chunk_sets_length_in_byte_1() {
        let b = enc(Request::WriteFileChunk(WriteChunk::new(b"hello").unwrap()));
        assert_eq!(b[1], 5);
        assert_eq!(b[2], 15);
        assert_eq!(&b[3..8], b"hello");
    }

    #[test]
    fn write_globals_groups_of_five() {
        let w = vec![
            GlobalWrite::new(0, 1).unwrap(),
            GlobalWrite::new(31, -2).unwrap(),
        ];
        let b = enc(Request::WriteGlobals(w));
        assert_eq!(b[2], 25);
        assert_eq!(&b[3..8], &[0x80, 1, 0, 0, 0]);
        assert_eq!(&b[8..13], &[0x80 | 31, 0xFE, 0xFF, 0xFF, 0xFF]);
        assert_eq!(b[13], 0, "unused group must not have bit 7 set");
        let too_many = vec![GlobalWrite::new(0, 0).unwrap(); 13];
        assert!(Request::WriteGlobals(too_many).encode().is_err());
        let twelve = vec![GlobalWrite::new(0, 0).unwrap(); 12];
        assert!(Request::WriteGlobals(twelve).encode().is_ok());
    }

    #[test]
    fn flags() {
        assert!(Request::DumpSd.enters_file_access_mode());
        assert!(!Request::GetInfo.enters_file_access_mode());
        assert!(Request::DumpGlobals { start: 0 }.ignores_busy());
        assert!(!Request::GetInfo.ignores_busy());
        assert!(Request::DeleteDir(SdPath::new("/x").unwrap()).writes_card());
        assert!(!Request::ReadFileChunk.writes_card());
        assert!(!Request::ReadFileChunk.reply_has_status());
        assert!(!Request::DumpSd.reply_has_status());
        assert!(Request::CloseFile.reply_has_status());
    }
}
