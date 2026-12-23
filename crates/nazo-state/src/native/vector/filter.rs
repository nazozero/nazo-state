//! Compile FILTER once into a postfix program; parse attributes only for
//! candidate nodes and only when the expression requests a field.
use super::invalid;
use serde_json::Value;
use std::io;

#[derive(Debug)]
pub struct VectorFilter(Vec<Instr>);

#[derive(Debug)]
enum Instr {
    Literal(Value),
    Field(String),
    Apply(&'static str),
}

fn precedence(op: &str) -> u8 {
    match op {
        "or" | "||" => 1,
        "and" | "&&" => 2,
        "<" | ">" | ">=" | "<=" | "==" | "!=" | "in" => 3,
        "+" | "-" => 4,
        "*" | "/" | "%" => 5,
        "**" => 6,
        "!" | "not" => 7,
        _ => 0,
    }
}
fn syntax() -> io::Error {
    invalid("ERR syntax error in FILTER expression")
}

fn literal(input: &mut &str) -> io::Result<Value> {
    let bytes = input.as_bytes();
    match bytes.first().copied() {
        Some(q @ (b'\'' | b'"')) => {
            let mut i = 1;
            while i < bytes.len() {
                if bytes[i] == q {
                    let out = Value::String(input[1..i].to_owned());
                    *input = &input[i + 1..];
                    return Ok(out);
                }
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            Err(syntax())
        }
        Some(b'-' | b'0'..=b'9') => {
            let len = 1 + bytes[1..]
                .iter()
                .take_while(|v| v.is_ascii_digit() || matches!(v, b'.' | b'e' | b'E'))
                .count();
            let n = input[..len].parse::<f64>().map_err(|_| syntax())?;
            let num = serde_json::Number::from_f64(n).ok_or_else(syntax)?;
            *input = &input[len..];
            Ok(Value::Number(num))
        }
        _ => Err(syntax()),
    }
}

impl VectorFilter {
    pub fn parse(input: &[u8]) -> io::Result<Self> {
        if input.len() > 64 * 1024 {
            return Err(syntax());
        }
        let input = std::str::from_utf8(input).map_err(|_| syntax())?;
        let mut rest = input.trim_start();
        let mut output = Vec::new();
        let mut ops = Vec::<&'static str>::new();
        let mut operand = true;
        while !rest.is_empty() {
            let before = rest;
            let first = rest.as_bytes()[0];
            if operand && first == b'(' {
                ops.push("(");
                rest = &rest[1..];
            } else if !operand && first == b')' {
                while ops.last().is_some_and(|o| *o != "(") {
                    output.push(Instr::Apply(ops.pop().unwrap()));
                }
                if ops.pop().is_none() {
                    return Err(syntax());
                }
                rest = &rest[1..];
            } else if operand && first == b'.' {
                let n = rest.as_bytes()[1..]
                    .iter()
                    .take_while(|&&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                    .count();
                if n == 0 {
                    return Err(syntax());
                }
                output.push(Instr::Field(rest[1..=n].to_owned()));
                rest = &rest[n + 1..];
                operand = false;
            } else if operand && first == b'[' {
                rest = rest[1..].trim_start();
                let mut members = Vec::new();
                while !rest.starts_with(']') {
                    members.push(literal(&mut rest)?);
                    rest = rest.trim_start();
                    if rest.starts_with(']') {
                        break;
                    }
                    rest = rest.strip_prefix(',').ok_or_else(syntax)?.trim_start();
                }
                rest = &rest[1..];
                output.push(Instr::Literal(Value::Array(members)));
                operand = false;
            } else if operand && matches!(first, b'\'' | b'"' | b'-' | b'0'..=b'9') {
                output.push(Instr::Literal(literal(&mut rest)?));
                operand = false;
            } else if operand && rest.starts_with("null") {
                output.push(Instr::Literal(Value::Null));
                rest = &rest[4..];
                operand = false;
            } else {
                let op = [
                    "**", ">=", "<=", "==", "!=", "&&", "||", "and", "not", "or", "in", ">", "<",
                    "!", "*", "/", "%", "+", "-",
                ]
                .into_iter()
                .find(|s| rest.starts_with(s))
                .ok_or_else(syntax)?;
                let unary = matches!(op, "!" | "not");
                if operand != unary {
                    return Err(syntax());
                }
                if !unary {
                    while ops
                        .last()
                        .is_some_and(|o| *o != "(" && precedence(o) >= precedence(op))
                    {
                        output.push(Instr::Apply(ops.pop().unwrap()));
                    }
                }
                ops.push(op);
                rest = &rest[op.len()..];
                operand = true;
            }
            debug_assert!(before.len() > rest.len());
            rest = rest.trim_start();
        }
        if operand || ops.contains(&"(") {
            return Err(syntax());
        }
        output.extend(ops.into_iter().rev().map(Instr::Apply));
        Ok(Self(output))
    }

    pub(super) fn work_bound(&self, attr_len: usize) -> usize {
        self.0.len().saturating_mul(attr_len.saturating_add(1))
    }
    pub fn matches(&self, attr: &[u8]) -> bool {
        let mut stack = Vec::new();
        let doc = std::cell::OnceCell::new();
        for instr in &self.0 {
            match instr {
                Instr::Literal(v) => stack.push(Operand::Json(v)),
                Instr::Field(name) => {
                    let obj = doc.get_or_init(|| serde_json::from_slice::<Value>(attr).ok());
                    let Some(v) = obj.as_ref().and_then(|v| v.get(name)) else {
                        return false;
                    };
                    if v.is_object()
                        || v.as_array()
                            .is_some_and(|a| a.iter().any(|v| v.is_object() || v.is_array()))
                    {
                        return false;
                    }
                    stack.push(Operand::Json(v));
                }
                Instr::Apply(op) => {
                    let Some(b) = stack.pop() else {
                        return false;
                    };
                    if matches!(*op, "!" | "not") {
                        stack.push(Operand::Number(f64::from(!b.truth())));
                        continue;
                    }
                    let Some(a) = stack.pop() else {
                        return false;
                    };
                    let (x, y) = (a.num(), b.num());
                    let value = match *op {
                        "**" => x.powf(y),
                        "*" => x * y,
                        "/" => x / y,
                        "%" => x % y,
                        "+" => x + y,
                        "-" => x - y,
                        ">" => f64::from(x > y),
                        ">=" => f64::from(x >= y),
                        "<" => f64::from(x < y),
                        "<=" => f64::from(x <= y),
                        "==" => f64::from(a.equals(b)),
                        "!=" => f64::from(!a.equals(b)),
                        "and" | "&&" => f64::from(a.truth() && b.truth()),
                        "or" | "||" => f64::from(a.truth() || b.truth()),
                        "in" => f64::from(match (a, b) {
                            (a, Operand::Json(Value::Array(items))) => {
                                items.iter().any(|v| a.equals(Operand::Json(v)))
                            }
                            (Operand::Json(Value::String(a)), Operand::Json(Value::String(b))) => {
                                b.contains(a.as_str())
                            }
                            _ => false,
                        }),
                        _ => return false,
                    };
                    stack.push(Operand::Number(value));
                }
            }
        }
        stack.len() == 1 && stack[0].truth()
    }
}
#[derive(Clone, Copy)]
enum Operand<'a> {
    Json(&'a Value),
    Number(f64),
}
impl Operand<'_> {
    fn num(self) -> f64 {
        match self {
            Self::Number(n) => n,
            Self::Json(v) => match v {
                Value::Number(n) => n.as_f64().unwrap_or(0.0),
                Value::Bool(b) => f64::from(*b),
                Value::String(s) if s.len() < 256 => s.trim_start().parse().unwrap_or(0.0),
                _ => 0.0,
            },
        }
    }
    fn truth(self) -> bool {
        match self {
            Self::Number(n) => n != 0.0,
            Self::Json(v) => match v {
                Value::Number(n) => n.as_f64() != Some(0.0),
                Value::Bool(b) => *b,
                Value::Null => false,
                Value::String(s) => !s.is_empty(),
                _ => true,
            },
        }
    }
    fn equals(self, other: Self) -> bool {
        match (self, other) {
            (Self::Json(Value::String(a)), Self::Json(Value::String(b))) => a == b,
            (Self::Json(Value::Null), Self::Json(Value::Null)) => true,
            (Self::Json(Value::Null), _) | (_, Self::Json(Value::Null)) => false,
            _ => self.num() == other.num(),
        }
    }
}
