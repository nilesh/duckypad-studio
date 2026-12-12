//! App settings kept on the Mac (DPS-121): `settings.json` in the app's
//! support folder. A missing or corrupt file gives the defaults.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// No Dock icon, no app menu and no Cmd-Tab entry, even with the window
    /// open. Off by default.
    pub hide_dock_icon: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            hide_dock_icon: false,
        }
    }
}

/// `~/Library/Application Support/duckyPad Studio/settings.json`.
pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home).join("Library/Application Support/duckyPad Studio/settings.json")
    })
}

pub fn load(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, path = %path.display(), "settings.corrupt");
            Settings::default()
        }),
        Err(_) => Settings::default(),
    }
}

pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut body = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    body.push('\n');
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::{Settings, load, save};

    #[test]
    fn corrupt_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(load(&path), Settings::default());
        std::fs::write(&path, "{nope").unwrap();
        assert_eq!(load(&path), Settings::default());
        let s = Settings {
            hide_dock_icon: true,
            ..Settings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
    }
}
