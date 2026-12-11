//! Port of `dsvm_preprocessor.py` (DPS-041).

use std::collections::BTreeMap;

use crate::lines::{Arena, LineId};
use crate::pytext::{
    first_word_space, first_word_ws, lstrip_st, py_int, replace_word, rstrip_st, split_ws, strip,
};
use crate::tables::*;
use crate::{CompileError, is_ds_keyword, is_hid_key, is_reserved_var, is_str_or_keypress_func};

/// Ordered dict with Python insertion semantics.
#[derive(Debug, Clone, Default)]
pub struct DefDict {
    items: Vec<(String, String)>,
}

impl DefDict {
    pub fn defaults() -> Self {
        DefDict {
            items: DEFAULT_DEFINES
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        }
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
    }

    /// `d[k] = v`: keeps the position of an existing key.
    pub fn set(&mut self, k: &str, v: &str) {
        match self.items.iter_mut().find(|(key, _)| key == k) {
            Some(slot) => slot.1 = v.to_string(),
            None => self.items.push((k.to_string(), v.to_string())),
        }
    }

    pub fn pop(&mut self, k: &str) {
        self.items.retain(|(key, _)| key != k);
    }

    pub fn items(&self) -> &[(String, String)] {
        &self.items
    }
}

fn needs_rstrip(first_word: &str) -> bool {
    !(first_word == KW_STRING || first_word == KW_STRINGLN || first_word == KW_OLED_PRINT)
}

fn replace_define_once(line: &str, dd: &mut DefDict) -> String {
    if line.starts_with(&format!("{KW_STRING} ")) || line.starts_with(&format!("{KW_STRINGLN} ")) {
        dd.pop("TRUE");
        dd.pop("FALSE");
    } else {
        dd.set("TRUE", "1");
        dd.set("FALSE", "0");
    }
    // sorted(keys, key=len, reverse=True) is stable: ties keep insertion order.
    let mut keys: Vec<(String, String)> = dd.items().to_vec();
    keys.sort_by_key(|k| std::cmp::Reverse(k.0.chars().count()));
    let mut line = line.to_string();
    for (k, v) in keys {
        let (new, n) = replace_word(&line, &k, &v);
        line = new;
        if n > 0 {
            break;
        }
    }
    line
}

pub fn replace_define(source: &str, dd: &mut DefDict) -> Result<String, String> {
    let mut last = String::new();
    let mut source = source.to_string();
    let mut iterations = 0usize;
    let max = 512.max(dd.items().len() * 2);
    let mut first = true;
    while first || last != source {
        first = false;
        if iterations > max {
            return Err("Recursive DEFINE".into());
        }
        last = source.clone();
        source = replace_define_once(&source, dd);
        iterations += 1;
    }
    Ok(source)
}

/// `is_valid_var_name`.
pub fn is_valid_var_name(name: &str) -> Result<(), String> {
    let Some(first) = name.chars().next() else {
        return Err("Empty name".into());
    };
    if first.is_numeric() {
        return Err(format!("Name can't begin with a number: {name}"));
    }
    if is_ds_keyword(name) {
        return Err(format!("Invalid Variable Name: {name}"));
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("Name contains invalid characters: {name}"));
    }
    Ok(())
}

fn new_define(line: &str, dd: &mut DefDict) -> Result<(), String> {
    let line = match line.rfind(KW_C_COMMENT) {
        Some(i) => line.get(..i).unwrap_or(""),
        None => line,
    };
    let line = line.trim_end_matches(crate::pytext::is_space);
    // skip_whitespace: from len("DEFINE"), skip spaces and tabs; -1 at end.
    let rest = line.get(KW_DEFINE.len()..).unwrap_or("");
    let start = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if start >= rest.len() {
        return Err("DEFINE content not found".into());
    }
    let body = rest.get(start..).unwrap_or("");
    let Some((src, dst)) = body.split_once(' ') else {
        return Err("empty DEFINE".into());
    };
    is_valid_var_name(src)?;
    if let Some(existing) = dd.get(src)
        && existing != dst
    {
        return Err(format!("{src} is already defined"));
    }
    dd.set(src, dst);
    Ok(())
}

