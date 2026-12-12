//! `autoswitch.json` in the app's support folder (DPS-110).
//!
//! Written to a temporary file in the same folder and renamed, so a crash
//! never leaves half a file. A corrupt file is moved aside, never deleted;
//! a file from a newer version is read-only.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::rules::RuleSet;

/// Schema version written by this build.
pub const VERSION: u32 = 1;

/// File name in the app's support folder.
pub const FILE_NAME: &str = "autoswitch.json";

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("could not read or write {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not encode the rules: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("{path} was written by a newer duckyPad Studio (version {version}); it is not changed")]
    NewerVersion { path: PathBuf, version: u64 },
}

/// What loading found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub rules: RuleSet,
    /// True when the file must not be overwritten (newer version).
    pub read_only: bool,
    /// A message for the screen, when something was not as expected.
    pub notice: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct FileV1 {
    version: u32,
    #[serde(flatten)]
    rules: RuleSet,
}

/// Loads the rules. A missing file gives an empty, switched-off rule set.
pub fn load(path: &Path) -> Result<Loaded, StoreError> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Loaded {
                rules: RuleSet::default(),
                read_only: false,
                notice: None,
            });
        }
        Err(source) => {
            return Err(StoreError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    let version = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("version").and_then(serde_json::Value::as_u64));
    if let Some(v) = version.filter(|v| *v > u64::from(VERSION)) {
        tracing::warn!(path = %path.display(), version = v, "autoswitch.rules.newer");
        return Ok(Loaded {
            rules: RuleSet::default(),
            read_only: true,
            notice: Some(format!(
                "The rules were saved by a newer duckyPad Studio (format {v}). They are shown as empty and not changed."
            )),
        });
    }
    match serde_json::from_str::<FileV1>(&text) {
        Ok(file) => {
            tracing::debug!(rules = file.rules.rules.len(), "autoswitch.rules.loaded");
            Ok(Loaded {
                rules: file.rules,
                read_only: false,
                notice: None,
            })
        }
        Err(e) => {
            let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S");
            let aside = path.with_file_name(format!("{FILE_NAME}.bad-{stamp}"));
            fs::rename(path, &aside).map_err(|source| StoreError::Io {
                path: path.to_owned(),
                source,
            })?;
            tracing::warn!(error = %e, moved_to = %aside.display(), "autoswitch.rules.corrupt");
            Ok(Loaded {
                rules: RuleSet::default(),
                read_only: false,
                notice: Some(format!(
                    "The rules file could not be read ({e}). It was kept as {} and the rules start empty.",
                    aside.display()
                )),
            })
        }
    }
}

/// Saves the rules, atomically. Refuses to overwrite a newer file.
pub fn save(path: &Path, rules: &RuleSet) -> Result<(), StoreError> {
    if let Ok(text) = fs::read_to_string(path) {
        let version = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("version").and_then(serde_json::Value::as_u64));
        if let Some(v) = version.filter(|v| *v > u64::from(VERSION)) {
            return Err(StoreError::NewerVersion {
                path: path.to_owned(),
                version: v,
            });
        }
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let io = |source| StoreError::Io {
        path: path.to_owned(),
        source,
    };
    fs::create_dir_all(dir).map_err(io)?;
    let file = FileV1 {
        version: VERSION,
        rules: rules.clone(),
    };
    let mut body = serde_json::to_string_pretty(&file)?;
    body.push('\n');
    let tmp = dir.join(format!(".{FILE_NAME}.tmp-{}", std::process::id()));
    {
        let mut f = fs::File::create(&tmp).map_err(io)?;
        f.write_all(body.as_bytes()).map_err(io)?;
        f.sync_all().map_err(io)?;
    }
    fs::rename(&tmp, path).map_err(io)?;
    tracing::debug!(rules = rules.rules.len(), "autoswitch.rules.saved");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{AppMatch, Fallback};

    fn sample() -> RuleSet {
        let mut s = RuleSet {
            enabled: true,
            ..RuleSet::default()
        };
        s.add(AppMatch::BundleId("com.apple.Safari".into()), "Browser");
        s.add(AppMatch::NameContains("Ghostty".into()), "Numpad");
        s.fallback = Fallback::Switch("MacOS".into());
        s
    }

    #[test]
    fn round_trip() -> Result<(), StoreError> {
        let dir = tempfile::tempdir().map_err(|source| StoreError::Io {
            path: "tmp".into(),
            source,
        })?;
        let path = dir.path().join("sub").join(FILE_NAME);
        save(&path, &sample())?;
        let loaded = load(&path)?;
        assert_eq!(
            loaded,
            Loaded {
                rules: sample(),
                read_only: false,
                notice: None
            }
        );
        let text = fs::read_to_string(&path).map_err(|source| StoreError::Io {
            path: path.clone(),
            source,
        })?;
        assert!(text.starts_with("{\n  \"version\": 1,"), "{text}");
        assert!(
            text.contains("\"bundle_id\": \"com.apple.Safari\""),
            "{text}"
        );
        assert!(text.contains("\"switch\": \"MacOS\""), "{text}");
        Ok(())
    }

    #[test]
    fn missing_file_is_empty_and_off() -> Result<(), StoreError> {
        let dir = tempfile::tempdir().map_err(|source| StoreError::Io {
            path: "tmp".into(),
            source,
        })?;
        let loaded = load(&dir.path().join(FILE_NAME))?;
        assert!(!loaded.rules.enabled);
        assert!(loaded.rules.rules.is_empty());
        Ok(())
    }

    #[test]
    fn corrupt_and_newer_files() -> Result<(), StoreError> {
        let dir = tempfile::tempdir().map_err(|source| StoreError::Io {
            path: "tmp".into(),
            source,
        })?;
        let path = dir.path().join(FILE_NAME);
        let io = |source| StoreError::Io {
            path: "test".into(),
            source,
        };

        fs::write(&path, "{not json").map_err(io)?;
        let loaded = load(&path)?;
        assert!(loaded.notice.is_some());
        assert!(!path.exists());
        let kept: Vec<_> = fs::read_dir(dir.path())
            .map_err(io)?
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert!(
            kept.iter()
                .any(|n| n.to_string_lossy().starts_with("autoswitch.json.bad-")),
            "{kept:?}"
        );

        fs::write(&path, r#"{"version": 2, "enabled": true, "something": []}"#).map_err(io)?;
        let loaded = load(&path)?;
        assert!(loaded.read_only);
        assert!(matches!(
            save(&path, &sample()),
            Err(StoreError::NewerVersion { version: 2, .. })
        ));
        let text = fs::read_to_string(&path).map_err(io)?;
        assert!(text.contains("\"version\": 2"));
        Ok(())
    }
}
