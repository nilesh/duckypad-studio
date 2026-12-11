//! `/profile_info.txt`: one `<number> <name>` per line.
//!
//! Firmware (`scan_profiles`): `atoi` on the line, skip numbers >= 32, the name is
//! the next argument with the newline stripped, at most 15 characters kept, and
//! the profile is used only if `/profile_<name>/config.txt` exists.
//! Configurator (`save_everything`): writes `f"{index+1} {name}\n"` for each profile.

use dp_proto::ProfileName;

/// Firmware `MAX_PROFILES`: slots 0 to 31.
pub const MAX_PROFILE_SLOTS: u32 = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEntry {
    /// Leading number as the firmware reads it with `atoi` (0 if none).
    pub number: u32,
    /// Name as written in the file, after the first run of spaces.
    pub name: String,
    /// 1-based line number in the file.
    pub line: usize,
}

impl ProfileEntry {
    /// True if the firmware would load this entry (number below 32). Whether the
    /// folder exists is checked by [`crate::Card`].
    pub fn in_firmware_range(&self) -> bool {
        self.number < MAX_PROFILE_SLOTS
    }

    /// The name the firmware keeps: the first 15 characters.
    pub fn firmware_name(&self) -> &str {
        match self.name.char_indices().nth(15) {
            Some((i, _)) => self.name.get(..i).unwrap_or(&self.name),
            None => &self.name,
        }
    }
}

/// Parsed `profile_info.txt`. Keeps the original text so it can be written back
/// unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileInfo {
    text: String,
    entries: Vec<ProfileEntry>,
}

impl ProfileInfo {
    pub fn parse(text: &str) -> Self {
        let entries = text
            .lines()
            .enumerate()
            .filter_map(|(i, raw)| {
                let line = raw.trim_end_matches('\r');
                let trimmed = line.trim_start();
                let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
                if digits.is_empty() {
                    return None;
                }
                let number = digits.parse().unwrap_or(u32::MAX);
                let name = trimmed
                    .get(digits.len()..)
                    .unwrap_or("")
                    .trim_start_matches(' ')
                    // The firmware keeps trailing spaces (only the newline is
                    // stripped), so a name with a trailing space points at a
                    // different folder. Keep them to match.
                    .to_string();
                if name.is_empty() {
                    return None;
                }
                Some(ProfileEntry {
                    number,
                    name,
                    line: i + 1,
                })
            })
            .collect();
        ProfileInfo {
            text: text.to_string(),
            entries,
        }
    }

    /// Canonical file for an ordered list of names, numbered from 1, as the
    /// official configurator writes it.
    pub fn from_names(names: &[ProfileName]) -> Self {
        let text: String = names
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{} {}\n", i + 1, n.as_str()))
            .collect();
        Self::parse(&text)
    }

    pub fn entries(&self) -> &[ProfileEntry] {
        &self.entries
    }

    pub fn to_text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let t = "1 Welcome\n2 Windows\n";
        let p = ProfileInfo::parse(t);
        assert_eq!(p.to_text(), t);
        assert_eq!(p.entries().len(), 2);
        assert_eq!(p.entries()[1].name, "Windows");
        assert_eq!(p.entries()[1].number, 2);
    }

    #[test]
    fn firmware_skips() {
        let p = ProfileInfo::parse("40 Big\n3 Ok\nnonsense\n5\n");
        let e = p.entries();
        assert_eq!(e.len(), 2, "lines without a number or name are not entries");
        assert!(!e[0].in_firmware_range());
        assert!(e[1].in_firmware_range());
    }

    #[test]
    fn names_with_spaces_and_crlf() {
        let p = ProfileInfo::parse("1 My Apps\r\n");
        assert_eq!(p.entries()[0].name, "My Apps");
        assert_eq!(p.to_text(), "1 My Apps\r\n");
    }

    #[test]
    fn long_name_truncated_like_firmware() {
        let p = ProfileInfo::parse("1 ABCDEFGHIJKLMNOPQ\n");
        assert_eq!(p.entries()[0].firmware_name(), "ABCDEFGHIJKLMNO");
    }

    #[test]
    fn canonical() {
        let names = [
            ProfileName::new("Code").unwrap(),
            ProfileName::new("Zoom").unwrap(),
        ];
        assert_eq!(
            ProfileInfo::from_names(&names).to_text(),
            "1 Code\n2 Zoom\n"
        );
    }
}
