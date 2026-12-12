use super::predicate::{Compare, Predicate};
use super::{DocumentPath, Expr, Value};
use std::io;

const TERM: &str = "decimal, from_current, from_root, boolean_true, boolean_false, null, array_literal, object_literal, function_name";
const OPERATORS: &str = "add, sub, mul, div, rem";

#[derive(Debug)]
struct ParseFailure {
    position: usize,
    expected: String,
}
impl std::fmt::Display for ParseFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Error occurred at position {}, Error at position {}: expected one of the following: {}",
            self.position, self.position, self.expected
        )
    }
}
impl std::error::Error for ParseFailure {}
fn error(position: usize, expected: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        ParseFailure {
            position,
            expected: expected.to_owned(),
        },
    )
}
fn shifted(failure: io::Error, offset: usize) -> io::Error {
    if let Some(parsed) = failure
        .get_ref()
        .and_then(|error| error.downcast_ref::<ParseFailure>())
    {
        error(parsed.position.saturating_add(offset), &parsed.expected)
    } else {
        failure
    }
}

pub(in crate::native::json) fn modern(source: &str) -> bool {
    fn rooted(bytes: &[u8]) -> bool {
        bytes.first() == Some(&b'(')
            || bytes.first() == Some(&b'$')
                && (bytes.len() == 1 || matches!(bytes.get(1), Some(b'.' | b'[' | b'~')))
    }
    let bytes = source.as_bytes();
    if rooted(bytes) {
        return true;
    }
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        return rooted(source[1..].trim_start_matches(' ').as_bytes());
    }
    let count = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
        .count();
    count != 0
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        && source[count..].trim_start_matches(' ').starts_with('(')
}

