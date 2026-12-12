//! Port of the AST walk in `dsvm_myast.py` and `visit_node` in
//! `dsvm_make_bytecode.py` (DPS-044, DPS-046).

use std::collections::{BTreeMap, BTreeSet};

use num_bigint::BigInt;

use crate::pyast::*;
use crate::tables::{self, *};
use crate::{is_ds_keyword, is_hid_key, keypress_func, reserved_func, str_func};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SymType {
    Global,
    FuncArg,
    FuncLocal,
    Reserved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    None,
    Int(BigInt),
    /// Label, variable or function name, resolved during assembly.
    Name(String),
    /// String literal for PUSHSTR.
    Str(String),
}

#[derive(Debug, Clone)]
pub struct Inst {
    pub op: Op,
    pub payload: Payload,
    pub label: Option<String>,
    pub parent_func: Option<String>,
    pub var_type: Option<SymType>,
}

impl Inst {
    pub fn new(op: Op, payload: Payload) -> Self {
        Inst {
            op,
            payload,
            label: None,
            parent_func: None,
            var_type: None,
        }
    }
}

/// Output of code generation, before assembly.
#[derive(Debug, Clone)]
pub struct Program {
    pub root: Vec<Inst>,
    /// Function name to instructions, in first-emitted order.
    pub funcs: Vec<(String, Vec<Inst>)>,
    /// `func_args_dict`: every function's parameters, in definition order.
    pub params: Vec<(String, Vec<String>)>,
    /// `var_info_set`.
    pub vars: BTreeSet<(String, SymType, Option<String>)>,
}

/// Parameters of every function in the unoptimised module (`symtable`).
pub fn function_params(module: &[Stmt]) -> Vec<(String, Vec<String>)> {
    module
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::FunctionDef(n, p, _) => Some((n.clone(), p.clone())),
            _ => None,
        })
        .collect()
}

type GenResult<T> = Result<T, (i64, String)>;

pub struct Context<'a> {
    user_vars: &'a BTreeMap<Option<String>, Vec<String>>,
    params: Vec<(String, Vec<String>)>,
    lnum_map: &'a dyn Fn(usize) -> Option<i64>,
    prog: Program,
    func_def_name: Option<String>,
    caller_func_name: Option<String>,
    if_destination_label: Option<String>,
    while_start_label: Option<String>,
    while_end_label: Option<String>,
    latest_line: i64,
}

impl<'a> Context<'a> {
    pub fn new(
        user_vars: &'a BTreeMap<Option<String>, Vec<String>>,
        params: Vec<(String, Vec<String>)>,
        lnum_map: &'a dyn Fn(usize) -> Option<i64>,
    ) -> Self {
        Context {
            user_vars,
            prog: Program {
                root: vec![Inst::new(
                    OP_VMVER,
                    Payload::Int(BigInt::from(DSVM_VERSION)),
                )],
                funcs: Vec::new(),
                params: params.clone(),
                vars: BTreeSet::new(),
            },
            params,
            lnum_map,
            func_def_name: None,
            caller_func_name: None,
            if_destination_label: None,
            while_start_label: None,
            while_end_label: None,
            latest_line: 0,
        }
    }

    fn fail<T>(&self, msg: impl Into<String>) -> GenResult<T> {
        Err((self.latest_line, msg.into()))
    }

    fn args_of(&self, func: &str) -> Option<usize> {
        self.params
            .iter()
            .find(|(n, _)| n == func)
            .map(|(_, p)| p.len())
    }

    fn list(&mut self) -> &mut Vec<Inst> {
        match &self.func_def_name {
            None => &mut self.prog.root,
            Some(f) => {
                let idx = match self.prog.funcs.iter().position(|(n, _)| n == f) {
                    Some(i) => i,
                    None => {
                        self.prog.funcs.push((f.clone(), Vec::new()));
                        self.prog.funcs.len() - 1
                    }
                };
                match self.prog.funcs.get_mut(idx) {
                    Some((_, v)) => v,
                    None => &mut self.prog.root,
                }
            }
        }
    }

