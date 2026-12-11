//! Port of `optimize_ast` in `dsvm_optimizer.py` (DPS-045): dead function
//! removal and constant folding with Python integer semantics.

use std::collections::{BTreeMap, BTreeSet};

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{Signed, ToPrimitive, Zero};

use crate::pyast::*;

/// Folded constants larger than this are rejected rather than computed
/// (Python would compute them, slowly). Documented divergence.
const MAX_BITS: u64 = 1 << 20;

pub fn optimize(module: Vec<Stmt>) -> Result<Vec<Stmt>, String> {
    let defined: BTreeMap<String, &Stmt> = module
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::FunctionDef(n, _, _) => Some((n.clone(), s)),
            _ => None,
        })
        .collect();
    let mut live: BTreeSet<String> = BTreeSet::new();
    let mut work: Vec<&Stmt> = module
        .iter()
        .filter(|s| !matches!(s.kind, StmtKind::FunctionDef(..)))
        .collect();
    while let Some(node) = work.pop() {
        let mut called = Vec::new();
        node.walk_exprs(&mut |e| {
            if let Expr::Call { func, .. } = e
                && let Expr::Name(n) = func.as_ref()
            {
                called.push(n.clone());
            }
        });
        for name in called {
            if let Some(def) = defined.get(&name)
                && live.insert(name)
            {
                work.push(def);
            }
        }
    }
    let mut out = Vec::new();
    for s in module {
        if let StmtKind::FunctionDef(n, _, _) = &s.kind
            && !live.contains(n)
        {
            continue;
        }
        out.push(fold_stmt(s)?);
    }
    Ok(out)
}

fn fold_stmt(s: Stmt) -> Result<Stmt, String> {
    let kind = match s.kind {
        StmtKind::Expr(e) => StmtKind::Expr(fold(e)?),
        StmtKind::Assign(t, v) => {
            let t = t.into_iter().map(fold).collect::<Result<_, _>>()?;
            StmtKind::Assign(t, fold(v)?)
        }
        StmtKind::AugAssign(t, op, v) => StmtKind::AugAssign(fold(t)?, op, fold(v)?),
        StmtKind::If(t, b, o) => StmtKind::If(fold(t)?, fold_body(b)?, fold_body(o)?),
        StmtKind::While(t, b, o) => StmtKind::While(fold(t)?, fold_body(b)?, fold_body(o)?),
        StmtKind::FunctionDef(n, p, b) => StmtKind::FunctionDef(n, p, fold_body(b)?),
        StmtKind::Return(Some(e)) => StmtKind::Return(Some(fold(e)?)),
        other => other,
    };
    Ok(Stmt { line: s.line, kind })
}

fn fold_body(b: Vec<Stmt>) -> Result<Vec<Stmt>, String> {
    b.into_iter().map(fold_stmt).collect()
}

fn int_of(e: &Expr) -> Option<&BigInt> {
    match e {
        Expr::Const(Const::Int(i)) => Some(i),
        _ => None,
    }
}

