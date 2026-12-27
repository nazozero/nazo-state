//! Bounded scalar expressions for aggregation pipelines. Field values stay borrowed
//! until an operation creates an output string.
use std::{borrow::Cow, cmp::Ordering, collections::BTreeSet, io};

use super::argument_error as invalid;

#[derive(Debug)]
pub struct MissingProperty(Vec<u8>);

impl std::fmt::Display for MissingProperty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SEARCH_VALUE_NOT_FOUND Could not find the value for a parameter name, consider using EXISTS if applicable for {}",
            String::from_utf8_lossy(&self.0)
        )
    }
}

impl std::error::Error for MissingProperty {}

#[derive(Clone)]
pub enum Value<'a> {
    Number(f64),
    Bytes(Cow<'a, [u8]>),
    Array(Vec<Value<'a>>),
    Map(Vec<(Vec<u8>, Value<'a>)>),
    /// A JSON projection has a scalar expression value and a separately
    /// rendered match sequence. Keep it boxed so ordinary scalar rows retain
    /// their existing size and do not allocate projection metadata.
    Dual(Box<DualValue<'a>>),
    Null,
    /// A missing group key or reducer input. It renders as null, but distinct
    /// reducers exclude it until an expression creates an explicit null value.
    Missing,
}
#[derive(Clone)]
pub struct DualValue<'a> {
    pub value: Value<'a>,
    pub rendered: Cow<'a, [u8]>,
    pub render_first: bool,
}
impl Value<'_> {
    pub fn logical(&self) -> &Value<'_> {
        match self {
            Self::Dual(value) => value.value.logical(),
            value => value,
        }
    }
    pub fn into_logical(self) -> Self {
        match self {
            Self::Dual(value) => value.value.into_logical(),
            value => value,
        }
    }
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Bytes(s) => std::str::from_utf8(s).ok()?.parse().ok(),
            Self::Dual(value) => value.value.number(),
            Self::Null | Self::Missing | Self::Array(_) | Self::Map(_) => None,
        }
    }
    pub fn borrowed(&self) -> Value<'_> {
        match self {
            Self::Number(n) => Value::Number(*n),
            Self::Bytes(bytes) => Value::Bytes(Cow::Borrowed(bytes)),
            Self::Array(values) => Value::Array(values.iter().map(Value::borrowed).collect()),
            Self::Map(values) => Value::Map(
                values
                    .iter()
                    .map(|(key, value)| (key.clone(), value.borrowed()))
                    .collect(),
            ),
            Self::Dual(value) => Value::Dual(Box::new(DualValue {
                value: value.value.borrowed(),
                rendered: Cow::Borrowed(&value.rendered),
                render_first: value.render_first,
            })),
            Self::Null => Value::Null,
            Self::Missing => Value::Missing,
        }
    }
    pub fn into_owned(self) -> Value<'static> {
        match self {
            Self::Number(n) => Value::Number(n),
            Self::Bytes(bytes) => Value::Bytes(Cow::Owned(bytes.into_owned())),
            Self::Array(values) => {
                Value::Array(values.into_iter().map(Value::into_owned).collect())
            }
            Self::Map(values) => Value::Map(
                values
                    .into_iter()
                    .map(|(key, value)| (key, value.into_owned()))
                    .collect(),
            ),
            Self::Dual(value) => Value::Dual(Box::new(DualValue {
                value: value.value.into_owned(),
                rendered: Cow::Owned(value.rendered.into_owned()),
                render_first: value.render_first,
            })),
            Self::Null => Value::Null,
            Self::Missing => Value::Missing,
        }
    }
    pub fn size(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Dual(value) => {
                std::mem::size_of::<DualValue<'_>>() + value.value.size() + value.rendered.len()
            }
            Self::Array(values) => values
                .iter()
                .map(|value| value.size().saturating_add(32))
                .sum(),
            Self::Map(values) => values
                .iter()
                .map(|(key, value)| key.len().saturating_add(value.size()).saturating_add(64))
                .sum(),
            _ => 32,
        }
    }
    pub fn truth(&self) -> bool {
        match self {
            Self::Number(n) => *n != 0.,
            Self::Bytes(s) => !s.is_empty(),
            Self::Array(values) => !values.is_empty(),
            Self::Dual(value) => value.value.truth(),
            Self::Null | Self::Missing | Self::Map(_) => false,
        }
    }
    pub fn output(self) -> Option<Vec<u8>> {
        match self.into_logical() {
            Self::Bytes(bytes) => Some(bytes.into_owned()),
            value => value.output_ref().map(Cow::into_owned),
        }
    }

    /// Render the scalar result without consuming a cached projection.
    pub fn output_ref(&self) -> Option<Cow<'_, [u8]>> {
        match self {
            Self::Number(n) if n.is_nan() => Some(Cow::Borrowed(if n.is_sign_negative() {
                b"-nan"
            } else {
                b"nan"
            })),
            Self::Number(n) => Some(Cow::Owned(format_number(*n).into_bytes())),
            Self::Bytes(s) => Some(Cow::Borrowed(s)),
            Self::Dual(value) => value.value.output_ref(),
            Self::Array(_) | Self::Map(_) => Some(Cow::Borrowed(&[])),
            Self::Null | Self::Missing => None,
        }
    }
    pub fn compare(&self, rhs: &Self) -> Option<Ordering> {
        match (self, rhs) {
            (Self::Null | Self::Missing, Self::Null | Self::Missing) => Some(Ordering::Equal),
            (Self::Null | Self::Missing, _) => Some(Ordering::Less),
            (_, Self::Null | Self::Missing) => Some(Ordering::Greater),
            (Self::Bytes(a), Self::Bytes(b)) => Some(a.cmp(b)),
            (Self::Dual(a), Self::Dual(b)) => a.value.compare(&b.value),
            (Self::Bytes(a), Self::Dual(_)) => Some(a.as_ref().cmp(b"")),
            (Self::Dual(_), Self::Bytes(b)) => Some(b"".as_slice().cmp(b)),
            (Self::Array(a), Self::Array(b)) => match (a.first(), b.first()) {
                (Some(a), Some(b)) => a.compare(b),
                _ => Some(a.len().cmp(&b.len())),
            },
            (Self::Map(_), Self::Map(_))
            | (Self::Array(_), Self::Map(_))
            | (Self::Map(_), Self::Array(_)) => Some(Ordering::Equal),
            (Self::Bytes(a), Self::Array(_) | Self::Map(_)) => Some(a.as_ref().cmp(b"")),
            (Self::Array(_) | Self::Map(_), Self::Bytes(b)) => Some(b"".as_slice().cmp(b)),
            _ => self.number()?.partial_cmp(&rhs.number()?),
        }
    }

    /// Null ordering uses the logical projection value. A null at the start of
    /// a JSON match sequence must not become a conversion error depending on
    /// which comparisons a sorting algorithm happens to perform.
    pub fn sort_compare(&self, rhs: &Self) -> io::Result<Ordering> {
        match (self.logical(), rhs.logical()) {
            (Value::Null | Value::Missing, Value::Null | Value::Missing) => {
                return Ok(Ordering::Equal);
            }
            (Value::Null | Value::Missing, _) => return Ok(Ordering::Less),
            (_, Value::Null | Value::Missing) => return Ok(Ordering::Greater),
            _ => {}
        }
        if matches!(self, Self::Number(_))
            && matches!(rhs, Self::Bytes(_) | Self::Dual(_))
            && rhs.number().is_none()
            || matches!(rhs, Self::Number(_))
                && matches!(self, Self::Bytes(_) | Self::Dual(_))
                && self.number().is_none()
        {
            return Err(invalid("Error converting string"));
        }
        Ok(self.compare(rhs).unwrap_or(Ordering::Equal))
    }
}

