use crate::{Result, argument_error, bytes, error, number};
use omnilua::{BudgetBuffer, Lua, Table, Value, Variadic};

#[derive(Clone, Copy)]
struct Field {
    code: u8,
    size: usize,
    little: bool,
    alignment: usize,
}

fn decimal(format: &[u8], position: &mut usize, default: usize) -> Result<usize> {
    let start = *position;
    let mut result = 0usize;
    while let Some(digit @ b'0'..=b'9') = format.get(*position) {
        result = result
            .checked_mul(10)
            .and_then(|value| value.checked_add(usize::from(digit - b'0')))
            .filter(|value| *value <= i32::MAX as usize)
            .ok_or_else(|| error("integral size overflow"))?;
        *position += 1;
    }
    Ok(if *position == start { default } else { result })
}

fn fields(format: &[u8], name: &str) -> Result<BudgetBuffer<Field>> {
    let mut position = 0;
    let mut little = cfg!(target_endian = "little");
    let mut alignment = 1usize;
    let mut result = BudgetBuffer::new();
    while let Some(&code) = format.get(position).filter(|code| **code != 0) {
        position += 1;
        match code {
            b' ' => continue,
            b'<' => {
                little = true;
                continue;
            }
            b'>' => {
                little = false;
                continue;
            }
            b'!' => {
                alignment = decimal(
                    format,
                    &mut position,
                    std::mem::align_of::<f64>().max(std::mem::align_of::<i32>()),
                )?;
                if !alignment.is_power_of_two() {
                    return Err(error(format_args!(
                        "alignment {alignment} is not a power of 2"
                    )));
                }
                continue;
            }
            _ => {}
        }
        let size = match code {
            b'x' | b'b' | b'B' => 1,
            b'h' | b'H' => 2,
            b'l' | b'L' | b'd' => 8,
            b'T' => std::mem::size_of::<usize>(),
            b'f' => 4,
            b'i' | b'I' => {
                let size = decimal(format, &mut position, 4)?;
                if size > 32 {
                    return Err(error(format_args!(
                        "integral size {size} is larger than limit of 32"
                    )));
                }
                size
            }
            b'c' => decimal(format, &mut position, 1)?,
            b's' => 0,
            _ if name == "size" && code.is_ascii_alphanumeric() => 0,
            _ => {
                return Err(argument_error(
                    name,
                    0,
                    format_args!("invalid format option '{}'", char::from(code)),
                ));
            }
        };
        result.push(Field {
            code,
            size,
            little,
            alignment,
        });
    }
    Ok(result)
}

fn padding(position: usize, field: Field) -> usize {
    if field.size == 0 || field.code == b'c' {
        return 0;
    }
    let size = field.size.min(field.alignment);
    size.wrapping_sub(position & (size - 1)) & (size - 1)
}

fn zeros(output: &mut BudgetBuffer<u8>, count: usize) -> Result<()> {
    let length = output
        .len()
        .checked_add(count)
        .ok_or_else(|| error("result too large"))?;
    output
        .try_reserve(count)
        .map_err(|_| error("not enough memory"))?;
    output.resize(length, 0);
    Ok(())
}

fn pack(lua: &Lua, mut args: Variadic<Value>) -> Result<omnilua::LuaString> {
    let format = bytes(&args, 0, "pack")?;
    // The original buffer API places a nil separator after the arguments.
    // Preserve the observable first missing-value error without a C stack.
    args.push(Value::Nil);
    let mut output = BudgetBuffer::new();
    let mut index = 1;
    for &field in &fields(&format, "pack")? {
        let pad = padding(output.len(), field);
        zeros(&mut output, pad)?;
        match field.code {
            b'x' => zeros(&mut output, 1)?,
            b'c' | b's' => {
                let value = bytes(&args, index, "pack")?;
                index += 1;
                let size = if field.size == 0 {
                    value.len()
                } else {
                    field.size
                };
                if size > value.len() {
                    return Err(argument_error("pack", index, "string too short"));
                }
                output.extend_from_slice(&value[..size]);
                if field.code == b's' {
                    output.push(0);
                }
            }
            b'f' | b'd' => {
                let value = number(&args, index, "pack")?;
                index += 1;
                if field.code == b'f' {
                    let data = (value as f32).to_bits();
                    let bytes = if field.little {
                        data.to_le_bytes()
                    } else {
                        data.to_be_bytes()
                    };
                    output.extend_from_slice(&bytes);
                } else {
                    let data = value.to_bits();
                    let bytes = if field.little {
                        data.to_le_bytes()
                    } else {
                        data.to_be_bytes()
                    };
                    output.extend_from_slice(&bytes);
                }
            }
            _ => {
                let value = number(&args, index, "pack")?;
                index += 1;
                let mut bits = if value < 0.0 {
                    value as i64 as u64
                } else {
                    value as u64
                };
                let mut data = [0u8; 32];
                for byte in &mut data[..field.size] {
                    *byte = bits as u8;
                    bits >>= 8;
                }
                if !field.little {
                    data[..field.size].reverse();
                }
                output.extend_from_slice(&data[..field.size]);
            }
        }
    }
    Ok(lua.create_string(output)?)
}

