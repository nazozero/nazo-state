use super::{
    Args, Native, NativeBackend, RespVersion, bulk, count, float, int, integer, invalid, io, resp,
};
use nazo_state::native::{ArrayView, LongDouble};

mod grep;

fn index(raw: &[u8], allow_max: bool) -> io::Result<u64> {
    use nazo_state::Codec;
    let raw = raw.split(|byte| *byte == 0).next().unwrap();
    if let Ok(value) = nazo_state::DecimalI64::decode(raw) {
        return u64::try_from(value).map_err(|_| invalid("ERR invalid array index"));
    }
    let raw = raw.trim_ascii_start();
    let (negative, digits) = match raw {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, raw),
    };
    let number = if digits.is_empty() {
        None
    } else {
        digits.iter().try_fold(0u64, |number, digit| {
            digit.is_ascii_digit().then_some(())?;
            number
                .checked_mul(10)?
                .checked_add(u64::from(*digit - b'0'))
        })
    };
    let value = number
        .map(|number| {
            if negative {
                0u64.wrapping_sub(number)
            } else {
                number
            }
        })
        .filter(|number| allow_max || *number != u64::MAX)
        .ok_or_else(|| invalid("ERR invalid array index"))?;
    Ok(value)
}

fn unsigned(out: &mut Vec<u8>, number: u64, ver: RespVersion) {
    if number <= i64::MAX as u64 {
        int(out, number as i64);
    } else if ver == RespVersion::Resp2 {
        bulk(out, Some(number.to_string().as_bytes()));
    } else {
        out.push(b'(');
        out.extend_from_slice(number.to_string().as_bytes());
        out.extend_from_slice(b"\r\n");
    }
}

fn nullable(out: &mut Vec<u8>, value: Option<&[u8]>, ver: RespVersion) {
    if let Some(value) = value {
        bulk(out, Some(value));
    } else {
        out.extend_from_slice(resp::nil(ver));
    }
}