    fn emit(&mut self, op: Op, payload: Payload) {
        let pf = self.func_def_name.clone();
        let mut i = Inst::new(op, payload);
        i.parent_func = pf;
        self.list().push(i);
    }

    fn emit_label(&mut self, op: Op, label: String) {
        let mut i = Inst::new(op, Payload::None);
        i.label = Some(label);
        self.list().push(i);
    }

    fn label_line(&self, line: Option<i64>) -> String {
        line.map_or_else(|| "None".to_string(), |l| l.to_string())
    }

    pub fn generate(mut self, module: &[Stmt]) -> Result<Program, (i64, String)> {
        for s in module {
            self.func_def_name = None;
            self.caller_func_name = None;
            self.stmt(s)?;
        }
        Ok(self.prog)
    }

    fn stmt(&mut self, s: &Stmt) -> GenResult<()> {
        let orig = (self.lnum_map)(s.line);
        if let Some(l) = orig {
            self.latest_line = l;
        }
        match &s.kind {
            StmtKind::Expr(e) => self.expr(e),
            StmtKind::Assign(targets, value) => {
                self.expr(value)?;
                if targets.len() != 1 {
                    return self.fail("Multiple Assignments");
                }
                match targets.first() {
                    Some(Expr::Name(n)) => self.name(n, true),
                    _ => self.fail("Unknown AST Node"),
                }
            }
            StmtKind::AugAssign(target, op, value) => {
                self.expr(value)?;
                let Expr::Name(n) = target else {
                    return self.fail("Unknown AST Node");
                };
                self.name(n, false)?;
                self.arith(op.py_name())?;
                self.name(n, true)
            }
            StmtKind::FunctionDef(name, _, body) => {
                let Some(argc) = self.args_of(name) else {
                    return self.fail("Invalid args");
                };
                if argc > usize::try_from(DSVM_FUNC_ARG_MAX_SIZE).unwrap_or(255) {
                    return self.fail("Too many args");
                }
                self.func_def_name = Some(name.clone());
                self.emit_label(OP_NOP, format!("func_{name}"));
                self.emit(OP_ALLOC, Payload::Name(name.clone()));
                for st in body {
                    self.stmt(st)?;
                }
                let last_is_ret = self.list().last().is_some_and(|i| i.op == OP_RET);
                if !last_is_ret {
                    self.emit(OP_PUSH0, Payload::None);
                    self.emit(OP_RET, Payload::Int(BigInt::from(argc)));
                }
                Ok(())
            }
            StmtKind::Return(value) => {
                match value {
                    None => self.emit(OP_PUSH0, Payload::None),
                    Some(e) => self.expr(e)?,
                }
                let Some(argc) = self.func_def_name.as_deref().and_then(|f| self.args_of(f)) else {
                    return self.fail("Invalid arg count");
                };
                self.emit(OP_RET, Payload::Int(BigInt::from(argc)));
                Ok(())
            }
            StmtKind::If(test, body, orelse) => {
                let n = self.label_line(orig);
                let end = format!("If_end@{n}");
                let skip = if orelse.is_empty() {
                    end.clone()
                } else {
                    format!("If_skip@{n}")
                };
                self.if_destination_label = Some(skip.clone());
                self.expr(test)?;
                let dest = self.if_destination_label.clone().unwrap_or_default();
                self.emit(OP_BRZ, Payload::Name(dest));
                for st in body {
                    self.stmt(st)?;
                }
                if !orelse.is_empty() {
                    self.emit(OP_JMP, Payload::Name(end.clone()));
                    self.emit_label(OP_NOP, skip);
                    for st in orelse {
                        self.stmt(st)?;
                    }
                }
                self.emit_label(OP_NOP, end);
                Ok(())
            }
            StmtKind::While(test, body, _orelse) => {
                let n = self.label_line(orig);
                let start = format!("While_start@{n}");
                let end = format!("While_end@{n}");
                self.emit_label(OP_NOP, start.clone());
                self.expr(test)?;
                self.while_start_label = Some(start.clone());
                self.while_end_label = Some(end.clone());
                self.emit(OP_BRZ, Payload::Name(end.clone()));
                for st in body {
                    self.stmt(st)?;
                }
                self.emit(OP_JMP, Payload::Name(start));
                self.emit_label(OP_NOP, end);
                Ok(())
            }
            StmtKind::Pass => {
                self.emit(OP_NOP, Payload::None);
                Ok(())
            }
            StmtKind::Break => match self.while_end_label.clone() {
                Some(l) => {
                    self.emit(OP_JMP, Payload::Name(l));
                    Ok(())
                }
                None => self.fail("'while_end_label'"),
            },
            StmtKind::Continue => match self.while_start_label.clone() {
                Some(l) => {
                    self.emit(OP_JMP, Payload::Name(l));
                    Ok(())
                }
                None => self.fail("'while_start_label'"),
            },
            StmtKind::Other(what) => self.fail(format!("Unsupported: {what}")),
        }
    }

