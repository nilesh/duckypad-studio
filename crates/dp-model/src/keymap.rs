//! Keyboard layout files `/keymaps/dpkm_<Layout>.txt`.
//!
//! Format (from `sample_profiles/keymaps` and `keymap_template_eng_us.txt`):
//! `//` comments, dead-key headers `dk_<name> 0xNNNN`, and entries
//! `0xNN 0xNNNN` mapping a character code to a 16-bit duckcode (low 8 bits HID
//! usage, bit 8 Shift, bit 9 AltGr, top 4 bits dead key). Files are UTF-8,
//! sometimes with a BOM. Read-only in this app.

use crate::ModelError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeadKey {
    /// Header name without `dk_`, for example `grave_accent`.
    pub name: String,
    pub duckcode: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    /// File name, for example `dpkm_German.txt`.
    pub file_name: String,
    map: Vec<u16>,
    dead_keys: Vec<DeadKey>,
}

impl Keymap {
    pub fn parse(file_name: &str, text: &str) -> Result<Self, ModelError> {
        let mut map = vec![0u16; 256];
        let mut dead_keys = Vec::new();
        let bad = |line: usize, msg: &str| ModelError::BadLine {
            path: file_name.to_string(),
            line,
            msg: msg.to_string(),
        };
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line_no = i + 1;
            let code = raw.split("//").next().unwrap_or("").trim();
            if code.is_empty() {
                continue;
            }
            let mut words = code.split_whitespace();
            let (Some(a), Some(b)) = (words.next(), words.next()) else {
                return Err(bad(line_no, "expected two values"));
            };
            let value = parse_hex(b).ok_or_else(|| bad(line_no, "value is not 0xNNNN"))?;
            if let Some(name) = a.strip_prefix("dk_") {
                dead_keys.push(DeadKey {
                    name: name.to_string(),
                    duckcode: value,
                });
                continue;
            }
            let index = parse_hex(a)
                .map(usize::from)
                .filter(|&v| v < 256)
                .ok_or_else(|| bad(line_no, "character code is not 0x00 to 0xFF"))?;
            if let Some(slot) = map.get_mut(index) {
                *slot = value;
            }
        }
        Ok(Keymap {
            file_name: file_name.to_string(),
            map,
            dead_keys,
        })
    }

    /// Layout name: file name without `dpkm_` and `.txt`.
    pub fn name(&self) -> &str {
        let f = self
            .file_name
            .strip_prefix("dpkm_")
            .unwrap_or(&self.file_name);
        f.strip_suffix(".txt").unwrap_or(f)
    }

    pub fn duckcode(&self, ch: u8) -> u16 {
        self.map.get(usize::from(ch)).copied().unwrap_or(0)
    }

    pub fn dead_keys(&self) -> &[DeadKey] {
        &self.dead_keys
    }
}

fn parse_hex(s: &str) -> Option<u16> {
    let h = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    u16::from_str_radix(h, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn german_sample_lines() {
        let text = "\u{feff}// duckyPad Keymap - German\n\ndk_grave_accent 0x012e\n0xfc 0x002f // ü\n0x41 0x0104\n";
        let k = Keymap::parse("dpkm_German.txt", text).unwrap();
        assert_eq!(k.name(), "German");
        assert_eq!(k.duckcode(0xfc), 0x002f);
        assert_eq!(k.duckcode(0x41), 0x0104);
        assert_eq!(k.duckcode(0x42), 0);
        assert_eq!(k.dead_keys()[0].name, "grave_accent");
        assert_eq!(k.dead_keys()[0].duckcode, 0x012e);
    }

    #[test]
    fn errors_have_line_numbers() {
        let e = Keymap::parse("x.txt", "0x41 0x0004\n0x100 0x0001\n").unwrap_err();
        assert_eq!(
            e,
            ModelError::BadLine {
                path: "x.txt".into(),
                line: 2,
                msg: "character code is not 0x00 to 0xFF".into()
            }
        );
        assert!(Keymap::parse("x.txt", "0x41\n").is_err());
    }
}
