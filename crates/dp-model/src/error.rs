use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ModelError {
    #[error("{path} is not valid UTF-8")]
    NotUtf8 { path: String },
    #[error("{path} line {line}: {msg}")]
    BadLine {
        path: String,
        line: usize,
        msg: String,
    },
    #[error("key {0} is out of range (1 to 15)")]
    KeyOutOfRange(u8),
    #[error("key name contains a line break")]
    KeyNameHasNewline,
    #[error("no profile named {0:?}")]
    NoSuchProfile(String),
    #[error("a profile named {0:?} already exists")]
    ProfileExists(String),
    #[error(transparent)]
    Name(#[from] dp_proto::ProtoError),
    #[error("I/O error on {path}: {msg}")]
    Io { path: String, msg: String },
}
