use crate::{
    GLOBALS_PER_WRITE, MAX_PROFILE_NAME_LEN, MAX_SD_PATH_LEN, PERSISTENT_GLOBAL_COUNT, ProtoError,
    READ_CHUNK_MAX,
};

/// An absolute path on the SD card that fits in one command packet.
///
/// Rules: starts with `/`, at most 55 bytes, printable ASCII. The firmware copies
/// the path with `strncpy(..., 55)` for reads and passes the raw buffer to FatFs for
/// the other commands; the official client rejects anything longer than 55 for all
/// of them (`make_hid_file_path`). We do the same, and restrict to printable ASCII
/// because the official client writes `ord(c)` into single bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SdPath(String);

impl SdPath {
    pub fn new(path: impl Into<String>) -> Result<Self, ProtoError> {
        let path = path.into();
        if !path.starts_with('/') {
            return Err(ProtoError::PathNotAbsolute(path));
        }
        if let Some(c) = path.chars().find(|c| !(' '..='~').contains(c)) {
            return Err(ProtoError::PathInvalidChar(c));
        }
        if path.len() > MAX_SD_PATH_LEN {
            return Err(ProtoError::PathTooLong {
                len: path.len(),
                max: MAX_SD_PATH_LEN,
            });
        }
        Ok(SdPath(path))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SdPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A profile name as the firmware stores it: 1 to 15 printable ASCII characters,
/// no `/` (it becomes part of the folder name `profile_<name>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProfileName(String);

impl ProfileName {
    pub fn new(name: impl Into<String>) -> Result<Self, ProtoError> {
        let name = name.into();
        if name.is_empty() {
            return Err(ProtoError::ProfileNameEmpty);
        }
        if let Some(c) = name
            .chars()
            .find(|c| !(' '..='~').contains(c) || *c == '/' || *c == '\\')
        {
            return Err(ProtoError::ProfileNameInvalidChar(c));
        }
        if name.len() > MAX_PROFILE_NAME_LEN {
            return Err(ProtoError::ProfileNameTooLong {
                len: name.len(),
                max: MAX_PROFILE_NAME_LEN,
            });
        }
        Ok(ProfileName(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ProfileName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Up to 61 bytes of file content for one write packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteChunk(Vec<u8>);

impl WriteChunk {
    pub fn new(data: &[u8]) -> Result<Self, ProtoError> {
        if data.len() > READ_CHUNK_MAX {
            return Err(ProtoError::ChunkTooLong {
                len: data.len(),
                max: READ_CHUNK_MAX,
            });
        }
        Ok(WriteChunk(data.to_vec()))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// One persistent global to write: index 0 to 31 and a signed 32-bit value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalWrite {
    index: u8,
    pub value: i32,
}

impl GlobalWrite {
    pub fn new(index: u8, value: i32) -> Result<Self, ProtoError> {
        if index >= PERSISTENT_GLOBAL_COUNT {
            return Err(ProtoError::GlobalIndexOutOfRange(index));
        }
        Ok(GlobalWrite { index, value })
    }

    pub fn index(&self) -> u8 {
        self.index
    }
}

pub(crate) fn check_globals(writes: &[GlobalWrite]) -> Result<(), ProtoError> {
    if writes.len() > GLOBALS_PER_WRITE {
        return Err(ProtoError::TooManyGlobals {
            count: writes.len(),
            max: GLOBALS_PER_WRITE,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sd_path_rules() {
        assert!(SdPath::new("/profile_Welcome/key1.txt").is_ok());
        assert_eq!(
            SdPath::new("profile_info.txt"),
            Err(ProtoError::PathNotAbsolute("profile_info.txt".into()))
        );
        assert_eq!(
            SdPath::new(format!("/{}", "a".repeat(55))),
            Err(ProtoError::PathTooLong { len: 56, max: 55 })
        );
        assert!(SdPath::new(format!("/{}", "a".repeat(54))).is_ok());
        assert_eq!(SdPath::new("/é"), Err(ProtoError::PathInvalidChar('é')));
        assert_eq!(SdPath::new("/a\nb"), Err(ProtoError::PathInvalidChar('\n')));
        // Spaces are allowed: keymap file names have them.
        assert!(SdPath::new("/keymaps/dpkm_English (US).txt").is_ok());
    }

    #[test]
    fn profile_name_rules() {
        assert!(ProfileName::new("Photoshop").is_ok());
        assert!(ProfileName::new("a".repeat(15)).is_ok());
        assert_eq!(
            ProfileName::new("a".repeat(16)),
            Err(ProtoError::ProfileNameTooLong { len: 16, max: 15 })
        );
        assert_eq!(ProfileName::new(""), Err(ProtoError::ProfileNameEmpty));
        assert_eq!(
            ProfileName::new("a/b"),
            Err(ProtoError::ProfileNameInvalidChar('/'))
        );
    }

    #[test]
    fn chunk_and_globals() {
        assert!(WriteChunk::new(&[0; 61]).is_ok());
        assert!(WriteChunk::new(&[0; 62]).is_err());
        assert!(GlobalWrite::new(31, -1).is_ok());
        assert_eq!(
            GlobalWrite::new(32, 0),
            Err(ProtoError::GlobalIndexOutOfRange(32))
        );
    }
}
