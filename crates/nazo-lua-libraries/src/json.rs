use crate::{Config, Result, argument_error, bytes, error, number, parse_number, type_name};
use omnilua::{BudgetBuffer, Lua, Table, Value, Variadic};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Settings {
    sparse_convert: bool,
    sparse_ratio: usize,
    sparse_safe: usize,
    encode_depth: usize,
    decode_depth: usize,
    precision: usize,
    keep_buffer: bool,
    encode_invalid: u8,
    decode_invalid: bool,
    array_mt: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sparse_convert: false,
            sparse_ratio: 2,
            sparse_safe: 10,
            encode_depth: 1000,
            decode_depth: 1000,
            precision: 14,
            keep_buffer: true,
            encode_invalid: 0,
            decode_invalid: true,
            array_mt: false,
        }
    }
}

pub(crate) fn format_number(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "nan"
        } else if value.is_sign_negative() {
            "-inf"
        } else {
            "inf"
        }
        .to_owned();
    }
    let scientific = format!("{:.*e}", precision - 1, value);
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific exponent");
    let exponent = exponent.parse::<i32>().expect("integer exponent");
    if exponent < -4 || exponent >= precision as i32 {
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        format!(
            "{mantissa}e{}{exponent:02}",
            if exponent >= 0 { "+" } else { "-" },
            exponent = exponent.unsigned_abs()
        )
    } else {
        let decimal_places = (precision as i32 - exponent - 1).max(0) as usize;
        let fixed = format!("{value:.decimal_places$}");
        if fixed.contains('.') {
            fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            fixed
        }
    }
}

fn string(output: &mut BudgetBuffer<u8>, value: &[u8]) {
    output.push(b'"');
    for byte in value {
        match byte {
            b'"' | b'\\' | b'/' => {
                output.push(b'\\');
                output.push(*byte);
            }
            8 => output.extend_from_slice(b"\\b"),
            9 => output.extend_from_slice(b"\\t"),
            10 => output.extend_from_slice(b"\\n"),
            12 => output.extend_from_slice(b"\\f"),
            13 => output.extend_from_slice(b"\\r"),
            0..=31 | 127 => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                output.extend_from_slice(&[
                    b'\\',
                    b'u',
                    b'0',
                    b'0',
                    HEX[(byte >> 4) as usize],
                    HEX[(byte & 15) as usize],
                ]);
            }
            _ => output.push(*byte),
        }
    }
    output.push(b'"');
}

fn append_number(output: &mut BudgetBuffer<u8>, value: f64, settings: &Settings) -> Result<()> {
    if !value.is_finite() {
        match settings.encode_invalid {
            0 => return Err(error("Cannot serialise number: must not be NaN or Inf")),
            2 => {
                output.extend_from_slice(b"null");
                return Ok(());
            }
            _ => {}
        }
    }
    output.extend_from_slice(format_number(value, settings.precision).as_bytes());
    Ok(())
}

enum EncodeTask {
    Value(Value, usize),
    Array {
        table: Table,
        next: usize,
        length: usize,
        depth: usize,
    },
    Object {
        pairs: BudgetBuffer<(Value, Value)>,
        position: usize,
        first: bool,
        depth: usize,
    },
}

