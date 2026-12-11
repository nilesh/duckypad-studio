use thiserror::Error;

/// Errors from building or reading packets. Transport errors live in
/// [`crate::transport::TransportError`].
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtoError {
    #[error("SD path must start with '/': {0:?}")]
    PathNotAbsolute(String),
    #[error("SD path is {len} bytes; the device accepts at most {max}")]
    PathTooLong { len: usize, max: usize },
    #[error("SD path contains {0:?}, which the device cannot take (printable ASCII only)")]
    PathInvalidChar(char),
    #[error("profile name is empty")]
    ProfileNameEmpty,
    #[error("profile name is {len} characters; the device accepts at most {max}")]
    ProfileNameTooLong { len: usize, max: usize },
    #[error("profile name contains {0:?} (printable ASCII only, no '/')")]
    ProfileNameInvalidChar(char),
    #[error("profile number {0} is out of range (0 to 31)")]
    ProfileNumberOutOfRange(u8),
    #[error("file chunk is {len} bytes; at most {max} fit in one packet")]
    ChunkTooLong { len: usize, max: usize },
    #[error("persistent global index {0} is out of range (0 to 31)")]
    GlobalIndexOutOfRange(u8),
    #[error("{count} globals in one write; at most {max} fit in one packet")]
    TooManyGlobals { count: usize, max: usize },
    #[error("reply is {0} bytes, expected 64")]
    BadLength(usize),
    #[error("reply has report ID {0:#04x}, expected 0x04")]
    BadReportId(u8),
    #[error("malformed {what} reply: {detail}")]
    Malformed { what: &'static str, detail: String },
}
