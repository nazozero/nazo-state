//! Rust implementations of the Redis Lua 5.1 data-library interfaces.
#![forbid(unsafe_code)]

use omnilua::{BudgetBuffer, FromLuaMulti, Function, IntoLuaMulti, Lua, LuaError, Table, Value};
use rustc_apfloat::{Float, ieee::Double};
use std::io::Write;
use std::sync::{Arc, Mutex};

#[path = "bit.rs"]
mod bit;
#[path = "json.rs"]
mod json;
#[path = "msgpack.rs"]
mod msgpack;
#[path = "struct_pack.rs"]
mod struct_pack;
#[cfg(test)]
mod tests;

/// Configuration belongs to a script/function VM, never to the process.
#[derive(Default)]
pub struct Config {
    settings: Mutex<json::Settings>,
    buffer: Mutex<Vec<u8>>,
}

impl Config {
    /// Restore the default library settings when its owning VM is reset.
    pub fn reset(&self) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = json::Settings::default();
        *self.buffer.lock().unwrap_or_else(|e| e.into_inner()) = Vec::new();
    }
}

/// Create the four data-library tables in the supplied Lua instance.
pub fn load(lua: &Lua, config: Arc<Config>) -> omnilua::Result<Vec<(&'static str, Table)>> {
    if matches!(
        lua.named_registry_value::<Value>(ERROR_FUNCTION)?,
        Value::Nil
    ) {
        lua.set_named_registry_value(ERROR_FUNCTION, lua.globals().get::<_, Function>("error")?)?;
    }
    Ok(vec![
        ("bit", bit::load(lua).map_err(omnilua::Error::from)?),
        (
            "struct",
            struct_pack::load(lua).map_err(omnilua::Error::from)?,
        ),
        (
            "cmsgpack",
            msgpack::load(lua).map_err(omnilua::Error::from)?,
        ),
        (
            "cjson",
            json::load(lua, config).map_err(omnilua::Error::from)?,
        ),
    ])
}

const ERROR_FUNCTION: &str = "nazo.data_library.error";

fn function<A, R, F>(lua: &Lua, callback: F) -> omnilua::Result<Function>
where
    A: FromLuaMulti + 'static,
    R: IntoLuaMulti + FromLuaMulti + 'static,
    F: Fn(&Lua, A) -> Result<R> + 'static,
{
    lua.create_function(move |lua, arguments: A| match callback(lua, arguments) {
        Ok(value) => Ok(value),
        Err(Error::Lua(failure)) => Err(failure),
        Err(Error::Library(message)) => {
            let message = lua.create_string(&message)?;
            lua.named_registry_value::<Function>(ERROR_FUNCTION)?
                .call((message, 2))
        }
    })
}

enum Error {
    Library(BudgetBuffer<u8>),
    Lua(omnilua::Error),
}

type Result<T> = std::result::Result<T, Error>;

impl From<omnilua::Error> for Error {
    fn from(value: omnilua::Error) -> Self {
        Self::Lua(value)
    }
}

impl From<Error> for omnilua::Error {
    fn from(value: Error) -> Self {
        match value {
            Error::Library(message) => LuaError::runtime(format_args!(
                "{}",
                std::str::from_utf8(&message).expect("formatted UTF-8")
            ))
            .into(),
            Error::Lua(value) => value,
        }
    }
}

fn error(message: impl std::fmt::Display) -> Error {
    let mut buffer = BudgetBuffer::new();
    write!(buffer, "{message}").expect("budgeted byte buffer write");
    Error::Library(buffer)
}

/// Render invalid UTF-8 for a diagnostic without an unbudgeted lossy copy.
struct Lossy<'a>(&'a [u8]);
impl std::fmt::Display for Lossy<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut remaining = self.0;
        loop {
            match std::str::from_utf8(remaining) {
                Ok(text) => return formatter.write_str(text),
                Err(error) => {
                    formatter.write_str(
                        std::str::from_utf8(&remaining[..error.valid_up_to()])
                            .expect("valid UTF-8 prefix"),
                    )?;
                    formatter.write_str("\u{fffd}")?;
                    let consumed = error.valid_up_to()
                        + error
                            .error_len()
                            .unwrap_or(remaining.len() - error.valid_up_to());
                    remaining = &remaining[consumed..];
                }
            }
        }
    }
}

fn type_name(value: Option<&Value>) -> &'static str {
    match value {
        None => "no value",
        Some(Value::Nil) => "nil",
        Some(Value::Boolean(_)) => "boolean",
        Some(Value::Integer(_) | Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Table(_)) => "table",
        Some(Value::Function(_)) => "function",
        Some(Value::Thread(_)) => "thread",
        Some(Value::UserData(_) | Value::LightUserData(_)) => "userdata",
    }
}

fn argument_error(name: &str, index: usize, message: impl std::fmt::Display) -> Error {
    error(format_args!(
        "bad argument #{} to '{}' ({message})",
        index + 1,
        name
    ))
}

fn number(args: &[Value], index: usize, name: &str) -> Result<f64> {
    let parsed = match args.get(index) {
        Some(Value::Integer(value)) => Some(*value as f64),
        Some(Value::Number(value)) => Some(*value),
        Some(Value::String(value)) => {
            let bytes = value.as_budget_bytes()?;
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| parse_number(text.trim()))
        }
        _ => None,
    };
    parsed.ok_or_else(|| {
        argument_error(
            name,
            index,
            format_args!("number expected, got {}", type_name(args.get(index))),
        )
    })
}

fn parse_number(text: &str) -> Option<f64> {
    let body = match text.as_bytes().first() {
        Some(b'-' | b'+') => &text[1..],
        _ => text,
    };
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        // Round the complete hexadecimal significand once, including gradual
        // underflow. Repeated f64 accumulation or powi would double-round.
        let value = if hex.contains(['p', 'P']) {
            text.parse::<Double>()
        } else {
            let mut input = BudgetBuffer::new();
            input.extend_from_slice(text.as_bytes());
            input.extend_from_slice(b"p0");
            std::str::from_utf8(&input)
                .expect("number UTF-8")
                .parse::<Double>()
        }
        .ok()?;
        return Some(f64::from_bits(value.to_bits() as u64));
    }
    text.parse().ok()
}

fn bytes(args: &[Value], index: usize, name: &str) -> Result<BudgetBuffer<u8>> {
    match args.get(index) {
        Some(Value::String(value)) => Ok(value.as_budget_bytes()?),
        Some(Value::Integer(value)) => {
            let mut output = BudgetBuffer::new();
            write!(output, "{value}").expect("budgeted byte buffer write");
            Ok(output)
        }
        Some(Value::Number(value)) => {
            let mut output = BudgetBuffer::new();
            output.extend_from_slice(json::format_number(*value, 14).as_bytes());
            Ok(output)
        }
        value => Err(argument_error(
            name,
            index,
            format_args!("string expected, got {}", type_name(value)),
        )),
    }
}