pub enum Expr {
    Number(f64),
    String(Vec<u8>),
    Null,
    Property(Vec<u8>),
    Not(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Function(Vec<u8>, Vec<Expr>),
}
impl Expr {
    pub fn properties(&self) -> Vec<Vec<u8>> {
        fn visit(expr: &Expr, names: &mut Vec<Vec<u8>>) {
            match expr {
                Expr::Property(name) => {
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
                Expr::Not(child) => visit(child, names),
                Expr::Binary(_, left, right) => {
                    visit(left, names);
                    visit(right, names);
                }
                Expr::Function(_, children) => {
                    for child in children {
                        visit(child, names);
                    }
                }
                _ => {}
            }
        }
        let mut names = Vec::new();
        visit(self, &mut names);
        names
    }

    pub fn size(&self) -> usize {
        std::mem::size_of::<Self>()
            + match self {
                Self::String(value) | Self::Property(value) => value.capacity(),
                Self::Not(child) => child.size(),
                Self::Binary(_, left, right) => left.size() + right.size(),
                Self::Function(name, children) => {
                    name.capacity()
                        + children.iter().map(Self::size).sum::<usize>()
                        + children.capacity().saturating_sub(children.len())
                            * std::mem::size_of::<Self>()
                }
                Self::Number(_) | Self::Null => 0,
            }
    }

    pub fn parse(input: &[u8]) -> io::Result<Self> {
        if input.len() > 64 * 1024 {
            return Err(invalid("SEARCH_EXPR expression exceeds service limit"));
        }
        let mut parser = Parser {
            input,
            at: 0,
            nodes: 0,
        };
        let expr = parser.expression(0, 0)?;
        parser.space();
        if parser.at != input.len() {
            return Err(parser.syntax());
        }
        if expr.depth() > 64 {
            return Err(invalid("SEARCH_EXPR expression exceeds service limit"));
        }
        Ok(expr)
    }
    fn depth(&self) -> usize {
        match self {
            Self::Not(child) => child.depth() + 1,
            Self::Binary(_, left, right) => left.depth().max(right.depth()) + 1,
            Self::Function(_, args) => args.iter().map(Self::depth).max().unwrap_or(0) + 1,
            _ => 1,
        }
    }
    pub fn validate(&self, available: &BTreeSet<Vec<u8>>) -> io::Result<()> {
        match self {
            Self::Property(name) if !available.contains(name) => Err(invalid(format!(
                "SEARCH_PROP_NOT_FOUND Property not loaded nor in pipeline: `{}`",
                String::from_utf8_lossy(name)
            ))),
            Self::Not(a) => a.validate(available),
            Self::Binary(_, a, b) => {
                a.validate(available)?;
                b.validate(available)
            }
            Self::Function(_, args) => args.iter().try_for_each(|a| a.validate(available)),
            _ => Ok(()),
        }
    }
    pub fn evaluate<'a>(
        &'a self,
        get: &impl Fn(&[u8]) -> Option<Value<'a>>,
    ) -> io::Result<Value<'a>> {
        self.evaluate_with(get, &mut 0)
    }
    fn evaluate_with<'a>(
        &'a self,
        get: &impl Fn(&[u8]) -> Option<Value<'a>>,
        allocated: &mut usize,
    ) -> io::Result<Value<'a>> {
        match self {
            Self::Number(n) => Ok(Value::Number(*n)),
            Self::String(s) => Ok(Value::Bytes(Cow::Borrowed(s))),
            Self::Null => Ok(Value::Null),
            Self::Property(name) => get(name)
                .map(|v| {
                    if matches!(v, Value::Missing) {
                        Value::Null
                    } else {
                        v
                    }
                })
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, MissingProperty(name.clone()))
                }),
            Self::Not(a) => Ok(Value::Number(f64::from(
                !a.evaluate_with(get, allocated)?.truth(),
            ))),
            Self::Binary(op, a, b) => {
                let a = a.evaluate_with(get, allocated)?;
                if (*op == "&&" && !a.truth()) || (*op == "||" && a.truth()) {
                    return Ok(Value::Number(f64::from(a.truth())));
                }
                let b = b.evaluate_with(get, allocated)?;
                let number = match *op {
                    "&&" | "||" => f64::from(b.truth()),
                    "==" => f64::from(a.compare(&b) == Some(Ordering::Equal)),
                    "!=" => f64::from(a.compare(&b) != Some(Ordering::Equal)),
                    "<" => f64::from(a.compare(&b) == Some(Ordering::Less)),
                    ">" => f64::from(a.compare(&b) == Some(Ordering::Greater)),
                    "<=" => f64::from(a.compare(&b).is_some_and(|v| !v.is_gt())),
                    ">=" => f64::from(a.compare(&b).is_some_and(|v| !v.is_lt())),
                    _ => {
                        let (Some(a), Some(b)) = (a.number(), b.number()) else {
                            return Err(invalid(
                                "SEARCH_NUMERIC_VALUE_INVALID Invalid numeric value",
                            ));
                        };
                        match *op {
                            "+" => a + b,
                            "-" => a - b,
                            "*" => a * b,
                            "/" => a / b,
                            "%" => a % b,
                            "^" => a.powf(b),
                            _ => unreachable!(),
                        }
                    }
                };
                Ok(Value::Number(number))
            }
            Self::Function(name, args) if name == b"exists" => {
                let value = match &args[0] {
                    Self::Property(name) => {
                        get(name).is_some_and(|v| !matches!(v, Value::Null | Value::Missing))
                    }
                    expr => !matches!(
                        expr.evaluate_with(get, allocated)?,
                        Value::Null | Value::Missing
                    ),
                };
                Ok(Value::Number(f64::from(value)))
            }
            Self::Function(name, args) if name == b"case" => {
                let i = if args[0].evaluate_with(get, allocated)?.truth() {
                    1
                } else {
                    2
                };
                args[i].evaluate_with(get, allocated)
            }
            Self::Function(name, args) => {
                let values = args
                    .iter()
                    .map(|arg| arg.evaluate_with(get, allocated))
                    .collect::<io::Result<Vec<_>>>()?;
                let value = function(name, values)?;
                if let Value::Bytes(Cow::Owned(bytes)) = &value {
                    *allocated = allocated.saturating_add(bytes.len());
                    if *allocated > 64 * 1024 * 1024 {
                        return Err(invalid("SEARCH_EXPR expression exceeds memory budget"));
                    }
                }
                Ok(value)
            }
        }
    }
}
fn argument_count(name: &[u8]) -> Option<(usize, usize)> {
    Some(match name {
        b"log" | b"floor" | b"abs" | b"ceil" | b"sqrt" | b"log2" | b"exp" | b"lower" | b"upper"
        | b"strlen" | b"to_number" | b"to_str" | b"exists" => (1, 1),
        b"contains" | b"startswith" => (2, 2),
        b"substr" | b"case" => (3, 3),
        b"format" => (1, usize::MAX),
        _ => return None,
    })
}
fn string<'a>(values: &'a [Value<'_>], name: &[u8], i: usize) -> io::Result<&'a [u8]> {
    if let Value::Bytes(s) = &values[i] {
        return Ok(s);
    }
    Err(invalid(format!(
        "SEARCH_PARSE_ARGS Invalid type ({}) for argument {i} in function '{}'. VALIDATE_ARG__STRING(v, {i}) was false.",
        match values[i] {
            Value::Null | Value::Missing => 3,
            Value::Array(_) => 5,
            Value::Map(_) => 8,
            _ => 1,
        },
        String::from_utf8_lossy(name)
    )))
}
fn function<'a>(name: &[u8], values: Vec<Value<'a>>) -> io::Result<Value<'a>> {
    let mut values: Vec<_> = values.into_iter().map(Value::into_logical).collect();
    let numeric = values[0].number().unwrap_or(f64::NAN);
    let number = match name {
        b"log" => Some(numeric.ln()),
        b"floor" => Some(numeric.floor()),
        b"abs" => Some(numeric.abs()),
        b"ceil" => Some(numeric.ceil()),
        b"sqrt" => Some(numeric.sqrt()),
        b"log2" => Some(numeric.log2()),
        b"exp" => Some(numeric.exp()),
        _ => None,
    };
    if let Some(n) = number {
        return Ok(Value::Number(n));
    }
    match name {
        b"to_number" => values[0].number().map(Value::Number).ok_or_else(|| {
            invalid(format!(
                "SEARCH_PARSE_ARGS to_number: cannot convert string '{}'",
                String::from_utf8_lossy(&match values.remove(0) {
                    Value::Bytes(value) => value.into_owned(),
                    _ => b"(null)".to_vec(),
                })
            ))
        }),
        b"to_str" => Ok(Value::Bytes(Cow::Owned(
            values.remove(0).output().unwrap_or_default(),
        ))),
        b"lower" | b"upper" => {
            let Value::Bytes(s) = values.remove(0) else {
                return Ok(Value::Null);
            };
            Ok(Value::Bytes(Cow::Owned(if name == b"lower" {
                s.to_ascii_lowercase()
            } else {
                s.to_ascii_uppercase()
            })))
        }
        b"strlen" => Ok(Value::Number(string(&values, name, 0)?.len() as f64)),
        b"startswith" | b"contains" => {
            let (text, term) = (string(&values, name, 0)?, string(&values, name, 1)?);
            let n = if name == b"startswith" {
                usize::from(text.starts_with(term))
            } else if term.is_empty() {
                text.len() + 1
            } else {
                text.windows(term.len()).filter(|s| *s == term).count()
            };
            Ok(Value::Number(n as f64))
        }
        b"substr" => {
            let text = string(&values, name, 0)?;
            let offset = values[1]
                .number()
                .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Invalid offset for substr"))?
                as i64;
            let len = values[2]
                .number()
                .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Invalid length for substr"))?
                as i64;
            let start = if offset < 0 {
                (text.len() as i64).saturating_add(offset)
            } else {
                offset
            }
            .clamp(0, text.len() as i64) as usize;
            let left = text.len() - start;
            let count = if len < 0 {
                (left as i64).saturating_add(len).max(0) as usize
            } else {
                len.min(left as i64) as usize
            };
            Ok(Value::Bytes(Cow::Owned(
                text[start..start + count].to_vec(),
            )))
        }
        b"format" => {
            let pattern = string(&values, name, 0)?;
            let mut result = Vec::new();
            let (mut at, mut argument) = (0, 1);
            while at < pattern.len() {
                if pattern[at] != b'%' {
                    result.push(pattern[at]);
                    at += 1;
                    continue;
                }
                let kind = *pattern
                    .get(at + 1)
                    .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Bad format string!"))?;
                at += 2;
                if kind == b'%' {
                    result.push(b'%');
                    continue;
                }
                if argument >= values.len() {
                    return Err(invalid("SEARCH_PARSE_ARGS Not enough arguments for format"));
                }
                if kind != b's' {
                    return Err(invalid("SEARCH_PARSE_ARGS Unknown format specifier passed"));
                }
                let value = match &values[argument] {
                    Value::Null | Value::Missing => Cow::Borrowed(b"(null)".as_slice()),
                    Value::Bytes(s) => Cow::Borrowed(s.as_ref()),
                    Value::Number(n) => Cow::Owned(format_number(*n).into_bytes()),
                    Value::Dual(value) => {
                        Cow::Owned(value.value.borrowed().output().unwrap_or_default())
                    }
                    Value::Array(_) | Value::Map(_) => Cow::Borrowed(b"".as_slice()),
                };
                if result.len().saturating_add(value.len()) > 8 * 1024 * 1024 {
                    return Err(invalid(
                        "SEARCH_EXPR expression result exceeds service limit",
                    ));
                }
                result.extend_from_slice(&value);
                argument += 1;
            }
            Ok(Value::Bytes(Cow::Owned(result)))
        }
        _ => unreachable!(),
    }
}

