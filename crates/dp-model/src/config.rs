//! `/profile_<name>/config.txt`.
//!
//! What the 2020 firmware 3.0.4 reads (`parse_profile_config_line`):
//! `z<N> <name>`, `BG_COLOR r g b`, `SWCOLOR_<N> r g b`, `KEYDOWN_COLOR r g b`,
//! `DIM_UNUSED_KEYS 0`. Key names are copied into an 8-byte buffer, so 7
//! characters fit.
//!
//! What the official configurator also reads and writes (`duck_objs.py`,
//! `save_everything`): `ab <N>` (allow abort) and `dr <N>` (don't repeat), which
//! it turns into a script prologue at compile time, plus Pro-only lines
//! `x<N>`, `IS_LANDSCAPE 1`, `UPPER_HS 1`, `LOWER_HS 1`.
//!
//! The model keeps every line as written. Edits replace or insert only the lines
//! they change; new lines go where the configurator would write them:
//! per key `z`, `x`, `ab`, `dr`; then `BG_COLOR`, `KEYDOWN_COLOR`,
//! `DIM_UNUSED_KEYS 0`, Pro options; then `SWCOLOR_<N>` lines.

use crate::{KeyId, ModelError, Rgb};

/// One line of `config.txt`, interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLine {
    KeyName {
        key: KeyId,
        name: String,
    },
    /// Pro second name line. Not read by the 2020 firmware; kept verbatim.
    SecondLine {
        key: KeyId,
        text: String,
    },
    AllowAbort(KeyId),
    DontRepeat(KeyId),
    BgColor(Rgb),
    KeydownColor(Rgb),
    DimUnusedOff,
    KeyColor {
        key: KeyId,
        color: Rgb,
    },
    /// `IS_LANDSCAPE 1`, `UPPER_HS 1`, `LOWER_HS 1`: Pro options, kept verbatim.
    ProOption(String),
    /// Anything else, kept verbatim.
    Other,
}

impl ConfigLine {
    fn parse(raw: &str) -> ConfigLine {
        let line = raw.trim_end_matches('\r');
        let (head, rest) = match line.split_once(' ') {
            Some((h, r)) => (h, r.trim_start_matches(' ')),
            None => (line, ""),
        };
        let key_after = |prefix: &str| -> Option<KeyId> {
            head.strip_prefix(prefix)
                .and_then(|n| n.parse::<u8>().ok())
                .and_then(|n| KeyId::new(n).ok())
        };
        let key_arg = || {
            rest.trim()
                .parse::<u8>()
                .ok()
                .and_then(|n| KeyId::new(n).ok())
        };
        match head {
            "BG_COLOR" => return parse_rgb(rest).map_or(ConfigLine::Other, ConfigLine::BgColor),
            "KEYDOWN_COLOR" => {
                return parse_rgb(rest).map_or(ConfigLine::Other, ConfigLine::KeydownColor);
            }
            "DIM_UNUSED_KEYS" if rest.trim() == "0" => return ConfigLine::DimUnusedOff,
            "IS_LANDSCAPE" | "UPPER_HS" | "LOWER_HS" => {
                return ConfigLine::ProOption(line.to_string());
            }
            "ab" => return key_arg().map_or(ConfigLine::Other, ConfigLine::AllowAbort),
            "dr" => return key_arg().map_or(ConfigLine::Other, ConfigLine::DontRepeat),
            _ => {}
        }
        if let Some(key) = key_after("z") {
            return ConfigLine::KeyName {
                key,
                name: rest.to_string(),
            };
        }
        if let Some(key) = key_after("x") {
            return ConfigLine::SecondLine {
                key,
                text: rest.to_string(),
            };
        }
        if let Some(key) = key_after("SWCOLOR_") {
            return parse_rgb(rest).map_or(ConfigLine::Other, |color| ConfigLine::KeyColor {
                key,
                color,
            });
        }
        ConfigLine::Other
    }

    /// Position class used to place new lines where the configurator writes them.
    fn rank(&self) -> Option<(u8, u8, u8)> {
        Some(match self {
            ConfigLine::KeyName { key, .. } => (0, key.get(), 0),
            ConfigLine::SecondLine { key, .. } => (0, key.get(), 1),
            ConfigLine::AllowAbort(k) => (0, k.get(), 2),
            ConfigLine::DontRepeat(k) => (0, k.get(), 3),
            ConfigLine::BgColor(_) => (1, 0, 0),
            ConfigLine::KeydownColor(_) => (1, 1, 0),
            ConfigLine::DimUnusedOff => (1, 2, 0),
            ConfigLine::ProOption(_) => (1, 3, 0),
            ConfigLine::KeyColor { key, .. } => (2, key.get(), 0),
            ConfigLine::Other => return None,
        })
    }
}