fn unpack(lua: &Lua, args: Variadic<Value>) -> Result<Variadic<Value>> {
    let format = bytes(&args, 0, "unpack")?;
    let input = bytes(&args, 1, "unpack")?;
    let offset = if args.get(2).is_none_or(|value| matches!(value, Value::Nil)) {
        1.0
    } else {
        number(&args, 2, "unpack")?
    };
    if offset < 1.0 || !offset.is_finite() {
        return Err(argument_error("unpack", 2, "offset must be 1 or greater"));
    }
    let mut position = (offset as usize).saturating_sub(1);
    let mut output = BudgetBuffer::new();
    for &field in &fields(&format, "unpack")? {
        position = position
            .checked_add(padding(position, field))
            .ok_or_else(|| argument_error("unpack", 1, "data string too short"))?;
        let mut size = field.size;
        if field.code == b'c' && size == 0 {
            let previous = output
                .pop()
                .ok_or_else(|| error("format 'c0' needs a previous size"))?;
            let length = match previous {
                Value::Number(value) => value,
                _ => return Err(error("format 'c0' needs a previous size")),
            };
            if length < 0.0 || !length.is_finite() {
                return Err(argument_error("unpack", 1, "data string too short"));
            }
            size = length as usize;
        }
        let end = position
            .checked_add(size)
            .filter(|end| *end <= input.len())
            .ok_or_else(|| argument_error("unpack", 1, "data string too short"))?;
        let data = &input[position..end];
        match field.code {
            b'x' => {}
            b'c' => output.push(Value::String(lua.create_string(data)?)),
            b's' => {
                let length = input[position..]
                    .iter()
                    .position(|byte| *byte == 0)
                    .ok_or_else(|| error("unfinished string in data"))?;
                output.push(Value::String(
                    lua.create_string(&input[position..position + length])?,
                ));
                size = length + 1;
            }
            b'f' => {
                let data: [u8; 4] = data.try_into().expect("four-byte format");
                output.push(Value::Number(if field.little {
                    f32::from_le_bytes(data)
                } else {
                    f32::from_be_bytes(data)
                } as f64));
            }
            b'd' => {
                let data: [u8; 8] = data.try_into().expect("eight-byte format");
                output.push(Value::Number(if field.little {
                    f64::from_le_bytes(data)
                } else {
                    f64::from_be_bytes(data)
                }));
            }
            _ => {
                let mut bits = 0u64;
                if field.little {
                    for byte in data.iter().rev() {
                        bits = bits.wrapping_shl(8) | u64::from(*byte);
                    }
                } else {
                    for byte in data {
                        bits = bits.wrapping_shl(8) | u64::from(*byte);
                    }
                }
                let signed = field.code.is_ascii_lowercase();
                // The release reference uses a 64-bit accumulator even for
                // wider fields and masks the sign-extension shift to 6 bits.
                let sign_mask = u64::MAX.wrapping_shl((size * 8).wrapping_sub(1) as u32);
                if signed && bits & sign_mask != 0 {
                    bits |= sign_mask;
                }
                output.push(Value::Number(if signed {
                    bits as i64 as f64
                } else {
                    bits as f64
                }));
            }
        }
        position += size;
    }
    output.push(Value::Number((position + 1) as f64));
    Ok(output.into())
}

pub fn load(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.set("pack", crate::function(lua, pack)?)?;
    table.set("unpack", crate::function(lua, unpack)?)?;
    table.set(
        "size",
        crate::function(lua, |_, args: Variadic<Value>| {
            let format = bytes(&args, 0, "size")?;
            let mut length = 0usize;
            for &field in &fields(&format, "size")? {
                if field.code == b's' || (field.code == b'c' && field.size == 0) {
                    let option = if field.code == b's' { "s" } else { "c0" };
                    return Err(argument_error(
                        "size",
                        0,
                        format_args!("option '{option}' has no fixed size"),
                    ));
                }
                length = length
                    .checked_add(padding(length, field))
                    .and_then(|length| length.checked_add(field.size))
                    .ok_or_else(|| error("result too large"))?;
            }
            Ok(length as f64)
        })?,
    )?;
    Ok(table)
}
