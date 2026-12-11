use dp_device::DeviceError;
use dp_model::ModelError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error("{path}: {msg}")]
    Io { path: String, msg: String },
    #[error("{path}: {msg}")]
    Json { path: String, msg: String },
    #[error("bad SD path {path}: {msg}")]
    Path { path: String, msg: String },
    #[error("cancelled; nothing was written")]
    Cancelled,
    #[error("after saving, {} file(s) on the device differ from what was saved: {}", .0.len(), .0.join(", "))]
    VerifyFailed(Vec<String>),
    #[error("{0}")]
    Invalid(String),
}

pub(crate) fn io(path: &std::path::Path, e: &std::io::Error) -> SyncError {
    SyncError::Io {
        path: path.display().to_string(),
        msg: e.to_string(),
    }
}

pub(crate) fn sd(path: &str) -> Result<dp_proto::SdPath, SyncError> {
    dp_proto::SdPath::new(path).map_err(|e| SyncError::Path {
        path: path.to_string(),
        msg: e.to_string(),
    })
}
