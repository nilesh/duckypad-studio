//! What the device drawing and OLED preview show (DPS-082).

use dp_model::{KeyId, Rgb, ScriptKind};

use crate::{Diagnostic, EditError, Workspace};

/// Characters of a key name the 2020 OLED shows.
pub const OLED_NAME_CHARS: usize = dp_model::KEY_NAME_SHOWN;

/// The name as the OLED shows it: first 7 characters.
pub fn shown_name(name: &str) -> String {
    name.chars().take(OLED_NAME_CHARS).collect()
}

/// One key as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyView {
    pub key: KeyId,
    pub name: Option<String>,
    /// What the OLED shows: the first 7 characters, `-` when unnamed.
    pub shown: String,
    /// Keycap colour: the key's own colour or the profile background.
    pub color: Rgb,
    /// Has an on-press script. Unused keys may be dimmed.
    pub used: bool,
    pub has_release: bool,
    pub allow_abort: bool,
    pub dont_repeat: bool,
    /// Drawn dimmed: unused and the profile dims unused keys.
    pub dimmed: bool,
    /// Files or settings of this key differ from the card as read.
    pub edited: bool,
    /// Worst diagnostic of its scripts.
    pub problem: Option<String>,
}

impl Workspace {
    pub fn key_view(&self, key: KeyId) -> Result<KeyView, EditError> {
        let cfg = self.config()?;
        let press = self.script(key, ScriptKind::Press)?;
        let release = self.script(key, ScriptKind::Release)?;
        let used = !press.trim().is_empty();
        let name = cfg.key_name(key);
        let problem = [ScriptKind::Press, ScriptKind::Release]
            .into_iter()
            .filter_map(|k| self.diagnostic(key, k))
            .find(|d: &&Diagnostic| !d.is_ok())
            .map(Diagnostic::summary);
        Ok(KeyView {
            key,
            shown: name.as_deref().map_or_else(|| "-".to_string(), shown_name),
            name,
            color: cfg.effective_color(key),
            used,
            has_release: !release.is_empty(),
            allow_abort: cfg.allow_abort(key),
            dont_repeat: cfg.dont_repeat(key),
            dimmed: !used && cfg.dim_unused(),
            edited: self.key_edited(key),
            problem,
        })
    }

    fn key_edited(&self, key: KeyId) -> bool {
        let (Some(base), Some(card), Some(p)) = (self.base(), self.card(), self.selected_profile())
        else {
            return false;
        };
        let files_differ = [ScriptKind::Press, ScriptKind::Release].iter().any(|k| {
            let path = dp_model::Card::script_path(p, key, *k);
            base.file(&path) != card.file(&path)
        });
        let cfg_differ = match (base.config(p), card.config(p)) {
            (Ok(a), Ok(b)) => {
                a.key_name(key) != b.key_name(key)
                    || a.key_color(key) != b.key_color(key)
                    || a.allow_abort(key) != b.allow_abort(key)
                    || a.dont_repeat(key) != b.dont_repeat(key)
            }
            (Err(_), Ok(_)) => true,
            _ => false,
        };
        files_differ || cfg_differ
    }

    /// The OLED in normal use: `P<n>: <name>` then 15 names, 3 per row as on
    /// the device (seen on Nilesh's duckyPad, 12 Dec 2026).
    pub fn oled_lines(&self) -> Result<Vec<String>, EditError> {
        let profile = self.selected_profile().ok_or(EditError::NoProfile)?;
        let number = self
            .profiles()
            .into_iter()
            .find(|p| p.name == profile)
            .map_or(0, |p| p.number);
        let cfg = self.config()?;
        let mut lines = vec![format!("P{number}: {profile}")];
        let names: Vec<String> = KeyId::all()
            .map(|k| {
                cfg.key_name(k)
                    .map_or_else(|| "-".to_string(), |n| shown_name(&n))
            })
            .collect();
        for row in names.chunks(3) {
            lines.push(row.join(" "));
        }
        Ok(lines)
    }
}
