use crate::packet::{PACKET_LEN, Packet};
use crate::{GLOBALS_PER_DUMP, ProtoError, READ_CHUNK_MAX};

/// Status byte (byte 2) of most replies, from `hid_task.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    GenericError,
    /// A script is running or a menu is open. Retry later with backoff.
    Busy,
    NoProfile,
    InvalidArg,
    UnknownCommand,
    Other(u8),
}

impl From<u8> for Status {
    fn from(b: u8) -> Self {
        match b {
            0 => Status::Ok,
            1 => Status::GenericError,
            2 => Status::Busy,
            4 => Status::NoProfile,
            5 => Status::InvalidArg,
            6 => Status::UnknownCommand,
            other => Status::Other(other),
        }
    }
}

/// A reply packet with typed accessors. Which accessor applies depends on the
/// request that was sent; byte 2 means different things for different commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply(pub Packet);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FirmwareVersion {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl std::fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Query-info reply. Layout from `parse_hid_msg` in `hid_task.c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub firmware: FirmwareVersion,
    /// 20 for the duckyPad (2020), 24 for the Pro.
    pub model: u8,
    /// Raw bytes 7 to 10 as sent (the firmware writes the 32-bit ID LSB first).
    pub serial_bytes: [u8; 4],
    /// Current profile slot (number from `profile_info.txt`).
    pub current_profile: u8,
    pub is_sleeping: bool,
    pub is_rtc_valid: bool,
    pub utc_offset_minutes: i16,
    /// Bytes 16 to 19. The firmware comment says 16-17 but it copies 4 bytes.
    pub unix_time: u32,
}

impl DeviceInfo {
    /// Serial as the official tools show it: bytes 7, 8, 9, 10 in that order as
    /// uppercase hex (`int.from_bytes(hid_msg[7:11], 'big')` in `hid_common.py`).
    pub fn serial(&self) -> String {
        self.serial_bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect()
    }
}

/// One step of the SD dump (`sd_walk` and `make_file_walk_hid_packet`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DumpSdStep {
    /// Byte 1 = 0: nothing to report, send the command again.
    Ack,
    /// Byte 1 = 1: entering a profile folder; path from byte 2, like `/profile_Name`.
    EnterDir(String),
    /// Byte 1 = 2: a small file with its content inline.
    InlineFile { name: String, content: Vec<u8> },
    /// Byte 1 = 3: a larger file; only its MD5 is sent. Name from byte 18.
    Md5File { name: String, md5: [u8; 16] },
    /// Byte 1 = 4: end of transmission.
    End,
}

impl Reply {
    pub fn parse(bytes: &[u8]) -> Result<Self, ProtoError> {
        Packet::parse_reply(bytes).map(Reply)
    }

    pub fn bytes(&self) -> &[u8; PACKET_LEN] {
        &self.0.0
    }

    pub fn status(&self) -> Status {
        Status::from(self.0.0[2])
    }

    pub fn device_info(&self) -> Result<DeviceInfo, ProtoError> {
        let b = &self.0.0;
        Ok(DeviceInfo {
            firmware: FirmwareVersion {
                major: b[3],
                minor: b[4],
                patch: b[5],
            },
            model: b[6],
            serial_bytes: [b[7], b[8], b[9], b[10]],
            current_profile: b[11],
            is_sleeping: b[12] != 0,
            is_rtc_valid: b[13] != 0,
            utc_offset_minutes: i16::from_le_bytes([b[14], b[15]]),
            unix_time: u32::from_le_bytes([b[16], b[17], b[18], b[19]]),
        })
    }

    /// Reply to [`crate::Request::OpenFileForReading`]: byte 2 is the FatFs result
    /// code, 0 means the file opened.
    pub fn fatfs_result(&self) -> u8 {
        self.0.0[2]
    }

    /// Reply to [`crate::Request::ReadFileChunk`]: byte 2 is the number of bytes
    /// (0 means end of file), data from byte 3. Byte 1 is the FatFs result.
    pub fn read_chunk(&self) -> Result<&[u8], ProtoError> {
        let b = &self.0.0;
        let n = usize::from(b[2]);
        if n > READ_CHUNK_MAX {
            return Err(malformed("read file", format!("chunk length {n} > 61")));
        }
        b.get(3..3 + n)
            .ok_or_else(|| malformed("read file", "chunk out of bounds".into()))
    }

    /// Reply to [`crate::Request::DumpGlobals`]: up to 15 little-endian i32 values.
    pub fn globals(&self) -> Vec<i32> {
        self.0
            .0
            .get(3..3 + GLOBALS_PER_DUMP * 4)
            .unwrap_or(&[])
            .chunks_exact(4)
            .filter_map(|c| <[u8; 4]>::try_from(c).ok())
            .map(i32::from_le_bytes)
            .collect()
    }

    /// Reply to [`crate::Request::DumpSd`].
    pub fn dump_step(&self) -> Result<DumpSdStep, ProtoError> {
        let b = &self.0.0;
        match b[1] {
            0 => Ok(DumpSdStep::Ack),
            1 => Ok(DumpSdStep::EnterDir(self.0.cstr_at(2))),
            2 => {
                // b[2] = index of the name terminator (4 + strlen(name)),
                // b[3] = index of the last content byte, inclusive.
                let name_end = usize::from(b[2]);
                let content_last = usize::from(b[3]);
                if name_end < 4 || content_last < name_end || content_last >= PACKET_LEN {
                    return Err(malformed(
                        "dump inline file",
                        format!("name end {name_end}, content end {content_last}"),
                    ));
                }
                let name = b
                    .get(4..name_end)
                    .map(|s| String::from_utf8_lossy(s).into_owned())
                    .unwrap_or_default();
                let content = b.get(name_end + 1..=content_last).unwrap_or(&[]).to_vec();
                Ok(DumpSdStep::InlineFile { name, content })
            }
            3 => {
                let mut md5 = [0u8; 16];
                md5.copy_from_slice(&b[2..18]);
                Ok(DumpSdStep::Md5File {
                    name: self.0.cstr_at(18),
                    md5,
                })
            }
            4 => Ok(DumpSdStep::End),
            other => Err(malformed("dump", format!("unknown step type {other}"))),
        }
    }
}

