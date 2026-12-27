//! Text helpers: simple formatting, Jinja-style field expressions for designs,
//! QR matrices and Code 128 bars.

use serde::Serialize;
use serde_json::Value;

// ---------------------------------------------------------------------------
// Simple formatting: blank line = paragraph, single line break, **bold**, *italic*
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, PartialEq)]
pub(crate) struct RichDoc {
    pub paragraphs: Vec<Vec<RichLine>>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub(crate) struct RichLine {
    pub spans: Vec<RichSpan>,
    pub bullet: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub(crate) struct RichSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

/// Insert zero-width spaces into very long unbroken words so table cells and narrow
/// boxes can break them (Typst otherwise lets them run past the cell edge).
pub(crate) fn soft_wrap_long_words(text: &str, limit: usize) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut run = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() || ch == '\u{200b}' {
            run = 0;
            out.push(ch);
            continue;
        }
        out.push(ch);
        run += 1;
        if run >= limit {
            out.push('\u{200b}');
            run = 0;
        }
    }
    out
}

pub(crate) fn parse_rich(text: &str) -> RichDoc {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();

    // Split into paragraphs on blank lines.
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    let paragraphs = blocks
        .into_iter()
        .map(|block| {
            block
                .into_iter()
                .map(|line| {
                    let trimmed_end = line.trim_end();
                    let (bullet, body) = if let Some(rest) = trimmed_end.strip_prefix("- ") {
                        (true, rest)
                    } else if let Some(rest) = trimmed_end.strip_prefix("• ") {
                        (true, rest)
                    } else {
                        (false, trimmed_end)
                    };
                    RichLine {
                        spans: parse_inline(body),
                        bullet,
                    }
                })
                .collect()
        })
        .collect();
    RichDoc { paragraphs }
}

fn parse_inline(text: &str) -> Vec<RichSpan> {
    let mut spans = Vec::new();
    let mut buf = String::new();
    let mut bold = false;
    let mut italic = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    let flush = |buf: &mut String, bold: bool, italic: bool, spans: &mut Vec<RichSpan>| {
        if !buf.is_empty() {
            spans.push(RichSpan {
                text: soft_wrap_long_words(&std::mem::take(buf), 18),
                bold,
                italic,
            });
        }
    };

    while i < chars.len() {
        if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let opens = bold || (i + 2 < chars.len() && !chars[i + 2].is_whitespace());
            if opens {
                flush(&mut buf, bold, italic, &mut spans);
                bold = !bold;
                i += 2;
            } else {
                buf.push('*');
                i += 1;
            }
        } else if chars[i] == '*' {
            let opens = italic || (i + 1 < chars.len() && !chars[i + 1].is_whitespace());
            if opens {
                flush(&mut buf, bold, italic, &mut spans);
                italic = !italic;
                i += 1;
            } else {
                buf.push('*');
                i += 1;
            }
        } else if chars[i] == '_' {
            // Underscore italic only when it looks like a marker (not inside a word).
            let prev_ok = i == 0 || !chars[i - 1].is_alphanumeric();
            let next_ok = i + 1 < chars.len() && !chars[i + 1].is_whitespace();
            if italic || (prev_ok && next_ok) {
                flush(&mut buf, bold, italic, &mut spans);
                italic = !italic;
                i += 1;
            } else {
                buf.push('_');
                i += 1;
            }
        } else {
            buf.push(chars[i]);
            i += 1;
        }
    }
    flush(&mut buf, bold, italic, &mut spans);
    spans
}

// ---------------------------------------------------------------------------
// Field expressions (`{{ invoice.number }}`) used by the old design JSON
// ---------------------------------------------------------------------------