fn fold(e: Expr) -> Result<Expr, String> {
    Ok(match e {
        Expr::BinOp(l, op, r) => {
            let l = fold(*l)?;
            let r = fold(*r)?;
            if let (Some(a), Some(b)) = (int_of(&l), int_of(&r))
                && let Some(v) = apply_bin(op, a, b)?
            {
                return Ok(Expr::Const(Const::Int(v)));
            }
            Expr::BinOp(Box::new(l), op, Box::new(r))
        }
        Expr::Compare(l, ops, comps) => {
            let l = fold(*l)?;
            let comps: Vec<Expr> = comps.into_iter().map(fold).collect::<Result<_, _>>()?;
            if ops.len() == 1
                && comps.len() == 1
                && let (Some(a), Some(b), Some(op)) =
                    (int_of(&l), comps.first().and_then(int_of), ops.first())
            {
                let v = match op {
                    CmpKind::Eq => Some(a == b),
                    CmpKind::NotEq => Some(a != b),
                    CmpKind::Lt => Some(a < b),
                    CmpKind::LtE => Some(a <= b),
                    CmpKind::Gt => Some(a > b),
                    CmpKind::GtE => Some(a >= b),
                    _ => None,
                };
                if let Some(v) = v {
                    return Ok(Expr::Const(Const::Int(BigInt::from(i32::from(v)))));
                }
            }
            Expr::Compare(Box::new(l), ops, comps)
        }
        Expr::BoolOp(op, values) => {
            let values: Vec<Expr> = values.into_iter().map(fold).collect::<Result<_, _>>()?;
            let consts: Option<Vec<&Const>> = values
                .iter()
                .map(|v| match v {
                    Expr::Const(c) => Some(c),
                    _ => None,
                })
                .collect();
            if let Some(cs) = consts {
                let v = match op {
                    BoolKind::And => cs.iter().all(|c| c.truthy()),
                    BoolKind::Or => cs.iter().any(|c| c.truthy()),
                };
                return Ok(Expr::Const(Const::Int(BigInt::from(i32::from(v)))));
            }
            Expr::BoolOp(op, values)
        }
        Expr::UnaryOp(op, e) => Expr::UnaryOp(op, Box::new(fold(*e)?)),
        Expr::Call {
            func,
            args,
            keywords,
        } => Expr::Call {
            func: Box::new(fold(*func)?),
            args: args.into_iter().map(fold).collect::<Result<_, _>>()?,
            keywords,
        },
        other => other,
    })
}

fn too_big(v: &BigInt) -> bool {
    v.bits() > MAX_BITS
}

/// `_apply_bin_op`. `Ok(None)`: not folded (unsupported op, ZeroDivisionError
/// or OverflowError, all caught by the reference). `Err`: an exception the
/// reference does not catch, so the compile fails.
fn apply_bin(op: BinOpKind, a: &BigInt, b: &BigInt) -> Result<Option<BigInt>, String> {
    let v = match op {
        BinOpKind::Add => a + b,
        BinOpKind::Sub => a - b,
        BinOpKind::Mult => {
            if a.bits() + b.bits() > MAX_BITS {
                return Err("constant too large".into());
            }
            a * b
        }
        BinOpKind::BitOr => a | b,
        BinOpKind::BitXor => a ^ b,
        BinOpKind::BitAnd => a & b,
        BinOpKind::LShift => {
            if b.is_negative() {
                return Err("negative shift count".into());
            }
            let Some(n) = b.to_u64().filter(|n| a.bits() + n <= MAX_BITS) else {
                if a.is_zero() {
                    return Ok(Some(BigInt::zero()));
                }
                return Err("constant too large".into());
            };
            a << n
        }
        BinOpKind::RShift => {
            if b.is_negative() {
                return Err("negative shift count".into());
            }
            match b.to_u64() {
                // Python >> on negative numbers floors (arithmetic shift).
                Some(n) if n < a.bits() + 1 => a >> n,
                _ => {
                    if a.is_negative() {
                        BigInt::from(-1)
                    } else {
                        BigInt::zero()
                    }
                }
            }
        }
        BinOpKind::Pow => {
            if b.is_negative() {
                // Python returns a float; int() truncates toward zero.
                if a.is_zero() {
                    return Ok(None); // ZeroDivisionError
                }
                if *a == BigInt::from(1) {
                    BigInt::from(1)
                } else if *a == BigInt::from(-1) {
                    if b.is_even() {
                        BigInt::from(1)
                    } else {
                        BigInt::from(-1)
                    }
                } else {
                    BigInt::zero()
                }
            } else {
                let Some(e) = b.to_u32() else {
                    if a.is_zero() || a.abs() == BigInt::from(1) {
                        return Ok(Some(if a.is_negative() && b.is_odd() {
                            BigInt::from(-1)
                        } else if a.is_zero() {
                            BigInt::zero()
                        } else {
                            BigInt::from(1)
                        }));
                    }
                    return Err("constant too large".into());
                };
                if a.bits().saturating_mul(u64::from(e)) > MAX_BITS {
                    return Err("constant too large".into());
                }
                num_traits::pow::pow(a.clone(), usize::try_from(e).unwrap_or(0))
            }
        }
        BinOpKind::Div | BinOpKind::FloorDiv => {
            if b.is_zero() {
                return Ok(None);
            }
            match c_style_div(a, b) {
                Some(v) => v,
                None => return Ok(None),
            }
        }
        BinOpKind::Mod => {
            // The reference folds `%` with `int(math.fmod(a, b))`, but
            // dsvm_optimizer.py never imports `math`, so every constant `%`
            // constant raises NameError and the compile fails (DEC-008). The
            // official configurator has the same code, so it fails there too.
            return Err(
                "constant % constant is not supported by the duckyScript compiler; write the result instead"
                    .into(),
            );
        }
        BinOpKind::MatMult => return Ok(None),
    };
    if too_big(&v) {
        return Err("constant too large".into());
    }
    Ok(Some(v))
}