/// `check_loop`: returns the loop number.
fn check_loop(line: &str) -> Result<i64, String> {
    let parts: Vec<&str> = line.split(KW_LOOP).filter(|x| !x.is_empty()).collect();
    let Some(first) = parts.first() else {
        return Err("list index out of range".into());
    };
    if !first.contains(':') {
        return Err("missing \":\"".into());
    }
    let nums: Vec<&str> = first.split(':').filter(|x| !x.is_empty()).collect();
    if nums.len() != 1 {
        return Err("wrong number of arguments".into());
    }
    nums.first()
        .and_then(|n| py_int(n))
        .ok_or_else(|| format!("invalid literal for int(): {first}"))
}

#[derive(Debug, Clone)]
struct IfFrame {
    root: i64,
    else_ifs: Vec<i64>,
    else_: Option<i64>,
}

/// Results of one `single_pass`.
#[derive(Debug, Clone, Default)]
pub struct PassResult {
    pub rem_blocks: Vec<(i64, Option<i64>)>,
    pub strln_blocks: Vec<(i64, Option<i64>)>,
    pub str_blocks: Vec<(i64, Option<i64>)>,
    pub loop_state_save_needed: bool,
    pub loop_size: Option<i64>,
    /// Function name (None for top level) to declared VAR names.
    pub user_vars: BTreeMap<Option<String>, Vec<String>>,
}

fn within_rem(l: i64, t: &[(i64, Option<i64>)]) -> bool {
    for (k, v) in t {
        match v {
            None => return l >= *k,
            Some(e) if *k <= l && l <= *e => return true,
            _ => {}
        }
    }
    false
}

fn within_block(l: i64, t: &[(i64, Option<i64>)]) -> bool {
    for (k, v) in t {
        match v {
            None => return true,
            Some(e) if *k < l && l < *e => return true,
            _ => {}
        }
    }
    false
}

fn set_block_end(t: &mut [(i64, Option<i64>)], start: i64, end: i64) {
    if let Some(slot) = t.iter_mut().find(|(k, _)| *k == start) {
        slot.1 = Some(end);
    }
}

fn arg_count(line: &str, expected: usize) -> Result<(), String> {
    let n = split_ws(line).len().saturating_sub(1);
    if n != expected {
        return Err(format!("Expected {expected} args, got {n}"));
    }
    Ok(())
}

fn err(line: i64, msg: impl Into<String>, line_str: impl Into<String>) -> CompileError {
    CompileError {
        line,
        message: msg.into(),
        line_str: line_str.into(),
    }
}