fn parse_rgb(s: &str) -> Option<Rgb> {
    let mut it = s.split(' ').filter(|w| !w.is_empty());
    let mut next = || it.next().and_then(|w| w.trim().parse::<u8>().ok());
    let rgb = Rgb(next()?, next()?, next()?);
    Some(rgb)
}

/// A profile's `config.txt`, line-preserving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileConfig {
    lines: Vec<String>,
    final_newline: bool,
}

impl Default for ProfileConfig {
    /// What the configurator writes for a new, empty profile.
    fn default() -> Self {
        Self::parse(&format!("BG_COLOR {}\n", Rgb::DEFAULT_BG.to_words()))
    }
}

impl ProfileConfig {
    pub fn parse(text: &str) -> Self {
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let final_newline = text.ends_with('\n');
        if final_newline || text.is_empty() {
            lines.pop();
        }
        ProfileConfig {
            lines,
            final_newline: final_newline || text.is_empty(),
        }
    }

    pub fn to_text(&self) -> String {
        let mut s = self.lines.join("\n");
        if self.final_newline && !self.lines.is_empty() {
            s.push('\n');
        }
        s
    }

    /// Every line with its interpretation, in file order.
    pub fn lines(&self) -> impl Iterator<Item = (&str, ConfigLine)> {
        self.lines
            .iter()
            .map(|l| (l.as_str(), ConfigLine::parse(l)))
    }

    fn parsed(&self) -> Vec<ConfigLine> {
        self.lines.iter().map(|l| ConfigLine::parse(l)).collect()
    }

    /// Last matching value wins, as in the firmware and the configurator.
    fn find_last<T>(&self, f: impl Fn(ConfigLine) -> Option<T>) -> Option<T> {
        self.parsed().into_iter().rev().find_map(f)
    }

    pub fn key_name(&self, key: KeyId) -> Option<String> {
        self.find_last(|l| match l {
            ConfigLine::KeyName { key: k, name } if k == key => Some(name),
            _ => None,
        })
    }

    pub fn bg_color(&self) -> Option<Rgb> {
        self.find_last(|l| match l {
            ConfigLine::BgColor(c) => Some(c),
            _ => None,
        })
    }

    pub fn keydown_color(&self) -> Option<Rgb> {
        self.find_last(|l| match l {
            ConfigLine::KeydownColor(c) => Some(c),
            _ => None,
        })
    }

    pub fn key_color(&self, key: KeyId) -> Option<Rgb> {
        self.find_last(|l| match l {
            ConfigLine::KeyColor { key: k, color } if k == key => Some(color),
            _ => None,
        })
    }

    /// Colour the key shows at rest: its own colour, else the profile background.
    pub fn effective_color(&self, key: KeyId) -> Rgb {
        self.key_color(key)
            .or_else(|| self.bg_color())
            .unwrap_or(Rgb(0, 0, 0))
    }

    pub fn dim_unused(&self) -> bool {
        !self.parsed().contains(&ConfigLine::DimUnusedOff)
    }

    pub fn allow_abort(&self, key: KeyId) -> bool {
        self.parsed().contains(&ConfigLine::AllowAbort(key))
    }

    pub fn dont_repeat(&self, key: KeyId) -> bool {
        self.parsed().contains(&ConfigLine::DontRepeat(key))
    }

    /// True if the file has lines only the duckyPad Pro uses. The app keeps them
    /// and shows a note.
    pub fn has_pro_lines(&self) -> bool {
        self.parsed()
            .iter()
            .any(|l| matches!(l, ConfigLine::SecondLine { .. } | ConfigLine::ProOption(_)))
    }

    /// Sets or removes a key's name. Names are stored as given; the OLED shows
    /// the first 7 characters (see [`crate::Problem::KeyNameTooLong`]).
    pub fn set_key_name(&mut self, key: KeyId, name: Option<&str>) -> Result<(), ModelError> {
        if name.is_some_and(|n| n.contains(['\n', '\r'])) {
            return Err(ModelError::KeyNameHasNewline);
        }
        let line = name.map(|n| format!("z{} {n}", key.get()));
        self.replace(
            |l| matches!(l, ConfigLine::KeyName { key: k, .. } if *k == key),
            line,
        );
        Ok(())
    }

