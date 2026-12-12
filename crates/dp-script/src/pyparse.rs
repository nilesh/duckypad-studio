//! A parser for the Python subset that `ast.parse` sees in the reference
//! compiler (DPS-042, DPS-043). Precedence and associativity follow the Python
//! grammar, because the reference parses duckyScript expressions with CPython.

use num_bigint::BigInt;
use num_traits::Num;

use crate::pyast::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Line in the joined Python source, from 1.
    pub line: usize,
    pub message: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Name(String),
    Int(BigInt),
    Float(f64),
    Imag,
    Str(String),
    Bytes(usize),
    /// f-string: Python builds a JoinedStr node, which the reference rejects.
    FStr,
    Op(&'static str),
    Newline,
    Indent,
    Dedent,
    End,
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
}

const OPS: &[&str] = &[
    "**=", "//=", ">>=", "<<=", "...", "!=", "%=", "&=", "**", "*=", "+=", "-=", "->", "//", "/=",
    ":=", "<<", "<=", "==", ">=", ">>", "@=", "^=", "|=", "!", "%", "&", "(", ")", "*", "+", ",",
    "-", ".", "/", ":", ";", "<", "=", ">", "@", "[", "]", "^", "{", "|", "}", "~",
];

fn is_id_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_id_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

struct Lexer<'a> {
    src: &'a [char],
    pos: usize,
    line: usize,
    lines: Vec<&'a str>,
}

fn perr(line: usize, msg: impl Into<String>, lines: &[&str]) -> ParseError {
    ParseError {
        line,
        message: msg.into(),
        text: lines
            .get(line.saturating_sub(1))
            .map(|s| (*s).to_string())
            .unwrap_or_default(),
    }
}

fn tokenize(source: &str) -> Result<Vec<Token>, ParseError> {
    let chars: Vec<char> = source.chars().collect();
    let mut lx = Lexer {
        src: &chars,
        pos: 0,
        line: 1,
        lines: source.split('\n').collect(),
    };
    let mut toks = Vec::new();
    let mut indents: Vec<usize> = vec![0];
    let mut depth = 0usize;
    let mut open_lines: Vec<usize> = Vec::new();
    let mut at_line_start = true;
    loop {
        if at_line_start && depth == 0 {
            // Measure indentation; skip blank and comment-only lines.
            let mut col = 0usize;
            let mut p = lx.pos;
            while let Some(&c) = lx.src.get(p) {
                match c {
                    ' ' => col += 1,
                    '\t' => col = (col / 8 + 1) * 8,
                    '\u{c}' => col = 0,
                    _ => break,
                }
                p += 1;
            }
            match lx.src.get(p) {
                None => {
                    lx.pos = p;
                    break;
                }
                Some('\n') | Some('#') | Some('\r') => {
                    // Blank or comment line.
                    while let Some(&c) = lx.src.get(p) {
                        p += 1;
                        if c == '\n' {
                            break;
                        }
                    }
                    lx.pos = p;
                    lx.line += 1;
                    continue;
                }
                Some('\\') if lx.src.get(p + 1) == Some(&'\n') => {}
                _ => {}
            }
            lx.pos = p;
            let cur = indents.last().copied().unwrap_or(0);
            if col > cur {
                indents.push(col);
                toks.push(Token {
                    tok: Tok::Indent,
                    line: lx.line,
                });
            } else {
                while col < indents.last().copied().unwrap_or(0) {
                    indents.pop();
                    toks.push(Token {
                        tok: Tok::Dedent,
                        line: lx.line,
                    });
                }
                if col != indents.last().copied().unwrap_or(0) {
                    return Err(perr(
                        lx.line,
                        "unindent does not match any outer indentation level",
                        &lx.lines,
                    ));
                }
            }
            at_line_start = false;
        }
        let Some(&c) = lx.src.get(lx.pos) else {
            break;
        };
        match c {
            ' ' | '\t' | '\u{c}' | '\r' => {
                lx.pos += 1;
            }
            '#' => {
                while lx.src.get(lx.pos).is_some_and(|&c| c != '\n') {
                    lx.pos += 1;
                }
            }
            '\n' => {
                lx.pos += 1;
                if depth == 0 {
                    toks.push(Token {
                        tok: Tok::Newline,
                        line: lx.line,
                    });
                    at_line_start = true;
                }
                lx.line += 1;
            }
            '\\' => {
                if lx.src.get(lx.pos + 1) == Some(&'\n') {
                    lx.pos += 2;
                    lx.line += 1;
                } else {
                    return Err(perr(
                        lx.line,
                        "unexpected character after line continuation character",
                        &lx.lines,
                    ));
                }
            }
            c if c.is_ascii_digit()
                || (c == '.' && lx.src.get(lx.pos + 1).is_some_and(char::is_ascii_digit)) =>
            {
                let line = lx.line;
                let t = lex_number(&mut lx)?;
                toks.push(Token { tok: t, line });
            }
            c if is_id_start(c) => {
                let start = lx.pos;
                while lx.src.get(lx.pos).is_some_and(|&c| is_id_continue(c)) {
                    lx.pos += 1;
                }
                let word: String = lx.src.get(start..lx.pos).unwrap_or(&[]).iter().collect();
                let next = lx.src.get(lx.pos).copied();
                let lower = word.to_ascii_lowercase();
                let is_prefix = matches!(
                    lower.as_str(),
                    "r" | "u" | "b" | "f" | "br" | "rb" | "fr" | "rf"
                );
                if is_prefix && matches!(next, Some('\'') | Some('"')) {
                    let line = lx.line;
                    let t = lex_string(&mut lx, &lower)?;
                    toks.push(Token { tok: t, line });
                } else {
                    toks.push(Token {
                        tok: Tok::Name(word),
                        line: lx.line,
                    });
                }
            }
            '\'' | '"' => {
                let line = lx.line;
                let t = lex_string(&mut lx, "")?;
                toks.push(Token { tok: t, line });
            }
            _ => {
                let rest: String = lx
                    .src
                    .get(lx.pos..(lx.pos + 3).min(lx.src.len()))
                    .unwrap_or(&[])
                    .iter()
                    .collect();
                let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) else {
                    return Err(perr(lx.line, format!("invalid character '{c}'"), &lx.lines));
                };
                if *op == "!" {
                    return Err(perr(lx.line, "invalid syntax", &lx.lines));
                }
                match *op {
                    "(" | "[" | "{" => {
                        depth += 1;
                        open_lines.push(lx.line);
                    }
                    ")" | "]" | "}" => {
                        if depth == 0 {
                            return Err(perr(lx.line, format!("unmatched '{op}'"), &lx.lines));
                        }
                        depth -= 1;
                        open_lines.pop();
                    }
                    _ => {}
                }
                lx.pos += op.chars().count();
                toks.push(Token {
                    tok: Tok::Op(op),
                    line: lx.line,
                });
            }
        }
    }
    if depth != 0 {
        // Python reports the line of the bracket that was never closed.
        let line = open_lines.last().copied().unwrap_or(lx.line);
        return Err(perr(line, "'(' was never closed", &lx.lines));
    }
    if !matches!(toks.last().map(|t| &t.tok), Some(Tok::Newline) | None) {
        toks.push(Token {
            tok: Tok::Newline,
            line: lx.line,
        });
    }
    while indents.len() > 1 {
        indents.pop();
        toks.push(Token {
            tok: Tok::Dedent,
            line: lx.line,
        });
    }
    toks.push(Token {
        tok: Tok::End,
        line: lx.line,
    });
    Ok(toks)
}