fn encode(value: Value, output: &mut BudgetBuffer<u8>, settings: &Settings) -> Result<()> {
    let mut tasks = BudgetBuffer::new();
    tasks.push(EncodeTask::Value(value, 0));
    while let Some(task) = tasks.pop() {
        match task {
            EncodeTask::Array {
                table,
                next,
                length,
                depth,
            } => {
                if next > length {
                    output.push(b']');
                    continue;
                }
                if next > 1 {
                    output.push(b',');
                }
                let value = table.raw_get::<_, Value>(next)?;
                tasks.push(EncodeTask::Array {
                    table,
                    next: next + 1,
                    length,
                    depth,
                });
                tasks.push(EncodeTask::Value(value, depth));
            }
            EncodeTask::Object {
                mut pairs,
                position,
                first,
                depth,
            } => {
                let Some((key, value)) = pairs
                    .get_mut(position)
                    .map(|pair| std::mem::replace(pair, (Value::Nil, Value::Nil)))
                else {
                    output.push(b'}');
                    continue;
                };
                if !first {
                    output.push(b',');
                }
                match key {
                    Value::String(key) => string(output, &key.as_budget_bytes()?),
                    Value::Integer(key) => {
                        output.push(b'"');
                        append_number(output, key as f64, settings)?;
                        output.push(b'"');
                    }
                    Value::Number(key) => {
                        output.push(b'"');
                        append_number(output, key, settings)?;
                        output.push(b'"');
                    }
                    other => {
                        return Err(error(format_args!(
                            "Cannot serialise {}: table key must be a number or string",
                            type_name(Some(&other))
                        )));
                    }
                }
                output.push(b':');
                tasks.push(EncodeTask::Object {
                    pairs,
                    position: position + 1,
                    first: false,
                    depth,
                });
                tasks.push(EncodeTask::Value(value, depth));
            }
            EncodeTask::Value(value, depth) => match value {
                Value::Nil => output.extend_from_slice(b"null"),
                Value::LightUserData(pointer) if pointer.is_null() => {
                    output.extend_from_slice(b"null")
                }
                Value::Boolean(value) => {
                    output.extend_from_slice(if value { b"true" } else { b"false" })
                }
                Value::Number(value) => append_number(output, value, settings)?,
                Value::Integer(value) => append_number(output, value as f64, settings)?,
                Value::String(value) => string(output, &value.as_budget_bytes()?),
                Value::Table(table) => {
                    let depth = depth + 1;
                    if depth > settings.encode_depth {
                        return Err(error(format_args!(
                            "Cannot serialise, excessive nesting ({depth})"
                        )));
                    }
                    let forced_array = if let Some(metatable) = table.get_metatable()? {
                        !matches!(
                            metatable.raw_get::<_, Value>("__is_cjson_array")?,
                            Value::Nil | Value::Boolean(false)
                        )
                    } else {
                        false
                    };
                    let pairs = table.raw_budget_pairs()?;
                    let mut length = 0usize;
                    let mut array = true;
                    for (key, _) in &pairs {
                        let index = match key {
                            Value::Integer(value) => *value as f64,
                            Value::Number(value) => *value,
                            _ => {
                                array = false;
                                break;
                            }
                        };
                        if !index.is_finite()
                            || index < 1.0
                            || index.fract() != 0.0
                            || index >= usize::MAX as f64
                        {
                            array = false;
                            break;
                        }
                        length = length.max(index as usize);
                    }
                    if forced_array {
                        array = true;
                        length = table.len()? as usize;
                    } else if array
                        && settings.sparse_ratio != 0
                        && length > pairs.len().saturating_mul(settings.sparse_ratio)
                        && length > settings.sparse_safe
                    {
                        if !settings.sparse_convert {
                            return Err(error("Cannot serialise table: excessively sparse array"));
                        }
                        array = false;
                    }
                    if array && (length > 0 || forced_array) {
                        output.push(b'[');
                        tasks.push(EncodeTask::Array {
                            table,
                            next: 1,
                            length,
                            depth,
                        });
                    } else {
                        output.push(b'{');
                        tasks.push(EncodeTask::Object {
                            pairs,
                            position: 0,
                            first: true,
                            depth,
                        });
                    }
                }
                other => {
                    return Err(error(format_args!(
                        "Cannot serialise {}: type not supported",
                        type_name(Some(&other))
                    )));
                }
            },
        }
    }
    Ok(())
}

struct Parser<'a> {
    input: &'a [u8],
    position: usize,
    settings: &'a Settings,
}