    pub fn set_bg_color(&mut self, color: Rgb) {
        self.replace(
            |l| matches!(l, ConfigLine::BgColor(_)),
            Some(format!("BG_COLOR {}", color.to_words())),
        );
    }

    pub fn set_keydown_color(&mut self, color: Option<Rgb>) {
        self.replace(
            |l| matches!(l, ConfigLine::KeydownColor(_)),
            color.map(|c| format!("KEYDOWN_COLOR {}", c.to_words())),
        );
    }

    pub fn set_dim_unused(&mut self, dim: bool) {
        self.replace(
            |l| matches!(l, ConfigLine::DimUnusedOff),
            (!dim).then(|| "DIM_UNUSED_KEYS 0".to_string()),
        );
    }

    pub fn set_key_color(&mut self, key: KeyId, color: Option<Rgb>) {
        self.replace(
            |l| matches!(l, ConfigLine::KeyColor { key: k, .. } if *k == key),
            color.map(|c| format!("SWCOLOR_{} {}", key.get(), c.to_words())),
        );
    }

    pub fn set_allow_abort(&mut self, key: KeyId, on: bool) {
        self.replace(
            |l| *l == ConfigLine::AllowAbort(key),
            on.then(|| format!("ab {}", key.get())),
        );
    }

    pub fn set_dont_repeat(&mut self, key: KeyId, on: bool) {
        self.replace(
            |l| *l == ConfigLine::DontRepeat(key),
            on.then(|| format!("dr {}", key.get())),
        );
    }

    /// Removes every line about `key` (name, Pro second line, options, colour).
    pub fn clear_key(&mut self, key: KeyId) {
        self.lines.retain(|l| {
            !matches!(ConfigLine::parse(l),
                ConfigLine::KeyName { key: k, .. }
                | ConfigLine::SecondLine { key: k, .. }
                | ConfigLine::AllowAbort(k)
                | ConfigLine::DontRepeat(k)
                | ConfigLine::KeyColor { key: k, .. } if k == key)
        });
    }