/// Python int -> float, `None` on OverflowError.
fn to_f64(v: &BigInt) -> Option<f64> {
    let f = v.to_f64()?;
    f.is_finite().then_some(f)
}

fn float_to_int(f: f64) -> i128 {
    // `int(float)` truncates toward zero; the values here are small.
    f.trunc() as i128
}

/// `int(a / b)` with Python's correctly rounded int/int true division. Exact
/// when both operands fit in 53 bits (always the case in practice); for larger
/// operands, truncated exact division (documented divergence).
fn c_style_div(a: &BigInt, b: &BigInt) -> Option<BigInt> {
    let limit = BigInt::from(1u64 << 53);
    if a.abs() <= limit && b.abs() <= limit {
        let q = to_f64(a)? / to_f64(b)?;
        return Some(BigInt::from(float_to_int(q)));
    }
    let (q, _) = a.div_rem(b);
    to_f64(&q)?;
    Some(q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pyparse::parse_module;

    fn folded(src: &str) -> Result<Expr, String> {
        let m = optimize(parse_module(src).unwrap())?;
        match &m[0].kind {
            StmtKind::Expr(e) => Ok(e.clone()),
            StmtKind::Assign(_, v) => Ok(v.clone()),
            other => panic!("{other:?}"),
        }
    }

    fn int(v: i64) -> Expr {
        Expr::Const(Const::Int(BigInt::from(v)))
    }

    #[test]
    fn c_style_division_and_modulo() {
        assert_eq!(
            folded("x = -7 / 2").unwrap(),
            Expr::BinOp(
                Box::new(Expr::UnaryOp(UnaryKind::USub, Box::new(int(7)))),
                BinOpKind::Div,
                Box::new(int(2))
            ),
            "unary minus is not folded"
        );
        assert_eq!(folded("x = (0 - 7) / 2").unwrap(), int(-3));
        assert_eq!(folded("x = (0 - 7) // 2").unwrap(), int(-3));
        assert!(
            folded("x = (0 - 7) % 3").is_err(),
            "reference NameError, DEC-008"
        );
        assert!(
            matches!(folded("x = a % 3").unwrap(), Expr::BinOp(..)),
            "only constants fold"
        );
        assert!(
            matches!(folded("x = 1 / 0").unwrap(), Expr::BinOp(..)),
            "left for run time"
        );
    }

    #[test]
    fn python_int_semantics() {
        assert_eq!(folded("x = 2 ** 10").unwrap(), int(1024));
        assert_eq!(folded("x = 2 ** (0 - 1)").unwrap(), int(0));
        assert_eq!(
            folded("x = 1 << 40").unwrap(),
            Expr::Const(Const::Int(BigInt::from(1u64 << 40)))
        );
        assert_eq!(folded("x = (0 - 9) >> 1").unwrap(), int(-5));
        assert!(folded("x = 1 << (0 - 1)").is_err());
        assert_eq!(folded("x = 3 == 3").unwrap(), int(1));
        assert_eq!(folded("x = 1 and 'a' and 2").unwrap(), int(1));
        assert_eq!(folded("x = 0 or None").unwrap(), int(0));
        assert_eq!(folded("x = True + 1").unwrap(), int(2));
    }

    #[test]
    fn dead_functions_removed() {
        let m = optimize(
            parse_module("def a():\n    b()\ndef b():\n    pass\ndef c():\n    pass\na()\n")
                .unwrap(),
        )
        .unwrap();
        let names: Vec<&str> = m
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::FunctionDef(n, _, _) => Some(n.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["a", "b"]);
    }
}
