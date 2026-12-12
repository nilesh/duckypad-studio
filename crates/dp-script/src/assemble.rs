//! Port of `optimize_pass`, `replace_dummy_with_drop`, `group_vars` and
//! `compile_to_bin` (DPS-045, DPS-046).

use std::collections::BTreeMap;

use num_bigint::BigInt;
use num_traits::ToPrimitive;

use crate::codegen::{Inst, Payload, Program, SymType};
use crate::tables::*;

struct VarInfo {
    args: Vec<String>,
    locals: Vec<String>,
}

fn group_vars(p: &Program) -> BTreeMap<String, VarInfo> {
    let mut out: BTreeMap<String, VarInfo> = BTreeMap::new();
    for (name, t, func) in &p.vars {
        if let (Some(f), SymType::FuncLocal) = (func, t) {
            out.entry(f.clone())
                .or_insert_with(|| VarInfo {
                    args: Vec::new(),
                    locals: Vec::new(),
                })
                .locals
                .push(name.clone());
        }
    }
    for (f, params) in &p.params {
        out.entry(f.clone())
            .or_insert_with(|| VarInfo {
                args: Vec::new(),
                locals: Vec::new(),
            })
            .args = params.clone();
    }
    for v in out.values_mut() {
        v.locals.sort();
    }
    out
}

fn is_zero_or_one(p: &Payload) -> Option<u8> {
    match p {
        Payload::Int(i) if *i == BigInt::from(0) => Some(0),
        Payload::Int(i) if *i == BigInt::from(1) => Some(1),
        _ => None,
    }
}

fn optimize_pass(list: Vec<Inst>, vars: &BTreeMap<String, VarInfo>) -> Vec<Inst> {
    let mut out = Vec::with_capacity(list.len());
    let mut i = 0;
    while let Some(cur) = list.get(i) {
        if let Some(next) = list.get(i + 1) {
            if cur.op == OP_PUSH0 && next.op == OP_DROP {
                i += 2;
                continue;
            }
            let same = (cur.op == OP_POPI && next.op == OP_PUSHI)
                || (cur.op == OP_POPR && next.op == OP_PUSHR);
            if same && cur.payload == next.payload {
                out.push(Inst::new(OP_DUP, Payload::None));
                out.push(cur.clone());
                i += 2;
                continue;
            }
        }
        let is_pushc = cur.op == OP_PUSHC8 || cur.op == OP_PUSHC16 || cur.op == OP_PUSHC32;
        if is_pushc && let Some(v) = is_zero_or_one(&cur.payload) {
            let mut n = Inst::new(if v == 0 { OP_PUSH0 } else { OP_PUSH1 }, Payload::None);
            n.label = cur.label.clone();
            out.push(n);
            i += 1;
            continue;
        }
        if cur.op == OP_ALLOC
            && let Payload::Name(f) = &cur.payload
            && vars.get(f).is_some_and(|v| v.locals.is_empty())
        {
            i += 1;
            continue;
        }
        out.push(cur.clone());
        i += 1;
    }
    out
}

fn reserved_addr(name: &str) -> Option<i64> {
    crate::reserved_var_addr(name)
}

/// `get_partial_varname_addr`: longest prefix of `msg` that names a variable.
fn partial_var(
    msg: &[char],
    parent: Option<&str>,
    vars: &BTreeMap<String, VarInfo>,
    globals: &BTreeMap<String, i64>,
) -> Option<(usize, i64, bool)> {
    for x in (0..=msg.len()).rev() {
        let name: String = msg.get(..x)?.iter().collect();
        if let Some(a) = reserved_addr(&name) {
            return Some((x, a, false));
        }
        if let Some(info) = parent.and_then(|p| vars.get(p)) {
            if let Some(i) = info.args.iter().position(|a| *a == name) {
                return Some((x, i64::try_from(i + 1).ok()? * 4, true));
            }
            if let Some(i) = info.locals.iter().position(|a| *a == name) {
                return Some((x, -(i64::try_from(i + 1).ok()? * 4), true));
            }
        }
        if let Some(a) = globals.get(&name) {
            return Some((x, *a, false));
        }
    }
    None
}

/// `extract_printf_specifier`: `^%[-+ #0]*(\d+)?(\.\d+)?[duxX]`.
fn printf_spec(s: &[char]) -> usize {
    let mut i = 0;
    if s.first() != Some(&'%') {
        return 0;
    }
    i += 1;
    while s.get(i).is_some_and(|c| "-+ #0".contains(*c)) {
        i += 1;
    }
    while s.get(i).is_some_and(char::is_ascii_digit) {
        i += 1;
    }
    if s.get(i) == Some(&'.') && s.get(i + 1).is_some_and(char::is_ascii_digit) {
        i += 1;
        while s.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
    }
    if s.get(i).is_some_and(|c| "duxX".contains(*c)) {
        i + 1
    } else {
        0
    }
}

