//! Port of `dsvm_ds2py.py` (DPS-042): rewrite preprocessed lines as Python text.

use crate::lines::{Arena, LineId};
use crate::pytext::{first_word_ws, lstrip_st, py_repr, strip};
use crate::tables::*;
use crate::{is_builtin_func, is_str_or_keypress_func, pyparse};

fn make_str_func(first_word: &str, line: &str) -> String {
    let content = line.get(first_word.len() + 1..).unwrap_or("");
    format!("{first_word}({})", py_repr(content))
}

fn make_arg_func(first_word: &str, line: &str) -> String {
    let rest = strip(line.get(first_word.len() + 1..).unwrap_or(""));
    let mut s = format!("{first_word}(");
    for item in rest.split(' ') {
        s.push_str(item);
        s.push_str(", ");
    }
    let mut s = s.trim_end_matches([',', ' ']).to_string();
    s.push(')');
    s
}

fn strip_then(s: &str) -> &str {
    let s = strip(s);
    s.strip_suffix(KW_THEN).unwrap_or(s)
}

/// `run_all`: returns the Python listing (with `pass` lines inserted).
pub fn run_all(arena: &mut Arena, listing: &[LineId]) -> Vec<LineId> {
    let mut out: Vec<LineId> = Vec::new();
    for &id in listing {
        let content = lstrip_st(&arena.get(id).content).to_string();
        arena.set_content(id, content.clone());
        let Some(fw) = first_word_ws(&content).map(str::to_string) else {
            out.push(id);
            continue;
        };
        let mut content = content;
        if fw == KW_VAR_DECLARE {
            content = strip(content.get(KW_VAR_DECLARE.len()..).unwrap_or("")).to_string();
            arena.set_content(id, content.clone());
        }
        if !is_str_or_keypress_func(&fw) {
            content = crate::replace_operators(&content);
            arena.set_content(id, content.clone());
        }
        let line = content;
        let new_text = if fw == KW_OLED_LPRINT {
            Some(format!(
                "{KW_OLED_OPTPRINT}(0, {})",
                py_repr(line.get(fw.len() + 1..).unwrap_or(""))
            ))
        } else if fw == KW_OLED_CPRINT {
            Some(format!(
                "{KW_OLED_OPTPRINT}(1, {})",
                py_repr(line.get(fw.len() + 1..).unwrap_or(""))
            ))
        } else if is_str_or_keypress_func(&fw) {
            Some(make_str_func(&fw, &line))
        } else if is_builtin_func(&fw) {
            Some(make_arg_func(&fw, &line))
        } else if fw == KW_IF {
            Some(format!(
                "if {}:",
                strip_then(line.get(KW_IF.len()..).unwrap_or(""))
            ))
        } else if line.starts_with(&format!("{KW_ELSE_IF} ")) {
            Some(format!(
                "elif {}:",
                strip_then(line.get(KW_ELSE_IF.len()..).unwrap_or(""))
            ))
        } else if fw == KW_ELSE {
            Some("else:".to_string())
        } else if fw == KW_CONTINUE {
            Some("continue".to_string())
        } else if fw == KW_LOOP_BREAK {
            Some("break".to_string())
        } else if fw == KW_RETURN {
            Some(format!(
                "return {}",
                strip(line.get(KW_RETURN.len()..).unwrap_or(""))
            ))
        } else if [KW_END_IF, KW_END_WHILE, KW_END_FUN].contains(&fw.as_str()) {
            continue;
        } else if fw == KW_WHILE {
            Some(format!(
                "while {}:",
                strip(line.get(KW_WHILE.len()..).unwrap_or(""))
            ))
        } else if fw == KW_FUN {
            Some(format!(
                "def {}:",
                strip(line.get(KW_FUN.len()..).unwrap_or(""))
            ))
        } else {
            None
        };
        match new_text {
            Some(t) => {
                let n = arena.deep_copy(id);
                arena.set_content(n, t);
                out.push(n);
            }
            None => out.push(id),
        }
    }
    for (i, &id) in out.iter().enumerate() {
        if let Some(l) = arena.get_mut(id) {
            l.py_lnum = Some(i + 1);
        }
        let content = arena.get(id).content.clone();
        if pyparse::first_stmt_is_expr(&content) {
            arena.set_content(id, format!("{DUMMY_VAR_NAME} = {content}"));
        }
    }
    // ensure_valid_python_blocks
    let mut fixed = Vec::with_capacity(out.len());
    for (i, &id) in out.iter().enumerate() {
        fixed.push(id);
        let l = arena.get(id).clone();
        if l.content.trim_end().ends_with(':') {
            let next_indent = out.get(i + 1).map_or(-1, |&n| arena.get(n).indent);
            if next_indent <= l.indent {
                let p = arena.add("pass", l.orig);
                if let Some(pl) = arena.get_mut(p) {
                    pl.indent = l.indent + 1;
                    pl.py_lnum = l.py_lnum;
                }
                fixed.push(p);
            }
        }
    }
    fixed
}

/// Joined Python source, 4 spaces per indent level (`dsline_to_source`).
pub fn to_source(arena: &Arena, listing: &[LineId]) -> String {
    let mut s = String::new();
    for &id in listing {
        let l = arena.get(id);
        for _ in 0..l.indent.max(0) {
            s.push_str("    ");
        }
        s.push_str(&l.content);
        s.push('\n');
    }
    s
}
