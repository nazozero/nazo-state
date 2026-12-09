use super::{DocumentPath, Expr, Value};
use std::io;

const TERM: &str = "decimal, from_current, from_root, boolean_true, boolean_false, null, array_literal, object_literal, function_name";
const OPERATORS: &str = "add, sub, mul, div, rem";

fn error(position: usize, expected: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "Error occurred at position {position}, Error at position {position}: expected one of the following: {expected}"
        ),
    )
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
pub(in crate::native::json) fn parse(source: &str) -> io::Result<Expr> {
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
impl<'a> Parser<'a> {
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
                let path = self.path()?;
                self.tail = Tail::Path;
                Ok(Expr::Path(DocumentPath::parse_plain(&path)?))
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
