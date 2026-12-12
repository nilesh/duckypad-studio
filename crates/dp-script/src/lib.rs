//! duckyScript compiler for DuckStack VM version 2 (E4).
//!
//! A port of the DuckStack reference compiler (`vendor/upstream/DuckStack/ds_compiler`,
//! commit `ddcad20`). Output must be byte-identical to the reference; see
//! `planning/E4-port-notes.md` for every behaviour that affects bytes.
//!
//! Pipeline: [`preprocess`] → [`ds2py`] (Python text) → [`pyparse`] (Python
//! subset parser) → [`optimize`] → [`codegen`] → [`assemble`].

mod assemble;
mod codegen;
mod ds2py;
mod lines;
mod lint;
mod optimize;
mod preprocess;
pub mod pyast;
mod pyparse;
mod pytext;
#[allow(clippy::all, clippy::pedantic)]
#[rustfmt::skip]
pub mod tables;

use std::collections::BTreeMap;

use lines::{Arena, LineId};

pub use lint::{Lint, LintLevel, MAX_2020_BYTECODE, MAX_2020_GLOBALS, check_2020_limits, lint};

/// A compile failure. `line` is the line in the user's script, from 1
/// (0 when unknown, negative inside an imported block).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {message}")]
pub struct CompileError {
    pub line: i64,
    pub message: String,
    pub line_str: String,
}

/// Compiled bytecode plus facts the 2020 limit checks need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    pub bytes: Vec<u8>,
    /// User global variables (`VAR` at top level) the script uses.
    pub user_globals: usize,
}

/// Key flags from `config.txt` that the configurator turns into a prologue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyFlags {
    pub allow_abort: bool,
    pub dont_repeat: bool,
}

/// Script blocks that `USE_UH` and `USE_STDLIB` pull in, keyed by the command word.
#[derive(Debug, Clone, Default)]
pub struct ImportSources {
    pub blocks: BTreeMap<String, Vec<String>>,
}

/// The duckyScript standard library, pinned at the vendored DPDS-Standard-Library
/// commit (DPS-048). The official app downloads the latest copy every 12 hours;
/// we update it only by re-vendoring, so builds are reproducible.
pub const STDLIB: &str = include_str!(
    "../../../vendor/upstream/DPDS-Standard-Library/releases/duckypad_stdlib_latest.txt"
);

/// Command words that pull in imports (`shared.py` in the configurator).
pub const USE_STDLIB: &str = "USE_STDLIB";
pub const USE_UH: &str = "USE_UH";

impl ImportSources {
    /// What the official configurator passes for every key: the standard
    /// library and the user header (`/user_header.txt`, empty if absent).
    pub fn configurator(user_header: Option<&str>) -> Self {
        let mut blocks = BTreeMap::new();
        // load_user_header: line.rstrip('\r\n') for each line of the file.
        let uh: Vec<String> = user_header
            .map(|t| {
                t.split_inclusive('\n')
                    .map(|l| l.trim_end_matches(['\r', '\n']).to_string())
                    .collect()
            })
            .unwrap_or_default();
        blocks.insert(USE_UH.to_string(), uh);
        // get_latest_stdlib_lines: f.read().splitlines()
        blocks.insert(USE_STDLIB.to_string(), py_splitlines(STDLIB));
        ImportSources { blocks }
    }
}

/// Python `str.splitlines()`.
fn py_splitlines(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(std::mem::take(&mut cur));
            }
            '\n' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}'
            | '\u{2029}' => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub(crate) fn is_hid_key(s: &str) -> bool {
    tables::HID_KEYS.iter().any(|(k, _, _)| *k == s)
}

pub(crate) fn is_reserved_var(s: &str) -> bool {
    tables::RESERVED_VARS.iter().any(|(k, _)| *k == s)
}

pub(crate) fn reserved_var_addr(s: &str) -> Option<i64> {
    tables::RESERVED_VARS
        .iter()
        .find(|(k, _)| *k == s)
        .map(|(_, a)| *a)
}

/// `is_ds_keyword`: Python keywords, duckyScript keywords and key names.
pub(crate) fn is_ds_keyword(s: &str) -> bool {
    tables::PY_KEYWORDS.contains(&s) || tables::DS_KEYWORDS.contains(&s) || is_hid_key(s)
}

pub(crate) fn str_func(s: &str) -> Option<&'static (&'static str, tables::Op, usize, bool)> {
    tables::DS_STR_FUNC_LOOKUP.iter().find(|(k, ..)| *k == s)
}

pub(crate) fn keypress_func(s: &str) -> Option<&'static (&'static str, tables::Op, usize, bool)> {
    tables::DS_KEYPRESS_FUNC_LOOKUP
        .iter()
        .find(|(k, ..)| *k == s)
}

pub(crate) fn builtin_func(s: &str) -> Option<&'static (&'static str, tables::Op, usize, bool)> {
    tables::DS_BUILTIN_FUNC_LOOKUP
        .iter()
        .find(|(k, ..)| *k == s)
}

/// `ds_func_to_parse_as_str`.
pub(crate) fn is_str_or_keypress_func(s: &str) -> bool {
    str_func(s).is_some() || keypress_func(s).is_some()
}

pub(crate) fn is_builtin_func(s: &str) -> bool {
    builtin_func(s).is_some()
}

/// `ds_reserved_funcs` lookup.
pub(crate) fn reserved_func(s: &str) -> Option<&'static (&'static str, tables::Op, usize, bool)> {
    str_func(s)
        .or_else(|| keypress_func(s))
        .or_else(|| builtin_func(s))
}