/// `replace_var_in_str`.
fn encode_string(
    msg: &str,
    parent: Option<&str>,
    vars: &BTreeMap<String, VarInfo>,
    globals: &BTreeMap<String, i64>,
) -> Result<Vec<u8>, String> {
    let chars: Vec<char> = msg.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&ch) = chars.get(i) {
        if ch == '$'
            && let Some((len, addr, rel)) =
                partial_var(chars.get(i + 1..).unwrap_or(&[]), parent, vars, globals)
        {
            let (marker, bytes) = if rel {
                let v = i16::try_from(addr).map_err(|_| "variable offset out of range")?;
                (0x1E_u8, v.to_le_bytes())
            } else {
                let v = u16::try_from(addr).map_err(|_| "variable address out of range")?;
                (0x1F_u8, v.to_le_bytes())
            };
            i += 1 + len;
            let spec_len = printf_spec(chars.get(i..).unwrap_or(&[]));
            out.push(marker);
            out.extend_from_slice(&bytes);
            let spec: String = chars.get(i..i + spec_len).unwrap_or(&[]).iter().collect();
            out.extend(spec.bytes().filter(u8::is_ascii));
            out.push(marker);
            i += spec_len;
            continue;
        }
        let mut buf = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        i += 1;
    }
    out.push(0);
    Ok(out)
}

fn pack(op: Op, v: &BigInt) -> Result<Vec<u8>, String> {
    let too = |w| format!("Value {v} does not fit in {w}");
    if op == OP_PUSHC8 {
        let b = if *v >= BigInt::from(0) {
            v.to_u8().ok_or_else(|| too("uint8_t"))?
        } else {
            v.to_i8().ok_or_else(|| too("int8_t"))?.to_le_bytes()[0]
        };
        Ok(vec![b])
    } else if op == OP_PUSHC32 {
        Ok(if *v >= BigInt::from(0) {
            v.to_u32()
                .ok_or_else(|| too("uint32_t"))?
                .to_le_bytes()
                .to_vec()
        } else {
            v.to_i32()
                .ok_or_else(|| too("int32_t"))?
                .to_le_bytes()
                .to_vec()
        })
    } else {
        Ok(if *v >= BigInt::from(0) {
            v.to_u16()
                .ok_or_else(|| too("uint16_t"))?
                .to_le_bytes()
                .to_vec()
        } else {
            v.to_i16()
                .ok_or_else(|| too("int16_t"))?
                .to_le_bytes()
                .to_vec()
        })
    }
}

