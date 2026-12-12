//! Import from the official autoswitcher (DPS-114).
//!
//! The official app (`duckypad_autoprofile.py` at 4908a1c, `save_config`)
//! writes `config.txt` as JSON under platformdirs
//! `user_data_dir('duckypad_autoswitcher', 'dekuNukem')`, which on macOS is
//! `~/Library/Application Support/duckypad_autoswitcher/config.txt`:
//!
//! ```json
//! {"autoswitch_enabled": true, "rules_list": [
//!   {"app_name": "Ghostty", "enabled": true, "switch_to": "Numpad", "window_title": ""}]}
//! ```
//!
//! The file is only read, never written.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

use crate::rules::{AppMatch, Rule, RuleSet};

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not an autoswitcher rules file: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

/// The official file, as read.
#[derive(Debug, Clone, Deserialize)]
pub struct OfficialConfig {
    #[serde(default = "yes")]
    pub autoswitch_enabled: bool,
    #[serde(default)]
    pub rules_list: Vec<OfficialRule>,
}

/// One official rule. `switch_to` is text in current versions; older files
/// may hold a number, which is used as text.
#[derive(Debug, Clone, Deserialize)]
pub struct OfficialRule {
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub window_title: String,
    #[serde(default)]
    pub switch_to: serde_json::Value,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// `~/Library/Application Support/duckypad_autoswitcher/config.txt`, if HOME is set.
pub fn default_official_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home).join("Library/Application Support/duckypad_autoswitcher/config.txt")
    })
}

pub fn read_official(path: &Path) -> Result<OfficialConfig, ImportError> {
    let text = std::fs::read_to_string(path).map_err(|source| ImportError::Io {
        path: path.to_owned(),
        source,
    })?;
    parse_official(&text).map_err(|source| ImportError::Parse {
        path: path.to_owned(),
        source,
    })
}

pub fn parse_official(text: &str) -> Result<OfficialConfig, serde_json::Error> {
    serde_json::from_str(text)
}

impl OfficialRule {
    /// The target as text; `None` when empty, as the official app ignores
    /// empty targets (`switch_queue_add`).
    fn target(&self) -> Option<String> {
        let t = match &self.switch_to {
            serde_json::Value::String(s) => s.trim().to_owned(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        (!t.is_empty()).then_some(t)
    }
}

/// The import preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Rules that would be added, in order (ids are placeholders until added).
    pub to_add: Vec<Rule>,
    /// Rules already in the set.
    pub duplicates: usize,
    /// Rules with no target, which the official app never used.
    pub no_target: usize,
    /// The official app's on/off switch, shown but not applied.
    pub official_enabled: bool,
}

impl OfficialConfig {
    /// What importing into `existing` would add.
    pub fn preview(&self, existing: &RuleSet) -> Preview {
        let mut to_add: Vec<Rule> = Vec::new();
        let mut duplicates = 0;
        let mut no_target = 0;
        for r in &self.rules_list {
            let Some(target) = r.target() else {
                no_target += 1;
                continue;
            };
            let title = r.window_title.trim();
            let rule = Rule {
                id: 0,
                enabled: r.enabled,
                app: AppMatch::NameContains(r.app_name.trim().to_owned()),
                window_title: (!title.is_empty()).then(|| title.to_owned()),
                target,
            };
            if existing
                .rules
                .iter()
                .chain(to_add.iter())
                .any(|e| e.same_as(&rule))
            {
                duplicates += 1;
            } else {
                to_add.push(rule);
            }
        }
        Preview {
            to_add,
            duplicates,
            no_target,
            official_enabled: self.autoswitch_enabled,
        }
    }
}

impl Preview {
    /// Appends the rules after the existing ones. Returns how many were added.
    pub fn apply(self, set: &mut RuleSet) -> usize {
        let n = self.to_add.len();
        for mut rule in self.to_add {
            rule.id = set.next_id();
            set.rules.push(rule);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::RuleIssue;

    // Same shape as a real config.txt; the values are made up.
    const SAMPLE: &str = r#"{"autoswitch_enabled": true, "rules_list": [
        {"app_name": "Terminal", "enabled": true, "switch_to": "Numpad", "window_title": ""},
        {"app_name": "Firefox", "enabled": false, "switch_to": "Browser", "window_title": ""}]}"#;

    #[test]
    fn maps_fields() -> Result<(), serde_json::Error> {
        let cfg = parse_official(SAMPLE)?;
        let mut set = RuleSet::default();
        let n = cfg.preview(&set).apply(&mut set);
        assert_eq!(n, 2);
        assert_eq!(set.rules.len(), 2);
        let first = &set.rules[0];
        assert_eq!(first.app, AppMatch::NameContains("Terminal".into()));
        assert_eq!(first.target, "Numpad");
        assert!(first.enabled);
        assert_eq!(first.window_title, None);
        assert!(!set.rules[1].enabled);
        assert_eq!((set.rules[0].id, set.rules[1].id), (1, 2));
        // The official on/off switch is not applied.
        assert!(!set.enabled);
        Ok(())
    }

    #[test]
    fn keeps_window_title() -> Result<(), serde_json::Error> {
        let cfg = parse_official(
            r#"{"rules_list": [{"app_name": "Chrome", "window_title": "Figma", "switch_to": "Browser", "enabled": true}]}"#,
        )?;
        let mut set = RuleSet::default();
        cfg.preview(&set).apply(&mut set);
        assert_eq!(set.rules[0].window_title.as_deref(), Some("Figma"));
        assert_eq!(set.issues(&[]), vec![(1, RuleIssue::NeedsWindowTitles)]);
        Ok(())
    }

    #[test]
    fn skips_duplicates() -> Result<(), serde_json::Error> {
        let cfg = parse_official(SAMPLE)?;
        let mut set = RuleSet::default();
        cfg.preview(&set).apply(&mut set);
        let again = cfg.preview(&set);
        assert_eq!((again.to_add.len(), again.duplicates), (0, 2));
        assert_eq!(again.apply(&mut set), 0);
        Ok(())
    }

    #[test]
    fn bad_json_number_target_any_app() -> Result<(), serde_json::Error> {
        assert!(parse_official("{not json").is_err());
        let cfg = parse_official(
            r#"{"rules_list": [
            {"app_name": "", "window_title": "", "switch_to": 2, "enabled": true},
            {"app_name": "Mail", "switch_to": "", "enabled": true},
            {"app_name": "Notes", "switch_to": null}]}"#,
        )?;
        let p = cfg.preview(&RuleSet::default());
        assert_eq!(p.no_target, 2);
        assert_eq!(p.to_add.len(), 1);
        assert_eq!(p.to_add[0].target, "2");
        let mut set = RuleSet::default();
        p.apply(&mut set);
        assert_eq!(set.issues(&[]), vec![(1, RuleIssue::MatchesEveryApp)]);
        Ok(())
    }

    #[test]
    fn unreadable_file_is_an_error() {
        let r = read_official(Path::new("/nonexistent/duckypad/config.txt"));
        assert!(matches!(r, Err(ImportError::Io { .. })));
    }
}
