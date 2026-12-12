use crate::{Result, number};
use omnilua::{Lua, Table, Value, Variadic};

fn bits(args: &[Value], index: usize, name: &str) -> Result<u32> {
    // Lua BitOp's double-number conversion rounds through the IEEE-754
    // significand. A cast would truncate fractions and saturate out of range.
    Ok((number(args, index, name)? + 6_755_399_441_055_744.0).to_bits() as u32)
}

pub fn load(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    for name in [
        "tobit", "bnot", "bswap", "band", "bor", "bxor", "lshift", "rshift", "arshift", "rol",
        "ror",
    ] {
        table.set(
            name,
            crate::function(lua, move |_, args: Variadic<Value>| {
                let mut value = bits(&args, 0, name)?;
                match name {
                    "bnot" => value = !value,
                    "bswap" => value = value.swap_bytes(),
                    "band" | "bor" | "bxor" => {
                        for index in (1..args.len()).rev() {
                            let next = bits(&args, index, name)?;
                            value = match name {
                                "band" => value & next,
                                "bor" => value | next,
                                _ => value ^ next,
                            };
                        }
                    }
                    "lshift" | "rshift" | "arshift" | "rol" | "ror" => {
                        let shift = bits(&args, 1, name)? & 31;
                        value = match name {
                            "lshift" => value << shift,
                            "rshift" => value >> shift,
                            "arshift" => ((value as i32) >> shift) as u32,
                            "rol" => value.rotate_left(shift),
                            _ => value.rotate_right(shift),
                        };
                    }
                    _ => {}
                }
                Ok(f64::from(value as i32))
            })?,
        )?;
    }
    table.set(
        "tohex",
        crate::function(lua, |lua, args: Variadic<Value>| {
            let value = bits(&args, 0, "tohex")?;
            let width = if args.len() > 1 {
                bits(&args, 1, "tohex")? as i32
            } else {
                8
            };
            let count = width.unsigned_abs().min(8) as usize;
            let alphabet = if width < 0 {
                b"0123456789ABCDEF"
            } else {
                b"0123456789abcdef"
            };
            let mut text = [0; 8];
            for (index, byte) in text.iter_mut().enumerate() {
                *byte = alphabet[((value >> ((7 - index) * 4)) & 15) as usize];
            }
            Ok(lua.create_string(&text[8 - count..])?)
        })?,
    )?;
    Ok(table)
}
