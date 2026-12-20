//! Bounded JSON conversion for the optional Lua runtime.
use super::vm::invalid;
use omnilua::{Lua, Value, Variadic};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

const MAX_BYTES: usize = 256 * 1024;
const MAX_NODES: usize = 8_192;
const MAX_DEPTH: usize = 32;
const MAX_MODULES: usize = 64;
static NULL: u8 = 0;

fn null() -> Value {
    Value::LightUserData(std::ptr::from_ref(&NULL).cast_mut().cast())
}

pub(super) struct JsonBudget(Rc<RefCell<Limits>>);

struct Limits {
    bytes: usize,
    nodes: usize,
    modules: usize,
}

impl JsonBudget {
    pub(super) fn reset(&self) {
        *self.0.borrow_mut() = Limits {
            bytes: MAX_BYTES,
            nodes: MAX_NODES,
            modules: MAX_MODULES,
        };
    }
}

impl Limits {
    fn spend(&mut self, count: usize) -> omnilua::Result<()> {
        if count > self.bytes {
            self.bytes = 0;
            return Err(invalid("cjson byte budget exceeded"));
        }
        self.bytes -= count;
        Ok(())
    }

    fn node(&mut self, depth: usize) -> omnilua::Result<()> {
        if self.nodes == 0 || depth > MAX_DEPTH {
            return Err(invalid("cjson node or depth budget exceeded"));
        }
        self.nodes -= 1;
        Ok(())
    }

    fn string(&mut self, value: &omnilua::LuaString) -> omnilua::Result<Vec<u8>> {
        if self.bytes == 0 {
            return Err(invalid("cjson byte budget exhausted"));
        }
        let bytes = value.as_bytes()?;
        self.spend(bytes.len())?;
        Ok(bytes)
    }
}

pub(super) fn install(lua: &Lua) -> omnilua::Result<JsonBudget> {
    let budget = JsonBudget(Rc::new(RefCell::new(Limits {
        bytes: 0,
        nodes: 0,
        modules: 0,
    })));
    budget.reset();
    lua.globals().raw_set("cjson", module(lua, &budget.0)?)?;
    Ok(budget)
}

fn module(lua: &Lua, limits: &Rc<RefCell<Limits>>) -> omnilua::Result<omnilua::Table> {
    let cjson = lua.create_table()?;
    let shared = limits.clone();
    cjson.raw_set(
        "new",
        lua.create_function(move |lua, _: Variadic<Value>| {
            {
                let mut limits = shared.borrow_mut();
                limits.modules = limits
                    .modules
                    .checked_sub(1)
                    .ok_or_else(|| invalid("cjson module budget exceeded"))?;
            }
            module(lua, &shared)
        })?,
    )?;
    cjson.raw_set("_NAME", "cjson")?;
    cjson.raw_set("_VERSION", "2.1.0")?;
    cjson.raw_set("null", null())?;
    let decode_limits = limits.clone();
    cjson.raw_set(
        "decode",
        lua.create_function(move |lua, args: Variadic<Value>| {
            let [Value::String(input)] = args.as_slice() else {
                return Err(invalid("cjson.decode expects one string"));
            };
            let limits = &mut *decode_limits.borrow_mut();
            let input = limits.string(input)?;
            decode(lua, json(&input)?, limits, 0)
        })?,
    )?;
    let limits = limits.clone();
    cjson.raw_set(
        "encode",
        lua.create_function(move |lua, args: Variadic<Value>| {
            let [value] = args.as_slice() else {
                return Err(invalid("cjson.encode expects one value"));
            };
            let limits = &mut *limits.borrow_mut();
            let mut encoder = Encoder {
                output: Vec::new(),
                limits,
            };
            encoder.value(value, 0)?;
            lua.create_string(&encoder.output)
        })?,
    )?;
    Ok(cjson)
}

fn json<'a, T: Deserialize<'a>>(input: &'a [u8]) -> omnilua::Result<T> {
    serde_json::from_slice(input).map_err(|_| invalid("invalid cjson input"))
}

fn decode(
    lua: &Lua,
    value: &RawValue,
    limits: &mut Limits,
    depth: usize,
) -> omnilua::Result<Value> {
    limits.node(depth)?;
    let text = value.get();
    let bytes = text.as_bytes();
    Ok(match bytes.first() {
        Some(b'n') => null(),
        Some(b't') => Value::Boolean(true),
        Some(b'f') => Value::Boolean(false),
        Some(b'"') => {
            let string: String = json(bytes)?;
            Value::String(lua.create_string(string.as_bytes())?)
        }
        Some(b'[') => {
            // Charge each additional scan before parsing child spans.
            limits.spend(bytes.len())?;
            let values: Vec<&RawValue> = json(bytes)?;
            let table = lua.create_table()?;
            for (index, value) in values.into_iter().enumerate() {
                table.raw_set(index + 1, decode(lua, value, limits, depth + 1)?)?;
            }
            Value::Table(table)
        }
        Some(b'{') => {
            limits.spend(bytes.len())?;
            let values: BTreeMap<String, &RawValue> = json(bytes)?;
            let table = lua.create_table()?;
            for (key, value) in values {
                table.raw_set(
                    lua.create_string(key.as_bytes())?,
                    decode(lua, value, limits, depth + 1)?,
                )?;
            }
            Value::Table(table)
        }
        _ => {
            // Use exact decimal conversion only for Lua. Changing Serde's
            // numeric parser feature would affect unrelated JSON commands.
            let number = text
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| invalid("unsupported cjson number"))?;
            Value::Number(number)
        }
    })
}