/// Fill every `{{ expression }}` in `text` from `context`. Unknown fields render
/// as empty text. A broken expression is left as it was written.
pub(crate) fn render_template(text: &str, context: &Value) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let expr_text = &after[..end];
        match eval_str(expr_text, context) {
            Ok(value) => out.push_str(&value_to_text(&value)),
            Err(_) => {
                out.push_str("{{");
                out.push_str(expr_text);
                out.push_str("}}");
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Evaluate an expression to a value (used for table `data` sources and `if` tests).
pub(crate) fn eval_to_value(text: &str, context: &Value) -> Option<Value> {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .unwrap_or(trimmed)
        .trim();
    let tokens = tokenize(inner).ok()?;
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_expr().ok()?;
    if parser.pos != parser.tokens.len() {
        return None;
    }
    eval(&expr, context).ok()
}

fn eval_str(text: &str, context: &Value) -> Result<Value, ()> {
    let tokens = tokenize(text)?;
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_expr()?;
    if parser.pos != parser.tokens.len() {
        return Err(());
    }
    eval(&expr, context)
}

pub(crate) fn value_to_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{}", f as i64)
                } else {
                    format!("{f}")
                }
            } else {
                n.to_string()
            }
        }
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(value_to_text).collect::<Vec<_>>().join(""),
        Value::Object(map) => serde_json::to_string(map).unwrap_or_default(),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(f64),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    Comma,
    Pipe,
    Tilde,
    Plus,
    Minus,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
}

/// The most tokens one expression may have; longer text is refused.
const MAX_TOKENS: usize = 512;

