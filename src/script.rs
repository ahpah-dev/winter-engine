//! WinterScript (.ws) — minimalist pure-Rust scripting language & VM for 2D/3D gameplay.
use crate::math::{Color, Vec3};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptDiagnostic {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Nil,
    Bool(bool),
    Num(f64),
    Str(String),
    Vec3(Vec3),
    Color(Color),
    List(Vec<Val>),
}

impl Val {
    pub fn as_num(&self) -> f64 {
        match self {
            Val::Num(n) => *n,
            Val::Bool(b) => if *b { 1.0 } else { 0.0 },
            _ => 0.0,
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Val::Nil => false,
            Val::Bool(b) => *b,
            Val::Num(n) => *n != 0.0,
            Val::Str(s) => !s.is_empty(),
            Val::List(l) => !l.is_empty(),
            _ => true,
        }
    }

    pub fn as_vec3(&self) -> Vec3 {
        match self {
            Val::Vec3(v) => *v,
            Val::List(l) => Vec3::new(
                l.first().map(|v| v.as_num() as f32).unwrap_or(0.0),
                l.get(1).map(|v| v.as_num() as f32).unwrap_or(0.0),
                l.get(2).map(|v| v.as_num() as f32).unwrap_or(0.0),
            ),
            _ => Vec3::ZERO,
        }
    }

    pub fn display_str(&self) -> String {
        match self {
            Val::Nil => "nil".into(),
            Val::Bool(b) => b.to_string(),
            Val::Num(n) => {
                if (n.fract()).abs() < 1e-6 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n:.3}")
                }
            }
            Val::Str(s) => s.clone(),
            Val::Vec3(v) => format!("vec3({:.2}, {:.2}, {:.2})", v.x, v.y, v.z),
            Val::Color(c) => c.to_hex(),
            Val::List(l) => {
                let parts: Vec<String> = l.iter().map(Val::display_str).collect();
                format!("[{}]", parts.join(", "))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum TokKind {
    Ident(String),
    Num(f64),
    Str(String),
    Let,
    Fn,
    If,
    Else,
    While,
    For,
    In,
    Return,
    Break,
    Continue,
    True,
    False,
    Nil,
    And,
    Or,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    DotDot,
    Semi,
    Eq,
    EqEq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusEq,
    MinusEq,
    Bang,
    Eof,
}

#[derive(Clone, Debug)]
struct Tok {
    kind: TokKind,
    line: usize,
    col: usize,
}

fn lex(src: &str) -> Result<Vec<Tok>, ScriptDiagnostic> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut out = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if ch.is_whitespace() {
            i += 1;
            col += 1;
            continue;
        }
        // Comments: // or #
        if (ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/') || ch == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        let start_col = col;
        if ch == '"' || ch == '\'' {
            let quote = ch;
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let c = chars[i];
                if c == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    match next {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        '\'' => s.push('\''),
                        other => s.push(other),
                    }
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == quote {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                s.push(c);
                i += 1;
            }
            if !closed {
                return Err(ScriptDiagnostic { line, col: start_col, message: "unterminated string literal".into() });
            }
            out.push(Tok { kind: TokKind::Str(s), line, col: start_col });
            continue;
        }

        if ch.is_ascii_digit() {
            let start = i;
            let mut has_dot = false;
            while i < chars.len() {
                let c = chars[i];
                if c.is_ascii_digit() {
                    i += 1;
                    col += 1;
                } else if c == '.' && !has_dot && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    has_dot = true;
                    i += 1;
                    col += 1;
                } else {
                    break;
                }
            }
            let num_str: String = chars[start..i].iter().collect();
            let val: f64 = num_str.parse().map_err(|_| ScriptDiagnostic {
                line,
                col: start_col,
                message: format!("invalid number literal `{num_str}`"),
            })?;
            out.push(Tok { kind: TokKind::Num(val), line, col: start_col });
            continue;
        }

        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
                col += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let kind = match ident.as_str() {
                "let" | "var" => TokKind::Let,
                "fn" | "func" => TokKind::Fn,
                "if" => TokKind::If,
                "else" => TokKind::Else,
                "while" => TokKind::While,
                "for" => TokKind::For,
                "in" => TokKind::In,
                "return" => TokKind::Return,
                "break" => TokKind::Break,
                "continue" => TokKind::Continue,
                "true" => TokKind::True,
                "false" => TokKind::False,
                "nil" | "null" => TokKind::Nil,
                "and" => TokKind::And,
                "or" => TokKind::Or,
                _ => TokKind::Ident(ident),
            };
            out.push(Tok { kind, line, col: start_col });
            continue;
        }

