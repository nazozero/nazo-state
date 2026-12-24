//! RedisJSON ReJSON-RL objects, including the current typed CBOR representation.
use super::len;
use super::module::{Module, put_bytes};
use nazo_state::native::{json_from_cbor, json_from_document, json_to_cbor_bounded, json_write};
use serde_json::Value;
use std::io;

pub(super) const MODULE: Module = Module("JSON", ID);

const ID: u64 = 0x45e2_5238_df91_2c04;

fn legacy(input: &mut &[u8], budget: &mut usize, depth: usize) -> Result<Value, String> {
    if depth > 128 {
        return Err("JSON nesting depth limit exceeded".into());
    }
    Ok(match MODULE.unsigned(input)? {
        1 => Value::Null,
        2 => Value::String(
            String::from_utf8(MODULE.bytes(input, budget)?).map_err(|error| error.to_string())?,
        ),
        4 => {
            let value = MODULE.double(input)?;
            Value::Number(
                serde_json::Number::from_f64(value).ok_or("Non-finite legacy JSON number")?,
            )
        }
        8 => Value::from(MODULE.unsigned(input)? as i64),
        16 => {
            let value = MODULE.bytes(input, budget)?;
            Value::Bool(*value.first().ok_or("Empty legacy JSON boolean")? == b'1')
        }
        32 => {
            let count = MODULE.unsigned(input)?;
            if count > (input.len() / 4) as u64 {
                return Err("Invalid legacy JSON object cardinality".into());
            }
            let mut fields = serde_json::Map::new();
            for _ in 0..count {
                if MODULE.unsigned(input)? != 128 {
                    return Err("Invalid legacy JSON object field".into());
                }
                let key = String::from_utf8(MODULE.bytes(input, budget)?)
                    .map_err(|error| error.to_string())?;
                fields.insert(key, legacy(input, budget, depth + 1)?);
            }
            Value::Object(fields)
        }
        64 => {
            let count = MODULE.unsigned(input)?;
            if count > (input.len() / 2) as u64 {
                return Err("Invalid legacy JSON array cardinality".into());
            }
            let mut values = Vec::new();
            values
                .try_reserve_exact(count as usize)
                .map_err(|error| error.to_string())?;
            for _ in 0..count {
                values.push(legacy(input, budget, depth + 1)?);
            }
            Value::Array(values)
        }
        _ => return Err("Unknown legacy JSON node type".into()),
    })
}

pub(super) fn load_version(
    version: u64,
    input: &mut &[u8],
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    let result = match version {
        0 => {
            let value = legacy(input, budget, 1)?;
            let mut raw = Vec::new();
            json_write(&mut raw, &value).map_err(|error| error.to_string())?;
            json_from_document(&raw)
        }
        2 | 3 => {
            let raw = MODULE.bytes(input, budget)?;
            if version == 2 && MODULE.unsigned(input)? != 0 {
                MODULE.bytes(input, budget)?;
                MODULE.bytes(input, budget)?;
            }
            json_from_document(&raw)
        }
        4 => json_from_cbor(&MODULE.bytes(input, budget)?),
        _ => return Err("Unsupported JSON RDB encoding version".into()),
    }
    .map_err(|error| error.to_string())?;
    MODULE.opcode(input, 0)?;
    Ok(result)
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>, max_output: usize) -> io::Result<()> {
    let body = json_to_cbor_bounded(
        raw,
        (max_output != usize::MAX).then_some(max_output.saturating_sub(out.len())),
    )?;
    out.push(7);
    len(out, ID);
    put_bytes(out, &body);
    len(out, 0);
    Ok(())
}