enum DecodeFrame {
    Array { table: Table, index: usize },
    Object { table: Table, key: BudgetBuffer<u8> },
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.input
            .get(self.position)
            .copied()
            .filter(|byte| *byte != 0)
    }
    fn whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.position += 1;
        }
    }

    fn expected(&self, expected: &str, found: Option<&str>) -> crate::Error {
        let token = found.unwrap_or_else(|| match self.peek() {
            None => "T_END",
            Some(b'{') => "T_OBJ_BEGIN",
            Some(b'}') => "T_OBJ_END",
            Some(b'[') => "T_ARR_BEGIN",
            Some(b']') => "T_ARR_END",
            Some(b':') => "T_COLON",
            Some(b',') => "T_COMMA",
            Some(b'"') => "T_STRING",
            Some(b'-' | b'0'..=b'9') => "T_NUMBER",
            Some(b't') if self.input[self.position..].starts_with(b"true") => "T_BOOLEAN",
            Some(b'f') if self.input[self.position..].starts_with(b"false") => "T_BOOLEAN",
            Some(b'n') if self.input[self.position..].starts_with(b"null") => "T_NULL",
            _ => "invalid token",
        });
        error(format_args!(
            "Expected {expected} but found {token} at character {}",
            self.position + 1
        ))
    }

    fn hex4(&mut self) -> Result<u32> {
        let mut value = 0;
        for _ in 0..4 {
            let digit = self
                .peek()
                .and_then(|byte| (byte as char).to_digit(16))
                .ok_or_else(|| self.expected("value", Some("invalid unicode escape code")))?;
            value = value * 16 + digit;
            self.position += 1;
        }
        Ok(value)
    }

    fn string(&mut self) -> Result<BudgetBuffer<u8>> {
        if self.peek() != Some(b'"') {
            return Err(self.expected("object key string", None));
        }
        self.position += 1;
        let mut output = BudgetBuffer::new();
        loop {
            let byte = self
                .peek()
                .ok_or_else(|| self.expected("value", Some("unexpected end of string")))?;
            if byte == b'"' {
                self.position += 1;
                return Ok(output);
            }
            if byte != b'\\' {
                output.push(byte);
                self.position += 1;
                continue;
            }
            let escape_start = self.position;
            self.position += 1;
            let escaped = match self.peek() {
                Some(b'"') => b'"',
                Some(b'\\') => b'\\',
                Some(b'/') => b'/',
                Some(b'b') => 8,
                Some(b't') => 9,
                Some(b'n') => 10,
                Some(b'f') => 12,
                Some(b'r') => 13,
                Some(b'u') => {
                    self.position += 1;
                    let decoded = (|| {
                        let mut code = self.hex4()?;
                        if (0xd800..=0xdfff).contains(&code) {
                            if code >= 0xdc00
                                || self.input.get(self.position..self.position + 2) != Some(b"\\u")
                            {
                                return Err(error("invalid unicode escape code"));
                            }
                            self.position += 2;
                            let low = self.hex4()?;
                            if !(0xdc00..=0xdfff).contains(&low) {
                                return Err(error("invalid unicode escape code"));
                            }
                            code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                        }
                        char::from_u32(code).ok_or_else(|| error("invalid unicode escape code"))
                    })();
                    let character = match decoded {
                        Ok(value) => value,
                        Err(_) => {
                            self.position = escape_start;
                            return Err(self.expected("value", Some("invalid unicode escape code")));
                        }
                    };
                    let mut buffer = [0; 4];
                    output.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
                    continue;
                }
                _ => {
                    self.position = escape_start;
                    return Err(self.expected("value", Some("invalid escape code")));
                }
            };
            output.push(escaped);
            self.position += 1;
        }
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.position;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.position += 1;
        }
        let body = self.position;
        let remainder = &self.input[body..];
        let invalid = self.input[start] == b'+'
            || remainder.get(..2).is_some_and(|prefix| {
                prefix[0] == b'0'
                    && (prefix[1].is_ascii_digit() || prefix[1].eq_ignore_ascii_case(&b'x'))
            })
            || remainder.get(..3).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case(b"inf") || prefix.eq_ignore_ascii_case(b"nan")
            });
        if invalid && !self.settings.decode_invalid {
            self.position = start;
            return Err(self.expected("value", Some("invalid number")));
        }
        if remainder
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"inf"))
        {
            self.position += if remainder
                .get(..8)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"infinity"))
            {
                8
            } else {
                3
            };
        } else if remainder
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"nan"))
        {
            self.position += 3;
        } else {
            let hex = remainder
                .get(..2)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"0x"));
            if hex {
                self.position += 2;
            }
            let before = self.position;
            while self.peek().is_some_and(|byte| {
                if hex {
                    byte.is_ascii_hexdigit()
                } else {
                    byte.is_ascii_digit()
                }
            }) {
                self.position += 1;
            }
            let mut digits = self.position - before;
            if self.peek() == Some(b'.') {
                self.position += 1;
                let before = self.position;
                while self.peek().is_some_and(|byte| {
                    if hex {
                        byte.is_ascii_hexdigit()
                    } else {
                        byte.is_ascii_digit()
                    }
                }) {
                    self.position += 1;
                }
                digits += self.position - before;
            }
            if digits == 0 {
                self.position = start;
                return Err(self.expected("value", Some("invalid number")));
            }
            if self.peek().is_some_and(|byte| {
                if hex {
                    byte.eq_ignore_ascii_case(&b'p')
                } else {
                    byte.eq_ignore_ascii_case(&b'e')
                }
            }) {
                let exponent = self.position;
                self.position += 1;
                if matches!(self.peek(), Some(b'+' | b'-')) {
                    self.position += 1;
                }
                let before = self.position;
                while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.position += 1;
                }
                if self.position == before {
                    self.position = exponent;
                }
            }
        }
        let text = std::str::from_utf8(&self.input[start..self.position])
            .map_err(|_| self.expected("value", Some("invalid number")))?;
        let value =
            parse_number(text).ok_or_else(|| self.expected("value", Some("invalid number")))?;
        Ok(Value::Number(value))
    }

    fn object_key(&mut self) -> Result<BudgetBuffer<u8>> {
        self.whitespace();
        let key = self.string()?;
        self.whitespace();
        if self.peek() != Some(b':') {
            return Err(self.expected("colon", None));
        }
        self.position += 1;
        Ok(key)
    }

    fn decode(&mut self, lua: &Lua, array_mt: &Table) -> Result<Value> {
        if self.input.len() >= 2 && (self.input[0] == 0 || self.input[1] == 0) {
            return Err(error("JSON parser does not support UTF-16 or UTF-32"));
        }
        let mut frames = BudgetBuffer::new();
        loop {
            self.whitespace();
            let mut value = match self.peek() {
                Some(b'"') => Value::String(lua.create_string(self.string()?)?),
                Some(b'[' | b'{') => {
                    let depth = frames.len() + 1;
                    if depth > self.settings.decode_depth {
                        return Err(error(format_args!(
                            "Found too many nested data structures ({depth}) at character {}",
                            self.position + 1
                        )));
                    }
                    let object = self.peek() == Some(b'{');
                    self.position += 1;
                    self.whitespace();
                    let table = lua.create_table()?;
                    if !object && self.settings.array_mt {
                        table.set_metatable(Some(array_mt))?;
                    }
                    if self.peek() == Some(if object { b'}' } else { b']' }) {
                        self.position += 1;
                        Value::Table(table)
                    } else {
                        frames.push(if object {
                            DecodeFrame::Object {
                                table,
                                key: self.object_key()?,
                            }
                        } else {
                            DecodeFrame::Array { table, index: 1 }
                        });
                        continue;
                    }
                }
                Some(b't') if self.input[self.position..].starts_with(b"true") => {
                    self.position += 4;
                    Value::Boolean(true)
                }
                Some(b'f') if self.input[self.position..].starts_with(b"false") => {
                    self.position += 5;
                    Value::Boolean(false)
                }
                Some(b'n') if self.input[self.position..].starts_with(b"null") => {
                    self.position += 4;
                    Value::LightUserData(std::ptr::null_mut())
                }
                Some(b'-' | b'0'..=b'9') => self.number()?,
                Some(b'+' | b'I' | b'i' | b'N' | b'n') if self.settings.decode_invalid => {
                    self.number()?
                }
                _ => return Err(self.expected("value", None)),
            };
            loop {
                let Some(frame) = frames.last_mut() else {
                    self.whitespace();
                    if self.peek().is_some() {
                        return Err(self.expected("the end", None));
                    }
                    return Ok(value);
                };
                self.whitespace();
                match frame {
                    DecodeFrame::Array { table, index } => {
                        table.raw_set(*index, value)?;
                        match self.peek() {
                            Some(b']') => {
                                self.position += 1;
                                value = Value::Table(table.clone());
                            }
                            Some(b',') => {
                                self.position += 1;
                                *index += 1;
                                break;
                            }
                            _ => return Err(self.expected("comma or array end", None)),
                        }
                    }
                    DecodeFrame::Object { table, key } => {
                        table.raw_set(lua.create_string(&*key)?, value)?;
                        match self.peek() {
                            Some(b'}') => {
                                self.position += 1;
                                value = Value::Table(table.clone());
                            }
                            Some(b',') => {
                                self.position += 1;
                                *key = self.object_key()?;
                                break;
                            }
                            _ => return Err(self.expected("comma or object end", None)),
                        }
                    }
                }
                frames.pop();
            }
        }
    }
}