        let two = if i + 1 < chars.len() { Some((ch, chars[i + 1])) } else { None };
        let kind = match two {
            Some(('=', '=')) => { i += 2; col += 2; TokKind::EqEq }
            Some(('!', '=')) => { i += 2; col += 2; TokKind::Neq }
            Some(('<', '=')) => { i += 2; col += 2; TokKind::Le }
            Some(('>', '=')) => { i += 2; col += 2; TokKind::Ge }
            Some(('+', '=')) => { i += 2; col += 2; TokKind::PlusEq }
            Some(('-', '=')) => { i += 2; col += 2; TokKind::MinusEq }
            Some(('&', '&')) => { i += 2; col += 2; TokKind::And }
            Some(('|', '|')) => { i += 2; col += 2; TokKind::Or }
            Some(('.', '.')) => { i += 2; col += 2; TokKind::DotDot }
            _ => {
                i += 1;
                col += 1;
                match ch {
                    '(' => TokKind::LParen,
                    ')' => TokKind::RParen,
                    '{' => TokKind::LBrace,
                    '}' => TokKind::RBrace,
                    '[' => TokKind::LBracket,
                    ']' => TokKind::RBracket,
                    ',' => TokKind::Comma,
                    '.' => TokKind::Dot,
                    ';' => TokKind::Semi,
                    '=' => TokKind::Eq,
                    '<' => TokKind::Lt,
                    '>' => TokKind::Gt,
                    '+' => TokKind::Plus,
                    '-' => TokKind::Minus,
                    '*' => TokKind::Star,
                    '/' => TokKind::Slash,
                    '%' => TokKind::Percent,
                    '!' => TokKind::Bang,
                    other => {
                        return Err(ScriptDiagnostic {
                            line,
                            col: start_col,
                            message: format!("unexpected character `{other}`"),
                        });
                    }
                }
            }
        };
        out.push(Tok { kind, line, col: start_col });
    }
    out.push(Tok { kind: TokKind::Eof, line, col });
    Ok(out)
}

#[derive(Clone, Debug)]
pub enum Expr {
    Lit(Val),
    Var(String),
    List(Vec<Expr>),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Clone, Copy, Debug)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let(String, Expr),
    Assign(String, Expr),
    AddAssign(String, Expr),
    SubAssign(String, Expr),
    FieldAssign(String, String, Expr),
    Expr(Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    ForRange(String, Expr, Expr, Vec<Stmt>),
    Return(Option<Expr>),
    Break,
    Continue,
}

