use crate::{Result, bytes, error, number};
use omnilua::{BudgetBuffer, Lua, Table, Value, Variadic};

fn integer(output: &mut BudgetBuffer<u8>, value: i64) {
    if (0..=127).contains(&value) || (-32..=-1).contains(&value) {
        output.push(value as u8);
    } else if value >= 0 {
        let (tag, length) = if value <= 0xff {
            (0xcc, 1)
        } else if value <= 0xffff {
            (0xcd, 2)
        } else if value <= 0xffff_ffff {
            (0xce, 4)
        } else {
            (0xcf, 8)
        };
        output.push(tag);
        output.extend_from_slice(&value.to_be_bytes()[8 - length..]);
    } else {
        let (tag, length) = if value >= -128 {
            (0xd0, 1)
        } else if value >= -32768 {
            (0xd1, 2)
        } else if value >= i64::from(i32::MIN) {
            (0xd2, 4)
        } else {
            (0xd3, 8)
        };
        output.push(tag);
        output.extend_from_slice(&value.to_be_bytes()[8 - length..]);
    }
}

fn length(output: &mut BudgetBuffer<u8>, size: usize, small: u8, wide: u8) -> Result<()> {
    let size = u32::try_from(size).map_err(|_| error("MessagePack value too large"))?;
    if size <= 15 {
        output.push(small | size as u8);
    } else if size <= 65535 {
        output.push(wide);
        output.extend_from_slice(&(size as u16).to_be_bytes());
    } else {
        output.push(wide + 1);
        output.extend_from_slice(&size.to_be_bytes());
    }
    Ok(())
}

fn encode(value: &Value, output: &mut BudgetBuffer<u8>, depth: usize) -> Result<()> {
    match value {
        Value::String(value) => {
            let data = value.as_budget_bytes()?;
            let size =
                u32::try_from(data.len()).map_err(|_| error("MessagePack value too large"))?;
            if size < 32 {
                output.push(0xa0 | size as u8);
            } else if size <= 255 {
                output.extend_from_slice(&[0xd9, size as u8]);
            } else if size <= 65535 {
                output.push(0xda);
                output.extend_from_slice(&(size as u16).to_be_bytes());
            } else {
                output.push(0xdb);
                output.extend_from_slice(&size.to_be_bytes());
            }
            output.extend_from_slice(&data);
        }
        Value::Integer(value) => integer(output, *value),
        Value::Number(value) => {
            if value.is_finite()
                && value.fract() == 0.0
                && *value >= i64::MIN as f64
                && *value < 9_223_372_036_854_775_808.0
            {
                integer(output, *value as i64);
            } else if f64::from(*value as f32) == *value {
                output.push(0xca);
                output.extend_from_slice(&(*value as f32).to_be_bytes());
            } else {
                output.push(0xcb);
                output.extend_from_slice(&value.to_be_bytes());
            }
        }
        Value::Boolean(value) => output.push(if *value { 0xc3 } else { 0xc2 }),
        Value::Table(table) if depth < 16 => {
            let pairs = table.raw_budget_pairs()?;
            let array = pairs.iter().all(|(key, _)| {
                let value = match key {
                    Value::Integer(value) => *value as f64,
                    Value::Number(value) => *value,
                    _ => return false,
                };
                value >= 1.0 && value <= pairs.len() as f64 && value.fract() == 0.0
            });
            if array {
                length(output, pairs.len(), 0x90, 0xdc)?;
                for index in 1..=pairs.len() {
                    encode(&table.raw_get::<_, Value>(index)?, output, depth + 1)?;
                }
            } else {
                length(output, pairs.len(), 0x80, 0xde)?;
                for (key, value) in &pairs {
                    encode(key, output, depth + 1)?;
                    encode(value, output, depth + 1)?;
                }
            }
        }
        _ => output.push(0xc0),
    }
    Ok(())
}

struct Decoder<'a> {
    input: &'a [u8],
    position: usize,
}

enum Frame {
    Array {
        table: Table,
        next: usize,
        length: usize,
    },
    Map {
        table: Table,
        key: Option<Value>,
        remaining: usize,
    },
}

