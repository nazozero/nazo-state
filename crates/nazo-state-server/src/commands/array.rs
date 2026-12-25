use super::{
    Args, Native, NativeBackend, NativeExecution, RespVersion, bulk, count, integer, invalid, io,
    resp,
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
    mut exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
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
    let budget = exec.budget;
    match name {
        b"ARSET" => {
            let first = index(a.at(2), false)?;
            let values: Vec<_> = a.tail(3).collect();
            super::scalar_integer(&mut exec.sink, out, {
                check_edit(db, key, budget)?;
                db.arset(key, first, &values)?
            } as i64);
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
            super::scalar_integer(&mut exec.sink, out, {
                check_edit(db, key, budget)?;
                db.armset(key, &entries)?
            } as i64);
        }
        b"ARDEL" => {
            let indices = a
                .tail(2)
                .map(|arg| index(arg, false))
                .collect::<io::Result<Vec<_>>>()?;
            super::scalar_integer(&mut exec.sink, out, {
                check_edit(db, key, budget)?;
                db.ardel(key, &indices)?
            } as i64);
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
            super::scalar_integer(&mut exec.sink, out, {
                check_edit(db, key, budget)?;
                db.ardelrange(key, &ranges)?
            } as i64);
        }
        b"ARSEEK" => {
            super::scalar_integer(
                &mut exec.sink,
                out,
                i64::from({
                    let next = index(a.at(2), true)?;
                    check_edit(db, key, budget)?;
                    db.arseek(key, next)?
                }),
            );
        }
        b"ARINSERT" => {
            super::scalar_unsigned(
                &mut exec.sink,
                out,
                {
                    check_edit(db, key, budget)?;
                    db.arinsert(key, &a.tail(2).collect::<Vec<_>>())?
                },
                ver,
            );
        }
        b"ARRING" => {
            let size = integer::<i64>(a.at(2)).map_err(|_| invalid("ERR invalid size"))?;
            if size <= 0 {
                return Err(invalid("ERR size must be positive"));
            }
            super::scalar_unsigned(
                &mut exec.sink,
                out,
                {
                    check_edit(db, key, budget)?;
                    db.arring(key, size as u64, &a.tail(3).collect::<Vec<_>>())?
                },
                ver,
            );
        }
        b"ARGET" | b"ARMGET" => db.read_array_projected(key, |array| {
            let indices = a
                .tail(2)
                .map(|arg| index(arg, false))
                .collect::<io::Result<Vec<_>>>()?;
            if name == b"ARGET" {
                super::scalar_item(&mut exec.sink, out, array.get(indices[0])?, ver);
            } else if exec.sink.is_some() {
                let values = indices
                    .iter()
                    .map(|&i| array.get(i))
                    .collect::<io::Result<smallvec::SmallVec<[Option<&[u8]>; 8]>>>()?;
                super::projected_array(&mut exec, out, &values, ver)?;
            } else {
                count(out, b'*', indices.len());
                for index in indices {
                    nullable(out, array.get(index)?, ver);
                }
            }
            Ok(())
        })?,
        b"ARLEN" | b"ARCOUNT" | b"ARNEXT" => db.read_array_projected(key, |array| {
            let value = match name {
                b"ARLEN" => Some(array.len),
                b"ARCOUNT" => Some(array.count() as u64),
                _ => array.next_index(),
            };
            if let Some(number) = value {
                super::scalar_unsigned(&mut exec.sink, out, number, ver);
            } else {
                super::scalar_item(&mut exec.sink, out, None, ver);
            }
            Ok(())
        })?,
        b"ARGETRANGE" => {
            let (start, end) = range(a)?;
            db.read_array_projected(key, |array| {
                let length = start.abs_diff(end) + 1;
                if length > 1_000_000 {
                    return Err(invalid("ERR range exceeds maximum of 1000000 items"));
                }
                let index = |offset| {
                    if start > end {
                        start - offset
                    } else {
                        start + offset
                    }
                };
                if budget.reply_items().is_some_and(|max| length > max as u64) {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                if exec.sink.is_some() {
                    let values = (0..length)
                        .map(|offset| array.get(index(offset)))
                        .collect::<io::Result<smallvec::SmallVec<[Option<&[u8]>; 8]>>>()?;
                    super::projected_array(&mut exec, out, &values, ver)?;
                } else {
                    count(out, b'*', length as usize);
                    for offset in 0..length {
                        nullable(out, array.get(index(offset))?, ver);
                    }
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
                value as usize
            } else if a.len() == 4 {
                usize::MAX
            } else {
                resp::wrong_arity(out, name);
                return Ok(true);
            };
            db.read_array_projected(key, |array| {
                let entries = array.range(start, end)?;
                if entries.len().min(limit) > indexed_limit(budget, true) {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                let rows = entries.take(limit).collect::<io::Result<Vec<_>>>()?;
                project_indexed(&mut exec, out, &rows, true, ver)?;
                Ok(())
            })?;
        }
        b"ARLASTITEMS" => {
            let amount = integer::<i64>(a.at(2)).map_err(|_| invalid("ERR invalid COUNT"))?;
            if amount <= 0 {
                super::projected_array(&mut exec, out, &[], ver)?;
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
            db.read_array_projected(key, |array| {
                let amount = (amount as u64).min(array.len);
                if amount > array.count() as u64 && amount > 1_000_000 {
                    return Err(invalid("ERR count exceeds maximum of 1000000 items"));
                }
                if budget.reply_items().is_some_and(|max| amount > max as u64) {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                let anchor = array
                    .cursor
                    .filter(|index| *index < array.len)
                    .unwrap_or(array.len.saturating_sub(1));
                let at = |item| {
                    let offset = if reverse { item } else { amount - item - 1 };
                    if offset <= anchor {
                        anchor - offset
                    } else {
                        array.len - (offset - anchor)
                    }
                };
                if exec.sink.is_some() {
                    let values = (0..amount)
                        .map(|i| array.get(at(i)))
                        .collect::<io::Result<smallvec::SmallVec<[Option<&[u8]>; 8]>>>()?;
                    super::projected_array(&mut exec, out, &values, ver)?;
                } else {
                    count(out, b'*', amount as usize);
                    for i in 0..amount {
                        nullable(out, array.get(at(i))?, ver);
                    }
                }
                Ok(())
            })?;
        }
        b"ARINFO" => {
            if a.len() > 3 || a.len() == 3 && !a.at(2).eq_ignore_ascii_case(b"FULL") {
                return Err(invalid("ERR syntax error"));
            }
            db.read_array_projected(key, |array| info(array, a.len() == 3, out, ver, &mut exec))?;
        }
        b"ARGREP" => grep::run(db, a, out, ver, &mut exec)?,
        b"AROP" => aggregate(db, a, out, ver, &mut exec)?,
        _ => unreachable!(),
    }
    Ok(true)
}

fn check_edit(
    db: &Native<impl NativeBackend>,
    key: &[u8],
    budget: impl crate::commands::CommandBudget,
) -> io::Result<()> {
    if let Some(max_work) = budget.collection_work() {
        // Existing staged transaction owns the row; this header read neither
        // materializes it nor acquires a second storage lock.
        db.read_array_projected(key, |view| {
            if view.materialization_work() > max_work {
                return Err(invalid("ERR script array edit exceeds work budget"));
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn indexed_limit(budget: impl crate::commands::CommandBudget, with_values: bool) -> usize {
    budget
        .reply_items()
        .map_or(usize::MAX, |items| items / if with_values { 3 } else { 1 })
}

fn project_indexed(
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    out: &mut Vec<u8>,
    rows: &[(u64, &[u8])],
    with_values: bool,
    ver: RespVersion,
) -> io::Result<()> {
    #[cfg(feature = "lua")]
    if exec.sink.is_some() || exec.budget.reply_limits().is_some() {
        let page = crate::engine::IndexedValues { rows, with_values };
        if exec
            .budget
            .reply_limits()
            .is_some_and(|limits| page.wire_bound(limits).is_none())
        {
            return Err(invalid("ERR command reply exceeds budget"));
        }
        if let Some(emit) = exec.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::IndexedValues(&page));
            return Ok(());
        }
    }
    let _ = exec;
    crate::engine::selection::write_indexed(out, rows, with_values, ver);
    Ok(())
}

fn info(
    array: ArrayView<'_>,
    full: bool,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    use crate::engine::NumberValue::{Double, Unsigned};
    if !array.present {
        return Err(invalid("ERR no such key"));
    }
    if exec
        .budget
        .collection_work()
        .is_some_and(|max| array.slice_count() > max)
    {
        return Err(invalid("ERR script array info exceeds work budget"));
    }
    let stats = array.slice_statistics()?;
    let mut fields: smallvec::SmallVec<[(&'static [u8], crate::engine::NumberValue); 12]> = [
        (b"count".as_slice(), Unsigned(array.count() as u64)),
        (b"len", Unsigned(array.len)),
        (
            b"next-insert-index",
            Unsigned(array.next_index().unwrap_or(0)),
        ),
        (b"slices", Unsigned(stats.dense + stats.sparse)),
        (
            b"directory-size",
            Unsigned(u64::from(array.directory_capacity)),
        ),
        (
            b"super-dir-entries",
            Unsigned(u64::from(array.super_blocks)),
        ),
        (b"slice-size", Unsigned(u64::from(array.slice_size))),
    ]
    .into_iter()
    .collect();
    if full {
        fields.extend([
            (b"dense-slices".as_slice(), Unsigned(stats.dense)),
            (b"sparse-slices", Unsigned(stats.sparse)),
        ]);
        for (name, value, denominator) in [
            (
                b"avg-dense-size".as_slice(),
                stats.dense_capacity,
                stats.dense,
            ),
            (b"avg-dense-fill", stats.dense_used, stats.dense_capacity),
            (b"avg-sparse-size", stats.sparse_capacity, stats.sparse),
        ] {
            fields.push((
                name,
                Double(if denominator == 0 {
                    0.
                } else {
                    value as f64 / denominator as f64
                }),
            ));
        }
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::NumericFields(&fields));
        return Ok(());
    }
    crate::engine::selection::write_numeric_fields(out, &fields, ver);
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
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    if let Some(work) = exec.budget.collection_work() {
        aggregate_impl::<true>(db, a, out, ver, exec, work)
    } else {
        aggregate_impl::<false>(db, a, out, ver, exec, 0)
    }
}

fn aggregate_impl<const BOUNDED: bool>(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    max_work: usize,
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
    let max_bytes = exec.budget.max_value_bytes().unwrap_or(usize::MAX);
    db.read_array_projected(a.at(1), |array| {
        let mut matches = 0i64;
        let mut number: Option<LongDouble> = None;
        let mut bits: Option<i64> = None;
        let entries = array.range(start, end)?;
        if BOUNDED && entries.len() > max_work {
            return Err(invalid("ERR script array aggregate exceeds work budget"));
        }
        let mut bytes = 0usize;
        for item in entries {
            let (_, value) = item?;
            if BOUNDED {
                bytes = bytes.saturating_add(value.len());
                if bytes > max_bytes {
                    return Err(invalid("ERR script array aggregate exceeds work budget"));
                }
            }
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
            super::scalar_integer(&mut exec.sink, out, matches);
        } else if let Some(value) = bits {
            super::scalar_integer(&mut exec.sink, out, value);
        } else if let Some(value) = number {
            super::scalar_item(&mut exec.sink, out, Some(value.automatic().as_bytes()), ver);
        } else {
            super::scalar_item(&mut exec.sink, out, None, ver);
        }
        Ok(())
    })
}