fn option_boolean(args: &[Value], index: usize, name: &str, current: bool) -> Result<bool> {
    match args.get(index) {
        None | Some(Value::Nil) => Ok(current),
        Some(Value::Boolean(value)) => Ok(*value),
        _ => match bytes(args, index, name)?.as_slice() {
            b"on" => Ok(true),
            b"off" => Ok(false),
            value => Err(argument_error(
                name,
                index,
                format_args!("invalid option '{}'", crate::Lossy(value)),
            )),
        },
    }
}

fn option_integer(
    args: &[Value],
    index: usize,
    name: &str,
    current: usize,
    min: usize,
    max: usize,
) -> Result<usize> {
    if args
        .get(index)
        .is_none_or(|value| matches!(value, Value::Nil))
    {
        return Ok(current);
    }
    let value = number(args, index, name)?.trunc();
    if !value.is_finite() || value < min as f64 || value > max as f64 {
        return Err(argument_error(
            name,
            0,
            format_args!("expected integer between {min} and {max}"),
        ));
    }
    Ok(value as usize)
}

pub fn load(lua: &Lua, config: Arc<Config>) -> Result<Table> {
    let table = lua.create_table()?;
    const ARRAY_METATABLE: &str = "nazo.cjson.array_metatable";
    if matches!(
        lua.named_registry_value::<Value>(ARRAY_METATABLE)?,
        Value::Nil
    ) {
        let array_mt = lua.create_table()?;
        array_mt.set("__is_cjson_array", true)?;
        lua.set_named_registry_value(ARRAY_METATABLE, array_mt)?;
    }
    let state = config.clone();
    table.set(
        "encode",
        crate::function(lua, move |lua, args: Variadic<Value>| {
            if args.len() != 1 {
                return Err(argument_error("encode", 0, "expected 1 argument"));
            }
            let settings = state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if settings.keep_buffer {
                let cached =
                    std::mem::take(&mut *state.buffer.lock().unwrap_or_else(|e| e.into_inner()));
                let mut output = BudgetBuffer::reuse_or_new(cached);
                output.clear();
                let result = encode(args[0].clone(), &mut output, &settings)
                    .and_then(|()| Ok(lua.create_string(&output)?));
                // Reuse one buffer without serializing independent Lua instances
                // while they traverse tables, format numbers or allocate strings.
                if state
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .keep_buffer
                {
                    let mut available = state.buffer.lock().unwrap_or_else(|e| e.into_inner());
                    if output.capacity() > available.capacity() {
                        *available = output.into_vec();
                    }
                }
                result
            } else {
                let mut output = BudgetBuffer::new();
                encode(args[0].clone(), &mut output, &settings)?;
                Ok(lua.create_string(output)?)
            }
        })?,
    )?;
    let state = config.clone();
    table.set(
        "decode",
        crate::function(lua, move |lua, args: Variadic<Value>| {
            if args.len() != 1 {
                return Err(argument_error("decode", 0, "expected 1 argument"));
            }
            let input = bytes(&args, 0, "decode")?;
            let settings = state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let array_mt = lua.named_registry_value::<Table>(ARRAY_METATABLE)?;
            Parser {
                input: &input,
                position: 0,
                settings: &settings,
            }
            .decode(lua, &array_mt)
        })?,
    )?;
    for name in [
        "encode_number_precision",
        "encode_max_depth",
        "decode_max_depth",
        "encode_keep_buffer",
        "encode_invalid_numbers",
        "decode_invalid_numbers",
        "decode_array_with_array_mt",
        "encode_sparse_array",
    ] {
        let state = config.clone();
        table.set(
            name,
            crate::function(lua, move |lua, args: Variadic<Value>| {
                let allowed = if name == "encode_sparse_array" { 3 } else { 1 };
                if args.len() > allowed {
                    return Err(argument_error(name, allowed, "found too many arguments"));
                }
                let mut settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                let result = match name {
                    "encode_number_precision" => {
                        settings.precision =
                            option_integer(&args, 0, name, settings.precision, 1, 14)?;
                        Value::Number(settings.precision as f64)
                    }
                    "encode_max_depth" => {
                        settings.encode_depth = option_integer(
                            &args,
                            0,
                            name,
                            settings.encode_depth,
                            1,
                            i32::MAX as usize,
                        )?;
                        Value::Number(settings.encode_depth as f64)
                    }
                    "decode_max_depth" => {
                        settings.decode_depth = option_integer(
                            &args,
                            0,
                            name,
                            settings.decode_depth,
                            1,
                            i32::MAX as usize,
                        )?;
                        Value::Number(settings.decode_depth as f64)
                    }
                    "encode_keep_buffer" => {
                        settings.keep_buffer =
                            option_boolean(&args, 0, name, settings.keep_buffer)?;
                        if !settings.keep_buffer {
                            *state.buffer.lock().unwrap_or_else(|e| e.into_inner()) = Vec::new();
                        }
                        Value::Boolean(settings.keep_buffer)
                    }
                    "encode_invalid_numbers" => {
                        if args
                            .first()
                            .is_some_and(|value| !matches!(value, Value::Nil))
                        {
                            settings.encode_invalid = match args.first() {
                                Some(Value::Boolean(value)) => u8::from(*value),
                                _ => match bytes(&args, 0, name)?.as_slice() {
                                    b"off" => 0,
                                    b"on" => 1,
                                    b"null" => 2,
                                    value => {
                                        return Err(argument_error(
                                            name,
                                            0,
                                            format_args!(
                                                "invalid option '{}'",
                                                crate::Lossy(value)
                                            ),
                                        ));
                                    }
                                },
                            };
                        }
                        if settings.encode_invalid == 2 {
                            Value::String(lua.create_string("null")?)
                        } else {
                            Value::Boolean(settings.encode_invalid != 0)
                        }
                    }
                    "decode_invalid_numbers" => {
                        settings.decode_invalid =
                            option_boolean(&args, 0, name, settings.decode_invalid)?;
                        Value::Boolean(settings.decode_invalid)
                    }
                    "decode_array_with_array_mt" => {
                        settings.array_mt = option_boolean(&args, 0, name, settings.array_mt)?;
                        Value::Boolean(settings.array_mt)
                    }
                    _ => {
                        settings.sparse_convert =
                            option_boolean(&args, 0, name, settings.sparse_convert)?;
                        settings.sparse_ratio = option_integer(
                            &args,
                            1,
                            name,
                            settings.sparse_ratio,
                            0,
                            i32::MAX as usize,
                        )?;
                        settings.sparse_safe = option_integer(
                            &args,
                            2,
                            name,
                            settings.sparse_safe,
                            0,
                            i32::MAX as usize,
                        )?;
                        return Ok(vec![
                            Value::Boolean(settings.sparse_convert),
                            Value::Number(settings.sparse_ratio as f64),
                            Value::Number(settings.sparse_safe as f64),
                        ]
                        .into());
                    }
                };
                Ok(Variadic::from(vec![result]))
            })?,
        )?;
    }
    table.set(
        "new",
        crate::function(lua, |lua, _: Variadic<Value>| {
            load(lua, Arc::new(Config::default()))
        })?,
    )?;
    table.set("null", Value::LightUserData(std::ptr::null_mut()))?;
    table.set("_NAME", "cjson")?;
    table.set("_VERSION", "2.1.0")?;
    Ok(table)
}