impl Decoder<'_> {
    fn take(&mut self, length: usize) -> Result<&[u8]> {
        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.input.len())
            .ok_or_else(|| error("Missing bytes in input."))?;
        let result = &self.input[self.position..end];
        self.position = end;
        Ok(result)
    }

    fn unsigned(&mut self, length: usize) -> Result<u64> {
        Ok(self
            .take(length)?
            .iter()
            .fold(0u64, |value, byte| (value << 8) | u64::from(*byte)))
    }

    fn one(&mut self, lua: &Lua) -> Result<Value> {
        let mut frames = BudgetBuffer::new();
        loop {
            let tag = self.take(1)?[0];
            let mut container = None;
            let mut value = match tag {
                0..=0x7f => Value::Number(f64::from(tag)),
                0xe0..=0xff => Value::Number(f64::from(tag as i8)),
                0xc0 => Value::Nil,
                0xc2 => Value::Boolean(false),
                0xc3 => Value::Boolean(true),
                0xcc..=0xce => Value::Number(self.unsigned(1 << (tag - 0xcc))? as f64),
                0xcf => Value::Number(self.unsigned(8)? as i64 as f64),
                0xd0..=0xd3 => {
                    let size = 1 << (tag - 0xd0);
                    let value = self.unsigned(size)?;
                    let shift = 64 - size * 8;
                    Value::Number(((value << shift) as i64 >> shift) as f64)
                }
                0xca => Value::Number(f32::from_bits(self.unsigned(4)? as u32) as f64),
                0xcb => Value::Number(f64::from_bits(self.unsigned(8)?)),
                0xa0..=0xbf | 0xd9..=0xdb => {
                    let size = if tag < 0xc0 {
                        usize::from(tag & 31)
                    } else {
                        self.unsigned(1 << (tag - 0xd9))? as usize
                    };
                    Value::String(lua.create_string(self.take(size)?)?)
                }
                0x80..=0x9f | 0xdc..=0xdf => {
                    let map = (0x80..=0x8f).contains(&tag) || tag >= 0xde;
                    let length = if tag < 0xa0 {
                        usize::from(tag & 15)
                    } else {
                        self.unsigned(if tag & 1 == 0 { 2 } else { 4 })? as usize
                    };
                    if length > (self.input.len() - self.position) / if map { 2 } else { 1 } {
                        return Err(error("Missing bytes in input."));
                    }
                    let table = lua.create_table()?;
                    if length > 0 {
                        container = Some(if map {
                            Frame::Map {
                                table: table.clone(),
                                key: None,
                                remaining: length,
                            }
                        } else {
                            Frame::Array {
                                table: table.clone(),
                                next: 1,
                                length,
                            }
                        });
                    }
                    Value::Table(table)
                }
                _ => return Err(error("Bad data format in input.")),
            };
            if let Some(frame) = container {
                frames.push(frame);
                continue;
            }
            loop {
                let Some(frame) = frames.last_mut() else {
                    return Ok(value);
                };
                match frame {
                    Frame::Array {
                        table,
                        next,
                        length,
                    } => {
                        table.raw_set(*next, value)?;
                        *next += 1;
                        if *next <= *length {
                            break;
                        }
                        value = Value::Table(table.clone());
                    }
                    Frame::Map {
                        table,
                        key,
                        remaining,
                    } => {
                        if let Some(key) = key.take() {
                            table.raw_set(key, value)?;
                            *remaining -= 1;
                            if *remaining != 0 {
                                break;
                            }
                            value = Value::Table(table.clone());
                        } else {
                            *key = Some(value);
                            break;
                        }
                    }
                }
                frames.pop();
            }
        }
    }
}

fn unpack(lua: &Lua, args: Variadic<Value>, name: &str) -> Result<Variadic<Value>> {
    let input = bytes(&args, 0, name)?;
    let limit = match name {
        "unpack_one" => 1,
        "unpack_limit" => number(&args, 1, name)? as i64,
        _ => 0,
    };
    let offset_index = if name == "unpack_one" { 1 } else { 2 };
    let offset = if name == "unpack"
        || args
            .get(offset_index)
            .is_none_or(|value| matches!(value, Value::Nil))
    {
        0
    } else {
        number(&args, offset_index, name)? as i64
    };
    if offset < 0 || limit < 0 {
        return Err(error(format_args!(
            "Invalid request to unpack with offset of {offset} and limit of {}.",
            input.len()
        )));
    }
    let offset = offset as usize;
    if offset > input.len() {
        return Err(error(format_args!(
            "Start offset {offset} greater than input length {}.",
            input.len()
        )));
    }
    let all = limit == 0 && offset == 0;
    let mut decoder = Decoder {
        input: &input,
        position: offset,
    };
    let mut output = BudgetBuffer::new();
    while decoder.position < input.len() && (all || output.len() < limit as usize) {
        output.push(decoder.one(lua)?);
    }
    if !all {
        output.insert(
            0,
            Value::Number(if decoder.position == input.len() {
                -1.0
            } else {
                decoder.position as f64
            }),
        );
    }
    Ok(output.into())
}

pub fn load(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.set(
        "pack",
        crate::function(lua, |lua, args: Variadic<Value>| {
            if args.is_empty() {
                return Err(error(
                    "bad argument #0 to 'pack' (MessagePack pack needs input.)",
                ));
            }
            let mut output = BudgetBuffer::new();
            for value in args {
                encode(&value, &mut output, 0)?;
            }
            Ok(lua.create_string(output)?)
        })?,
    )?;
    for name in ["unpack", "unpack_one", "unpack_limit"] {
        table.set(
            name,
            crate::function(lua, move |lua, args: Variadic<Value>| {
                unpack(lua, args, name)
            })?,
        )?;
    }
    table.set("_NAME", "cmsgpack")?;
    table.set("_VERSION", "lua-cmsgpack 0.4.0")?;
    table.set("_DESCRIPTION", "MessagePack Rust implementation for Lua")?;
    Ok(table)
}
