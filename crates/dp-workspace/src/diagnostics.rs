//! Compile results shown in the script editor (DPS-084).

use dp_script::{
    CompileError, ImportSources, KeyFlags, Lint, LintLevel, check_2020_limits,
    compile_key_detailed, lint,
};

/// Code space the 2020 VM can fetch (DEC-002).
pub const CODE_LIMIT: usize = dp_script::MAX_2020_BYTECODE;

/// The outcome of compiling one script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Bytecode size and user globals, when it compiled.
    pub compiled: Option<CompiledInfo>,
    /// First compile error: line (1-based as the reference reports it) and message.
    pub error: Option<(i64, String)>,
    /// Lints and 2020 limit problems.
    pub lints: Vec<Lint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompiledInfo {
    pub bytes: usize,
    pub globals: usize,
}

impl Diagnostic {
    /// True when the script compiles and no 2020 limit is exceeded.
    pub fn is_ok(&self) -> bool {
        self.error.is_none() && !self.lints.iter().any(|l| l.level == LintLevel::Error)
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Lint> {
        self.lints.iter().filter(|l| l.level == LintLevel::Warning)
    }

    /// One line for a status bar.
    pub fn summary(&self) -> String {
        if let Some((line, msg)) = &self.error {
            return format!("Line {line}: {msg}");
        }
        if let Some(l) = self.lints.iter().find(|l| l.level == LintLevel::Error) {
            return format!("Line {}: {}", l.line, l.message);
        }
        match self.compiled {
            Some(c) => {
                let w = self.warnings().count();
                let warn = match w {
                    0 => String::new(),
                    1 => ", 1 warning".to_string(),
                    n => format!(", {n} warnings"),
                };
                format!("Compiles: {} of {} bytes{warn}", c.bytes, CODE_LIMIT)
            }
            None => "Not compiled".to_string(),
        }
    }
}

/// Compiles `source` as a key script and collects lints. Pure; safe to run on
/// a background thread.
pub fn diagnose(source: &str, flags: KeyFlags, user_header: Option<&str>) -> Diagnostic {
    let imports = ImportSources::configurator(user_header);
    let mut lints = lint(source);
    match compile_key_detailed(source, flags, Some(&imports)) {
        Ok(c) => {
            lints.extend(check_2020_limits(&c));
            Diagnostic {
                compiled: Some(CompiledInfo {
                    bytes: c.bytes.len(),
                    globals: c.user_globals,
                }),
                error: None,
                lints,
            }
        }
        Err(CompileError { line, message, .. }) => Diagnostic {
            compiled: None,
            error: Some((line, message)),
            lints,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_command_has_line() {
        let d = diagnose("STRING ok\nFOO 1\n", KeyFlags::default(), None);
        let (line, _) = d.error.clone().unwrap();
        assert_eq!(line, 2);
        assert!(!d.is_ok());
        assert!(d.summary().starts_with("Line 2:"));
    }

    #[test]
    fn size_matches_compile() {
        let d = diagnose("STRING hi\n", KeyFlags::default(), None);
        let bytes = dp_script::compile_key("STRING hi\n", KeyFlags::default(), None)
            .unwrap()
            .len();
        assert_eq!(d.compiled.unwrap().bytes, bytes);
        assert!(d.is_ok());
        assert!(d.summary().contains(&format!("{bytes} of 57344")));
    }
}
