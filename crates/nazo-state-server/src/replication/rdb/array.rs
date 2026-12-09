//! Redis array object type 28: logical entries and insertion cursor only.
use super::{len, length, string, string_out, take};
use nazo_state::native::{ArrayConfig, ArrayView, encode_array, format_float};
use std::io;

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let array = ArrayView::open(Some(raw))?;
    out.push(28);
    len(out, array.count() as u64);
    len(out, u64::from(array.cursor.is_some()));
    if let Some(cursor) = array.cursor {
        len(out, cursor);
    }
    for entry in array.entries() {
        let (index, value) = entry?;
        len(out, index);
        // The SDS representation round-trips every logical byte string.
        // Redis chooses its own immediate encoding when it loads this tag.
        len(out, 0);
        string_out(out, value);
    }
    Ok(())
}

pub(super) fn load(
    input: &mut &[u8],
    budget: &mut usize,
    config: ArrayConfig,
) -> Result<Vec<u8>, String> {
    let count = length(input)?;
    if count == 0 || count > input.len() / 3 {
        return Err("Invalid array RDB cardinality".into());
    }
    let cursor = match length(input)? {
        0 => None,
        1 => Some(length(input)? as u64),
        _ => return Err("Invalid array insertion cursor flag".into()),
    };
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count)
        .map_err(|error| error.to_string())?;
    for _ in 0..count {
        let index = length(input)? as u64;
        let tag = length(input)?;
        let value = match tag {
            0 | 3 => {
                let value = string(input, budget)?;
                if tag == 3 && value.len() > 7 {
                    return Err("Invalid array RDB small string length".into());
                }
                value
            }
            1 | 2 => {
                let raw = take(input, 8)?.try_into().unwrap();
                let value = if tag == 1 {
                    i64::from_le_bytes(raw).to_string().into_bytes()
                } else {
                    // Redis's immediate representation reserves the low two
                    // bits and formats whole finite floats with a .0 suffix.
                    let number = f64::from_bits(u64::from_le_bytes(raw) & !3);
                    let mut value = format_float(number).as_bytes().to_vec();
                    if number.is_finite()
                        && !value.iter().any(|byte| matches!(byte, b'.' | b'e' | b'E'))
                    {
                        value.extend_from_slice(b".0");
                    }
                    value
                };
                *budget = budget
                    .checked_sub(value.len())
                    .ok_or("RDB array value budget exceeded")?;
                value
            }
            _ => return Err("Unknown array RDB element tag".into()),
        };
        entries.push((index, value));
    }
    encode_array(
        entries
            .iter()
            .map(|(index, value)| (*index, value.as_slice())),
        cursor,
        config,
    )
    .map_err(|error| error.to_string())
}