struct Parser<'a> {
    input: &'a [u8],
    at: usize,
    nodes: usize,
}
impl Parser<'_> {
    fn space(&mut self) {
        while self.input.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn syntax(&self) -> io::Error {
        // The expression lexer keeps the last value token while punctuation
        // advances its error offset. Reconstruct that small diagnostic state
        // only on failure; successful expressions need no token allocations.
        let (mut offset, mut label, mut at) = (0, 0..0, 0);
        while at < self.input.len() {
            if self.input[at].is_ascii_whitespace() {
                at += 1;
                continue;
            }
            if at > self.at {
                break;
            }
            offset = at;
            let byte = self.input[at];
            if byte == b'@' || byte.is_ascii_alphabetic() || byte == b'_' {
                let start = at + usize::from(byte == b'@');
                at = start;
                while self
                    .input
                    .get(at)
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                {
                    at += 1;
                }
                label = start..at;
                if at == start {
                    at += 1;
                }
            } else if byte.is_ascii_digit()
                || byte == b'.'
                || matches!(byte, b'+' | b'-')
                    && self
                        .input
                        .get(at + 1)
                        .is_some_and(|byte| byte.is_ascii_digit() || *byte == b'.')
            {
                let start = at;
                at += 1;
                while self.input.get(at).is_some_and(|byte| {
                    byte.is_ascii_digit()
                        || matches!(*byte, b'.' | b'e' | b'E')
                        || matches!(*byte, b'+' | b'-') && matches!(self.input[at - 1], b'e' | b'E')
                }) {
                    at += 1;
                }
                label = start..at;
            } else if matches!(byte, b'\'' | b'"') {
                let start = at + 1;
                at = start;
                while self.input.get(at).is_some_and(|next| *next != byte) {
                    if self.input[at] == b'\\' {
                        at += 1;
                    }
                    at = (at + 1).min(self.input.len());
                }
                label = start..at;
                at += usize::from(at < self.input.len());
            } else {
                at += 1;
            }
        }
        invalid(format!(
            "SEARCH_EXPR Syntax error at offset {} near '{}'",
            offset,
            String::from_utf8_lossy(&self.input[label])
        ))
    }
    fn expression(&mut self, minimum: u8, depth: usize) -> io::Result<Expr> {
        if depth > 64 || self.nodes >= 4096 {
            return Err(invalid("SEARCH_EXPR expression exceeds service limit"));
        }
        self.nodes += 1;
        self.space();
        let mut lhs = self.atom(depth)?;
        loop {
            self.space();
            let Some((operator, precedence)) = self.operator() else {
                break;
            };
            if precedence < minimum {
                break;
            }
            self.at += operator.len();
            let rhs = self.expression(precedence + u8::from(operator != "^"), depth + 1)?;
            if lhs.depth().max(rhs.depth()) >= 64 {
                return Err(invalid("SEARCH_EXPR expression exceeds service limit"));
            }
            lhs = Expr::Binary(operator, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn operator(&self) -> Option<(&'static str, u8)> {
        let rest = &self.input[self.at..];
        if rest.first().is_some_and(|c| matches!(c, b'+' | b'-'))
            && rest
                .get(1)
                .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
        {
            return None;
        }
        [
            ("||", 1),
            ("&&", 2),
            ("==", 4),
            ("!=", 4),
            ("<=", 4),
            (">=", 4),
            ("<", 4),
            (">", 4),
            ("+", 5),
            ("-", 5),
            ("*", 6),
            ("/", 6),
            ("%", 6),
            ("^", 7),
        ]
        .into_iter()
        .find(|(s, _)| rest.starts_with(s.as_bytes()))
    }
    fn atom(&mut self, depth: usize) -> io::Result<Expr> {
        let first = *self.input.get(self.at).ok_or_else(|| self.syntax())?;
        if first == b'!' {
            self.at += 1;
            return Ok(Expr::Not(Box::new(self.expression(3, depth + 1)?)));
        }
        if first == b'(' {
            self.at += 1;
            let value = self.expression(0, depth + 1)?;
            self.space();
            if self.input.get(self.at) != Some(&b')') {
                return Err(self.syntax());
            }
            self.at += 1;
            return Ok(value);
        }
        if matches!(first, b'\'' | b'"') {
            self.at += 1;
            let mut text = Vec::new();
            while let Some(&c) = self.input.get(self.at) {
                self.at += 1;
                if c == first {
                    return Ok(Expr::String(text));
                }
                if c == b'\\' {
                    let c = *self.input.get(self.at).ok_or_else(|| self.syntax())?;
                    self.at += 1;
                    text.push(c);
                } else {
                    text.push(c);
                }
            }
            return Err(self.syntax());
        }
        if first == b'@' {
            self.at += 1;
            return Ok(Expr::Property(self.name()?.to_vec()));
        }
        if matches!(first, b'+' | b'-' | b'.' | b'0'..=b'9') {
            let start = self.at;
            self.at += 1;
            while let Some(&c) = self.input.get(self.at) {
                if c.is_ascii_digit()
                    || matches!(c, b'.' | b'e' | b'E')
                    || (matches!(c, b'+' | b'-') && matches!(self.input[self.at - 1], b'e' | b'E'))
                {
                    self.at += 1;
                } else {
                    break;
                }
            }
            let value = std::str::from_utf8(&self.input[start..self.at])
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| self.syntax())?;
            return Ok(Expr::Number(value));
        }
        let name = self.name()?.to_vec();
        if name == b"NULL" {
            return Ok(Expr::Null);
        }
        self.space();
        if self.input.get(self.at) != Some(&b'(') {
            return Err(invalid(format!(
                "SEARCH_EXPR Unknown symbol '{}'",
                String::from_utf8_lossy(&name)
            )));
        }
        self.at += 1;
        self.space();
        let mut args = Vec::new();
        if self.input.get(self.at) == Some(&b',') {
            self.at += 1;
        }
        while self.input.get(self.at) != Some(&b')') {
            args.push(self.expression(0, depth + 1)?);
            self.space();
            if self.input.get(self.at) == Some(&b')') {
                break;
            }
            if self.input.get(self.at) != Some(&b',') {
                return Err(self.syntax());
            }
            self.at += 1;
        }
        self.at += 1;
        let Some((min, max)) = argument_count(&name) else {
            return Err(invalid(format!(
                "SEARCH_EXPR Unknown function name '{}'",
                String::from_utf8_lossy(&name)
            )));
        };
        if !(min..=max).contains(&args.len()) {
            return Err(invalid(format!(
                "SEARCH_EXPR Function '{}' expects {} arguments, but got {}",
                String::from_utf8_lossy(&name),
                min,
                args.len()
            )));
        }
        Ok(Expr::Function(name, args))
    }
    fn name(&mut self) -> io::Result<&[u8]> {
        let start = self.at;
        while self
            .input
            .get(self.at)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        {
            self.at += 1;
        }
        if start == self.at {
            return Err(self.syntax());
        }
        Ok(&self.input[start..self.at])
    }
}

// RediSearch renders distances as twelve significant digits.
pub fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.is_nan() {
        return if value.is_sign_negative() {
            "-nan"
        } else {
            "nan"
        }
        .to_owned();
    }
    if !value.is_finite() {
        return value.to_string();
    }
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
        return (value as i64).to_string();
    }
    let scientific = format!("{value:.11e}");
    let (mantissa, exp) = scientific.split_once('e').unwrap();
    let exponent: i32 = exp.parse().unwrap();
    if !(-4..12).contains(&exponent) {
        return format!(
            "{}e{exponent:+03}",
            mantissa.trim_end_matches('0').trim_end_matches('.')
        );
    }
    let digits = (11 - exponent).max(0) as usize;
    let fixed = format!("{value:.digits$}");
    if fixed.contains('.') {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        fixed
    }
}