/// Assembled bytecode and the number of user global variables it uses.
pub fn assemble(mut p: Program) -> Result<(Vec<u8>, usize), String> {
    // replace_dummy_with_drop
    let dummy = |list: &mut Vec<Inst>| {
        for i in list.iter_mut() {
            if i.op == OP_POPI && i.payload == Payload::Name(DUMMY_VAR_NAME.to_string()) {
                i.op = OP_DROP;
                i.payload = Payload::None;
            }
        }
    };
    dummy(&mut p.root);
    for (_, l) in &mut p.funcs {
        dummy(l);
    }
    let vars = group_vars(&p);
    let mut root = optimize_pass(std::mem::take(&mut p.root), &vars);
    let funcs: Vec<(String, Vec<Inst>)> = std::mem::take(&mut p.funcs)
        .into_iter()
        .map(|(n, l)| (n, optimize_pass(l, &vars)))
        .collect();
    root.push(Inst::new(OP_HALT, Payload::None));

    // Global variable addresses.
    let mut names: Vec<&String> = p
        .vars
        .iter()
        .filter(|(_, t, _)| *t == SymType::Global)
        .map(|(n, _, _)| n)
        .collect();
    names.sort();
    names.dedup();
    let globals: BTreeMap<String, i64> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            (
                (*n).clone(),
                i64::try_from(i).unwrap_or(0) * USER_VAR_BYTE_WIDTH + USER_VAR_START_ADDRESS,
            )
        })
        .collect();
    if i64::try_from(globals.len()).unwrap_or(i64::MAX) > MAX_UDV_COUNT {
        return Err("Too many user-declared global variables".into());
    }

    let mut all: Vec<Inst> = root;
    for (_, l) in funcs {
        all.extend(l);
    }
    let mut addrs = Vec::with_capacity(all.len());
    let mut addr: i64 = 0;
    for i in &all {
        addrs.push(addr);
        addr += i64::from(i.op.len);
    }
    let mut labels: BTreeMap<String, i64> = BTreeMap::new();
    for (i, a) in all.iter().zip(&addrs) {
        if let Some(l) = i.label.as_ref().filter(|l| !l.is_empty()) {
            labels.insert(l.clone(), *a);
        }
    }

    // Resolve payloads. Strings are encoded now and placed after the code.
    let mut strings: Vec<Vec<u8>> = Vec::new();
    let mut resolved: Vec<(Op, Option<BigInt>, Option<Vec<u8>>)> = Vec::with_capacity(all.len());
    for inst in &all {
        let needs = inst.op.is_virtual
            || (inst.op.len != 1 && matches!(inst.payload, Payload::Name(_) | Payload::Str(_)));
        if !needs {
            if inst.op.len != 1 && inst.payload == Payload::None {
                return Err(format!("Unable to resolve: {}", inst.op.name));
            }
            let v = match &inst.payload {
                Payload::Int(v) => Some(v.clone()),
                _ => None,
            };
            resolved.push((inst.op, v, None));
            continue;
        }
        if inst.op == OP_PUSHSTR {
            let Payload::Str(s) = &inst.payload else {
                return Err("PUSHSTR without a string".into());
            };
            let bytes = encode_string(s, inst.parent_func.as_deref(), &vars, &globals)?;
            if !strings.contains(&bytes) {
                strings.push(bytes.clone());
            }
            resolved.push((inst.op, None, Some(bytes)));
            continue;
        }
        if inst.op == OP_HCF {
            return Err("I'm on fire!".into());
        }
        let name = match &inst.payload {
            Payload::Name(n) | Payload::Str(n) => n.clone(),
            _ => return Err(format!("Unable to resolve {}", inst.op.name)),
        };
        if let Some(a) = labels.get(&name) {
            resolved.push((inst.op, Some(BigInt::from(*a)), None));
        } else if inst.op == OP_ALLOC {
            let n = vars.get(&name).map_or(0, |v| v.locals.len());
            if n > 255 {
                return Err(format!("Too many local variables in function \"{name}()\""));
            }
            resolved.push((inst.op, Some(BigInt::from(n)), None));
        } else if inst.op == OP_PUSHI || inst.op == OP_POPI {
            let a = reserved_addr(&name)
                .or_else(|| globals.get(&name).copied())
                .ok_or_else(|| format!("Unknown variable: {name}"))?;
            resolved.push((inst.op, Some(BigInt::from(a)), None));
        } else if inst.op == OP_PUSHR || inst.op == OP_POPR {
            let f = inst
                .parent_func
                .as_ref()
                .filter(|f| !f.is_empty())
                .ok_or_else(|| format!("Insufficient info for {name}"))?;
            let info = vars
                .get(f)
                .ok_or_else(|| format!("Insufficient info for {name} in {f}()"))?;
            let off = match inst.var_type {
                Some(SymType::FuncArg) => {
                    let i = info
                        .args
                        .iter()
                        .position(|a| *a == name)
                        .ok_or_else(|| format!("Not an arg: {name} in {f}()"))?;
                    i64::try_from(i + 1).unwrap_or(0) * 4
                }
                Some(SymType::FuncLocal) => {
                    let i = info
                        .locals
                        .iter()
                        .position(|a| *a == name)
                        .ok_or_else(|| format!("Not an local: {name} in {f}()"))?;
                    -(i64::try_from(i + 1).unwrap_or(0) * 4)
                }
                _ => return Err(format!("Insufficient info for {name} in {f}()")),
            };
            resolved.push((inst.op, Some(BigInt::from(off)), None));
        } else {
            return Err(format!("Unknown instruction: {}", inst.op.name));
        }
    }

    let mut str_addr: BTreeMap<Vec<u8>, i64> = BTreeMap::new();
    let mut next = addr;
    for s in &strings {
        str_addr.insert(s.clone(), next);
        next += i64::try_from(s.len()).unwrap_or(0);
    }

    let mut out = Vec::new();
    for (op, v, s) in resolved {
        let (op, v) = match s {
            Some(bytes) => (
                OP_PUSHC16,
                Some(BigInt::from(str_addr.get(&bytes).copied().unwrap_or(0))),
            ),
            None => (op, v),
        };
        out.push(op.code);
        if let Some(v) = v {
            out.extend(pack(op, &v)?);
        }
    }
    for s in &strings {
        out.extend_from_slice(s);
    }
    if i64::try_from(out.len()).unwrap_or(i64::MAX) > MAX_BIN_SIZE {
        return Err(format!(
            "Bin size too large!\nThis: {}, Max: {MAX_BIN_SIZE}",
            out.len()
        ));
    }
    Ok((out, globals.len()))
}