fn malformed(what: &'static str, detail: String) -> ProtoError {
    ProtoError::Malformed { what, detail }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(f: impl FnOnce(&mut [u8; 64])) -> Reply {
        let mut p = Packet::from_device();
        f(&mut p.0);
        Reply(p)
    }

    #[test]
    fn status_codes() {
        for (b, s) in [
            (0, Status::Ok),
            (1, Status::GenericError),
            (2, Status::Busy),
            (4, Status::NoProfile),
            (5, Status::InvalidArg),
            (6, Status::UnknownCommand),
            (3, Status::Other(3)),
        ] {
            assert_eq!(reply(|p| p[2] = b).status(), s);
        }
    }

    #[test]
    fn device_info_layout() {
        let r = reply(|p| {
            p[3..6].copy_from_slice(&[3, 0, 4]);
            p[6] = 20;
            // get_uuid() = 0x07614278, sent LSB first.
            p[7..11].copy_from_slice(&[0x78, 0x42, 0x61, 0x07]);
            p[11] = 2;
            p[12] = 0;
            p[13] = 1;
            p[14..16].copy_from_slice(&330i16.to_le_bytes());
            p[16..20].copy_from_slice(&1_765_500_000u32.to_le_bytes());
        });
        let info = r.device_info().unwrap();
        assert_eq!(info.firmware.to_string(), "3.0.4");
        assert_eq!(info.model, 20);
        assert_eq!(info.serial(), "78426107");
        assert_eq!(info.current_profile, 2);
        assert!(!info.is_sleeping);
        assert!(info.is_rtc_valid);
        assert_eq!(info.utc_offset_minutes, 330);
        assert_eq!(info.unix_time, 1_765_500_000);
    }

    #[test]
    fn read_chunk() {
        let r = reply(|p| {
            p[2] = 3;
            p[3..6].copy_from_slice(b"abc");
        });
        assert_eq!(r.read_chunk().unwrap(), b"abc");
        assert_eq!(reply(|p| p[2] = 0).read_chunk().unwrap(), b"");
        assert_eq!(reply(|p| p[2] = 61).read_chunk().unwrap().len(), 61);
        assert!(reply(|p| p[2] = 62).read_chunk().is_err());
    }

    #[test]
    fn dump_inline_file_matches_firmware_layout() {
        // make_file_walk_hid_packet for "config.txt" containing "z1 A\n":
        // b[2] = 4 + 10 = 14 (terminator), b[3] = 14 + 5 = 19.
        let r = reply(|p| {
            p[1] = 2;
            p[2] = 14;
            p[3] = 19;
            p[4..14].copy_from_slice(b"config.txt");
            p[15..20].copy_from_slice(b"z1 A\n");
        });
        assert_eq!(
            r.dump_step().unwrap(),
            DumpSdStep::InlineFile {
                name: "config.txt".into(),
                content: b"z1 A\n".to_vec()
            }
        );
    }

    #[test]
    fn dump_inline_empty_file() {
        let r = reply(|p| {
            p[1] = 2;
            p[2] = 12;
            p[3] = 12;
            p[4..12].copy_from_slice(b"key1.txt");
        });
        assert_eq!(
            r.dump_step().unwrap(),
            DumpSdStep::InlineFile {
                name: "key1.txt".into(),
                content: vec![]
            }
        );
    }

    #[test]
    fn dump_other_steps() {
        assert_eq!(reply(|p| p[1] = 0).dump_step().unwrap(), DumpSdStep::Ack);
        assert_eq!(reply(|p| p[1] = 4).dump_step().unwrap(), DumpSdStep::End);
        let dir = reply(|p| {
            p[1] = 1;
            p[2..18].copy_from_slice(b"/profile_Welcome");
        });
        assert_eq!(
            dir.dump_step().unwrap(),
            DumpSdStep::EnterDir("/profile_Welcome".into())
        );
        let md5 = reply(|p| {
            p[1] = 3;
            p[2..18].copy_from_slice(&[0xAB; 16]);
            p[18..26].copy_from_slice(b"key1.dsb");
        });
        assert_eq!(
            md5.dump_step().unwrap(),
            DumpSdStep::Md5File {
                name: "key1.dsb".into(),
                md5: [0xAB; 16]
            }
        );
        assert!(reply(|p| p[1] = 9).dump_step().is_err());
    }

    #[test]
    fn dump_inline_rejects_bad_indexes() {
        assert!(
            reply(|p| {
                p[1] = 2;
                p[2] = 10;
                p[3] = 5;
            })
            .dump_step()
            .is_err()
        );
        assert!(
            reply(|p| {
                p[1] = 2;
                p[2] = 10;
                p[3] = 64;
            })
            .dump_step()
            .is_err()
        );
    }

    #[test]
    fn globals_dump() {
        let r = reply(|p| {
            p[3..7].copy_from_slice(&(-5i32).to_le_bytes());
            p[59..63].copy_from_slice(&7i32.to_le_bytes());
        });
        let g = r.globals();
        assert_eq!(g.len(), 15);
        assert_eq!(g[0], -5);
        assert_eq!(g[14], 7);
    }
}