fn lex_number(lx: &mut Lexer<'_>) -> Result<Tok, ParseError> {
    let start = lx.pos;
    let peek = |lx: &Lexer<'_>, o: usize| lx.src.get(lx.pos + o).copied();
    let bad = |lx: &Lexer<'_>| perr(lx.line, "invalid decimal literal", &lx.lines);
    if peek(lx, 0) == Some('0') && matches!(peek(lx, 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B')) {
        let radix = match peek(lx, 1) {
            Some('x' | 'X') => 16,
            Some('o' | 'O') => 8,
            _ => 2,
        };
        lx.pos += 2;
        let ds = lx.pos;
        while peek(lx, 0).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            lx.pos += 1;
        }
        let digits: String = lx.src.get(ds..lx.pos).unwrap_or(&[]).iter().collect();
        if !valid_underscores(digits.trim_start_matches('_')) || digits.is_empty() {
            return Err(bad(lx));
        }
        let clean: String = digits.chars().filter(|&c| c != '_').collect();
        return BigInt::from_str_radix(&clean, radix)
            .map(Tok::Int)
            .map_err(|_| bad(lx));
    }
    let mut is_float = false;
    while peek(lx, 0).is_some_and(|c| c.is_ascii_digit() || c == '_') {
        lx.pos += 1;
    }
    if peek(lx, 0) == Some('.') && !(peek(lx, 1) == Some('.') && peek(lx, 2) == Some('.')) {
        is_float = true;
        lx.pos += 1;
        while peek(lx, 0).is_some_and(|c| c.is_ascii_digit() || c == '_') {
            lx.pos += 1;
        }
    }
    if matches!(peek(lx, 0), Some('e' | 'E')) {
        let save = lx.pos;
        lx.pos += 1;
        if matches!(peek(lx, 0), Some('+' | '-')) {
            lx.pos += 1;
        }
        if peek(lx, 0).is_some_and(|c| c.is_ascii_digit()) {
            is_float = true;
            while peek(lx, 0).is_some_and(|c| c.is_ascii_digit() || c == '_') {
                lx.pos += 1;
            }
        } else {
            lx.pos = save;
        }
    }
    let text: String = lx.src.get(start..lx.pos).unwrap_or(&[]).iter().collect();
    if matches!(peek(lx, 0), Some('j' | 'J')) {
        lx.pos += 1;
        return Ok(Tok::Imag);
    }
    if peek(lx, 0).is_some_and(is_id_start) {
        return Err(bad(lx));
    }
    let clean: String = text.chars().filter(|&c| c != '_').collect();
    if is_float {
        return clean.parse::<f64>().map(Tok::Float).map_err(|_| bad(lx));
    }
    if !valid_underscores(&text) {
        return Err(bad(lx));
    }
    if clean.len() > 1 && clean.starts_with('0') && clean.chars().any(|c| c != '0') {
        return Err(perr(
            lx.line,
            "leading zeros in decimal integer literals are not permitted",
            &lx.lines,
        ));
    }
    BigInt::from_str_radix(&clean, 10)
        .map(Tok::Int)
        .map_err(|_| bad(lx))
}