fn range(a: Args<'_>) -> io::Result<(u64, u64)> {
    Ok((index(a.at(2), false)?, index(a.at(3), false)?))
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let arity: i32 = match name {
        b"ARGET" | b"ARSEEK" => 3,
        b"ARLEN" | b"ARCOUNT" | b"ARNEXT" => 2,
        b"ARGETRANGE" => 4,
        b"ARMGET" | b"ARDEL" | b"ARINSERT" | b"ARLASTITEMS" => -3,
        b"ARSET" | b"ARMSET" | b"ARDELRANGE" | b"ARSCAN" | b"ARRING" => -4,
        b"AROP" => -5,
        b"ARGREP" => -6,
        b"ARINFO" => -2,
        _ => return Ok(false),
    };
    if (arity > 0 && a.len() != arity as usize) || a.len() < arity.unsigned_abs() as usize {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let key = a.at(1);
    match name {
        b"ARSET" => {
            let first = index(a.at(2), false)?;
            let values: Vec<_> = a.tail(3).collect();
            int(out, db.arset(key, first, &values)? as i64);
        }
        b"ARMSET" => {
            if !a.len().is_multiple_of(2) {
                resp::wrong_arity(out, name);
                return Ok(true);
            }
            let entries = (2..a.len())
                .step_by(2)
                .map(|i| Ok((index(a.at(i), false)?, a.at(i + 1))))
                .collect::<io::Result<Vec<_>>>()?;
            int(out, db.armset(key, &entries)? as i64);
        }
        b"ARDEL" => {
            let indices = a
                .tail(2)
                .map(|arg| index(arg, false))
                .collect::<io::Result<Vec<_>>>()?;
            int(out, db.ardel(key, &indices)? as i64);
        }
        b"ARDELRANGE" => {
            if !a.len().is_multiple_of(2) {
                resp::wrong_arity(out, name);
                return Ok(true);
            }
            let ranges = (2..a.len())
                .step_by(2)
                .map(|i| Ok((index(a.at(i), false)?, index(a.at(i + 1), false)?)))
                .collect::<io::Result<Vec<_>>>()?;
            int(out, db.ardelrange(key, &ranges)? as i64);
        }
        b"ARSEEK" => {
            int(out, i64::from(db.arseek(key, index(a.at(2), true)?)?));
        }
        b"ARINSERT" => {
            unsigned(out, db.arinsert(key, &a.tail(2).collect::<Vec<_>>())?, ver);
        }
        b"ARRING" => {
            let size = integer::<i64>(a.at(2)).map_err(|_| invalid("ERR invalid size"))?;
            if size <= 0 {
                return Err(invalid("ERR size must be positive"));
            }
            unsigned(
                out,
                db.arring(key, size as u64, &a.tail(3).collect::<Vec<_>>())?,
                ver,
            );
        }
        b"ARGET" | b"ARMGET" => db.read_array(key, |array| {
            let indices = a
                .tail(2)
                .map(|arg| index(arg, false))
                .collect::<io::Result<Vec<_>>>()?;
            if name == b"ARMGET" {
                count(out, b'*', indices.len());
            }
            for index in indices {
                nullable(out, array.get(index)?, ver);
            }
            Ok(())
        })?,
        b"ARLEN" | b"ARCOUNT" | b"ARNEXT" => db.read_array(key, |array| {
            let value = match name {
                b"ARLEN" => Some(array.len),
                b"ARCOUNT" => Some(array.count() as u64),
                _ => array.next_index(),
            };
            if let Some(number) = value {
                unsigned(out, number, ver);
            } else {
                out.extend_from_slice(resp::nil(ver));
            }
            Ok(())
        })?,
        b"ARGETRANGE" => {
            let (start, end) = range(a)?;
            db.read_array(key, |array| {
                let length = start.abs_diff(end) + 1;
                if length > 1_000_000 {
                    return Err(invalid("ERR range exceeds maximum of 1000000 items"));
                }
                count(out, b'*', length as usize);
                for offset in 0..length {
                    let index = if start > end {
                        start - offset
                    } else {
                        start + offset
                    };
                    nullable(out, array.get(index)?, ver);
                }
                Ok(())
            })?;
        }
        b"ARSCAN" => {
            let (start, end) = range(a)?;
            let limit = if a.len() == 6 {
                if !a.at(4).eq_ignore_ascii_case(b"LIMIT") {
                    return Err(invalid("ERR syntax error"));
                }
                let value = integer::<i64>(a.at(5))?;
                if value <= 0 {
                    return Err(invalid("ERR LIMIT must be positive"));
                }
                crate::commands::count_limit(value)
            } else if a.len() == 4 {
                usize::MAX
            } else {
                resp::wrong_arity(out, name);
                return Ok(true);
            };
            db.read_array(key, |array| {
                let rows = array
                    .range(start, end)?
                    .take(limit)
                    .collect::<io::Result<Vec<_>>>()?;
                count(out, b'*', rows.len());
                for (index, value) in rows {
                    count(out, b'*', 2);
                    unsigned(out, index, ver);
                    bulk(out, Some(value));
                }
                Ok(())
            })?;
        }
        b"ARLASTITEMS" => {
            let amount = integer::<i64>(a.at(2)).map_err(|_| invalid("ERR invalid COUNT"))?;
            if amount <= 0 {
                count(out, b'*', 0);
                return Ok(true);
            }
            let reverse = a.len() == 4;
            if reverse && !a.at(3).eq_ignore_ascii_case(b"REV") {
                return Err(invalid("ERR syntax error"));
            }
            if a.len() > 4 {
                resp::wrong_arity(out, name);
                return Ok(true);
            }
            db.read_array(key, |array| {
                let amount = (amount as u64).min(array.len);
                if amount > array.count() as u64 && amount > 1_000_000 {
                    return Err(invalid("ERR count exceeds maximum of 1000000 items"));
                }
                count(out, b'*', amount as usize);
                if amount == 0 {
                    return Ok(());
                }
                let anchor = array
                    .cursor
                    .filter(|index| *index < array.len)
                    .unwrap_or(array.len - 1);
                for item in 0..amount {
                    let offset = if reverse { item } else { amount - item - 1 };
                    let index = if offset <= anchor {
                        anchor - offset
                    } else {
                        array.len - (offset - anchor)
                    };
                    nullable(out, array.get(index)?, ver);
                }
                Ok(())
            })?;
        }
        b"ARINFO" => {
            if a.len() > 3 || a.len() == 3 && !a.at(2).eq_ignore_ascii_case(b"FULL") {
                return Err(invalid("ERR syntax error"));
            }
            db.read_array(key, |array| info(array, a.len() == 3, out, ver))?;
        }
        b"ARGREP" => grep::run(db, a, out, ver)?,
        b"AROP" => aggregate(db, a, out, ver)?,
        _ => unreachable!(),
    }
    Ok(true)
}

fn info(array: ArrayView<'_>, full: bool, out: &mut Vec<u8>, ver: RespVersion) -> io::Result<()> {
    if !array.present {
        return Err(invalid("ERR no such key"));
    }
    let stats = array.slice_statistics()?;
    let fields = if full { 12 } else { 7 };
    count(
        out,
        if ver == RespVersion::Resp3 {
            b'%'
        } else {
            b'*'
        },
        fields * if ver == RespVersion::Resp3 { 1 } else { 2 },
    );
    for (name, value) in [
        (b"count".as_slice(), array.count() as u64),
        (b"len", array.len),
        (b"next-insert-index", array.next_index().unwrap_or(0)),
        (b"slices", stats.dense + stats.sparse),
        (b"directory-size", u64::from(array.directory_capacity)),
        (b"super-dir-entries", u64::from(array.super_blocks)),
        (b"slice-size", u64::from(array.slice_size)),
    ] {
        bulk(out, Some(name));
        unsigned(out, value, ver);
    }
    if full {
        for (name, value) in [
            (b"dense-slices".as_slice(), stats.dense),
            (b"sparse-slices", stats.sparse),
        ] {
            bulk(out, Some(name));
            unsigned(out, value, ver);
        }
        for (name, value, denominator) in [
            (
                b"avg-dense-size".as_slice(),
                stats.dense_capacity,
                stats.dense,
            ),
            (b"avg-dense-fill", stats.dense_used, stats.dense_capacity),
            (b"avg-sparse-size", stats.sparse_capacity, stats.sparse),
        ] {
            bulk(out, Some(name));
            float(
                out,
                if denominator == 0 {
                    0.
                } else {
                    value as f64 / denominator as f64
                },
                ver,
            );
        }
    }
    Ok(())
}

fn array_number(raw: &[u8]) -> io::Result<LongDouble> {
    // Array inline floats retain their binary64 value. Other strings use the
    // reference's extended-precision parser at aggregation time.
    if raw.contains(&b'.')
        && !raw.contains(&b'e')
        && !raw.contains(&b'E')
        && let Ok(text) = std::str::from_utf8(raw)
        && let Ok(number) = text.parse::<f64>()
    {
        let truncated = f64::from_bits(number.to_bits() & !3);
        let canonical = truncated.to_string();
        if canonical == text || !canonical.contains('.') && format!("{canonical}.0") == text {
            return Ok(LongDouble::from_f64(truncated));
        }
    }
    LongDouble::parse(raw)
}

fn aggregate(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<()> {
    let (start, end) = range(a)?;
    let operation = a.at(4).to_ascii_uppercase();
    if !matches!(
        operation.as_slice(),
        b"SUM" | b"MIN" | b"MAX" | b"AND" | b"OR" | b"XOR" | b"MATCH" | b"USED"
    ) {
        return Err(invalid("ERR unknown operation"));
    }
    if operation == b"MATCH" && a.len() != 6 {
        return Err(invalid("ERR MATCH requires a value argument"));
    }
    if operation != b"MATCH" && a.len() != 5 {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    db.read_array(a.at(1), |array| {
        let mut matches = 0i64;
        let mut number: Option<LongDouble> = None;
        let mut bits: Option<i64> = None;
        for item in array.range(start, end)? {
            let (_, value) = item?;
            if operation == b"USED" || operation == b"MATCH" && value == a.at(5) {
                matches += 1;
            }
            if operation == b"USED" || operation == b"MATCH" {
                continue;
            }
            let Ok(value) = array_number(value) else {
                continue;
            };
            if matches!(operation.as_slice(), b"AND" | b"OR" | b"XOR") {
                if let Some(value) = value.integer() {
                    bits = Some(match bits {
                        None => value,
                        Some(old) => match operation.as_slice() {
                            b"AND" => old & value,
                            b"OR" => old | value,
                            _ => old ^ value,
                        },
                    });
                }
            } else {
                number = Some(match number {
                    None => value,
                    Some(old) => match operation.as_slice() {
                        b"SUM" => old.plus(value),
                        b"MIN" if value < old => value,
                        b"MAX" if value > old => value,
                        _ => old,
                    },
                });
            }
        }
        if operation == b"USED" || operation == b"MATCH" {
            int(out, matches);
        } else if let Some(value) = bits {
            int(out, value);
        } else if let Some(value) = number {
            bulk(out, Some(value.automatic().as_bytes()));
        } else {
            out.extend_from_slice(resp::nil(ver));
        }
        Ok(())
    })
}