    fn arith(&mut self, py_name: &str) -> GenResult<()> {
        match tables::ARITH_LOOKUP.iter().find(|(k, _)| *k == py_name) {
            Some((_, op)) => {
                self.emit(*op, Payload::None);
                Ok(())
            }
            None => self.fail(format!("Unsupported Operation: {py_name}")),
        }
    }

    fn expr(&mut self, e: &Expr) -> GenResult<()> {
        match e {
            Expr::Name(n) => self.name(n, false),
            Expr::Const(c) => self.constant(c),
            Expr::BinOp(l, op, r) => {
                self.expr(r)?;
                self.expr(l)?;
                self.arith(op.py_name())
            }
            Expr::BoolOp(op, values) => {
                for v in values.iter().rev() {
                    self.expr(v)?;
                }
                let name = match op {
                    BoolKind::And => "And",
                    BoolKind::Or => "Or",
                };
                for _ in 1..values.len() {
                    self.arith(name)?;
                }
                Ok(())
            }
            Expr::UnaryOp(op, operand) => {
                self.expr(operand)?;
                self.arith(op.py_name())
            }
            Expr::Compare(left, ops, comps) => {
                if ops.len() > 1 || comps.len() > 1 {
                    return self.fail("Multiple Comparators");
                }
                if let Some(c) = comps.first() {
                    self.expr(c)?;
                }
                self.expr(left)?;
                match ops.first() {
                    Some(op) => self.arith(op.py_name()),
                    None => self.fail("Unknown AST Node"),
                }
            }
            Expr::Call {
                func,
                args,
                keywords,
            } => {
                let Expr::Name(name) = func.as_ref() else {
                    return self.fail("'func' has no attribute 'id'");
                };
                if *keywords != 0 {
                    return self.fail("Invalid arguments");
                }
                let callee = match reserved_func(name) {
                    Some((_, _, n, _)) => Some(*n),
                    None => self.args_of(name),
                };
                let Some(callee) = callee else {
                    return self.fail(format!("Function {name}() not found"));
                };
                if callee != args.len() {
                    return self.fail("Wrong number of arguments");
                }
                self.caller_func_name = Some(name.clone());
                for a in args.iter().rev() {
                    self.expr(a)?;
                }
                match reserved_func(name) {
                    Some((_, op, _, has_ret)) => {
                        if *op == OP_HCF {
                            // Assembled as an error, like the reference ("I'm on fire!").
                        }
                        self.emit(*op, Payload::None);
                        if !*has_ret {
                            self.emit(OP_PUSH0, Payload::None);
                        }
                    }
                    None => self.emit(OP_CALL, Payload::Name(format!("func_{name}"))),
                }
                Ok(())
            }
            Expr::Other(what) => self.fail(format!("Unknown AST Node: {what}")),
        }
    }

