//! RedisBloom CMSk-TYPE module encodings zero and one.
use super::{len, length, string, string_out};
use nazo_state::native::probabilistic::{CountMin, Sketch};
use std::{borrow::Cow, io};

const ID: u64 = 0x08c4_a4f9_360f_1001;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected count-min RDB opcode".into())
    }
}

fn unsigned(input: &mut &[u8]) -> Result<u64, String> {
    opcode(input, 2)?;
    Ok(length(input)? as u64)
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let Sketch::CountMin(sketch) = Sketch::open(raw)? else {
        return Err(io::Error::other("Invalid count-min sketch"));
    };
    out.push(7);
    len(out, ID);
    for value in [
        u64::from(sketch.width),
        u64::from(sketch.depth),
        sketch.count,
        u64::from(sketch.cell_size),
    ] {
        len(out, 2);
        len(out, value);
    }
    len(out, 5);
    string_out(out, sketch.cells());
    len(out, 0);
    Ok(())
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 1 {
        return Err("Unsupported count-min RDB encoding version".into());
    }
    let width = u32::try_from(unsigned(input)?).map_err(|error| error.to_string())?;
    let depth = u32::try_from(unsigned(input)?).map_err(|error| error.to_string())?;
    let count = unsigned(input)?;
    let cell_size = if version == 0 {
        4
    } else {
        u32::try_from(unsigned(input)?).map_err(|error| error.to_string())?
    };
    opcode(input, 5)?;
    let cells = string(input, budget)?;
    opcode(input, 0)?;
    let sketch = CountMin::from_parts(width, depth, cell_size, count, Cow::Owned(cells))
        .map_err(|error| error.to_string())?;
    Sketch::CountMin(sketch)
        .encode()
        .map_err(|error| error.to_string())
}
