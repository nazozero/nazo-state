//! RedisJSON pins the Ryu JSON number spelling. Keep that wire choice local to
//! documents, and avoid rounding numbers again when reopening their text cache.
use super::{Value, json_error};
use serde::Serialize;
use std::io;

struct Formatter;
impl serde_json::ser::Formatter for Formatter {
    fn write_f32<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f32) -> io::Result<()> {
        writer.write_all(ryu::Buffer::new().format_finite(value).as_bytes())
    }

    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(ryu::Buffer::new().format_finite(value).as_bytes())
    }
}

pub(super) fn write<W: io::Write, T: Serialize + ?Sized>(writer: W, value: &T) -> io::Result<()> {
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            writer, Formatter,
        ))
        .map_err(json_error)
}

/// Only use on a document previously serialized by this module. Client input
/// intentionally uses RedisJSON's ordinary serde parser and its number rules.
pub(super) fn read(input: &[u8]) -> io::Result<Value> {
    let mut value: Value = serde_json::from_slice(input).map_err(json_error)?;
    let mut tokens = Numbers { remaining: input };
    restore(&mut value, &mut tokens)?;
    Ok(value)
}

fn restore(value: &mut Value, tokens: &mut Numbers<'_>) -> io::Result<()> {
    match value {
        Value::Number(number) => {
            let raw = tokens
                .next()
                .ok_or_else(|| json_error("missing cached JSON number"))?;
            if number.is_f64() {
                let exact = std::str::from_utf8(raw)
                    .map_err(json_error)?
                    .parse::<f64>()
                    .map_err(json_error)?;
                *value = Value::Number(
                    serde_json::Number::from_f64(exact)
                        .ok_or_else(|| json_error("invalid cached JSON number"))?,
                );
            }
        }
        Value::Array(values) => {
            for value in values {
                restore(value, tokens)?;
            }
        }
        Value::Object(values) => {
            for value in values.values_mut() {
                restore(value, tokens)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The serde parse above validates the grammar. This cursor only recovers the
/// exact decimal tokens, skipping strings without allocating a second tree.
struct Numbers<'a> {
    remaining: &'a [u8],
}
impl<'a> Iterator for Numbers<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<Self::Item> {
        while let Some((&first, rest)) = self.remaining.split_first() {
            if first == b'"' {
                self.remaining = rest;
                while let Some((&byte, rest)) = self.remaining.split_first() {
                    self.remaining = rest;
                    if byte == b'"' {
                        break;
                    }
                    if byte == b'\\' {
                        self.remaining = self.remaining.get(1..)?;
                    }
                }
            } else if first == b'-' || first.is_ascii_digit() {
                let length = self
                    .remaining
                    .iter()
                    .position(|byte| {
                        !byte.is_ascii_digit() && !matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E')
                    })
                    .unwrap_or(self.remaining.len());
                let (number, rest) = self.remaining.split_at(length);
                self.remaining = rest;
                return Some(number);
            } else {
                self.remaining = rest;
            }
        }
        None
    }
}