    /// Replaces the last line matching `is_target` with `new` and drops earlier
    /// duplicates; inserts `new` at its configurator position if none match;
    /// removes all matches if `new` is `None`.
    fn replace(&mut self, is_target: impl Fn(&ConfigLine) -> bool, new: Option<String>) {
        let parsed = self.parsed();
        let matches: Vec<usize> = parsed
            .iter()
            .enumerate()
            .filter(|(_, l)| is_target(l))
            .map(|(i, _)| i)
            .collect();
        match (new, matches.last()) {
            (Some(raw), Some(&last)) => {
                let keep_cr = self.lines.get(last).is_some_and(|l| l.ends_with('\r'));
                if let Some(slot) = self.lines.get_mut(last) {
                    *slot = if keep_cr { format!("{raw}\r") } else { raw };
                }
                for &i in matches.iter().rev().skip(1) {
                    self.lines.remove(i);
                }
            }
            (Some(raw), None) => {
                let rank = ConfigLine::parse(&raw).rank();
                let pos = parsed
                    .iter()
                    .position(|l| matches!((l.rank(), rank), (Some(a), Some(b)) if a > b))
                    .unwrap_or_else(|| {
                        // After the last ranked line, so trailing unknown lines stay last.
                        parsed
                            .iter()
                            .rposition(|l| l.rank().is_some())
                            .map_or(self.lines.len(), |i| i + 1)
                    });
                self.lines.insert(pos, raw);
            }
            (None, _) => {
                for &i in matches.iter().rev() {
                    self.lines.remove(i);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(n: u8) -> KeyId {
        KeyId::new(n).unwrap()
    }

    const WELCOME: &str = "z1 Start\nz2 File\nz11 Count\nab 11\nBG_COLOR 128 0 255\nSWCOLOR_1 255 0 0\nSWCOLOR_10 0 0 255\n";

    #[test]
    fn reads_welcome() {
        let c = ProfileConfig::parse(WELCOME);
        assert_eq!(c.key_name(k(1)).as_deref(), Some("Start"));
        assert_eq!(c.key_name(k(3)), None);
        assert!(c.allow_abort(k(11)));
        assert!(!c.dont_repeat(k(11)));
        assert_eq!(c.bg_color(), Some(Rgb(128, 0, 255)));
        assert_eq!(c.key_color(k(10)), Some(Rgb(0, 0, 255)));
        assert_eq!(c.effective_color(k(2)), Rgb(128, 0, 255));
        assert!(c.dim_unused());
        assert_eq!(c.to_text(), WELCOME);
    }

    #[test]
    fn keeps_unknown_lines() {
        let src = "z3 A\nx3 Line2\nIS_LANDSCAPE 1\n# note\nBG_COLOR 1 2 3\n";
        let mut c = ProfileConfig::parse(src);
        assert!(c.has_pro_lines());
        c.set_key_name(k(3), Some("Copy")).unwrap();
        assert_eq!(
            c.to_text(),
            "z3 Copy\nx3 Line2\nIS_LANDSCAPE 1\n# note\nBG_COLOR 1 2 3\n"
        );
    }

    #[test]
    fn insert_position() {
        let mut c = ProfileConfig::parse(WELCOME);
        c.set_key_name(k(5), Some("Copy")).unwrap();
        c.set_allow_abort(k(2), true);
        c.set_key_color(k(4), Some(Rgb(1, 2, 3)));
        c.set_keydown_color(Some(Rgb(9, 9, 9)));
        c.set_dim_unused(false);
        assert_eq!(
            c.to_text(),
            "z1 Start\nz2 File\nab 2\nz5 Copy\nz11 Count\nab 11\nBG_COLOR 128 0 255\nKEYDOWN_COLOR 9 9 9\nDIM_UNUSED_KEYS 0\nSWCOLOR_1 255 0 0\nSWCOLOR_4 1 2 3\nSWCOLOR_10 0 0 255\n"
        );
        c.set_dim_unused(true);
        c.set_keydown_color(None);
        c.set_key_color(k(4), None);
        c.set_allow_abort(k(2), false);
        c.set_key_name(k(5), None).unwrap();
        assert_eq!(c.to_text(), WELCOME);
    }

    #[test]
    fn last_value_wins_and_duplicates_collapse() {
        let mut c = ProfileConfig::parse("z1 A\nz1 B\n");
        assert_eq!(c.key_name(k(1)).as_deref(), Some("B"));
        c.set_key_name(k(1), Some("C")).unwrap();
        assert_eq!(c.to_text(), "z1 C\n");
    }

    #[test]
    fn no_trailing_newline_and_crlf_are_preserved() {
        let src = "z1 A\r\nBG_COLOR 1 2 3";
        let mut c = ProfileConfig::parse(src);
        assert_eq!(c.key_name(k(1)).as_deref(), Some("A"));
        assert_eq!(c.to_text(), src);
        c.set_key_name(k(1), Some("B")).unwrap();
        assert_eq!(c.to_text(), "z1 B\r\nBG_COLOR 1 2 3");
    }

    #[test]
    fn malformed_lines_are_other() {
        let c = ProfileConfig::parse("z99 X\nBG_COLOR 300 0 0\nSWCOLOR_3 1 2\nab x\n");
        assert!(c.lines().all(|(_, l)| l == ConfigLine::Other));
        assert_eq!(c.bg_color(), None);
    }

    #[test]
    fn key_name_with_spaces_and_newline_rejected() {
        let mut c = ProfileConfig::default();
        c.set_key_name(k(1), Some("a b")).unwrap();
        assert_eq!(c.key_name(k(1)).as_deref(), Some("a b"));
        assert_eq!(
            c.set_key_name(k(1), Some("a\nb")),
            Err(ModelError::KeyNameHasNewline)
        );
    }

    #[test]
    fn default_and_clear_key() {
        let mut c = ProfileConfig::default();
        assert_eq!(c.to_text(), "BG_COLOR 84 22 180\n");
        c.set_key_name(k(7), Some("X")).unwrap();
        c.set_dont_repeat(k(7), true);
        c.set_key_color(k(7), Some(Rgb(0, 0, 0)));
        c.clear_key(k(7));
        assert_eq!(c.to_text(), "BG_COLOR 84 22 180\n");
    }

    #[test]
    fn empty_text() {
        let mut c = ProfileConfig::parse("");
        assert_eq!(c.to_text(), "");
        c.set_bg_color(Rgb(1, 1, 1));
        assert_eq!(c.to_text(), "BG_COLOR 1 1 1\n");
    }
}