/// `replace_operators` in `dsvm_common.py`.
pub(crate) fn replace_operators(line: &str) -> String {
    if lstrip_any(line).starts_with(tables::KW_DEFINE) {
        return line.to_string();
    }
    const PLACEHOLDER: &str = "\u{0}NOTEQ\u{0}";
    let t = line.replace("!=", PLACEHOLDER);
    let t = t
        .replace(tables::KW_VAR_PREFIX, "")
        .replace("||", " or ")
        .replace("&&", " and ")
        .replace('!', " not ");
    t.replace(PLACEHOLDER, "!=")
}

fn lstrip_any(s: &str) -> &str {
    s.trim_start_matches(pytext::is_space)
}

/// Compiles a script exactly as the reference `dsvm_make_bytecode.py` does when
/// run on a file (lines split on newlines, `\r` removed).
pub fn compile(source: &str) -> Result<Vec<u8>, CompileError> {
    let lines: Vec<String> = source
        .split_inclusive('\n')
        .map(|l| l.trim_end_matches(['\r', '\n']).to_string())
        .collect();
    compile_lines(&lines, None).map(|c| c.bytes)
}

/// Compiles a key script the way the official configurator does: the
/// `ab`/`dr` prologue is prepended and the text is split on `\n` only.
pub fn compile_key(
    script: &str,
    flags: KeyFlags,
    imports: Option<&ImportSources>,
) -> Result<Vec<u8>, CompileError> {
    compile_key_detailed(script, flags, imports).map(|c| c.bytes)
}

/// [`compile_key`] with the facts needed for the 2020 limit checks.
pub fn compile_key_detailed(
    script: &str,
    flags: KeyFlags,
    imports: Option<&ImportSources>,
) -> Result<Compiled, CompileError> {
    let mut lines = Vec::new();
    if flags.allow_abort {
        lines.push("$_ALLOW_ABORT = 1".to_string());
    }
    if flags.dont_repeat {
        lines.push("$_DONT_REPEAT = 1".to_string());
    }
    lines.extend(
        script
            .trim_start_matches([' ', '\t'])
            .split('\n')
            .map(str::to_string),
    );
    compile_lines(&lines, imports)
}

fn compile_lines(
    lines: &[String],
    imports: Option<&ImportSources>,
) -> Result<Compiled, CompileError> {
    let mut arena = Arena::default();
    let listing: Vec<LineId> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| arena.add(l.clone(), i64::try_from(i + 1).unwrap_or(i64::MAX)))
        .collect();
    let orig: Vec<String> = lines.to_vec();
    let import_map = imports.map(|src| preprocess_imports(&mut arena, src));
    let (pp, pass, _) = preprocess::run_all(&mut arena, listing, import_map.as_ref())?;
    let py = ds2py::run_all(&mut arena, &pp);
    let source = ds2py::to_source(&arena, &py);
    let lnum_map = |py_lnum: usize| -> Option<i64> {
        py.iter()
            .find(|&&id| arena.get(id).py_lnum == Some(py_lnum))
            .map(|&id| arena.get(id).orig)
    };
    let line_str = |orig_line: i64| -> String {
        usize::try_from(orig_line)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| orig.get(i))
            .cloned()
            .unwrap_or_default()
    };
    let module = pyparse::parse_module(&source).map_err(|e| {
        let line = lnum_map(e.line).unwrap_or(0);
        CompileError {
            line,
            message: e.message,
            line_str: e.text,
        }
    })?;
    let params = codegen::function_params(&module);
    let module = optimize::optimize(module).map_err(|e| CompileError {
        line: 0,
        message: e,
        line_str: String::new(),
    })?;
    let ctx = codegen::Context::new(&pass.user_vars, params, &lnum_map);
    let program = ctx
        .generate(&module)
        .map_err(|(line, message)| CompileError {
            line,
            message,
            line_str: line_str(line),
        })?;
    let (bytes, user_globals) = assemble::assemble(program).map_err(|message| CompileError {
        line: 0,
        message,
        line_str: String::new(),
    })?;
    Ok(Compiled {
        bytes,
        user_globals,
    })
}

/// `preprocess_import_str_dict`, with line numbers negated
/// (`flip_import_line_number`).
fn preprocess_imports(arena: &mut Arena, src: &ImportSources) -> preprocess::Imports {
    let mut out = preprocess::Imports::new();
    for (key, text) in &src.blocks {
        let mut ids: Vec<LineId> = text
            .iter()
            .enumerate()
            .map(|(i, l)| arena.add(l.clone(), i64::try_from(i + 1).unwrap_or(0)))
            .collect();
        let result = preprocess::run_all(arena, ids.clone(), None);
        let (mut listing, dd) = match result {
            Ok((listing, _, dd)) => (listing, Some(dd)),
            Err(_) => (Vec::new(), None),
        };
        let ok = dd.is_some();
        if let Some(dd) = dd {
            let defaults = preprocess::DefDict::defaults();
            for (k, v) in dd.items() {
                if defaults.get(k).is_some() {
                    continue;
                }
                let d = arena.add(format!("DEFINE {k} {v}"), 1);
                ids.insert(0, d);
                listing.insert(0, d);
            }
        }
        let chosen = if ok { listing } else { ids };
        for &id in &chosen {
            if let Some(l) = arena.get_mut(id) {
                l.orig = -l.orig;
            }
        }
        out.insert(key.clone(), chosen);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operators() {
        assert_eq!(
            replace_operators("IF $a != 1 && !$b"),
            "IF a != 1  and   not b"
        );
        assert_eq!(replace_operators("DEFINE X !1"), "DEFINE X !1");
    }
}