    fn constant(&mut self, c: &Const) -> GenResult<()> {
        let caller = self.caller_func_name.clone().unwrap_or_default();
        match c {
            Const::Str(s) if str_func(&caller).is_some() => {
                self.emit(OP_PUSHSTR, Payload::Str(s.clone()));
                Ok(())
            }
            Const::Str(s) if keypress_func(&caller).is_some() => {
                let v =
                    key_value(s).ok_or_else(|| (self.latest_line, format!("Invalid Key: {s}")))?;
                let mut i = Inst::new(OP_PUSHC16, Payload::Int(BigInt::from(v)));
                i.parent_func = self.func_def_name.clone();
                self.list().push(i);
                Ok(())
            }
            Const::Int(v) => {
                self.push_const(v);
                Ok(())
            }
            Const::Str(s) => {
                let mut cs = s.chars();
                match (cs.next(), cs.next()) {
                    (Some(ch), None) if u32::from(ch) <= 0xFF => {
                        self.push_const(&BigInt::from(u32::from(ch)));
                        Ok(())
                    }
                    _ => self.fail(format!("Unsupported Constant: {s}")),
                }
            }
            other => self.fail(format!("Unsupported Constant: {other:?}")),
        }
    }

    /// `make_instruction_pushc`: `value & 0xFFFFFFFF`, smallest PUSHC.
    fn push_const(&mut self, v: &BigInt) {
        let masked: BigInt = v & BigInt::from(0xFFFF_FFFFu64);
        let op = if masked > BigInt::from(0xFFFF) {
            OP_PUSHC32
        } else if masked > BigInt::from(0xFF) {
            OP_PUSHC16
        } else {
            OP_PUSHC8
        };
        self.list().push(Inst::new(op, Payload::Int(masked)));
    }

    fn classify(&self, name: &str) -> GenResult<SymType> {
        if is_ds_keyword(name) {
            return self.fail(format!("Invalid Variable Name: \"{name}\""));
        }
        if crate::is_reserved_var(name) {
            return Ok(SymType::Reserved);
        }
        if let Some(f) = &self.func_def_name {
            let params = self
                .params
                .iter()
                .find(|(n, _)| n == f)
                .map(|(_, p)| p.as_slice())
                .unwrap_or(&[]);
            let locals = self.user_vars.get(&Some(f.clone()));
            let is_local = locals.is_some_and(|l| l.iter().any(|v| v == name));
            let is_param = params.iter().any(|p| p == name);
            if is_param && is_local {
                return self.fail(format!("Variable \"{name}\" cannot be both arg and local"));
            }
            if is_param {
                return Ok(SymType::FuncArg);
            }
            if is_local {
                return Ok(SymType::FuncLocal);
            }
        }
        if self
            .user_vars
            .get(&None)
            .is_some_and(|g| g.iter().any(|v| v == name))
        {
            return Ok(SymType::Global);
        }
        let in_func = self
            .func_def_name
            .as_ref()
            .map(|f| format!(" in function \"{f}()\""))
            .unwrap_or_default();
        self.fail(format!("Unknown symbol \"{name}\"{in_func}"))
    }

    fn name(&mut self, name: &str, store: bool) -> GenResult<()> {
        let t = self.classify(name)?;
        let parent = match t {
            SymType::Global | SymType::Reserved => None,
            _ => self.func_def_name.clone(),
        };
        self.prog.vars.insert((name.to_string(), t, parent));
        let rel = matches!(t, SymType::FuncArg | SymType::FuncLocal);
        let op = match (store, rel) {
            (true, true) => OP_POPR,
            (true, false) => OP_POPI,
            (false, true) => OP_PUSHR,
            (false, false) => OP_PUSHI,
        };
        let mut i = Inst::new(op, Payload::Name(name.to_string()));
        i.parent_func = self.func_def_name.clone();
        i.var_type = Some(t);
        self.list().push(i);
        Ok(())
    }
}

/// `get_key_combined_value`.
fn key_value(key: &str) -> Option<i64> {
    let (code, typ) = if is_hid_key(key) {
        tables::HID_KEYS
            .iter()
            .find(|(k, _, _)| *k == key)
            .map(|(_, c, t)| (*c, *t))?
    } else {
        let mut cs = key.chars();
        match (cs.next(), cs.next()) {
            (Some(ch), None) => (i64::from(u32::from(ch)), KEY_TYPE_CHAR),
            _ => return None,
        }
    };
    // Python `%` with a positive modulus is never negative.
    Some(((typ.rem_euclid(0xff)) << 8) | code.rem_euclid(0xff))
}