#[derive(Clone, Debug)]
pub struct FnDef {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub globals: Vec<(String, Expr)>,
    pub functions: HashMap<String, FnDef>,
    pub top_stmts: Vec<Stmt>,
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.pos).unwrap_or_else(|| self.toks.last().unwrap())
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, ScriptDiagnostic> {
        let t = self.peek();
        Err(ScriptDiagnostic { line: t.line, col: t.col, message: msg.into() })
    }

    fn expect(&mut self, kind: &TokKind, what: &str) -> Result<(), ScriptDiagnostic> {
        if &self.peek().kind == kind {
            self.next();
            Ok(())
        } else {
            self.err(format!("expected {what}"))
        }
    }

    fn skip_semis(&mut self) {
        while self.peek().kind == TokKind::Semi {
            self.next();
        }
    }

    fn parse_program(&mut self) -> Result<Program, ScriptDiagnostic> {
        let mut prog = Program::default();
        self.skip_semis();
        while self.peek().kind != TokKind::Eof {
            if self.peek().kind == TokKind::Fn {
                let f = self.parse_fn()?;
                prog.functions.insert(f.name.clone(), f);
            } else if self.peek().kind == TokKind::Let {
                let st = self.parse_stmt()?;
                if let Stmt::Let(name, expr) = st {
                    prog.globals.push((name, expr));
                }
            } else {
                let st = self.parse_stmt()?;
                prog.top_stmts.push(st);
            }
            self.skip_semis();
        }
        Ok(prog)
    }

    fn parse_fn(&mut self) -> Result<FnDef, ScriptDiagnostic> {
        self.expect(&TokKind::Fn, "`fn`")?;
        let name = match self.next().kind {
            TokKind::Ident(s) => s,
            _ => return self.err("expected function name"),
        };
        self.expect(&TokKind::LParen, "`(`")?;
        let mut params = Vec::new();
        while self.peek().kind != TokKind::RParen {
            match self.next().kind {
                TokKind::Ident(p) => params.push(p),
                _ => return self.err("expected parameter name"),
            }
            if self.peek().kind == TokKind::Comma {
                self.next();
            } else {
                break;
            }
        }
        self.expect(&TokKind::RParen, "`)`")?;
        let body = self.parse_block()?;
        Ok(FnDef { name, params, body })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, ScriptDiagnostic> {
        self.expect(&TokKind::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        self.skip_semis();
        while self.peek().kind != TokKind::RBrace {
            if self.peek().kind == TokKind::Eof {
                return self.err("unclosed `{` block");
            }
            stmts.push(self.parse_stmt()?);
            self.skip_semis();
        }
        self.next();
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ScriptDiagnostic> {
        match &self.peek().kind {
            TokKind::Let => {
                self.next();
                let name = match self.next().kind {
                    TokKind::Ident(s) => s,
                    _ => return self.err("expected variable name after `let`"),
                };
                self.expect(&TokKind::Eq, "`=`")?;
                let expr = self.parse_expr()?;
                Ok(Stmt::Let(name, expr))
            }
            TokKind::If => {
                self.next();
                let cond = self.parse_expr()?;
                let then_b = self.parse_block()?;
                let else_b = if self.peek().kind == TokKind::Else {
                    self.next();
                    if self.peek().kind == TokKind::If {
                        vec![self.parse_stmt()?]
                    } else {
                        self.parse_block()?
                    }
                } else {
                    Vec::new()
                };
                Ok(Stmt::If(cond, then_b, else_b))
            }
            TokKind::While => {
                self.next();
                let cond = self.parse_expr()?;
                let body = self.parse_block()?;
                Ok(Stmt::While(cond, body))
            }
            TokKind::For => {
                self.next();
                let var = match self.next().kind {
                    TokKind::Ident(s) => s,
                    _ => return self.err("expected loop variable name"),
                };
                self.expect(&TokKind::In, "`in`")?;
                let start = self.parse_expr()?;
                self.expect(&TokKind::DotDot, "`..`")?;
                let end = self.parse_expr()?;
                let body = self.parse_block()?;
                Ok(Stmt::ForRange(var, start, end, body))
            }
            TokKind::Return => {
                self.next();
                if matches!(self.peek().kind, TokKind::RBrace | TokKind::Semi | TokKind::Eof) {
                    Ok(Stmt::Return(None))
                } else {
                    Ok(Stmt::Return(Some(self.parse_expr()?)))
                }
            }
            TokKind::Break => {
                self.next();
                Ok(Stmt::Break)
            }
            TokKind::Continue => {
                self.next();
                Ok(Stmt::Continue)
            }
            TokKind::Ident(_) => {
                let saved = self.pos;
                if let TokKind::Ident(name) = self.next().kind {
                    if self.peek().kind == TokKind::Dot {
                        self.next();
                        if let TokKind::Ident(field) = self.next().kind {
                            if self.peek().kind == TokKind::Eq {
                                self.next();
                                let rhs = self.parse_expr()?;
                                return Ok(Stmt::FieldAssign(name, field, rhs));
                            }
                        }
                    } else if self.peek().kind == TokKind::Eq {
                        self.next();
                        let rhs = self.parse_expr()?;
                        return Ok(Stmt::Assign(name, rhs));
                    } else if self.peek().kind == TokKind::PlusEq {
                        self.next();
                        let rhs = self.parse_expr()?;
                        return Ok(Stmt::AddAssign(name, rhs));
                    } else if self.peek().kind == TokKind::MinusEq {
                        self.next();
                        let rhs = self.parse_expr()?;
                        return Ok(Stmt::SubAssign(name, rhs));
                    }
                }
                self.pos = saved;
                Ok(Stmt::Expr(self.parse_expr()?))
            }
            _ => Ok(Stmt::Expr(self.parse_expr()?)),
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, ScriptDiagnostic> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut lhs = self.parse_and()?;
        while self.peek().kind == TokKind::Or {
            self.next();
            let rhs = self.parse_and()?;
            lhs = Expr::Binary(BinOp::Or, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut lhs = self.parse_eq()?;
        while self.peek().kind == TokKind::And {
            self.next();
            let rhs = self.parse_eq()?;
            lhs = Expr::Binary(BinOp::And, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_eq(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut lhs = self.parse_cmp()?;
        loop {
            let op = match self.peek().kind {
                TokKind::EqEq => BinOp::Eq,
                TokKind::Neq => BinOp::Neq,
                _ => break,
            };
            self.next();
            let rhs = self.parse_cmp()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Lt => BinOp::Lt,
                TokKind::Le => BinOp::Le,
                TokKind::Gt => BinOp::Gt,
                TokKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.next();
            let rhs = self.parse_add()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Plus => BinOp::Add,
                TokKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.next();
            let rhs = self.parse_mul()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Star => BinOp::Mul,
                TokKind::Slash => BinOp::Div,
                TokKind::Percent => BinOp::Rem,
                _ => break,
            };
            self.next();
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, ScriptDiagnostic> {
        match self.peek().kind {
            TokKind::Minus => {
                self.next();
                Ok(Expr::Unary(UnaryOp::Neg, Box::new(self.parse_unary()?)))
            }
            TokKind::Bang => {
                self.next();
                Ok(Expr::Unary(UnaryOp::Not, Box::new(self.parse_unary()?)))
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.peek().kind == TokKind::Dot {
                self.next();
                let field = match self.next().kind {
                    TokKind::Ident(s) => s,
                    _ => return self.err("expected field name after `.`"),
                };
                expr = Expr::Field(Box::new(expr), field);
            } else if self.peek().kind == TokKind::LBracket {
                self.next();
                let idx = self.parse_expr()?;
                self.expect(&TokKind::RBracket, "`]`")?;
                expr = Expr::Index(Box::new(expr), Box::new(idx));
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ScriptDiagnostic> {
        let t = self.next();
        match t.kind {
            TokKind::Num(n) => Ok(Expr::Lit(Val::Num(n))),
            TokKind::Str(s) => Ok(Expr::Lit(Val::Str(s))),
            TokKind::True => Ok(Expr::Lit(Val::Bool(true))),
            TokKind::False => Ok(Expr::Lit(Val::Bool(false))),
            TokKind::Nil => Ok(Expr::Lit(Val::Nil)),
            TokKind::LParen => {
                let e = self.parse_expr()?;
                self.expect(&TokKind::RParen, "`)`")?;
                Ok(e)
            }
            TokKind::LBracket => {
                let mut items = Vec::new();
                while self.peek().kind != TokKind::RBracket {
                    items.push(self.parse_expr()?);
                    if self.peek().kind == TokKind::Comma {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.expect(&TokKind::RBracket, "`]`")?;
                Ok(Expr::List(items))
            }
            TokKind::Ident(name) => {
                if self.peek().kind == TokKind::LParen {
                    self.next();
                    let mut args = Vec::new();
                    while self.peek().kind != TokKind::RParen {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokKind::Comma {
                            self.next();
                        } else {
                            break;
                        }
                    }
                    self.expect(&TokKind::RParen, "`)`")?;
                    Ok(Expr::Call(name, args))
                } else {
                    Ok(Expr::Var(name))
                }
            }
            _ => Err(ScriptDiagnostic {
                line: t.line,
                col: t.col,
                message: format!("unexpected token {:?}", t.kind),
            }),
        }
    }
}

pub fn compile_script(src: &str) -> Result<Program, ScriptDiagnostic> {
    let toks = lex(src)?;
    let mut p = Parser { toks, pos: 0 };
    p.parse_program()
}

pub trait EngineHost {
    fn self_id(&self) -> &str;
    fn call_builtin(&mut self, name: &str, args: Vec<Val>) -> Result<Val, String>;
}

pub struct VmState {
    pub globals: HashMap<String, Val>,
}

impl VmState {
    pub fn new() -> Self {
        Self { globals: HashMap::new() }
    }
}

enum Flow {
    None,
    Return(Val),
    Break,
    Continue,
}

pub fn init_vm(prog: &Program, vm: &mut VmState, host: &mut dyn EngineHost) -> Result<(), String> {
    let mut env = HashMap::new();
    for (k, expr) in &prog.globals {
        let v = eval_expr(expr, prog, vm, &mut env, host)?;
        vm.globals.insert(k.clone(), v);
    }
    let _ = exec_stmts(&prog.top_stmts, prog, vm, &mut env, host)?;
    Ok(())
}

pub fn call_fn(
    prog: &Program,
    fn_name: &str,
    args: Vec<Val>,
    vm: &mut VmState,
    host: &mut dyn EngineHost,
) -> Result<Val, String> {
    let Some(f) = prog.functions.get(fn_name) else {
        return Ok(Val::Nil);
    };
    let mut env = HashMap::new();
    for (i, p) in f.params.iter().enumerate() {
        env.insert(p.clone(), args.get(i).cloned().unwrap_or(Val::Nil));
    }
    match exec_stmts(&f.body, prog, vm, &mut env, host)? {
        Flow::Return(v) => Ok(v),
        _ => Ok(Val::Nil),
    }
}

fn exec_stmts(
    stmts: &[Stmt],
    prog: &Program,
    vm: &mut VmState,
    env: &mut HashMap<String, Val>,
    host: &mut dyn EngineHost,
) -> Result<Flow, String> {
    for st in stmts {
        match st {
            Stmt::Let(k, e) => {
                let v = eval_expr(e, prog, vm, env, host)?;
                env.insert(k.clone(), v);
            }
            Stmt::Assign(k, e) => {
                let v = eval_expr(e, prog, vm, env, host)?;
                if env.contains_key(k) {
                    env.insert(k.clone(), v);
                } else {
                    vm.globals.insert(k.clone(), v);
                }
            }
            Stmt::AddAssign(k, e) => {
                let rhs = eval_expr(e, prog, vm, env, host)?;
                let cur = lookup_var(k, vm, env);
                let new_v = bin_op(BinOp::Add, cur, rhs)?;
                if env.contains_key(k) {
                    env.insert(k.clone(), new_v);
                } else {
                    vm.globals.insert(k.clone(), new_v);
                }
            }
            Stmt::SubAssign(k, e) => {
                let rhs = eval_expr(e, prog, vm, env, host)?;
                let cur = lookup_var(k, vm, env);
                let new_v = bin_op(BinOp::Sub, cur, rhs)?;
                if env.contains_key(k) {
                    env.insert(k.clone(), new_v);
                } else {
                    vm.globals.insert(k.clone(), new_v);
                }
            }
            Stmt::FieldAssign(k, field, e) => {
                let rhs = eval_expr(e, prog, vm, env, host)?;
                let mut cur = lookup_var(k, vm, env);
                if let Val::Vec3(ref mut v) = cur {
                    match field.as_str() {
                        "x" => v.x = rhs.as_num() as f32,
                        "y" => v.y = rhs.as_num() as f32,
                        "z" => v.z = rhs.as_num() as f32,
                        _ => {}
                    }
                    if env.contains_key(k) {
                        env.insert(k.clone(), cur);
                    } else {
                        vm.globals.insert(k.clone(), cur);
                    }
                }
            }
            Stmt::Expr(e) => {
                let _ = eval_expr(e, prog, vm, env, host)?;
            }
            Stmt::If(cond, then_b, else_b) => {
                let c = eval_expr(cond, prog, vm, env, host)?;
                let branch = if c.as_bool() { then_b } else { else_b };
                let f = exec_stmts(branch, prog, vm, env, host)?;
                if !matches!(f, Flow::None) {
                    return Ok(f);
                }
            }
            Stmt::While(cond, body) => {
                let mut guard = 0usize;
                while eval_expr(cond, prog, vm, env, host)?.as_bool() {
                    guard += 1;
                    if guard > 20_000 {
                        return Err("while loop exceeded 20,000 iterations".into());
                    }
                    match exec_stmts(body, prog, vm, env, host)? {
                        Flow::None | Flow::Continue => {}
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                    }
                }
            }
            Stmt::ForRange(var, s, e, body) => {
                let sv = eval_expr(s, prog, vm, env, host)?.as_num() as i64;
                let ev = eval_expr(e, prog, vm, env, host)?.as_num() as i64;
                let mut guard = 0usize;
                for idx in sv..ev {
                    guard += 1;
                    if guard > 20_000 {
                        return Err("for loop exceeded 20,000 iterations".into());
                    }
                    env.insert(var.clone(), Val::Num(idx as f64));
                    match exec_stmts(body, prog, vm, env, host)? {
                        Flow::None | Flow::Continue => {}
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                    }
                }
            }
            Stmt::Return(opt) => {
                let v = match opt {
                    Some(e) => eval_expr(e, prog, vm, env, host)?,
                    None => Val::Nil,
                };
                return Ok(Flow::Return(v));
            }
            Stmt::Break => return Ok(Flow::Break),
            Stmt::Continue => return Ok(Flow::Continue),
        }
    }
    Ok(Flow::None)
}

fn lookup_var(k: &str, vm: &VmState, env: &HashMap<String, Val>) -> Val {
    env.get(k)
        .or_else(|| vm.globals.get(k))
        .cloned()
        .unwrap_or(Val::Nil)
}

fn eval_expr(
    expr: &Expr,
    prog: &Program,
    vm: &mut VmState,
    env: &mut HashMap<String, Val>,
    host: &mut dyn EngineHost,
) -> Result<Val, String> {
    match expr {
        Expr::Lit(v) => Ok(v.clone()),
        Expr::Var(k) => Ok(lookup_var(k, vm, env)),
        Expr::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for it in items {
                out.push(eval_expr(it, prog, vm, env, host)?);
            }
            Ok(Val::List(out))
        }
        Expr::Field(base, field) => {
            let v = eval_expr(base, prog, vm, env, host)?;
            match v {
                Val::Vec3(p) => Ok(match field.as_str() {
                    "x" => Val::Num(p.x as f64),
                    "y" => Val::Num(p.y as f64),
                    "z" => Val::Num(p.z as f64),
                    "len" => Val::Num(p.len() as f64),
                    _ => Val::Nil,
                }),
                Val::Color(c) => Ok(match field.as_str() {
                    "r" => Val::Num(c.r as f64),
                    "g" => Val::Num(c.g as f64),
                    "b" => Val::Num(c.b as f64),
                    "a" => Val::Num(c.a as f64),
                    _ => Val::Nil,
                }),
                Val::List(l) => Ok(if field == "len" { Val::Num(l.len() as f64) } else { Val::Nil }),
                Val::Str(s) => Ok(if field == "len" { Val::Num(s.len() as f64) } else { Val::Nil }),
                _ => Ok(Val::Nil),
            }
        }
        Expr::Index(base, idx) => {
            let b = eval_expr(base, prog, vm, env, host)?;
            let i = eval_expr(idx, prog, vm, env, host)?.as_num() as usize;
            match b {
                Val::List(l) => Ok(l.get(i).cloned().unwrap_or(Val::Nil)),
                _ => Ok(Val::Nil),
            }
        }
        Expr::Unary(op, inner) => {
            let v = eval_expr(inner, prog, vm, env, host)?;
            match op {
                UnaryOp::Neg => match v {
                    Val::Num(n) => Ok(Val::Num(-n)),
                    Val::Vec3(p) => Ok(Val::Vec3(p.scale(-1.0))),
                    _ => Ok(Val::Num(-v.as_num())),
                },
                UnaryOp::Not => Ok(Val::Bool(!v.as_bool())),
            }
        }
        Expr::Binary(op, l, r) => {
            if matches!(op, BinOp::And) {
                let lv = eval_expr(l, prog, vm, env, host)?;
                if !lv.as_bool() {
                    return Ok(Val::Bool(false));
                }
                return Ok(Val::Bool(eval_expr(r, prog, vm, env, host)?.as_bool()));
            }
            if matches!(op, BinOp::Or) {
                let lv = eval_expr(l, prog, vm, env, host)?;
                if lv.as_bool() {
                    return Ok(Val::Bool(true));
                }
                return Ok(Val::Bool(eval_expr(r, prog, vm, env, host)?.as_bool()));
            }
            let lv = eval_expr(l, prog, vm, env, host)?;
            let rv = eval_expr(r, prog, vm, env, host)?;
            bin_op(*op, lv, rv)
        }
        Expr::Call(name, arg_exprs) => {
            let mut args = Vec::with_capacity(arg_exprs.len());
            for a in arg_exprs {
                args.push(eval_expr(a, prog, vm, env, host)?);
            }
            match name.as_str() {
            "push" => {
                // push(list, val) -> returns new list (immutable-friendly)
                let mut list = match args.first() {
                    Some(Val::List(l)) => l.clone(),
                    _ => Vec::new(),
                };
                if let Some(v) = args.get(1) {
                    list.push(v.clone());
                }
                Ok(Val::List(list))
            }
            _ => {
                if prog.functions.contains_key(name) {
                    call_fn(prog, name, args, vm, host)
                } else {
                    host.call_builtin(name, args)
                }
            }
        }
        }
    }
}

fn bin_op(op: BinOp, l: Val, r: Val) -> Result<Val, String> {
    match (op, l, r) {
        (BinOp::Add, Val::Num(a), Val::Num(b)) => Ok(Val::Num(a + b)),
        (BinOp::Add, Val::Vec3(a), Val::Vec3(b)) => Ok(Val::Vec3(a.add(b))),
        (BinOp::Add, Val::Str(a), b) => Ok(Val::Str(format!("{a}{}", b.display_str()))),
        (BinOp::Add, a, Val::Str(b)) => Ok(Val::Str(format!("{}{b}", a.display_str()))),
        (BinOp::Sub, Val::Num(a), Val::Num(b)) => Ok(Val::Num(a - b)),
        (BinOp::Sub, Val::Vec3(a), Val::Vec3(b)) => Ok(Val::Vec3(a.sub(b))),
        (BinOp::Mul, Val::Num(a), Val::Num(b)) => Ok(Val::Num(a * b)),
        (BinOp::Mul, Val::Vec3(a), Val::Num(b)) => Ok(Val::Vec3(a.scale(b as f32))),
        (BinOp::Mul, Val::Num(a), Val::Vec3(b)) => Ok(Val::Vec3(b.scale(a as f32))),
        (BinOp::Div, Val::Num(a), Val::Num(b)) => Ok(Val::Num(if b.abs() < 1e-12 { 0.0 } else { a / b })),
        (BinOp::Rem, Val::Num(a), Val::Num(b)) => Ok(Val::Num(if b.abs() < 1e-12 { 0.0 } else { a % b })),
        (BinOp::Eq, a, b) => Ok(Val::Bool(a == b)),
        (BinOp::Neq, a, b) => Ok(Val::Bool(a != b)),
        (BinOp::Lt, Val::Num(a), Val::Num(b)) => Ok(Val::Bool(a < b)),
        (BinOp::Le, Val::Num(a), Val::Num(b)) => Ok(Val::Bool(a <= b)),
        (BinOp::Gt, Val::Num(a), Val::Num(b)) => Ok(Val::Bool(a > b)),
        (BinOp::Ge, Val::Num(a), Val::Num(b)) => Ok(Val::Bool(a >= b)),
        _ => Ok(Val::Nil),
    }
}
