//! Bounded JSON conversion for the optional Lua runtime.
use super::vm::invalid;
use omnilua::{Lua, Value, Variadic};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard},
};

const MAX_BYTES: usize = 256 * 1024;
const MAX_NODES: usize = 8_192;
const MAX_DEPTH: usize = 32;
const DEFAULT_CONFIG_DEPTH: usize = 1_000;
const MAX_MODULES: usize = 64;
static NULL: u8 = 0;

fn null() -> Value {
    Value::LightUserData(std::ptr::from_ref(&NULL).cast_mut().cast())
}

#[derive(Clone, Default)]
pub(super) struct Config(Arc<Mutex<Options>>);

impl Config {
    pub(super) fn snapshot(&self) -> std::io::Result<Self> {
        let options = *self
            .0
            .lock()
            .map_err(|_| std::io::Error::other("cjson configuration lock poisoned"))?;
        Ok(Self(Arc::new(Mutex::new(options))))
    }

    fn options(&self) -> omnilua::Result<MutexGuard<'_, Options>> {
        self.0
            .lock()
            .map_err(|_| invalid("cjson configuration lock poisoned"))
    }
}

#[derive(Clone, Copy)]
enum NonFinite {
    Reject,
    Literal,
    Null,
}

#[derive(Clone, Copy)]
struct Options {
    precision: u8,
    non_finite: NonFinite,
    convert_sparse: bool,
    sparse_ratio: usize,
    sparse_safe: usize,
    encode_depth: usize,
    decode_depth: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            precision: 14,
            non_finite: NonFinite::Reject,
            convert_sparse: false,
            sparse_ratio: 2,
            sparse_safe: 10,
            encode_depth: DEFAULT_CONFIG_DEPTH,
            decode_depth: DEFAULT_CONFIG_DEPTH,
        }
    }
}

impl Options {
    fn number(self, value: f64) -> omnilua::Result<String> {
        if value.is_finite() {
            return number(value, self.precision);
        }
        let token = match self.non_finite {
            NonFinite::Reject => return Err(invalid("non-finite cjson number")),
            NonFinite::Null => "null",
            NonFinite::Literal if value.is_nan() => "nan",
            NonFinite::Literal if value.is_sign_negative() => "-inf",
            NonFinite::Literal => "inf",
        };
        Ok(token.into())
    }
}

type ModuleConfig = Rc<RefCell<Config>>;

pub(super) struct JsonBudget {
    limits: Rc<RefCell<Limits>>,
    config: ModuleConfig,
}

struct Limits {
    bytes: usize,
    nodes: usize,
    modules: usize,
}

impl JsonBudget {
    pub(super) fn bind_config(&self, config: Config) {
        *self.config.borrow_mut() = config;
    }