fn valid_underscores(s: &str) -> bool {
    !s.ends_with('_') && !s.contains("__")
}

fn lex_string(lx: &mut Lexer<'_>, prefix: &str) -> Result<Tok, ParseError> {
    let raw = prefix.contains('r');
    let bytes = prefix.contains('b');
    let fstr = prefix.contains('f');
    let Some(&q) = lx.src.get(lx.pos) else {
        return Err(perr(lx.line, "unterminated string literal", &lx.lines));
    };
    let triple = lx.src.get(lx.pos + 1) == Some(&q) && lx.src.get(lx.pos + 2) == Some(&q);
    lx.pos += if triple { 3 } else { 1 };
    let start_line = lx.line;
    let mut out = String::new();
    loop {
        let Some(&c) = lx.src.get(lx.pos) else {
            return Err(perr(start_line, "unterminated string literal", &lx.lines));
        };
        if c == q {
            if !triple {
                lx.pos += 1;
                break;
            }
            if lx.src.get(lx.pos + 1) == Some(&q) && lx.src.get(lx.pos + 2) == Some(&q) {
                lx.pos += 3;
                break;
            }
        }
        if c == '\n' {
            if !triple {
                return Err(perr(start_line, "unterminated string literal", &lx.lines));
            }
            lx.line += 1;
        }
        if c == '\\' {
            let Some(&n) = lx.src.get(lx.pos + 1) else {
                return Err(perr(start_line, "unterminated string literal", &lx.lines));
            };
            if raw {
                out.push('\\');
                out.push(n);
                if n == '\n' {
                    lx.line += 1;
                }
                lx.pos += 2;
                continue;
            }
            lx.pos += 2;
            match n {
                '\n' => lx.line += 1,
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                'a' => out.push('\u{7}'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'v' => out.push('\u{b}'),
                '0'..='7' => {
                    let mut v = n.to_digit(8).unwrap_or(0);
                    for _ in 0..2 {
                        match lx.src.get(lx.pos).and_then(|c| c.to_digit(8)) {
                            Some(d) => {
                                v = v * 8 + d;
                                lx.pos += 1;
                            }
                            None => break,
                        }
                    }
                    out.push(char::from_u32(v).unwrap_or('\u{fffd}'));
                }
                'x' | 'u' | 'U' if !bytes || n == 'x' => {
                    let len = match n {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let hex: String = lx
                        .src
                        .get(lx.pos..lx.pos + len)
                        .unwrap_or(&[])
                        .iter()
                        .collect();
                    let v = (hex.chars().count() == len)
                        .then(|| u32::from_str_radix(&hex, 16).ok())
                        .flatten()
                        .and_then(char::from_u32)
                        .ok_or_else(|| {
                            perr(start_line, "(unicode error) truncated escape", &lx.lines)
                        })?;
                    lx.pos += len;
                    out.push(v);
                }
                'N' if !bytes => {
                    return Err(perr(
                        start_line,
                        "named unicode escapes are not supported by duckyPad Studio",
                        &lx.lines,
                    ));
                }
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            continue;
        }
        out.push(c);
        lx.pos += 1;
    }
    Ok(if fstr {
        Tok::FStr
    } else if bytes {
        Tok::Bytes(out.chars().count())
    } else {
        Tok::Str(out)
    })
}

struct Parser<'a> {
    toks: Vec<Token>,
    pos: usize,
    lines: Vec<&'a str>,
}

type PResult<T> = Result<T, ParseError>;

impl Parser<'_> {
    fn peek(&self) -> &Tok {
        self.toks.get(self.pos).map_or(&Tok::End, |t| &t.tok)
    }

    fn peek_at(&self, o: usize) -> &Tok {
        self.toks.get(self.pos + o).map_or(&Tok::End, |t| &t.tok)
    }

    fn line(&self) -> usize {
        self.toks.get(self.pos).map_or(0, |t| t.line)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        self.pos += 1;
        t
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Tok::Op(o) if *o == op)
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Tok::Name(n) if n == kw)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn err<T>(&self, msg: impl Into<String>) -> PResult<T> {
        Err(perr(self.line(), msg, &self.lines))
    }

    fn expect_op(&mut self, op: &str) -> PResult<()> {
        if self.eat_op(op) {
            Ok(())
        } else {
            self.err(format!("expected '{op}'"))
        }
    }

    fn file(&mut self) -> PResult<Vec<Stmt>> {
        let mut out = Vec::new();
        while !matches!(self.peek(), Tok::End) {
            if matches!(self.peek(), Tok::Newline) {
                self.pos += 1;
                continue;
            }
            out.extend(self.statement()?);
        }
        Ok(out)
    }

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        // suite: simple_stmts | NEWLINE INDENT statements DEDENT
        if !matches!(self.peek(), Tok::Newline) {
            return self.simple_stmts();
        }
        self.pos += 1;
        if !matches!(self.peek(), Tok::Indent) {
            return self.err("expected an indented block");
        }
        self.pos += 1;
        let mut out = Vec::new();
        while !matches!(self.peek(), Tok::Dedent | Tok::End) {
            out.extend(self.statement()?);
        }
        self.pos += 1;
        Ok(out)
    }

    fn statement(&mut self) -> PResult<Vec<Stmt>> {
        let line = self.line();
        if matches!(self.peek(), Tok::Indent) {
            return self.err("unexpected indent");
        }
        if self.eat_kw("if") {
            return Ok(vec![self.if_rest(line)?]);
        }
        if self.eat_kw("while") {
            let test = self.named_expr()?;
            self.expect_op(":")?;
            let body = self.block()?;
            let orelse = if self.is_kw("else") && matches!(self.peek_at(1), Tok::Op(":")) {
                self.pos += 2;
                self.block()?
            } else {
                Vec::new()
            };
            return Ok(vec![Stmt {
                line,
                kind: StmtKind::While(test, body, orelse),
            }]);
        }
        if self.eat_kw("def") {
            let Tok::Name(name) = self.bump() else {
                return self.err("invalid syntax");
            };
            self.expect_op("(")?;
            let mut params = Vec::new();
            while !self.is_op(")") {
                let Tok::Name(p) = self.bump() else {
                    return self.err("invalid syntax");
                };
                if crate::tables::PY_KEYWORDS.contains(&p.as_str()) {
                    return self.err("invalid syntax");
                }
                if params.contains(&p) {
                    return self.err(format!("duplicate argument '{p}' in function definition"));
                }
                params.push(p);
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op(")")?;
            self.expect_op(":")?;
            let body = self.block()?;
            return Ok(vec![Stmt {
                line,
                kind: StmtKind::FunctionDef(name, params, body),
            }]);
        }
        for kw in ["for", "try", "with", "class", "async", "match"] {
            if self.is_kw(kw) && !(kw == "match" && !self.looks_like_match()) {
                return self.err(format!("'{kw}' statements are not supported"));
            }
        }
        if self.is_op("@") {
            return self.err("decorators are not supported");
        }
        self.simple_stmts()
    }

    fn looks_like_match(&self) -> bool {
        false
    }

    fn if_rest(&mut self, line: usize) -> PResult<Stmt> {
        let test = self.named_expr()?;
        self.expect_op(":")?;
        let body = self.block()?;
        let orelse = if self.is_kw("elif") {
            let l = self.line();
            self.pos += 1;
            vec![self.if_rest(l)?]
        } else if self.is_kw("else") && matches!(self.peek_at(1), Tok::Op(":")) {
            self.pos += 2;
            self.block()?
        } else {
            Vec::new()
        };
        Ok(Stmt {
            line,
            kind: StmtKind::If(test, body, orelse),
        })
    }

    fn simple_stmts(&mut self) -> PResult<Vec<Stmt>> {
        let mut out = vec![self.simple_stmt()?];
        while self.eat_op(";") {
            if matches!(self.peek(), Tok::Newline) {
                break;
            }
            out.push(self.simple_stmt()?);
        }
        if !matches!(self.peek(), Tok::Newline) {
            return self.err("invalid syntax");
        }
        self.pos += 1;
        Ok(out)
    }

    fn simple_stmt(&mut self) -> PResult<Stmt> {
        let line = self.line();
        let kind = if self.eat_kw("pass") {
            StmtKind::Pass
        } else if self.eat_kw("break") {
            StmtKind::Break
        } else if self.eat_kw("continue") {
            StmtKind::Continue
        } else if self.eat_kw("return") {
            if matches!(self.peek(), Tok::Newline) || self.is_op(";") {
                StmtKind::Return(None)
            } else {
                StmtKind::Return(Some(self.star_exprs()?))
            }
        } else if [
            "global", "nonlocal", "del", "import", "from", "assert", "raise", "yield", "type",
        ]
        .iter()
        .any(|k| self.is_kw(k) && !(*k == "type" && !matches!(self.peek_at(1), Tok::Name(_))))
        {
            // Consume to the end of the statement: Python accepts these, the
            // reference code generator rejects them.
            while !matches!(self.peek(), Tok::Newline | Tok::End) && !self.is_op(";") {
                self.pos += 1;
            }
            StmtKind::Other("statement")
        } else {
            let first = self.star_exprs()?;
            if let Some(op) = self.aug_op() {
                self.pos += 1;
                check_target(&first, self)?;
                let value = self.star_exprs()?;
                StmtKind::AugAssign(first, op, value)
            } else if self.is_op("=") {
                let mut targets = vec![first];
                let mut value;
                loop {
                    self.expect_op("=")?;
                    value = self.star_exprs()?;
                    if self.is_op("=") {
                        targets.push(value);
                        continue;
                    }
                    break;
                }
                for t in &targets {
                    check_target(t, self)?;
                }
                StmtKind::Assign(targets, value)
            } else if self.is_op(":") {
                return self.err("annotations are not supported");
            } else {
                StmtKind::Expr(first)
            }
        };
        Ok(Stmt { line, kind })
    }

    fn aug_op(&self) -> Option<BinOpKind> {
        let Tok::Op(o) = self.peek() else { return None };
        Some(match *o {
            "+=" => BinOpKind::Add,
            "-=" => BinOpKind::Sub,
            "*=" => BinOpKind::Mult,
            "@=" => BinOpKind::MatMult,
            "/=" => BinOpKind::Div,
            "//=" => BinOpKind::FloorDiv,
            "%=" => BinOpKind::Mod,
            "**=" => BinOpKind::Pow,
            "<<=" => BinOpKind::LShift,
            ">>=" => BinOpKind::RShift,
            "|=" => BinOpKind::BitOr,
            "^=" => BinOpKind::BitXor,
            "&=" => BinOpKind::BitAnd,
            _ => return None,
        })
    }

    /// star_expressions: a tuple when there is a top-level comma.
    fn star_exprs(&mut self) -> PResult<Expr> {
        let first = self.named_expr()?;
        if self.is_op(",") {
            while self.eat_op(",") {
                if matches!(self.peek(), Tok::Newline | Tok::End)
                    || self.is_op("=")
                    || self.is_op(")")
                    || self.is_op(";")
                {
                    break;
                }
                self.named_expr()?;
            }
            return Ok(Expr::Other("Tuple"));
        }
        Ok(first)
    }

    fn named_expr(&mut self) -> PResult<Expr> {
        if matches!(self.peek(), Tok::Name(_)) && matches!(self.peek_at(1), Tok::Op(":=")) {
            self.pos += 2;
            self.expression()?;
            return Ok(Expr::Other("NamedExpr"));
        }
        if self.is_op("*") {
            self.pos += 1;
            self.bitwise_or()?;
            return Ok(Expr::Other("Starred"));
        }
        self.expression()
    }

    fn expression(&mut self) -> PResult<Expr> {
        if self.eat_kw("lambda") {
            while !self.is_op(":") {
                if matches!(self.peek(), Tok::Newline | Tok::End) {
                    return self.err("invalid syntax");
                }
                self.pos += 1;
            }
            self.pos += 1;
            self.expression()?;
            return Ok(Expr::Other("Lambda"));
        }
        let e = self.disjunction()?;
        if self.eat_kw("if") {
            self.disjunction()?;
            if !self.eat_kw("else") {
                return self.err("expected 'else' after 'if' expression");
            }
            self.expression()?;
            return Ok(Expr::Other("IfExp"));
        }
        Ok(e)
    }

    fn disjunction(&mut self) -> PResult<Expr> {
        let first = self.conjunction()?;
        if !self.is_kw("or") {
            return Ok(first);
        }
        let mut values = vec![first];
        while self.eat_kw("or") {
            values.push(self.conjunction()?);
        }
        Ok(Expr::BoolOp(BoolKind::Or, values))
    }

    fn conjunction(&mut self) -> PResult<Expr> {
        let first = self.inversion()?;
        if !self.is_kw("and") {
            return Ok(first);
        }
        let mut values = vec![first];
        while self.eat_kw("and") {
            values.push(self.inversion()?);
        }
        Ok(Expr::BoolOp(BoolKind::And, values))
    }

    fn inversion(&mut self) -> PResult<Expr> {
        if self.eat_kw("not") {
            let e = self.inversion()?;
            return Ok(Expr::UnaryOp(UnaryKind::Not, Box::new(e)));
        }
        self.comparison()
    }

    fn cmp_op(&mut self) -> Option<CmpKind> {
        let k = match self.peek() {
            Tok::Op("==") => CmpKind::Eq,
            Tok::Op("!=") => CmpKind::NotEq,
            Tok::Op("<") => CmpKind::Lt,
            Tok::Op("<=") => CmpKind::LtE,
            Tok::Op(">") => CmpKind::Gt,
            Tok::Op(">=") => CmpKind::GtE,
            Tok::Name(n) if n == "in" => CmpKind::In,
            Tok::Name(n) if n == "is" => {
                if matches!(self.peek_at(1), Tok::Name(m) if m == "not") {
                    self.pos += 1;
                    CmpKind::IsNot
                } else {
                    CmpKind::Is
                }
            }
            Tok::Name(n) if n == "not" && matches!(self.peek_at(1), Tok::Name(m) if m == "in") => {
                self.pos += 1;
                CmpKind::NotIn
            }
            _ => return None,
        };
        self.pos += 1;
        Some(k)
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let left = self.bitwise_or()?;
        let mut ops = Vec::new();
        let mut comps = Vec::new();
        while let Some(op) = self.cmp_op() {
            ops.push(op);
            comps.push(self.bitwise_or()?);
        }
        if ops.is_empty() {
            Ok(left)
        } else {
            Ok(Expr::Compare(Box::new(left), ops, comps))
        }
    }

    fn binary(
        &mut self,
        next: fn(&mut Self) -> PResult<Expr>,
        ops: &[(&str, BinOpKind)],
    ) -> PResult<Expr> {
        let mut left = next(self)?;
        'outer: loop {
            for (s, k) in ops {
                if self.eat_op(s) {
                    let right = next(self)?;
                    left = Expr::BinOp(Box::new(left), *k, Box::new(right));
                    continue 'outer;
                }
            }
            return Ok(left);
        }
    }

    fn bitwise_or(&mut self) -> PResult<Expr> {
        self.binary(Self::bitwise_xor, &[("|", BinOpKind::BitOr)])
    }

    fn bitwise_xor(&mut self) -> PResult<Expr> {
        self.binary(Self::bitwise_and, &[("^", BinOpKind::BitXor)])
    }

    fn bitwise_and(&mut self) -> PResult<Expr> {
        self.binary(Self::shift, &[("&", BinOpKind::BitAnd)])
    }

    fn shift(&mut self) -> PResult<Expr> {
        self.binary(
            Self::sum,
            &[("<<", BinOpKind::LShift), (">>", BinOpKind::RShift)],
        )
    }

    fn sum(&mut self) -> PResult<Expr> {
        self.binary(Self::term, &[("+", BinOpKind::Add), ("-", BinOpKind::Sub)])
    }

    fn term(&mut self) -> PResult<Expr> {
        self.binary(
            Self::factor,
            &[
                ("*", BinOpKind::Mult),
                ("//", BinOpKind::FloorDiv),
                ("/", BinOpKind::Div),
                ("%", BinOpKind::Mod),
                ("@", BinOpKind::MatMult),
            ],
        )
    }

    fn factor(&mut self) -> PResult<Expr> {
        let op = if self.eat_op("+") {
            UnaryKind::UAdd
        } else if self.eat_op("-") {
            UnaryKind::USub
        } else if self.eat_op("~") {
            UnaryKind::Invert
        } else {
            return self.power();
        };
        let e = self.factor()?;
        Ok(Expr::UnaryOp(op, Box::new(e)))
    }

    fn power(&mut self) -> PResult<Expr> {
        let base = self.primary()?;
        if self.eat_op("**") {
            let exp = self.factor()?;
            return Ok(Expr::BinOp(Box::new(base), BinOpKind::Pow, Box::new(exp)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> PResult<Expr> {
        if self.eat_kw("await") {
            self.primary()?;
            return Ok(Expr::Other("Await"));
        }
        let mut e = self.atom()?;
        loop {
            if self.eat_op("(") {
                let mut args = Vec::new();
                let mut keywords = 0usize;
                let mut other = false;
                while !self.is_op(")") {
                    if self.is_op("*") || self.is_op("**") {
                        self.pos += 1;
                        self.expression()?;
                        other = true;
                    } else if matches!(self.peek(), Tok::Name(_))
                        && matches!(self.peek_at(1), Tok::Op("="))
                    {
                        self.pos += 2;
                        self.expression()?;
                        keywords += 1;
                    } else {
                        let a = self.named_expr()?;
                        if self.is_kw("for") {
                            return self.err("generator expressions are not supported");
                        }
                        if keywords > 0 {
                            return self.err("positional argument follows keyword argument");
                        }
                        args.push(a);
                    }
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect_op(")")?;
                e = if other {
                    Expr::Other("Call with unpacking")
                } else {
                    Expr::Call {
                        func: Box::new(e),
                        args,
                        keywords,
                    }
                };
            } else if self.eat_op("[") {
                self.skip_balanced("]")?;
                e = Expr::Other("Subscript");
            } else if self.eat_op(".") {
                if !matches!(self.bump(), Tok::Name(_)) {
                    return self.err("invalid syntax");
                }
                e = Expr::Other("Attribute");
            } else {
                return Ok(e);
            }
        }
    }

    /// Skips to the matching closing bracket (already inside it).
    fn skip_balanced(&mut self, close: &str) -> PResult<()> {
        let mut depth = 1;
        while depth > 0 {
            match self.bump() {
                Tok::Op(o) if ["(", "[", "{"].contains(&o) => depth += 1,
                Tok::Op(o) if [")", "]", "}"].contains(&o) => {
                    depth -= 1;
                    if depth == 0 && o != close {
                        return self.err("closing bracket does not match");
                    }
                }
                Tok::End => return self.err("unexpected end of input"),
                _ => {}
            }
        }
        Ok(())
    }

    fn atom(&mut self) -> PResult<Expr> {
        let line = self.line();
        match self.bump() {
            Tok::Name(n) => match n.as_str() {
                "True" => Ok(Expr::Const(Const::Int(BigInt::from(1)))),
                "False" => Ok(Expr::Const(Const::Int(BigInt::from(0)))),
                "None" => Ok(Expr::Const(Const::None)),
                kw if crate::tables::PY_KEYWORDS.contains(&kw) => {
                    Err(perr(line, "invalid syntax", &self.lines))
                }
                _ => Ok(Expr::Name(n)),
            },
            Tok::Int(i) => Ok(Expr::Const(Const::Int(i))),
            Tok::Float(f) => Ok(Expr::Const(Const::Float(f))),
            Tok::Imag => Ok(Expr::Const(Const::Complex)),
            Tok::Str(s) => {
                // Implicit concatenation of adjacent literals.
                let mut s = s;
                let mut joined = false;
                loop {
                    match self.peek().clone() {
                        Tok::Str(t) => {
                            s.push_str(&t);
                            self.pos += 1;
                        }
                        Tok::FStr => {
                            self.pos += 1;
                            joined = true;
                        }
                        Tok::Bytes(_) => {
                            return Err(perr(
                                line,
                                "cannot mix bytes and nonbytes literals",
                                &self.lines,
                            ));
                        }
                        _ => break,
                    }
                }
                Ok(if joined {
                    Expr::Other("JoinedStr")
                } else {
                    Expr::Const(Const::Str(s))
                })
            }
            Tok::FStr => {
                while matches!(self.peek(), Tok::Str(_) | Tok::FStr) {
                    self.pos += 1;
                }
                Ok(Expr::Other("JoinedStr"))
            }
            Tok::Bytes(n) => {
                let mut n = n;
                while let Tok::Bytes(m) = self.peek().clone() {
                    n += m;
                    self.pos += 1;
                }
                if matches!(self.peek(), Tok::Str(_) | Tok::FStr) {
                    return Err(perr(
                        line,
                        "cannot mix bytes and nonbytes literals",
                        &self.lines,
                    ));
                }
                Ok(Expr::Const(Const::Bytes(n)))
            }
            Tok::Op("...") => Ok(Expr::Const(Const::Ellipsis)),
            Tok::Op("(") => {
                if self.eat_op(")") {
                    return Ok(Expr::Other("Tuple"));
                }
                let e = self.named_expr()?;
                if self.is_kw("for") {
                    self.skip_balanced(")")?;
                    return Ok(Expr::Other("GeneratorExp"));
                }
                if self.is_op(",") {
                    self.skip_balanced(")")?;
                    return Ok(Expr::Other("Tuple"));
                }
                if self.is_kw("yield") {
                    return self.err("yield is not supported");
                }
                self.expect_op(")")?;
                Ok(e)
            }
            Tok::Op("[") => {
                self.skip_balanced("]")?;
                Ok(Expr::Other("List"))
            }
            Tok::Op("{") => {
                self.skip_balanced("}")?;
                Ok(Expr::Other("Dict"))
            }
            _ => Err(perr(line, "invalid syntax", &self.lines)),
        }
    }
}

fn check_target(e: &Expr, p: &Parser<'_>) -> PResult<()> {
    match e {
        Expr::Name(_) => Ok(()),
        Expr::Other("Tuple" | "List" | "Attribute" | "Subscript" | "Starred") => Ok(()),
        _ => p.err("cannot assign to expression"),
    }
}

/// Parses a whole module (`ast.parse(source, mode="exec")`).
pub fn parse_module(source: &str) -> Result<Vec<Stmt>, ParseError> {
    let toks = tokenize(source)?;
    let mut p = Parser {
        toks,
        pos: 0,
        lines: source.split('\n').collect(),
    };
    p.file()
}

/// `line_has_unconsumed_stack_value` in `dsvm_ds2py.py`: does this single
/// line parse on its own with an expression statement first?
pub fn first_stmt_is_expr(line: &str) -> bool {
    match parse_module(line) {
        Ok(body) => matches!(body.first().map(|s| &s.kind), Some(StmtKind::Expr(_))),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expr(src: &str) -> Expr {
        let m = parse_module(src).unwrap();
        match &m[0].kind {
            StmtKind::Expr(e) => e.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn name(n: &str) -> Box<Expr> {
        Box::new(Expr::Name(n.into()))
    }

    #[test]
    fn python_precedence() {
        // `!a == b` is rewritten to ` not a == b`, which Python reads as not (a == b).
        assert_eq!(
            expr("not a == b"),
            Expr::UnaryOp(
                UnaryKind::Not,
                Box::new(Expr::Compare(
                    name("a"),
                    vec![CmpKind::Eq],
                    vec![Expr::Name("b".into())]
                ))
            )
        );
        // ** is right associative and binds tighter than unary minus on its left.
        assert_eq!(
            expr("-a ** b ** c"),
            Expr::UnaryOp(
                UnaryKind::USub,
                Box::new(Expr::BinOp(
                    name("a"),
                    BinOpKind::Pow,
                    Box::new(Expr::BinOp(name("b"), BinOpKind::Pow, name("c")))
                ))
            )
        );
        // & binds tighter than ==, unlike C.
        assert!(
            matches!(expr("a & 1 == 0"), Expr::Compare(l, _, _) if matches!(*l, Expr::BinOp(_, BinOpKind::BitAnd, _)))
        );
        assert_eq!(
            expr("a or b or c"),
            Expr::BoolOp(
                BoolKind::Or,
                vec![
                    Expr::Name("a".into()),
                    Expr::Name("b".into()),
                    Expr::Name("c".into())
                ]
            )
        );
        assert!(matches!(expr("a < b < c"), Expr::Compare(_, ops, _) if ops.len() == 2));
    }

    #[test]
    fn numbers_and_strings() {
        assert_eq!(expr("0x1F"), Expr::Const(Const::Int(BigInt::from(31))));
        assert_eq!(expr("1_000"), Expr::Const(Const::Int(BigInt::from(1000))));
        assert_eq!(expr("0b101"), Expr::Const(Const::Int(BigInt::from(5))));
        assert!(parse_module("007").is_err());
        assert_eq!(expr("1.5"), Expr::Const(Const::Float(1.5)));
        assert_eq!(expr("'a\\x41\\n'"), Expr::Const(Const::Str("aA\n".into())));
        assert_eq!(expr("'ab' \"cd\""), Expr::Const(Const::Str("abcd".into())));
        assert_eq!(expr("r'\\n'"), Expr::Const(Const::Str("\\n".into())));
        assert_eq!(expr("f'x'"), Expr::Other("JoinedStr"));
        assert_eq!(expr("True"), Expr::Const(Const::Int(BigInt::from(1))));
    }

    #[test]
    fn blocks_and_line_numbers() {
        let m = parse_module("a = 1\nif a:\n    pass\nelif b:\n    x = 2\nelse:\n    pass\nwhile a:\n    break\ndef f(x, y):\n    return x\n").unwrap();
        assert_eq!(m.len(), 4);
        let StmtKind::If(_, _, orelse) = &m[1].kind else {
            panic!()
        };
        assert_eq!(orelse[0].line, 4, "elif is a nested If on its own line");
        assert!(matches!(&m[3].kind, StmtKind::FunctionDef(n, p, _) if n == "f" && p.len() == 2));
    }

    #[test]
    fn statement_checks() {
        assert!(first_stmt_is_expr("DELAY(100)"));
        assert!(first_stmt_is_expr("foo()"));
        assert!(!first_stmt_is_expr("a = 1"));
        assert!(!first_stmt_is_expr("if a:"));
        assert!(!first_stmt_is_expr("DELAY(a, +, 1)"));
        assert!(
            parse_module("a = (1 +\n2)\n").is_ok(),
            "implicit line joining"
        );
        assert!(matches!(
            parse_module("a = b = 1\n").unwrap()[0].kind,
            StmtKind::Assign(ref t, _) if t.len() == 2
        ));
        assert!(parse_module("f() = 1\n").is_err());
        assert!(parse_module("a = 1; b = 2\n").unwrap().len() == 2);
    }
}