pub(in crate::native::json) fn looks_computed(source: &str) -> bool {
    let mut brackets = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (index, byte) in source.bytes().enumerate() {
        if let Some(end) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == end {
                quote = None;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'[' => brackets += 1,
            b']' => brackets = brackets.saturating_sub(1),
            b'(' | b')' | b'~' | b' ' if brackets == 0 => return true,
            b'+' | b'-' if brackets == 0 && index == 0 => return true,
            b'*' if brackets == 0
                && !matches!(
                    source.as_bytes().get(index.wrapping_sub(1)),
                    Some(b'$' | b'@' | b'.')
                ) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

#[derive(Clone, Copy)]
enum Tail {
    Plain,
    Path,
    Method,
    Keys,
}
impl Tail {
    fn expected(self, end: bool) -> String {
        let mut expected = if end {
            format!("EOI, {OPERATORS}")
        } else {
            OPERATORS.to_owned()
        };
        match self {
            Self::Path => expected.push_str(", postfix_method, get_keys_op, '..'"),
            Self::Method => expected.push_str(", postfix_method"),
            _ => {}
        }
        expected
    }
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
    depth: usize,
    tail: Tail,
}
fn preflight(source: &str) -> io::Result<()> {
    let (mut depth, mut quote, mut escaped) = (0usize, None, false);
    for byte in source.bytes() {
        if let Some(end) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == end {
                quote = None;
            }
        } else {
            match byte {
                b'\'' | b'"' => quote = Some(byte),
                b'(' | b'[' | b'{' => {
                    depth += 1;
                    if depth > 128 {
                        return Err(super::invalid(
                            "Error occurred at position 0, JSONPath nesting too deep (max depth 128)",
                        ));
                    }
                }
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    Ok(())
}

pub(in crate::native::json) fn parse(source: &str) -> io::Result<Expr> {
    preflight(source)?;
    let mut parser = Parser {
        source,
        position: 0,
        depth: 0,
        tail: Tail::Plain,
    };
    let result = parser.expression(0)?;
    parser.spaces();
    if parser.position != source.len() {
        return Err(error(parser.position, &parser.tail.expected(true)));
    }
    Ok(result)
}
pub(in crate::native::json) fn parse_predicate(
    source: &str,
    offset: usize,
) -> io::Result<Predicate> {
    parse_predicate_inner(source).map_err(|error| shifted(error, offset))
}
fn parse_predicate_inner(source: &str) -> io::Result<Predicate> {
    preflight(source)?;
    let mut parser = Parser {
        source,
        position: 0,
        depth: 0,
        tail: Tail::Plain,
    };
    let result = parser.predicate_or()?;
    parser.spaces();
    if parser.position != source.len() {
        return Err(error(parser.position, "EOI, filter_relation"));
    }
    Ok(result)
}

impl<'a> Parser<'a> {
    fn consume(&mut self, token: &str) -> bool {
        if self.source[self.position..].starts_with(token) {
            self.position += token.len();
            true
        } else {
            false
        }
    }
    fn predicate_or(&mut self) -> io::Result<Predicate> {
        let mut value = self.predicate_and()?;
        loop {
            self.spaces();
            if !self.consume("||") {
                break;
            }
            value = Predicate::Or(Box::new(value), Box::new(self.predicate_and()?));
        }
        Ok(value)
    }
    fn predicate_and(&mut self) -> io::Result<Predicate> {
        let mut value = self.predicate_atom()?;
        loop {
            self.spaces();
            if !self.consume("&&") {
                break;
            }
            value = Predicate::And(Box::new(value), Box::new(self.predicate_atom()?));
        }
        Ok(value)
    }
    fn predicate_atom(&mut self) -> io::Result<Predicate> {
        self.spaces();
        self.depth += 1;
        if self.depth > 128 {
            return Err(error(self.position, "filter"));
        }
        let value = if self.consume("!") {
            Predicate::Not(Box::new(self.predicate_atom()?))
        } else if self.grouped_filter() {
            self.position += 1;
            let value = self.predicate_or()?;
            self.close(b')')?;
            value
        } else {
            let left = self.expression(0)?;
            self.spaces();
            if let Some(operator) = self.comparison() {
                Predicate::Compare(operator, left, self.expression(0)?)
            } else {
                Predicate::Test(left)
            }
        };
        self.depth -= 1;
        Ok(value)
    }
    fn comparison(&mut self) -> Option<Compare> {
        for (token, operator) in [
            (">=", Compare::Ge),
            (">", Compare::Gt),
            ("<=", Compare::Le),
            ("<", Compare::Lt),
            ("==", Compare::Eq),
            ("!=", Compare::Ne),
            ("=~", Compare::Regex),
            ("subsetof", Compare::Subset),
            ("anyof", Compare::Any),
            ("noneof", Compare::None),
            ("sizeof", Compare::Size),
            ("size", Compare::Size),
            ("empty", Compare::Empty),
            ("nin", Compare::NotIn),
            ("in", Compare::In),
        ] {
            let remaining = &self.source[self.position..];
            if remaining.starts_with(token)
                && (!token.as_bytes()[0].is_ascii_alphabetic()
                    || !remaining
                        .as_bytes()
                        .get(token.len())
                        .is_some_and(|v| v.is_ascii_alphanumeric() || *v == b'_'))
            {
                self.position += token.len();
                return Some(operator);
            }
        }
        None
    }
    fn grouped_filter(&mut self) -> bool {
        if self.byte() != Some(b'(') {
            return false;
        }
        let (mut depth, mut quote, mut escaped) = (0usize, None, false);
        let start = self.position;
        for (offset, byte) in self.source.as_bytes()[start..].iter().copied().enumerate() {
            if let Some(end) = quote {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == end {
                    quote = None;
                }
                continue;
            }
            match byte {
                b'\'' | b'"' => quote = Some(byte),
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        self.position = start + offset + 1;
                        self.spaces();
                        let arithmetic = self.byte().is_some_and(|v| b"+-*/%".contains(&v));
                        let comparison = self.comparison().is_some();
                        self.position = start;
                        return !arithmetic && !comparison;
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn byte(&self) -> Option<u8> {
        self.source.as_bytes().get(self.position).copied()
    }
    fn spaces(&mut self) {
        while self.byte() == Some(b' ') {
            self.position += 1;
        }
    }
    fn expression(&mut self, precedence: u8) -> io::Result<Expr> {
        self.depth += 1;
        if self.depth > 128 {
            return Err(super::invalid(
                "Error occurred at position 0, JSONPath nesting too deep (max depth 128)",
            ));
        }
        self.spaces();
        let mut left = self.factor()?;
        loop {
            self.spaces();
            let Some(operator) = self.byte() else { break };
            let level = match operator {
                b'+' | b'-' => 1,
                b'*' | b'/' | b'%' => 2,
                _ => break,
            };
            if level < precedence {
                break;
            }
            self.position += 1;
            let right = self.expression(level + 1)?;
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
        self.depth -= 1;
        Ok(left)
    }
    fn factor(&mut self) -> io::Result<Expr> {
        self.spaces();
        let sign = self.byte().filter(|byte| matches!(byte, b'+' | b'-'));
        if sign.is_some() {
            self.position += 1;
            self.spaces();
        }
        let result = if self.byte() == Some(b'(') {
            self.position += 1;
            let result = self.expression(0)?;
            self.spaces();
            if self.byte() != Some(b')') {
                return Err(error(self.position, &self.tail.expected(false)));
            }
            self.position += 1;
            self.tail = Tail::Plain;
            result
        } else {
            let mut result = self.term("arith_factor")?;
            self.spaces();
            if self.byte() == Some(b'~') {
                self.position += 1;
                self.tail = Tail::Keys;
                result = Expr::Function("keys".to_owned(), vec![result]);
            } else {
                while self.byte() == Some(b'.') {
                    let start = self.position;
                    self.position += 1;
                    let name = self.name();
                    self.spaces();
                    if name.is_empty() || self.byte() != Some(b'(') {
                        self.position = start;
                        break;
                    }
                    self.position += 1;
                    let mut args = vec![result];
                    self.arguments(&mut args, true)?;
                    result = Expr::Function(name.to_owned(), args);
                    self.tail = Tail::Method;
                    self.spaces();
                }
            }
            result
        };
        Ok(match sign {
            Some(sign) => Expr::Unary(sign == b'-', Box::new(result)),
            None => result,
        })
    }
    fn term(&mut self, expected: &str) -> io::Result<Expr> {
        self.spaces();
        let start = self.position;
        self.tail = Tail::Plain;
        match self.byte() {
            Some(b'$' | b'@') => {
                let current = self.byte() == Some(b'@');
                let path = self.path()?;
                self.tail = Tail::Path;
                let path =
                    DocumentPath::parse_plain(&path).map_err(|error| shifted(error, start))?;
                Ok(if current {
                    Expr::Current(path)
                } else {
                    Expr::Path(path)
                })
            }
            Some(b'\'' | b'"' | b'[' | b'{' | b'0'..=b'9' | b'-') => {
                self.literal().map(Expr::Literal)
            }
            Some(_) => {
                let name = self.name();
                if name.is_empty() {
                    return Err(error(start, expected));
                }
                let literal = match name {
                    "true" => Some(Value::Bool(true)),
                    "false" => Some(Value::Bool(false)),
                    "null" => Some(Value::Null),
                    _ => None,
                };
                if let Some(value) = literal {
                    return Ok(Expr::Literal(value));
                }
                self.spaces();
                if self.byte() != Some(b'(') {
                    return Err(error(self.position, "function_name"));
                }
                self.position += 1;
                let mut args = Vec::new();
                self.arguments(&mut args, false)?;
                self.tail = Tail::Plain;
                Ok(Expr::Function(name.to_owned(), args))
            }
            None => Err(error(start, expected)),
        }
    }
    fn arguments(&mut self, args: &mut Vec<Expr>, expression: bool) -> io::Result<()> {
        self.spaces();
        if self.byte() == Some(b')') {
            self.position += 1;
            return Ok(());
        }
        loop {
            args.push(if expression {
                self.expression(0)?
            } else {
                self.term(TERM)?
            });
            self.spaces();
            if !expression && matches!(self.tail, Tail::Path) && self.byte() == Some(b'.') {
                let dot = self.position;
                self.position += 1;
                let named = !self.name().is_empty();
                self.spaces();
                let method = named && self.byte() == Some(b'(');
                self.position = dot;
                if method {
                    return Err(error(
                        dot + 1,
                        "'*', unexpected tokens found: function_name",
                    ));
                }
            }
            match self.byte() {
                Some(b')') => {
                    self.position += 1;
                    return Ok(());
                }
                Some(b',') => {
                    self.position += 1;
                }
                _ => {
                    return Err(error(
                        self.position,
                        if expression {
                            "arith_factor"
                        } else if matches!(self.tail, Tail::Path) {
                            "'..'"
                        } else {
                            TERM
                        },
                    ));
                }
            }
        }
    }
    fn name(&mut self) -> &'a str {
        let start = self.position;
        if !self.byte().is_some_and(|byte| byte.is_ascii_alphabetic()) {
            return &self.source[start..start];
        }
        self.position += 1;
        while self
            .byte()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.position += 1;
        }
        &self.source[start..self.position]
    }
    fn path(&mut self) -> io::Result<String> {
        let start = self.position;
        self.position += 1;
        loop {
            let before_space = self.position;
            self.spaces();
            match self.byte() {
                Some(b'[') => self.bracket()?,
                Some(b'.') => {
                    let dot = self.position;
                    self.position += 1;
                    if self.byte() == Some(b'.') {
                        self.position += 1;
                    } else {
                        let name_start = self.position;
                        self.name();
                        self.spaces();
                        let method = self.byte() == Some(b'(');
                        self.position = name_start;
                        if method {
                            self.position = dot;
                            break;
                        }
                    }
                    if self.byte() == Some(b'[') {
                        self.bracket()?;
                    } else if self.byte() == Some(b'*') {
                        self.position += 1;
                    } else {
                        self.segment();
                    }
                }
                Some(b'*') if self.position == start + 1 => {
                    self.position += 1;
                }
                Some(byte) if self.position == start + 1 && segment_char(byte) => self.segment(),
                _ => {
                    self.position = before_space;
                    break;
                }
            }
        }
        let mut path = self.source[start..self.position]
            .trim_end_matches(' ')
            .to_owned();
        if path.starts_with('@') {
            path.replace_range(..1, "$");
        }
        Ok(path)
    }
    fn segment(&mut self) {
        while self.byte().is_some_and(segment_char) {
            self.position += 1;
        }
    }
    fn bracket(&mut self) -> io::Result<()> {
        let mut depth = 0usize;
        let mut quote = None;
        let mut escaped = false;
        while let Some(byte) = self.byte() {
            self.position += 1;
            if let Some(end) = quote {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == end {
                    quote = None;
                }
                continue;
            }
            match byte {
                b'\'' | b'"' => quote = Some(byte),
                b'[' => {
                    depth += 1;
                    if depth > 128 {
                        return Err(error(self.position, "arith_factor"));
                    }
                }
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err(error(self.position, "arith_factor"))
    }
    fn literal(&mut self) -> io::Result<Value> {
        self.spaces();
        match self.byte() {
            Some(b'\'' | b'"') => self.string().map(Value::String),
            Some(b'[') => {
                self.position += 1;
                self.spaces();
                let mut values = Vec::new();
                if self.byte() != Some(b']') {
                    loop {
                        values.push(self.literal()?);
                        self.spaces();
                        if self.byte() != Some(b',') {
                            break;
                        }
                        self.position += 1;
                    }
                }
                self.close(b']')?;
                Ok(Value::Array(values))
            }
            Some(b'{') => {
                self.position += 1;
                self.spaces();
                let mut values = serde_json::Map::new();
                if self.byte() != Some(b'}') {
                    loop {
                        self.spaces();
                        let key = self.string()?;
                        self.spaces();
                        self.close(b':')?;
                        values.insert(key, self.literal()?);
                        self.spaces();
                        if self.byte() != Some(b',') {
                            break;
                        }
                        self.position += 1;
                    }
                }
                self.close(b'}')?;
                Ok(Value::Object(values))
            }
            Some(b'-' | b'0'..=b'9') => {
                let start = self.position;
                if self.byte() == Some(b'-') {
                    self.position += 1;
                }
                if self.byte() == Some(b'0') {
                    self.position += 1;
                } else {
                    while self.byte().is_some_and(|byte| byte.is_ascii_digit()) {
                        self.position += 1;
                    }
                }
                if self.byte() == Some(b'.') {
                    self.position += 1;
                    let digits = self.position;
                    while self.byte().is_some_and(|byte| byte.is_ascii_digit()) {
                        self.position += 1;
                    }
                    if self.position == digits {
                        return Err(error(self.position, "decimal"));
                    }
                }
                let text = &self.source[start..self.position];
                if let Ok(value) = text.parse::<i64>() {
                    Ok(Value::from(value))
                } else {
                    text.parse::<f64>()
                        .ok()
                        .and_then(serde_json::Number::from_f64)
                        .map(Value::Number)
                        .ok_or_else(|| error(start, "decimal"))
                }
            }
            _ => {
                let start = self.position;
                match self.name() {
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    "null" => Ok(Value::Null),
                    _ => Err(error(start, TERM)),
                }
            }
        }
    }
    fn close(&mut self, byte: u8) -> io::Result<()> {
        self.spaces();
        if self.byte() != Some(byte) {
            return Err(error(self.position, TERM));
        }
        self.position += 1;
        Ok(())
    }
    fn string(&mut self) -> io::Result<String> {
        let quote = self
            .byte()
            .filter(|byte| matches!(byte, b'\'' | b'"'))
            .ok_or_else(|| error(self.position, TERM))?;
        self.position += 1;
        let start = self.position;
        let mut out = Vec::new();
        while let Some(byte) = self.byte() {
            self.position += 1;
            if byte == quote {
                return String::from_utf8(out).map_err(super::super::json_error);
            }
            if byte == b'\\' {
                match self.byte() {
                    Some(byte) if byte == quote || byte == b'\\' => {
                        out.push(byte);
                        self.position += 1;
                    }
                    _ => return Err(error(self.position, "string_value")),
                }
            } else {
                out.push(byte);
            }
        }
        Err(error(start, "string_value"))
    }
}

fn segment_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-_`+#%$^/:".contains(&byte)
}