/// `single_pass`. Sets indent levels on the lines and validates structure.
pub fn single_pass(
    arena: &mut Arena,
    listing: &[LineId],
    dd: &mut DefDict,
) -> Result<PassResult, CompileError> {
    let mut res = PassResult::default();
    let mut loop_numbers: Vec<i64> = Vec::new();
    let mut func_stack: Vec<String> = Vec::new();
    let mut func_table: BTreeMap<String, i64> = BTreeMap::new();
    let mut if_stack: Vec<IfFrame> = Vec::new();
    let mut while_stack: Vec<i64> = Vec::new();
    let mut rem_stack: Vec<i64> = Vec::new();
    let mut strln_stack: Vec<i64> = Vec::new();
    let mut str_stack: Vec<i64> = Vec::new();

    for &id in listing {
        let lnum = arena.get(id).orig;
        let mut this_line = lstrip_st(&arena.get(id).content).to_string();
        if this_line.is_empty() {
            continue;
        }
        let Some(fw) = first_word_ws(&this_line).map(str::to_string) else {
            return Err(err(lnum, "list index out of range", this_line));
        };
        if needs_rstrip(&fw) {
            this_line = rstrip_st(&this_line).to_string();
        }
        let mut indent = i64::try_from(if_stack.len() + func_stack.len() + while_stack.len())
            .unwrap_or(i64::MAX);
        let mut first_word = fw;
        if first_word != KW_DEFINE {
            this_line =
                replace_define(&this_line, dd).map_err(|m| err(lnum, m, this_line.clone()))?;
            first_word = first_word_ws(&this_line)
                .map(str::to_string)
                .ok_or_else(|| err(lnum, "list index out of range", this_line.clone()))?;
        }

        let r: Result<(), String> = if first_word == KW_END_REM {
            if rem_stack.is_empty() {
                Err("orphan END_REM".into())
            } else if rem_stack.len() != 1 {
                Err("unmatched REM_BLOCK".into())
            } else {
                let s = rem_stack.pop().unwrap_or(0);
                set_block_end(&mut res.rem_blocks, s, lnum);
                Ok(())
            }
        } else if within_rem(lnum, &res.rem_blocks) {
            Ok(())
        } else if first_word == KW_END_STRINGLN {
            if strln_stack.is_empty() {
                Err("orphan END_STRINGLN".into())
            } else if strln_stack.len() != 1 {
                Err("unmatched STRINGLN_BLOCK".into())
            } else {
                let s = strln_stack.pop().unwrap_or(0);
                set_block_end(&mut res.strln_blocks, s, lnum);
                Ok(())
            }
        } else if within_block(lnum, &res.strln_blocks) {
            Ok(())
        } else if first_word == KW_END_STRING {
            if str_stack.is_empty() {
                Err("orphan END_STRING".into())
            } else if str_stack.len() != 1 {
                Err("unmatched STRING_BLOCK".into())
            } else {
                let s = str_stack.pop().unwrap_or(0);
                set_block_end(&mut res.str_blocks, s, lnum);
                Ok(())
            }
        } else if within_block(lnum, &res.str_blocks) {
            Ok(())
        } else if first_word == KW_DEFINE {
            new_define(&this_line, dd)
        } else if first_word == KW_VAR_DECLARE {
            check_var_declare(&this_line, &mut res.user_vars, &func_stack)
        } else if first_word == KW_FUN {
            new_func_check(&this_line, lnum, &mut func_stack, &mut func_table)
        } else if first_word == KW_END_FUN {
            indent -= 1;
            if func_stack.pop().is_none() {
                Err("orphan END_FUN".into())
            } else {
                Ok(())
            }
        } else if first_word == KW_IF {
            if_stack.push(IfFrame {
                root: lnum,
                else_ifs: Vec::new(),
                else_: None,
            });
            Ok(())
        } else if this_line.starts_with(KW_ELSE_IF) {
            indent -= 1;
            match if_stack.last_mut() {
                None => Err("orphan ELSE IF".into()),
                Some(f) if f.else_.is_some() => Err("ELSE IF must be before ELSE".into()),
                Some(f) => {
                    f.else_ifs.push(lnum);
                    Ok(())
                }
            }
        } else if first_word == KW_ELSE {
            indent -= 1;
            if this_line != KW_ELSE && !this_line.contains(KW_C_COMMENT) {
                Err("extra stuff at end".into())
            } else {
                match if_stack.last_mut() {
                    None => Err("orphan ELSE".into()),
                    Some(f) if f.else_.is_some() => Err("unmatched ELSE".into()),
                    Some(f) => {
                        f.else_ = Some(lnum);
                        Ok(())
                    }
                }
            }
        } else if first_word == KW_END_IF {
            indent -= 1;
            if this_line != KW_END_IF {
                Err("missing END_IF at end".into())
            } else if if_stack.pop().is_none() {
                Err("orphan END_IF".into())
            } else {
                Ok(())
            }
        } else if first_word == KW_WHILE {
            while_stack.push(lnum);
            Ok(())
        } else if first_word == KW_END_WHILE {
            indent -= 1;
            if this_line != KW_END_WHILE && !this_line.contains(KW_C_COMMENT) {
                Err("extra stuff at end".into())
            } else if while_stack.pop().is_none() {
                Err("orphan END_WHILE".into())
            } else {
                Ok(())
            }
        } else if first_word == KW_LOOP_BREAK || first_word == KW_CONTINUE {
            let n = this_line.split(' ').filter(|x| !x.is_empty()).count();
            if n != 1 && !this_line.contains(KW_C_COMMENT) {
                Err("extra stuff at end".into())
            } else if while_stack.is_empty() {
                Err(if first_word == KW_LOOP_BREAK {
                    "BREAK outside WHILE".into()
                } else {
                    "CONTINUE outside WHILE".into()
                })
            } else {
                Ok(())
            }
        } else if first_word == KW_REM_BLOCK {
            open_block(
                &mut rem_stack,
                &mut res.rem_blocks,
                lnum,
                "unmatched END_REM",
            )
        } else if first_word == KW_STRINGLN_BLOCK {
            open_block(
                &mut strln_stack,
                &mut res.strln_blocks,
                lnum,
                "unmatched END_STRINGLN",
            )
        } else if first_word == KW_STRING_BLOCK {
            open_block(
                &mut str_stack,
                &mut res.str_blocks,
                lnum,
                "unmatched END_STRING",
            )
        } else if first_word == KW_RETURN {
            if func_stack.is_empty() {
                Err("RETURN outside function".into())
            } else {
                Ok(())
            }
        } else if [KW_SWCC, KW_SWCF, KW_SWCR].contains(&first_word.as_str()) {
            Ok(())
        } else if [
            KW_OLED_UPDATE,
            KW_OLED_CLEAR,
            KW_OLED_RESTORE,
            KW_BCLR,
            KW_NEXT_PROFILE,
            KW_PREV_PROFILE,
            KW_DP_SLEEP,
        ]
        .contains(&first_word.as_str())
        {
            arg_count(&this_line, 0)
        } else if first_word == KW_KEYDOWN || first_word == KW_KEYUP {
            arg_count(&this_line, 1)
        } else if this_line.starts_with(KW_SWCOLOR) {
            Ok(())
        } else if this_line.starts_with(KW_LOOP) {
            match check_loop(&this_line) {
                Ok(v) => {
                    res.loop_state_save_needed = true;
                    loop_numbers.push(v);
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            Ok(())
        };

        let r = if indent < 0 {
            Err("Invalid indent level".to_string())
        } else {
            r
        };
        if let Some(l) = arena.get_mut(id) {
            l.indent = indent;
        }
        if let Err(m) = r {
            return Err(err(lnum, m, this_line));
        }
    }

    if let Some(f) = if_stack.first() {
        return Err(err(f.root, "Missing END_IF", ""));
    }
    if let Some(name) = func_stack.first() {
        return Err(err(
            func_table.get(name).copied().unwrap_or(0),
            "Missing END_FUN",
            "",
        ));
    }
    if let Some(l) = while_stack.last() {
        return Err(err(*l, "Missing END_WHILE", ""));
    }
    for (table, msg) in [
        (&res.rem_blocks, "Missing END_REM"),
        (&res.strln_blocks, "Missing END_STRINGLN"),
        (&res.str_blocks, "Missing END_STRING"),
    ] {
        if let Some((k, _)) = table.iter().find(|(_, v)| v.is_none()) {
            return Err(err(*k, msg, ""));
        }
    }
    res.loop_size = loop_numbers.into_iter().max();
    Ok(res)
}

fn open_block(
    stack: &mut Vec<i64>,
    table: &mut Vec<(i64, Option<i64>)>,
    lnum: i64,
    msg: &str,
) -> Result<(), String> {
    if !stack.is_empty() {
        return Err(msg.into());
    }
    stack.push(lnum);
    match table.iter_mut().find(|(k, _)| *k == lnum) {
        Some(slot) => slot.1 = None,
        None => table.push((lnum, None)),
    }
    Ok(())
}

fn new_func_check(
    line: &str,
    lnum: i64,
    stack: &mut Vec<String>,
    table: &mut BTreeMap<String, i64>,
) -> Result<(), String> {
    if !stack.is_empty() {
        return Err("unmatched END_FUN".into());
    }
    if !line.ends_with(')') {
        return Err("missing )".into());
    }
    let name = split_ws(line)
        .get(1)
        .map(|w| w.split('(').next().unwrap_or(""))
        .ok_or("invalid func name")?
        .to_string();
    is_valid_var_name(&name)?;
    if table.contains_key(&name) {
        return Err("function already exists".into());
    }
    let inner = line.split_once('(').map_or(line, |(_, r)| r);
    let inner = inner.rsplit_once(')').map_or(inner, |(l, _)| l);
    let args: Vec<&str> = inner
        .split(',')
        .map(strip)
        .filter(|x| !x.is_empty())
        .collect();
    for a in &args {
        is_valid_var_name(a)?;
    }
    let mut uniq = args.clone();
    uniq.sort_unstable();
    uniq.dedup();
    if uniq.len() != args.len() {
        return Err("Duplicate arg name".into());
    }
    stack.push(name.clone());
    table.insert(name, lnum);
    Ok(())
}

fn check_var_declare(
    line: &str,
    vars: &mut BTreeMap<Option<String>, Vec<String>>,
    func_stack: &[String],
) -> Result<(), String> {
    let line = crate::replace_operators(line);
    let after = line
        .split_once(KW_VAR_DECLARE)
        .map_or(line.as_str(), |(_, r)| r);
    let sides: Vec<&str> = after.split('=').collect();
    let (Some(name), Some(right)) = (sides.first(), sides.get(1)) else {
        return Err("Invalid VAR declaration".into());
    };
    let name = strip(name);
    if strip(right).is_empty() {
        return Err("Empty VAR declaration".into());
    }
    is_valid_var_name(name)?;
    if is_reserved_var(name) {
        return Err("Re-declaration of reserved variable".into());
    }
    let parent = func_stack.last().cloned();
    let set = vars.entry(parent).or_default();
    if set.iter().any(|v| v == name) {
        return Err("Duplicate var name".into());
    }
    set.push(name.to_string());
    Ok(())
}

fn split_string(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let max = usize::try_from(STRING_MAX_SIZE).unwrap_or(256);
    if chars.len() <= max {
        return vec![s.to_string()];
    }
    chars.chunks(max).map(|c| c.iter().collect()).collect()
}

fn split_str_cmd(arena: &mut Arena, kw: &str, id: LineId) -> Vec<LineId> {
    let content = arena.get(id).content.clone();
    let orig = arena.get(id).orig;
    let str_content = content
        .split_once(&format!("{kw} "))
        .map_or(content.as_str(), |(_, r)| r)
        .to_string();
    let max = usize::try_from(STRING_MAX_SIZE).unwrap_or(256);
    if str_content.chars().count() <= max {
        return vec![id];
    }
    let mut out: Vec<LineId> = split_string(&str_content)
        .into_iter()
        .map(|part| arena.add(format!("{KW_STRING} {part}"), orig))
        .collect();
    if kw == KW_STRINGLN {
        out.push(arena.add(KW_ENTER, orig));
    }
    out
}

fn parse_combo(arena: &mut Arena, id: LineId) -> Result<Vec<LineId>, String> {
    let content = arena.get(id).content.clone();
    let keys: Vec<&str> = content.split(' ').filter(|x| !x.is_empty()).collect();
    if keys.len() > MAX_COMBO {
        return Err(format!("No more than {MAX_COMBO} combos"));
    }
    for k in keys.iter().filter(|k| !is_hid_key(k)) {
        let lower = k.to_lowercase();
        let mut cs = lower.chars();
        let valid = match (cs.next(), cs.next()) {
            (Some(c), None) => VALID_COMBO_CHARS.contains(c),
            _ => false,
        };
        if !valid {
            return Err("Invalid combo character".into());
        }
    }
    let mut out = Vec::new();
    for k in &keys {
        let n = arena.deep_copy(id);
        arena.set_content(n, format!("KEYDOWN {k}"));
        out.push(n);
    }
    for k in keys.iter().rev() {
        let n = arena.deep_copy(id);
        arena.set_content(n, format!("KEYUP {k}"));
        out.push(n);
    }
    Ok(out)
}

/// Imported line blocks (`USE_STDLIB`, `USE_UH`), already preprocessed.
pub type Imports = BTreeMap<String, Vec<LineId>>;

/// `run_all`. Returns the final listing; indent levels are set on the lines.
pub fn run_all(
    arena: &mut Arena,
    listing: Vec<LineId>,
    imports: Option<&Imports>,
) -> Result<(Vec<LineId>, PassResult, DefDict), CompileError> {
    let mut dd = DefDict::defaults();
    let mut imported: Vec<String> = Vec::new();
    let r1 = single_pass(arena, &listing, &mut dd)?;

    let mut next: Vec<LineId> = Vec::new();
    for &id in &listing {
        let lnum = arena.get(id).orig;
        let content = arena.get(id).content.clone();
        let new_content = if within_block(lnum, &r1.strln_blocks) {
            format!("{KW_STRINGLN} {content}")
        } else if within_block(lnum, &r1.str_blocks) {
            format!("{KW_STRING} {content}")
        } else if within_rem(lnum, &r1.rem_blocks) {
            format!("{KW_C_COMMENT} {content}")
        } else {
            lstrip_st(&content).to_string()
        };
        arena.set_content(id, new_content.clone());
        if new_content.is_empty() {
            continue;
        }
        let fw = first_word_space(&new_content).to_string();
        if let Some(imp) = imports
            && let Some(lines) = imp.get(&fw)
        {
            if imported.contains(&fw) {
                continue;
            }
            imported.push(fw.clone());
            if !lines.is_empty() {
                next.extend(lines.iter().copied());
                continue;
            }
        }
        if [
            KW_STRINGLN_BLOCK,
            KW_END_STRINGLN,
            KW_STRING_BLOCK,
            KW_END_STRING,
        ]
        .contains(&fw.as_str())
        {
            continue;
        }
        if fw == KW_STRINGLN || fw == KW_STRING {
            next.extend(split_str_cmd(arena, &fw, id));
        } else {
            next.push(id);
        }
    }

    let mut listing2: Vec<LineId> = Vec::new();
    for id in next {
        let content = lstrip_st(&arena.get(id).content).to_string();
        let fw = first_word_space(&content).to_string();
        if fw == KW_REM || fw.starts_with(KW_C_COMMENT) {
            arena.set_content(id, content);
            continue;
        }
        let mut content = content;
        if fw == KW_INJECT_MOD {
            content = content.replacen(KW_INJECT_MOD, "", 1);
        }
        if !is_str_or_keypress_func(&fw) {
            if let Some(cpos) = content.find(KW_C_COMMENT) {
                content = rstrip_st(content.get(..cpos).unwrap_or("")).to_string();
            }
            content = crate::replace_operators(&content);
        }
        if fw == KW_PREV_PROFILE {
            content = format!("{KW_SKIP_PROFILE} -1");
        }
        if fw == KW_NEXT_PROFILE {
            content = format!("{KW_SKIP_PROFILE} 1");
        }
        if strip(&content) == KW_GOTO_PROFILE {
            let orig = arena.get(id).orig;
            return Err(err(orig, "Missing profile name", content));
        }
        arena.set_content(id, lstrip_st(&content).to_string());
        listing2.push(id);
    }

    let r2 = single_pass(arena, &listing2, &mut dd)?;

    let mut second: Vec<LineId> = Vec::new();
    let mut needs_end_if = false;
    let mut epilogue = 0;
    if r2.loop_state_save_needed {
        epilogue |= 0x1;
    }
    if epilogue != 0 {
        second.push(arena.add(format!("_EPILOGUE_ACTIONS = {epilogue}"), 0));
    }
    if let Some(size) = r2.loop_size {
        second.push(arena.add(format!("_LOOP_SIZE = {}", size + 1), 0));
    }
    let mut last_lnum = 0;
    for &id in &listing2 {
        let lnum = arena.get(id).orig;
        last_lnum = lnum;
        let this_line = lstrip_st(&arena.get(id).content).to_string();
        if this_line.is_empty() {
            continue;
        }
        let fw = first_word_space(&this_line).to_string();
        if needs_rstrip(&fw) {
            arena.set_content(id, rstrip_st(&this_line).to_string());
        }
        if fw == KW_DEFINE {
            continue;
        }
        let replaced =
            replace_define(&this_line, &mut dd).map_err(|m| err(lnum, m, this_line.clone()))?;
        arena.set_content(id, replaced.clone());
        let this_line = lstrip_st(&replaced).to_string();

        if fw == KW_REPEAT {
            let Some(&last) = second.last() else {
                return Err(err(lnum, "Nothing before REPEAT", this_line));
            };
            let count = this_line
                .get(KW_REPEAT.len()..)
                .and_then(|s| py_int(strip(s)))
                .filter(|&c| c <= REPEAT_MAX_SIZE)
                .ok_or_else(|| err(lnum, "Invalid REPEAT count", this_line.clone()))?;
            for _ in 0..count.max(0) {
                second.push(last);
            }
        } else if this_line.starts_with(KW_LOOP) {
            let value = check_loop(&this_line).map_err(|m| err(lnum, m, this_line.clone()))?;
            if needs_end_if {
                second.push(arena.add(KW_END_IF, lnum));
            }
            second.push(arena.add(
                format!("{KW_IF} _KEYPRESS_COUNT % _LOOP_SIZE == {value}"),
                lnum,
            ));
            needs_end_if = true;
        } else {
            second.push(id);
        }
    }
    if needs_end_if {
        second.push(arena.add(KW_END_IF, last_lnum));
    }

    let mut third: Vec<LineId> = Vec::new();
    for id in second {
        let content = arena.get(id).content.clone();
        let fw = first_word_space(&content).to_string();
        if is_hid_key(&fw) {
            let new =
                parse_combo(arena, id).map_err(|m| err(arena.get(id).orig, m, content.clone()))?;
            third.extend(new);
            continue;
        }
        arena.set_content(id, lstrip_st(&content).to_string());
        third.push(id);
    }

    let r3 = single_pass(arena, &third, &mut dd)?;
    Ok((third, r3, dd))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &[&str]) -> Result<Vec<(String, i64)>, CompileError> {
        let mut a = Arena::default();
        let listing: Vec<LineId> = src
            .iter()
            .enumerate()
            .map(|(i, l)| a.add(*l, i64::try_from(i).unwrap() + 1))
            .collect();
        let (out, _, _) = run_all(&mut a, listing, None)?;
        Ok(out
            .iter()
            .map(|&id| (a.get(id).content.clone(), a.get(id).indent))
            .collect())
    }

    #[test]
    fn defines_and_operators() {
        let out = run(&[
            "DEFINE PATH C:\\user",
            "VAR a = 0",
            "IF $a && !$a",
            "STRING PATH",
            "END_IF",
        ])
        .unwrap();
        let text: Vec<&str> = out.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(
            text,
            [
                "VAR a = 0",
                "IF a  and   not a",
                "STRING C:\\user",
                "END_IF"
            ]
        );
        assert_eq!(out[2].1, 1);
    }

    #[test]
    fn combos_and_repeat() {
        let out = run(&["CTRL SHIFT a", "DELAY 10", "REPEAT 2"]).unwrap();
        let text: Vec<&str> = out.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(
            text,
            [
                "KEYDOWN CTRL",
                "KEYDOWN SHIFT",
                "KEYDOWN a",
                "KEYUP a",
                "KEYUP SHIFT",
                "KEYUP CTRL",
                "DELAY 10",
                "DELAY 10",
                "DELAY 10"
            ]
        );
    }

    #[test]
    fn structure_errors() {
        assert_eq!(
            run(&["IF 1", "DELAY 1"]).unwrap_err().message,
            "Missing END_IF"
        );
        // The reference reports the indent check, which runs after "orphan END_IF".
        assert_eq!(
            run(&["END_IF"]).unwrap_err().message,
            "Invalid indent level"
        );
        assert_eq!(
            run(&["RETURN 1"]).unwrap_err().message,
            "RETURN outside function"
        );
        assert_eq!(
            run(&["REPEAT 1"]).unwrap_err().message,
            "Nothing before REPEAT"
        );
        assert_eq!(
            run(&["FUN PEEK32(addr)", "END_FUN"]).unwrap_err().message,
            "Invalid Variable Name: PEEK32"
        );
    }

    #[test]
    fn long_string_split() {
        let long = format!("STRING {}", "x".repeat(300));
        let out = run(&[&long]).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0.len(), 7 + 256);
    }
}