struct Encoder<'a> {
    output: Vec<u8>,
    limits: &'a mut Limits,
}

impl Encoder<'_> {
    fn append(&mut self, bytes: &[u8]) -> omnilua::Result<()> {
        self.limits.spend(bytes.len())?;
        self.output.extend_from_slice(bytes);
        Ok(())
    }

    fn string(&mut self, bytes: &[u8]) -> omnilua::Result<()> {
        self.append(b"\"")?;
        let mut start = 0;
        for (index, &byte) in bytes.iter().enumerate() {
            let escape: &[u8] = match byte {
                b'"' => br#"\""#,
                b'\\' => br"\\",
                b'/' => br"\/",
                8 => br"\b",
                9 => br"\t",
                10 => br"\n",
                12 => br"\f",
                13 => br"\r",
                0..=31 | 127 => {
                    self.append(&bytes[start..index])?;
                    let hex = b"0123456789abcdef";
                    self.append(&[
                        b'\\',
                        b'u',
                        b'0',
                        b'0',
                        hex[(byte >> 4) as usize],
                        hex[(byte & 15) as usize],
                    ])?;
                    start = index + 1;
                    continue;
                }
                _ => continue,
            };
            self.append(&bytes[start..index])?;
            self.append(escape)?;
            start = index + 1;
        }
        self.append(&bytes[start..])?;
        self.append(b"\"")
    }

    fn value(&mut self, value: &Value, depth: usize) -> omnilua::Result<()> {
        self.limits.node(depth)?;
        match value {
            Value::Nil => self.append(b"null"),
            Value::LightUserData(ptr) if std::ptr::eq(ptr.cast::<u8>(), &NULL) => {
                self.append(b"null")
            }
            Value::Boolean(value) => self.append(if *value { b"true" } else { b"false" }),
            Value::String(value) => {
                let bytes = self.limits.string(value)?;
                self.string(&bytes)
            }
            Value::Integer(value) => self.append(number(*value as f64)?.as_bytes()),
            Value::Number(value) => self.append(number(*value)?.as_bytes()),
            Value::Table(table) => self.table(table, depth),
            _ => Err(invalid("unsupported cjson value")),
        }
    }

    fn table(&mut self, table: &omnilua::Table, depth: usize) -> omnilua::Result<()> {
        let mut pairs = Vec::new();
        for pair in table.raw_pairs_iter()? {
            if pairs.len() >= self.limits.nodes {
                return Err(invalid("cjson node budget exceeded"));
            }
            pairs.push(pair?);
        }
        if !pairs.is_empty() && pairs.iter().all(|(key, _)| array_index(key).is_some()) {
            pairs.sort_unstable_by_key(|(key, _)| array_index(key));
            let maximum = pairs
                .last()
                .and_then(|(key, _)| array_index(key))
                .unwrap_or(0);
            if maximum > 10 && maximum > 2 * pairs.len() {
                return Err(invalid("excessively sparse cjson array"));
            }
            self.append(b"[")?;
            let mut previous = 0;
            for (key, value) in pairs {
                let index = array_index(&key).expect("array keys were validated");
                while previous + 1 < index {
                    self.limits.node(depth + 1)?;
                    self.array_separator(previous)?;
                    self.append(b"null")?;
                    previous += 1;
                }
                self.array_separator(previous)?;
                self.value(&value, depth + 1)?;
                previous = index;
            }
            return self.append(b"]");
        }
        self.append(b"{")?;
        for (index, (key, value)) in pairs.into_iter().enumerate() {
            self.array_separator(index)?;
            let key = match key {
                Value::String(key) => self.limits.string(&key)?,
                Value::Integer(key) => number(key as f64)?.into_bytes(),
                Value::Number(key) => number(key)?.into_bytes(),
                _ => return Err(invalid("cjson object key must be a string or number")),
            };
            self.string(&key)?;
            self.append(b":")?;
            self.value(&value, depth + 1)?;
        }
        self.append(b"}")
    }

    fn array_separator(&mut self, index: usize) -> omnilua::Result<()> {
        if index > 0 {
            self.append(b",")?;
        }
        Ok(())
    }
}

fn array_index(key: &Value) -> Option<usize> {
    let number = match key {
        Value::Integer(n) => *n as f64,
        Value::Number(n) => *n,
        _ => return None,
    };
    // Out-of-budget integer indexes remain array indexes for the sparse check.
    (number >= 1.0 && number.is_finite() && number.fract() == 0.0).then_some(number as usize)
}

// Redis cjson defaults to the equivalent of %.14g. Use a rounded scientific
// mantissa, then choose the decimal form using its post-rounding exponent.
fn number(value: f64) -> omnilua::Result<String> {
    if !value.is_finite() {
        return Err(invalid("non-finite cjson number"));
    }
    let formatted = format!("{:.13e}", value.abs());
    let (mantissa, exponent) = formatted.split_once('e').expect("scientific number");
    let exponent: i32 = exponent.parse().expect("scientific exponent");
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    if !(-4..14).contains(&exponent) {
        return Ok(format!("{sign}{mantissa}e{exponent:+03}"));
    }
    let digits = mantissa.replace('.', "");
    let point = exponent + 1;
    Ok(if point <= 0 {
        format!("{sign}0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let point = point as usize;
        if point < digits.len() {
            format!("{sign}{}.{}", &digits[..point], &digits[point..])
        } else {
            format!("{sign}{digits}{}", "0".repeat(point - digits.len()))
        }
    })
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/cjson.rs"]
mod tests;
