//! Compile every key script before a save, as the official configurator does
//! (`compile_all_scripts`), with each key's `ab`/`dr` flags and the card's
//! user header. Unchanged scripts compile to identical bytes, so the diff only
//! writes keys that really changed.

use dp_model::{Card, KeyId, ScriptKind};
use dp_script::{ImportSources, KeyFlags, Lint, check_2020_limits, compile_key_detailed};

/// One compile problem, located for the save sheet and the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileProblem {
    pub profile: String,
    pub key: KeyId,
    pub kind: ScriptKind,
    pub line: i64,
    pub message: String,
}

impl std::fmt::Display for CompileProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} key {} {}, line {}: {}",
            self.profile, self.key, self.kind, self.line, self.message
        )
    }
}

/// Recompiles every script in the loaded profiles and stores the bytecode in
/// the card. Returns every problem; the card is only changed when there are
/// none.
pub fn compile_card(card: &mut Card) -> Result<(), Vec<CompileProblem>> {
    let header = card.user_header().ok().flatten();
    let imports = ImportSources::configurator(header.as_deref());
    let mut problems = Vec::new();
    let mut results: Vec<(String, KeyId, ScriptKind, Option<Vec<u8>>)> = Vec::new();
    let profiles = card.profiles().unwrap_or_default();
    for p in profiles.iter().filter(|p| p.loaded_by_firmware) {
        let Ok(cfg) = card.config(&p.name) else {
            continue;
        };
        for key in KeyId::all() {
            let flags = KeyFlags {
                allow_abort: cfg.allow_abort(key),
                dont_repeat: cfg.dont_repeat(key),
            };
            for kind in [ScriptKind::Press, ScriptKind::Release] {
                let src = match card.script(&p.name, key, kind) {
                    Ok(Some(s)) => s,
                    Ok(None) => {
                        if kind == ScriptKind::Release {
                            results.push((p.name.clone(), key, kind, None));
                        }
                        continue;
                    }
                    Err(e) => {
                        problems.push(CompileProblem {
                            profile: p.name.clone(),
                            key,
                            kind,
                            line: 0,
                            message: e.to_string(),
                        });
                        continue;
                    }
                };
                // The configurator compiles on-release only when it has content.
                if kind == ScriptKind::Release && src.trim_start_matches([' ', '\t']).is_empty() {
                    results.push((p.name.clone(), key, kind, None));
                    continue;
                }
                match compile_key_detailed(&src, flags, Some(&imports)) {
                    Ok(c) => {
                        for l in check_2020_limits(&c) {
                            problems.push(problem(&p.name, key, kind, &l));
                        }
                        results.push((p.name.clone(), key, kind, Some(c.bytes)));
                    }
                    Err(e) => problems.push(CompileProblem {
                        profile: p.name.clone(),
                        key,
                        kind,
                        line: e.line,
                        message: e.message,
                    }),
                }
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    for (profile, key, kind, bytes) in results {
        match bytes {
            Some(b) => card.set_bytecode(&profile, key, kind, b),
            None => {
                card.remove_file(&Card::bytecode_path(&profile, key, kind));
            }
        }
    }
    Ok(())
}

fn problem(profile: &str, key: KeyId, kind: ScriptKind, l: &Lint) -> CompileProblem {
    CompileProblem {
        profile: profile.to_string(),
        key,
        kind,
        line: i64::try_from(l.line).unwrap_or(0),
        message: l.message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(n: u8) -> KeyId {
        KeyId::new(n).unwrap()
    }

    #[test]
    fn compiles_with_flags_and_header() {
        let mut card = Card::from_files([
            ("/profile_info.txt", b"1 A\n".to_vec()),
            ("/profile_A/config.txt", b"z1 X\nab 1\n".to_vec()),
            ("/profile_A/key1.txt", b"USE_UH\nhello()\n".to_vec()),
            ("/profile_A/key2.txt", b"STRING hi\n".to_vec()),
            ("/profile_A/key2-release.dsb", vec![9]),
            (
                "/user_header.txt",
                b"FUN hello()\nSTRING hi\nEND_FUN\n".to_vec(),
            ),
        ]);
        compile_card(&mut card).unwrap();
        let ab = dp_script::compile_key(
            "USE_UH\nhello()\n",
            KeyFlags {
                allow_abort: true,
                dont_repeat: false,
            },
            Some(&ImportSources::configurator(Some(
                "FUN hello()\nSTRING hi\nEND_FUN\n",
            ))),
        )
        .unwrap();
        assert_eq!(
            card.bytecode("A", k(1), ScriptKind::Press).unwrap(),
            ab.as_slice()
        );
        assert!(card.bytecode("A", k(2), ScriptKind::Press).is_some());
        assert!(
            card.bytecode("A", k(2), ScriptKind::Release).is_none(),
            "stale release removed"
        );
    }

    #[test]
    fn errors_leave_card_unchanged() {
        let mut card = Card::from_files([
            ("/profile_info.txt", b"1 A\n".to_vec()),
            ("/profile_A/config.txt", b"".to_vec()),
            ("/profile_A/key1.txt", b"STRING ok\n".to_vec()),
            ("/profile_A/key3.txt", b"STRING ok\nIF 1\n".to_vec()),
        ]);
        let before = card.clone();
        let errs = compile_card(&mut card).unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].key.get(), 3);
        assert_eq!(errs[0].line, 2);
        assert_eq!(card, before);
    }
}
