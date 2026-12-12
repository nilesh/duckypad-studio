//! The Python AST subset the reference compiler walks. Constructs Python
//! accepts but the reference code generator rejects are kept as `Other`, so
//! they fail at the same stage.

use num_bigint::BigInt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOpKind {
    Add,
    Sub,
    Mult,
    MatMult,
    Div,
    FloorDiv,
    Mod,
    Pow,
    LShift,
    RShift,
    BitOr,
    BitXor,
    BitAnd,
}

impl BinOpKind {
    /// Python AST class name, the key of `arith_lookup`.
    pub fn py_name(self) -> &'static str {
        match self {
            BinOpKind::Add => "Add",
            BinOpKind::Sub => "Sub",
            BinOpKind::Mult => "Mult",
            BinOpKind::MatMult => "MatMult",
            BinOpKind::Div => "Div",
            BinOpKind::FloorDiv => "FloorDiv",
            BinOpKind::Mod => "Mod",
            BinOpKind::Pow => "Pow",
            BinOpKind::LShift => "LShift",
            BinOpKind::RShift => "RShift",
            BinOpKind::BitOr => "BitOr",
            BinOpKind::BitXor => "BitXor",
            BinOpKind::BitAnd => "BitAnd",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryKind {
    Invert,
    Not,
    UAdd,
    USub,
}

impl UnaryKind {
    pub fn py_name(self) -> &'static str {
        match self {
            UnaryKind::Invert => "Invert",
            UnaryKind::Not => "Not",
            UnaryKind::UAdd => "UAdd",
            UnaryKind::USub => "USub",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolKind {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpKind {
    Eq,
    NotEq,
    Lt,
    LtE,
    Gt,
    GtE,
    In,
    NotIn,
    Is,
    IsNot,
}

impl CmpKind {
    pub fn py_name(self) -> &'static str {
        match self {
            CmpKind::Eq => "Eq",
            CmpKind::NotEq => "NotEq",
            CmpKind::Lt => "Lt",
            CmpKind::LtE => "LtE",
            CmpKind::Gt => "Gt",
            CmpKind::GtE => "GtE",
            CmpKind::In => "In",
            CmpKind::NotIn => "NotIn",
            CmpKind::Is => "Is",
            CmpKind::IsNot => "IsNot",
        }
    }
}

/// `ast.Constant` values.
#[derive(Debug, Clone, PartialEq)]
pub enum Const {
    /// Python int, and bool (an int subclass).
    Int(BigInt),
    Str(String),
    Float(f64),
    Complex,
    Bytes(usize),
    None,
    Ellipsis,
}

impl Const {
    /// Python truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Const::Int(i) => *i != BigInt::from(0),
            Const::Str(s) => !s.is_empty(),
            Const::Float(f) => *f != 0.0,
            Const::Complex | Const::Ellipsis => true,
            Const::Bytes(n) => *n > 0,
            Const::None => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Name(String),
    Const(Const),
    BinOp(Box<Expr>, BinOpKind, Box<Expr>),
    UnaryOp(UnaryKind, Box<Expr>),
    BoolOp(BoolKind, Vec<Expr>),
    Compare(Box<Expr>, Vec<CmpKind>, Vec<Expr>),
    Call {
        func: Box<Expr>,
        args: Vec<Expr>,
        keywords: usize,
    },
    /// Attribute, subscript, tuple, list, dict, lambda, conditional and so on:
    /// syntax Python accepts and the reference compiler rejects.
    Other(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub line: usize,
    pub kind: StmtKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    Assign(Vec<Expr>, Expr),
    AugAssign(Expr, BinOpKind, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>, Vec<Stmt>),
    FunctionDef(String, Vec<String>, Vec<Stmt>),
    Return(Option<Expr>),
    Pass,
    Break,
    Continue,
    /// global, nonlocal, import, del, for, try and other statements the
    /// reference rejects.
    Other(&'static str),
}

impl Expr {
    /// Visits this expression and every expression inside it (`ast.walk`).
    pub fn walk(&self, f: &mut dyn FnMut(&Expr)) {
        f(self);
        match self {
            Expr::BinOp(l, _, r) => {
                l.walk(f);
                r.walk(f);
            }
            Expr::UnaryOp(_, e) => e.walk(f),
            Expr::BoolOp(_, v) => v.iter().for_each(|e| e.walk(f)),
            Expr::Compare(l, _, c) => {
                l.walk(f);
                c.iter().for_each(|e| e.walk(f));
            }
            Expr::Call { func, args, .. } => {
                func.walk(f);
                args.iter().for_each(|e| e.walk(f));
            }
            Expr::Name(_) | Expr::Const(_) | Expr::Other(_) => {}
        }
    }
}

impl Stmt {
    /// Visits every expression in this statement and nested statements.
    pub fn walk_exprs(&self, f: &mut dyn FnMut(&Expr)) {
        match &self.kind {
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => e.walk(f),
            StmtKind::Assign(t, v) => {
                t.iter().for_each(|e| e.walk(f));
                v.walk(f);
            }
            StmtKind::AugAssign(t, _, v) => {
                t.walk(f);
                v.walk(f);
            }
            StmtKind::If(t, b, o) | StmtKind::While(t, b, o) => {
                t.walk(f);
                b.iter().chain(o.iter()).for_each(|s| s.walk_exprs(f));
            }
            StmtKind::FunctionDef(_, _, b) => b.iter().for_each(|s| s.walk_exprs(f)),
            StmtKind::Return(None)
            | StmtKind::Pass
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Other(_) => {}
        }
    }
}