    pub(super) fn reset(&self) {
        *self.limits.borrow_mut() = Limits {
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
    let budget = JsonBudget {
        limits: Rc::new(RefCell::new(Limits {
            bytes: 0,
            nodes: 0,
            modules: 0,
        })),
        config: Rc::default(),
    };
    budget.reset();
    lua.globals()
        .raw_set("cjson", module(lua, &budget.limits, budget.config.clone())?)?;
    Ok(budget)
}

fn module(
    lua: &Lua,
    limits: &Rc<RefCell<Limits>>,
    config: ModuleConfig,
) -> omnilua::Result<omnilua::Table> {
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
            module(lua, &shared, Rc::default())
        })?,
    )?;
    cjson.raw_set("_NAME", "cjson")?;
    cjson.raw_set("_VERSION", "2.1.0")?;
    cjson.raw_set("null", null())?;
    let decode_limits = limits.clone();
    let decode_config = config.clone();
    cjson.raw_set(
        "decode",
        lua.create_function(move |lua, args: Variadic<Value>| {
            let [Value::String(input)] = args.as_slice() else {
                return Err(invalid("cjson.decode expects one string"));
            };
            let limits = &mut *decode_limits.borrow_mut();
            let input = limits.string(input)?;
            let maximum = decode_config
                .borrow()
                .options()?
                .decode_depth
                .min(MAX_DEPTH);
            decode(lua, json(&input)?, limits, 0, maximum)
        })?,
    )?;
    let setting = config.clone();
    let option_limits = limits.clone();
    cjson.raw_set(
        "encode_number_precision",
        lua.create_function(move |_, args: Variadic<Value>| {
            let binding = setting.borrow();
            let mut options = binding.options()?;
            match args.as_slice() {
                [] | [Value::Nil] => {}
                [arg] => {
                    options.precision =
                        integer_option(arg, 1, 14, &mut option_limits.borrow_mut())? as u8;
                }
                _ => return Err(invalid("cjson precision expects at most one argument")),
            }
            Ok(i64::from(options.precision))
        })?,
    )?;
    let option_limits = limits.clone();
    let setting = config.clone();
    cjson.raw_set(
        "encode_sparse_array",
        lua.create_function(move |_, args: Variadic<Value>| {
            if args.len() > 3 {
                return Err(invalid(
                    "cjson sparse array expects at most three arguments",
                ));
            }
            let binding = setting.borrow();
            let mut options = binding.options()?;
            let mut limits = option_limits.borrow_mut();
            // Redis applies earlier options even if a later argument is invalid.
            for (index, arg) in args.as_slice().iter().enumerate() {
                if matches!(arg, Value::Nil) {
                    continue;
                }
                match index {
                    0 => options.convert_sparse = bool_option(arg, &mut limits)?,
                    1 => options.sparse_ratio = integer_option(arg, 0, i32::MAX, &mut limits)?,
                    _ => options.sparse_safe = integer_option(arg, 0, i32::MAX, &mut limits)?,
                }
            }
            Ok((
                options.convert_sparse,
                options.sparse_ratio as i64,
                options.sparse_safe as i64,
            ))
        })?,
    )?;
    let setting = config.clone();
    let option_limits = limits.clone();
    cjson.raw_set(
        "encode_invalid_numbers",
        lua.create_function(move |lua, args: Variadic<Value>| {
            let binding = setting.borrow();
            let mut options = binding.options()?;
            options.non_finite = match args.as_slice() {
                [] | [Value::Nil] => options.non_finite,
                [Value::Boolean(false)] => NonFinite::Reject,
                [Value::Boolean(true)] => NonFinite::Literal,
                [Value::String(value)] => {
                    match option_bytes(value, &mut option_limits.borrow_mut())?.as_slice() {
                        b"off" => NonFinite::Reject,
                        b"on" => NonFinite::Literal,
                        b"null" => NonFinite::Null,
                        _ => return Err(invalid("invalid cjson number policy")),
                    }
                }
                _ => return Err(invalid("cjson number policy expects at most one option")),
            };
            Ok(match options.non_finite {
                NonFinite::Reject => Value::Boolean(false),
                NonFinite::Literal => Value::Boolean(true),
                NonFinite::Null => Value::String(lua.create_string(b"null")?),
            })
        })?,
    )?;
    for (name, encode) in [("encode_max_depth", true), ("decode_max_depth", false)] {
        let setting = config.clone();
        let option_limits = limits.clone();
        cjson.raw_set(
            name,
            lua.create_function(move |_, args: Variadic<Value>| {
                let binding = setting.borrow();
                let mut options = binding.options()?;
                let depth = if encode {
                    &mut options.encode_depth
                } else {
                    &mut options.decode_depth
                };
                match args.as_slice() {
                    [] | [Value::Nil] => {}
                    [arg] => {
                        *depth = integer_option(arg, 1, i32::MAX, &mut option_limits.borrow_mut())?
                    }
                    _ => return Err(invalid("cjson depth expects at most one argument")),
                }
                Ok(*depth as i64)
            })?,
        )?;
    }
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
                options: *config.borrow().options()?,
                limits,
            };
            encoder.value(value, 0)?;
            lua.create_string(&encoder.output)
        })?,
    )?;
    Ok(cjson)
}

fn integer_option(arg: &Value, min: i32, max: i32, limits: &mut Limits) -> omnilua::Result<usize> {
    let number = match arg {
        Value::Integer(value) => Some(*value as f64),
        Value::Number(value) => Some(*value),
        Value::String(value) => {
            let bytes = option_bytes(value, limits)?;
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|s| s.trim().parse().ok())
        }
        _ => None,
    };
    number
        .map(f64::trunc)
        .filter(|n| (f64::from(min)..=f64::from(max)).contains(n))
        .map(|n| n as usize)
        .ok_or_else(|| invalid("cjson integer option out of range"))
}