fn tokenize(src: &str) -> Result<Vec<Tok>, ()> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if out.len() >= MAX_TOKENS {
            return Err(());
        }
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '\'' || c == '"' {
            let quote = c;
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    let esc = chars[i + 1];
                    match esc {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        other => s.push(other),
                    }
                    i += 2;
                } else if ch == quote {
                    closed = true;
                    i += 1;
                    break;
                } else {
                    s.push(ch);
                    i += 1;
                }
            }
            if !closed {
                return Err(());
            }
            out.push(Tok::Str(s));
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Tok::Num(text.parse().map_err(|_| ())?));
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Tok::Ident(text));
            continue;
        }
        let next = chars.get(i + 1).copied();
        match (c, next) {
            ('=', Some('=')) => {
                out.push(Tok::EqEq);
                i += 2;
            }
            ('!', Some('=')) => {
                out.push(Tok::NotEq);
                i += 2;
            }
            ('<', Some('=')) => {
                out.push(Tok::Le);
                i += 2;
            }
            ('>', Some('=')) => {
                out.push(Tok::Ge);
                i += 2;
            }
            ('<', _) => {
                out.push(Tok::Lt);
                i += 1;
            }
            ('>', _) => {
                out.push(Tok::Gt);
                i += 1;
            }
            ('(', _) => {
                out.push(Tok::LParen);
                i += 1;
            }
            (')', _) => {
                out.push(Tok::RParen);
                i += 1;
            }
            ('[', _) => {
                out.push(Tok::LBracket);
                i += 1;
            }
            (']', _) => {
                out.push(Tok::RBracket);
                i += 1;
            }
            ('.', _) => {
                out.push(Tok::Dot);
                i += 1;
            }
            (',', _) => {
                out.push(Tok::Comma);
                i += 1;
            }
            ('|', _) => {
                out.push(Tok::Pipe);
                i += 1;
            }
            ('~', _) => {
                out.push(Tok::Tilde);
                i += 1;
            }
            ('+', _) => {
                out.push(Tok::Plus);
                i += 1;
            }
            ('-', _) => {
                out.push(Tok::Minus);
                i += 1;
            }
            _ => return Err(()),
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum Expr {
    Lit(Value),
    Var(String, Vec<String>),
    List(Vec<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    UnaryNot(Box<Expr>),
    Neg(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    IsNone(Box<Expr>, bool),
    Filter(Box<Expr>, String, Vec<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// The deepest nesting of parentheses, lists, calls and `not`/`-` one expression may have.
const MAX_DEPTH: usize = 64;

struct Parser {
    tokens: Vec<Tok>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn new(tokens: Vec<Tok>) -> Self {
        Self {
            tokens,
            pos: 0,
            depth: 0,
        }
    }

    fn enter(&mut self) -> Result<(), ()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err(())
        } else {
            Ok(())
        }
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn is_ident(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case(word))
    }

    fn eat_ident(&mut self, word: &str) -> bool {
        if self.is_ident(word) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, ()> {
        self.enter()?;
        let result = self.parse_expr_inner();
        self.leave();
        result
    }

    fn parse_expr_inner(&mut self) -> Result<Expr, ()> {
        let then = self.parse_or()?;
        if self.eat_ident("if") {
            let cond = self.parse_or()?;
            let otherwise = if self.eat_ident("else") {
                self.parse_expr()?
            } else {
                Expr::Lit(Value::Null)
            };
            Ok(Expr::Cond(
                Box::new(then),
                Box::new(cond),
                Box::new(otherwise),
            ))
        } else {
            Ok(then)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_and()?;
        while self.eat_ident("or") {
            let right = self.parse_and()?;
            left = Expr::Binary("or".into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_not()?;
        while self.eat_ident("and") {
            let right = self.parse_not()?;
            left = Expr::Binary("and".into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<Expr, ()> {
        if self.eat_ident("not") {
            self.enter()?;
            let inner = self.parse_not();
            self.leave();
            Ok(Expr::UnaryNot(Box::new(inner?)))
        } else {
            self.parse_compare()
        }
    }

    fn parse_compare(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_concat()?;
        loop {
            if self.eat_ident("is") {
                let negated = self.eat_ident("not");
                if self.eat_ident("none") || self.eat_ident("null") {
                    left = Expr::IsNone(Box::new(left), negated);
                } else {
                    return Err(());
                }
                continue;
            }
            let op = match self.peek() {
                Some(Tok::EqEq) => "==",
                Some(Tok::NotEq) => "!=",
                Some(Tok::Lt) => "<",
                Some(Tok::Le) => "<=",
                Some(Tok::Gt) => ">",
                Some(Tok::Ge) => ">=",
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_concat()?;
            left = Expr::Binary(op.into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_additive()?;
        while matches!(self.peek(), Some(Tok::Tilde)) {
            self.pos += 1;
            let right = self.parse_additive()?;
            left = Expr::Binary("~".into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_filter()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => "+",
                Some(Tok::Minus) => "-",
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_filter()?;
            left = Expr::Binary(op.into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_filter(&mut self) -> Result<Expr, ()> {
        let mut expr = self.parse_unary()?;
        while matches!(self.peek(), Some(Tok::Pipe)) {
            self.pos += 1;
            let name = match self.next() {
                Some(Tok::Ident(n)) => n,
                _ => return Err(()),
            };
            let mut args = Vec::new();
            if matches!(self.peek(), Some(Tok::LParen)) {
                args = self.parse_args()?;
            }
            expr = Expr::Filter(Box::new(expr), name, args);
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, ()> {
        if matches!(self.peek(), Some(Tok::Minus)) {
            self.pos += 1;
            self.enter()?;
            let inner = self.parse_unary();
            self.leave();
            return Ok(Expr::Neg(Box::new(inner?)));
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, ()> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(Tok::Dot) => {
                    self.pos += 1;
                    match self.next() {
                        Some(Tok::Ident(name)) => match &mut expr {
                            Expr::Var(_, path) => path.push(name),
                            other => {
                                *other = Expr::Binary(
                                    "attr".into(),
                                    Box::new(other.clone()),
                                    Box::new(Expr::Lit(Value::String(name))),
                                );
                            }
                        },
                        _ => return Err(()),
                    }
                }
                Some(Tok::LParen) => {
                    let args = self.parse_args()?;
                    expr = Expr::Call(Box::new(expr), args);
                }
                Some(Tok::LBracket) => {
                    self.pos += 1;
                    let key = self.parse_expr()?;
                    if !matches!(self.next(), Some(Tok::RBracket)) {
                        return Err(());
                    }
                    match (&mut expr, &key) {
                        (Expr::Var(_, path), Expr::Lit(Value::String(s))) => path.push(s.clone()),
                        _ => {
                            expr = Expr::Binary("getitem".into(), Box::new(expr), Box::new(key));
                        }
                    }
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_args(&mut self) -> Result<Vec<Expr>, ()> {
        if !matches!(self.next(), Some(Tok::LParen)) {
            return Err(());
        }
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Tok::RParen)) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            args.push(self.parse_expr()?);
            match self.next() {
                Some(Tok::Comma) => continue,
                Some(Tok::RParen) => break,
                _ => return Err(()),
            }
        }
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<Expr, ()> {
        match self.next() {
            Some(Tok::Str(s)) => Ok(Expr::Lit(Value::String(s))),
            Some(Tok::Num(n)) => Ok(Expr::Lit(Value::Number(
                serde_json::Number::from_f64(n).ok_or(())?,
            ))),
            Some(Tok::LParen) => {
                let e = self.parse_expr()?;
                if !matches!(self.next(), Some(Tok::RParen)) {
                    return Err(());
                }
                Ok(e)
            }
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                if matches!(self.peek(), Some(Tok::RBracket)) {
                    self.pos += 1;
                    return Ok(Expr::List(items));
                }
                loop {
                    items.push(self.parse_expr()?);
                    match self.next() {
                        Some(Tok::Comma) => continue,
                        Some(Tok::RBracket) => break,
                        _ => return Err(()),
                    }
                }
                Ok(Expr::List(items))
            }
            Some(Tok::Ident(name)) => match name.to_ascii_lowercase().as_str() {
                "true" => Ok(Expr::Lit(Value::Bool(true))),
                "false" => Ok(Expr::Lit(Value::Bool(false))),
                "none" | "null" => Ok(Expr::Lit(Value::Null)),
                _ => Ok(Expr::Var(name, Vec::new())),
            },
            _ => Err(()),
        }
    }
}

fn lookup<'a>(context: &'a Value, base: &str, path: &[String]) -> &'a Value {
    static NULL: Value = Value::Null;
    let mut cur = context.get(base).unwrap_or(&NULL);
    for key in path {
        cur = match cur {
            Value::Object(map) => map.get(key).unwrap_or(&NULL),
            Value::Array(arr) => match key.parse::<usize>() {
                Ok(i) => arr.get(i).unwrap_or(&NULL),
                Err(_) => &NULL,
            },
            _ => &NULL,
        };
    }
    cur
}

fn eval(expr: &Expr, context: &Value) -> Result<Value, ()> {
    match expr {
        Expr::Lit(v) => Ok(v.clone()),
        Expr::Var(base, path) => Ok(lookup(context, base, path).clone()),
        Expr::List(items) => {
            let mut out = Vec::new();
            for item in items {
                out.push(eval(item, context)?);
            }
            Ok(Value::Array(out))
        }
        Expr::Call(callee, args) => {
            let name = match callee.as_ref() {
                Expr::Var(base, path) => path.last().cloned().unwrap_or_else(|| base.clone()),
                _ => return Err(()),
            };
            let mut values = Vec::new();
            for a in args {
                values.push(eval(a, context)?);
            }
            call_builtin(&name, &values, context)
        }
        Expr::UnaryNot(inner) => Ok(Value::Bool(!truthy(&eval(inner, context)?))),
        Expr::Neg(inner) => match eval(inner, context)? {
            Value::Number(n) => Ok(Value::Number(
                serde_json::Number::from_f64(-n.as_f64().unwrap_or(0.0)).ok_or(())?,
            )),
            _ => Err(()),
        },
        Expr::IsNone(inner, negated) => {
            let is_none = matches!(eval(inner, context)?, Value::Null);
            Ok(Value::Bool(if *negated { !is_none } else { is_none }))
        }
        Expr::Cond(then, cond, otherwise) => {
            if truthy(&eval(cond, context)?) {
                eval(then, context)
            } else {
                eval(otherwise, context)
            }
        }
        Expr::Filter(inner, name, args) => {
            let value = eval(inner, context)?;
            let mut values = Vec::new();
            for a in args {
                values.push(eval(a, context)?);
            }
            apply_filter(name, value, &values, context)
        }
        Expr::Binary(op, left, right) => match op.as_str() {
            "and" => {
                let l = eval(left, context)?;
                if !truthy(&l) {
                    Ok(l)
                } else {
                    eval(right, context)
                }
            }
            "or" => {
                let l = eval(left, context)?;
                if truthy(&l) {
                    Ok(l)
                } else {
                    eval(right, context)
                }
            }
            "attr" => {
                let l = eval(left, context)?;
                let key = value_to_text(&eval(right, context)?);
                Ok(match l {
                    Value::Object(map) => map.get(&key).cloned().unwrap_or(Value::Null),
                    _ => Value::Null,
                })
            }
            "getitem" => {
                let l = eval(left, context)?;
                let key = eval(right, context)?;
                Ok(match (&l, &key) {
                    (Value::Object(map), Value::String(s)) => {
                        map.get(s).cloned().unwrap_or(Value::Null)
                    }
                    (Value::Array(arr), Value::Number(n)) => n
                        .as_u64()
                        .and_then(|i| arr.get(i as usize).cloned())
                        .unwrap_or(Value::Null),
                    _ => Value::Null,
                })
            }
            "~" | "+" => {
                let l = eval(left, context)?;
                let r = eval(right, context)?;
                if op == "+" {
                    if let (Some(a), Some(b)) = (l.as_f64(), r.as_f64()) {
                        return Ok(Value::Number(
                            serde_json::Number::from_f64(a + b).ok_or(())?,
                        ));
                    }
                }
                Ok(Value::String(format!(
                    "{}{}",
                    value_to_text(&l),
                    value_to_text(&r)
                )))
            }
            "-" | "*" | "/" => {
                let a = eval(left, context)?.as_f64().ok_or(())?;
                let b = eval(right, context)?.as_f64().ok_or(())?;
                let n = match op.as_str() {
                    "-" => a - b,
                    "*" => a * b,
                    _ => a / b,
                };
                Ok(Value::Number(serde_json::Number::from_f64(n).ok_or(())?))
            }
            "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                let l = eval(left, context)?;
                let r = eval(right, context)?;
                let ord = compare(&l, &r);
                let result = match op.as_str() {
                    "==" => l == r,
                    "!=" => l != r,
                    "<" => ord == Some(std::cmp::Ordering::Less),
                    "<=" => matches!(
                        ord,
                        Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
                    ),
                    ">" => ord == Some(std::cmp::Ordering::Greater),
                    ">=" => matches!(
                        ord,
                        Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
                    ),
                    _ => false,
                };
                Ok(Value::Bool(result))
            }
            _ => Err(()),
        },
    }
}

fn compare(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64()?.partial_cmp(&y.as_f64()?),
        (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

fn call_builtin(name: &str, args: &[Value], context: &Value) -> Result<Value, ()> {
    let arg0 = args.first().cloned().unwrap_or(Value::Null);
    match name {
        "format_money" | "money" => match &arg0 {
            Value::String(s) => Ok(Value::String(s.clone())),
            Value::Number(n) => Ok(Value::String(format!("{:.2}", n.as_f64().unwrap_or(0.0)))),
            Value::Null => Ok(Value::String(String::new())),
            other => Ok(Value::String(value_to_text(other))),
        },
        "format_date" | "doc_date" | "format_tax_rate" | "qty" | "lines" | "paragraphs" => {
            Ok(Value::String(value_to_text(&arg0)))
        }
        "len" => Ok(Value::Number(serde_json::Number::from(match &arg0 {
            Value::String(s) => s.chars().count(),
            Value::Array(a) => a.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        }))),
        "has_logo" => Ok(Value::Bool(
            context
                .get("settings")
                .and_then(|s| s.get("logo"))
                .map(|v| !value_to_text(v).is_empty())
                .unwrap_or(false),
        )),
        "get_logo_path" => Ok(Value::String(
            if context
                .get("settings")
                .and_then(|s| s.get("logo"))
                .map(|v| !value_to_text(v).is_empty())
                .unwrap_or(false)
            {
                "logo".into()
            } else {
                String::new()
            },
        )),
        "get_logo_base64" => {
            let present = context
                .get("settings")
                .and_then(|s| s.get("logo"))
                .map(|v| !value_to_text(v).is_empty())
                .unwrap_or(false);
            if present {
                Ok(Value::String("logo".into()))
            } else {
                Ok(Value::String(String::new()))
            }
        }
        "get_image_base64" => Ok(Value::String(value_to_text(&arg0))),
        _ => Err(()),
    }
}

fn apply_filter(name: &str, value: Value, args: &[Value], context: &Value) -> Result<Value, ()> {
    match name {
        "select" => Ok(match value {
            Value::Array(items) => Value::Array(items.into_iter().filter(truthy).collect()),
            other => {
                if truthy(&other) {
                    other
                } else {
                    Value::Array(Vec::new())
                }
            }
        }),
        "join" => {
            let sep = args.first().map(value_to_text).unwrap_or_default();
            match value {
                Value::Array(items) => Ok(Value::String(
                    items
                        .iter()
                        .map(value_to_text)
                        .collect::<Vec<_>>()
                        .join(&sep),
                )),
                other => Ok(Value::String(value_to_text(&other))),
            }
        }
        "upper" => Ok(Value::String(value_to_text(&value).to_uppercase())),
        "lower" => Ok(Value::String(value_to_text(&value).to_lowercase())),
        "title" => Ok(Value::String(title_case(&value_to_text(&value)))),
        "trim" => Ok(Value::String(value_to_text(&value).trim().to_string())),
        "length" => Ok(Value::Number(serde_json::Number::from(match &value {
            Value::String(s) => s.chars().count(),
            Value::Array(a) => a.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        }))),
        "first" => Ok(match value {
            Value::Array(a) => a.into_iter().next().unwrap_or(Value::Null),
            Value::String(s) => s
                .chars()
                .next()
                .map(|c| Value::String(c.to_string()))
                .unwrap_or(Value::Null),
            _ => Value::Null,
        }),
        "last" => Ok(match value {
            Value::Array(a) => a.into_iter().last().unwrap_or(Value::Null),
            Value::String(s) => s
                .chars()
                .last()
                .map(|c| Value::String(c.to_string()))
                .unwrap_or(Value::Null),
            _ => Value::Null,
        }),
        "default" => {
            if matches!(value, Value::Null) || value == Value::String(String::new()) {
                Ok(args.first().cloned().unwrap_or(Value::Null))
            } else {
                Ok(value)
            }
        }
        "safe" | "string" => Ok(Value::String(value_to_text(&value))),
        "int" => Ok(Value::Number(serde_json::Number::from(
            value_to_text(&value).trim().parse::<i64>().unwrap_or(0),
        ))),
        "format_tax_rate" | "format_money" | "money" | "qty" | "format_date" | "doc_date" => {
            call_builtin(name, &[value], context)
        }
        _ => Err(()),
    }
}

fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut new_word = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if new_word {
                out.extend(ch.to_uppercase());
                new_word = false;
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            new_word = true;
            out.push(ch);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// QR code matrix as dark runs (row, start column, length)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub(crate) struct QrMatrix {
    pub size: usize,
    pub runs: Vec<(usize, usize, usize)>,
}

/// Build a QR matrix for `payload`. `None` when the payload is empty or cannot be encoded.
pub(crate) fn qr_matrix(payload: &str) -> Option<QrMatrix> {
    if payload.trim().is_empty() {
        return None;
    }
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let mut runs = Vec::new();
    for y in 0..width {
        let mut x = 0;
        while x < width {
            if colors[y * width + x] == qrcode::Color::Dark {
                let start = x;
                while x < width && colors[y * width + x] == qrcode::Color::Dark {
                    x += 1;
                }
                runs.push((y, start, x - start));
            } else {
                x += 1;
            }
        }
    }
    Some(QrMatrix { size: width, runs })
}

// ---------------------------------------------------------------------------
// Code 128 barcode bars in module units (quiet zone included)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub(crate) struct BarcodeBars {
    /// Total width in module units, quiet zones included.
    pub total: usize,
    /// (x, width) pairs in module units.
    pub bars: Vec<(usize, usize)>,
}

pub(crate) fn barcode_bars(payload: &str) -> Option<BarcodeBars> {
    if payload.trim().is_empty() {
        return None;
    }
    let code = code128::Code128::encode_str(payload)
        .unwrap_or_else(|| code128::Code128::encode(payload.as_bytes()));
    let total = code.len();
    let bars: Vec<(usize, usize)> = code
        .bar_coordinates()
        .map(|b| (b.x as usize, b.width as usize))
        .collect();
    Some(BarcodeBars { total, bars })
}

// ---------------------------------------------------------------------------
// Image opacity helper (raster pictures composited over white)
// ---------------------------------------------------------------------------

/// Composite a PNG/JPEG over white at the given opacity and return PNG bytes.
/// SVG is returned unchanged (the caller handles SVG opacity separately).
pub(crate) fn apply_image_opacity(
    image: &crate::model::ImageData,
    opacity: f32,
) -> Option<Vec<u8>> {
    use crate::model::ImageFormat;
    if opacity >= 0.999 {
        return Some(image.bytes.clone());
    }
    if image.format == ImageFormat::Svg {
        return None;
    }
    let mut decoded = image::load_from_memory(&image.bytes).ok()?.to_rgba8();
    let alpha = opacity.clamp(0.0, 1.0);
    for px in decoded.pixels_mut() {
        let a = px[3] as f32 / 255.0 * alpha;
        for channel in &mut px.0[..3] {
            let base = *channel as f32;
            let over_white = base * a + 255.0 * (1.0 - a);
            *channel = over_white.round().clamp(0.0, 255.0) as u8;
        }
        px[3] = 255;
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(decoded)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

/// Put an opacity attribute on the root SVG element (when the element has opacity < 1).
pub(crate) fn svg_with_opacity(svg: &[u8], opacity: f32) -> Option<Vec<u8>> {
    if opacity >= 0.999 {
        return Some(svg.to_vec());
    }
    let text = std::str::from_utf8(svg).ok()?;
    let idx = text.find("<svg")?;
    let after = idx + 4;
    let rest = &text[after..];
    let insert_at = rest
        .find(|c: char| c == '>' || c.is_whitespace())
        .map(|i| after + i)?;
    let mut out = String::with_capacity(text.len() + 24);
    out.push_str(&text[..insert_at]);
    out.push_str(&format!(" opacity=\"{:.3}\"", opacity.clamp(0.0, 1.0)));
    out.push_str(&text[insert_at..]);
    Some(out.into_bytes())
}

/// True when image bytes can be read by the renderer (bad pictures are skipped like the old code).
pub(crate) fn image_is_readable(image: &crate::model::ImageData) -> bool {
    if image.bytes.is_empty() {
        return false;
    }
    match image.format {
        crate::model::ImageFormat::Png | crate::model::ImageFormat::Jpg => {
            image::load_from_memory(&image.bytes).is_ok()
        }
        crate::model::ImageFormat::Svg => std::str::from_utf8(&image.bytes)
            .map(|s| s.contains("<svg"))
            .unwrap_or(false),
    }
}

/// Decode a `data:image/...;base64,...` URI.
pub(crate) fn decode_data_uri(uri: &str) -> Option<crate::model::ImageData> {
    use crate::model::ImageFormat;
    use base64::Engine;
    let rest = uri.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    if !meta.contains(";base64") {
        return None;
    }
    let mime = meta.split(';').next().unwrap_or("");
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpg,
        "image/svg+xml" => ImageFormat::Svg,
        _ => return None,
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()?;
    Some(crate::model::ImageData { format, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rich_text_keeps_paragraphs_lines_bold_italic_and_bullets() {
        let doc = parse_rich("Hello **world** and *you*.\nSecond line.\n\n- one\n- two");
        assert_eq!(doc.paragraphs.len(), 2);
        let first = &doc.paragraphs[0];
        assert_eq!(first.len(), 2);
        assert_eq!(
            first[0]
                .spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            vec!["Hello ", "world", " and ", "you", "."]
        );
        assert!(first[0].spans[1].bold);
        assert!(first[0].spans[3].italic);
        assert_eq!(first[1].spans[0].text, "Second line.");
        let second = &doc.paragraphs[1];
        assert!(second[0].bullet && second[1].bullet);
        assert_eq!(second[0].spans[0].text, "one");
        // Empty input gives no paragraphs.
        assert!(parse_rich("").paragraphs.is_empty());
        // Unmatched markers stay literal.
        let odd = parse_rich("2 * 3 = 6");
        assert_eq!(odd.paragraphs[0][0].spans[0].text, "2 * 3 = 6");
    }

    #[test]
    fn soft_wrap_breaks_only_long_unbroken_words() {
        let text = format!("short {} end", "x".repeat(40));
        let wrapped = soft_wrap_long_words(&text, 10);
        assert!(wrapped.contains('\u{200b}'));
        assert!(wrapped.starts_with("short "));
        assert!(wrapped.ends_with(" end"));
        assert_eq!(wrapped.replace('\u{200b}', ""), text);
        assert_eq!(soft_wrap_long_words("Hello world", 10), "Hello world");
    }

    #[test]
    fn template_expressions_cover_condition_values_concat_and_filters() {
        let ctx = json!({
            "invoice": {"number": "42", "subtotal": "1 232.50", "notes": "", "items": ["a", "b"]},
            "quote": {"notes": "Note", "terms": "Terms", "discount_value": "50.00", "subtotal": "100.00"},
            "settings": {"logo": "logo"},
        });
        assert_eq!(render_template("{{ invoice.number }}", &ctx), "42");
        assert_eq!(
            render_template("{{ 'yes' if invoice.number else 'no' }}", &ctx),
            "yes"
        );
        assert_eq!(
            render_template("{{ '-' ~ quote.discount_value }}", &ctx),
            "-50.00"
        );
        assert_eq!(
            render_template(
                "{{ [quote.notes, quote.terms] | select | join(' / ') }}",
                &ctx
            ),
            "Note / Terms"
        );
        assert_eq!(render_template("{{ quote.notes | upper }}", &ctx), "NOTE");
        assert_eq!(render_template("{{ invoice.items | length }}", &ctx), "2");
        assert_eq!(render_template("{{ invoice.missing }}", &ctx), "");
        assert_eq!(
            render_template(
                "{{ invoice.missing if invoice.missing is not none else 'fallback' }}",
                &ctx
            ),
            "fallback"
        );
        assert_eq!(
            render_template("{{ 1 + 2 }} {{ invoice.number == '42' }}", &ctx),
            "3 True"
        );
        assert_eq!(
            render_template("{{ this is not valid }}", &ctx),
            "{{ this is not valid }}"
        );
        assert_eq!(
            render_template(
                "{{ get_logo_base64(settings.get_logo_path()) if settings.has_logo() else '' }}",
                &ctx
            ),
            "logo"
        );
        assert_eq!(
            render_template("{{ format_money(invoice.subtotal) }}", &ctx),
            "1 232.50"
        );
        assert_eq!(render_template("no fields here", &ctx), "no fields here");
        let items = eval_to_value("{{ invoice.items }}", &ctx).unwrap();
        assert_eq!(items.as_array().unwrap().len(), 2);
        assert_eq!(eval_to_value("invoice.items", &ctx).unwrap()[0], "a");
    }

    #[test]
    fn a_deep_or_long_expression_is_refused_without_overflow() {
        let ctx = json!({"invoice": {"number": "42"}});
        let deep = format!("{{{{ {}1{} }}}}", "(".repeat(200), ")".repeat(200));
        assert_eq!(render_template(&deep, &ctx), deep);
        let nots = format!("{{{{ {}true }}}}", "not ".repeat(200));
        assert_eq!(render_template(&nots, &ctx), nots);
        let long = format!("{{{{ {} }}}}", vec!["1"; 600].join(" + "));
        assert_eq!(render_template(&long, &ctx), long);
        assert!(eval_to_value(&deep, &ctx).is_none());
        // A normal nested expression still works.
        assert_eq!(
            render_template("{{ (1 + 2) + ((3 + 4)) }}", &ctx),
            "10"
        );
    }
}
