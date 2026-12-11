//! Editor hints that do not change compilation (DPS-050) and the duckyPad
//! (2020) limit checks (DEC-002).

use crate::Compiled;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LintLevel {
    Hint,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lint {
    /// Line from 1; 0 for whole-script findings.
    pub line: usize,
    pub level: LintLevel,
    pub message: String,
}

/// Largest compiled script the 2020 VM can address: code from 0x0000 to 0xDFFF
/// (`EXE_BIN_END_ADDRESS_INCLUSIVE` in firmware 3.0.4 `ds_vm.h`).
pub const MAX_2020_BYTECODE: usize = 0xE000;
/// User variables the 2020 VM maps: 0xF000 to 0xF0FF, 4 bytes each.
pub const MAX_2020_GLOBALS: usize = (0xF0FF - 0xF000 + 1) / 4;

/// Errors for scripts that compile but would fail on the duckyPad (2020).
pub fn check_2020_limits(c: &Compiled) -> Vec<Lint> {
    let mut out = Vec::new();
    if c.bytes.len() > MAX_2020_BYTECODE {
        out.push(Lint {
            line: 0,
            level: LintLevel::Error,
            message: format!(
                "Compiled script is {} bytes; the duckyPad (2020) runs at most {MAX_2020_BYTECODE}.",
                c.bytes.len()
            ),
        });
    }
    if c.user_globals > MAX_2020_GLOBALS {
        out.push(Lint {
            line: 0,
            level: LintLevel::Error,
            message: format!(
                "Script uses {} global variables; the duckyPad (2020) has room for {MAX_2020_GLOBALS}.",
                c.user_globals
            ),
        });
    }
    out
}

/// Words that suggest a secret is being typed.
const SECRET_WORDS: &[&str] = &[
    "password", "passwd", "pwd", "secret", "token", "api_key", "apikey", "pin ",
];

/// Hints for a script source. Never blocks saving.
pub fn lint(script: &str) -> Vec<Lint> {
    let mut out = Vec::new();
    let has_char_delay = script.lines().any(|l| {
        let t = l.trim_start();
        t.starts_with("DEFAULTCHARDELAY") || t.starts_with("$_DEFAULTCHARDELAY")
    });
    let mut prev_comment = String::new();
    for (i, raw) in script.lines().enumerate() {
        let line = raw.trim_start_matches([' ', '\t']);
        let lower = line.to_lowercase();
        let is_string = ["STRING ", "STRINGLN "].iter().any(|k| line.starts_with(k));
        if is_string {
            let content = line.split_once(' ').map_or("", |(_, r)| r);
            let mentions_secret = SECRET_WORDS
                .iter()
                .any(|w| prev_comment.contains(w) || lower.contains(w));
            if mentions_secret {
                out.push(Lint {
                    line: i + 1,
                    level: LintLevel::Warning,
                    message: "This looks like a password or secret. Scripts are stored as plain text on the SD card; don't put secrets in macros.".into(),
                });
            }
            if !has_char_delay && content.chars().count() > 64 {
                out.push(Lint {
                    line: i + 1,
                    level: LintLevel::Hint,
                    message: "Long text typed at full speed can drop characters on some computers. Consider DEFAULTCHARDELAY.".into(),
                });
            }
        }
        prev_comment = if line.starts_with("//") || line.starts_with("REM") {
            lower
        } else {
            String::new()
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_and_speed() {
        let l = lint("// my password\nSTRING hunter2\nSTRING ok\n");
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].line, 2);
        assert_eq!(l[0].level, LintLevel::Warning);
        let long = format!("STRING {}", "x".repeat(80));
        assert_eq!(lint(&long)[0].level, LintLevel::Hint);
        assert!(lint(&format!("DEFAULTCHARDELAY 10\n{long}")).is_empty());
    }

    #[test]
    fn limits_2020() {
        assert_eq!(MAX_2020_GLOBALS, 64);
        let ok = Compiled {
            bytes: vec![0; 100],
            user_globals: 64,
        };
        assert!(check_2020_limits(&ok).is_empty());
        let big = Compiled {
            bytes: vec![0; MAX_2020_BYTECODE + 1],
            user_globals: 65,
        };
        assert_eq!(check_2020_limits(&big).len(), 2);
    }

    #[test]
    fn globals_are_counted() {
        let src: String = (0..65).map(|i| format!("VAR v{i} = {i}\n")).collect();
        let c = crate::compile_key_detailed(&src, crate::KeyFlags::default(), None).unwrap();
        assert_eq!(c.user_globals, 65);
        assert_eq!(check_2020_limits(&c).len(), 1);
    }
}