fn bool_option(arg: &Value, limits: &mut Limits) -> omnilua::Result<bool> {
    match arg {
        Value::Boolean(value) => return Ok(*value),
        Value::String(value) => match option_bytes(value, limits)?.as_slice() {
            b"on" => return Ok(true),
            b"off" => return Ok(false),
            _ => {}
        },
        _ => {}
    }
    Err(invalid(
        "cjson boolean option expects true, false, 'on' or 'off'",
    ))
}

fn option_bytes(value: &omnilua::LuaString, limits: &mut Limits) -> omnilua::Result<Vec<u8>> {
    let bytes = limits.string(value)?;
    if bytes.len() > 128 {
        return Err(invalid("cjson option exceeds byte limit"));
    }
    Ok(bytes)
}

fn json<'a, T: Deserialize<'a>>(input: &'a [u8]) -> omnilua::Result<T> {
    serde_json::from_slice(input).map_err(|_| invalid("invalid cjson input"))
}

fn decode(
    lua: &Lua,
    value: &RawValue,
    limits: &mut Limits,
    depth: usize,
    maximum: usize,
) -> omnilua::Result<Value> {
    limits.node(depth)?;
    let text = value.get();
    let bytes = text.as_bytes();
    if matches!(bytes.first(), Some(b'[' | b'{')) {
        check_container_depth(depth, maximum)?;
    }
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
                table.raw_set(index + 1, decode(lua, value, limits, depth + 1, maximum)?)?;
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
                    decode(lua, value, limits, depth + 1, maximum)?,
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
    options: Options,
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
            Value::Integer(value) => self.append(self.options.number(*value as f64)?.as_bytes()),
            Value::Number(value) => self.append(self.options.number(*value)?.as_bytes()),
            Value::Table(table) => {
                check_container_depth(depth, self.options.encode_depth.min(MAX_DEPTH))?;
                self.table(table, depth)
            }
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
        let max_index = pairs.iter().try_fold(0, |maximum, (key, _)| {
            array_index(key).map(|index| maximum.max(index))
        });
        if let Some(maximum) = max_index.filter(|&maximum| maximum != 0) {
            let sparse = self.options.sparse_ratio != 0
                && maximum > self.options.sparse_safe
                && maximum > self.options.sparse_ratio.saturating_mul(pairs.len());
            if !sparse {
                if maximum > self.limits.nodes {
                    return Err(invalid("cjson node budget exceeded"));
                }
                return self.array(pairs, depth);
            }
            if !self.options.convert_sparse {
                return Err(invalid("excessively sparse cjson array"));
            }
        }
        self.append(b"{")?;
        for (index, (key, value)) in pairs.into_iter().enumerate() {
            self.array_separator(index)?;
            let key = match key {
                Value::String(key) => self.limits.string(&key)?,
                Value::Integer(key) => self.options.number(key as f64)?.into_bytes(),
                Value::Number(key) => self.options.number(key)?.into_bytes(),
                _ => return Err(invalid("cjson object key must be a string or number")),
            };
            self.string(&key)?;
            self.append(b":")?;
            self.value(&value, depth + 1)?;
        }
        self.append(b"}")
    }

    fn array(&mut self, mut pairs: Vec<(Value, Value)>, depth: usize) -> omnilua::Result<()> {
        pairs.sort_unstable_by_key(|(key, _)| array_index(key));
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
        self.append(b"]")
    }

    fn array_separator(&mut self, index: usize) -> omnilua::Result<()> {
        if index > 0 {
            self.append(b",")?;
        }
        Ok(())
    }
}

// Root containers count as one level; scalars never add a level.
fn check_container_depth(depth: usize, maximum: usize) -> omnilua::Result<()> {
    if depth >= maximum {
        return Err(invalid("cjson container nesting limit exceeded"));
    }
    Ok(())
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
fn number(value: f64, precision: u8) -> omnilua::Result<String> {
    if !value.is_finite() {
        return Err(invalid("non-finite cjson number"));
    }
    let decimals = usize::from(precision) - 1;
    let formatted = format!("{:.decimals$e}", value.abs());
    let (mantissa, exponent) = formatted.split_once('e').expect("scientific number");
    let exponent: i32 = exponent.parse().expect("scientific exponent");
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let mantissa = if mantissa.contains('.') {
        mantissa.trim_end_matches('0').trim_end_matches('.')
    } else {
        mantissa
    };
    if !(-4..i32::from(precision)).contains(&exponent) {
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
