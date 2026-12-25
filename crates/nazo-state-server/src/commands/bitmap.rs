use super::{
    Aggregate, Args, Change, Engine, Native, NativeBackend, NativeExecution, RespVersion, integer,
    invalid, io, resp,
};
use nazo_state::native::{BitAction, BitField, BitOverflow, BitRange, bitmap_operation_bounded};
fn bit_mode(raw: &[u8]) -> io::Result<bool> {
    if raw.eq_ignore_ascii_case(b"BIT") {
        Ok(true)
    } else if raw.eq_ignore_ascii_case(b"BYTE") {
        Ok(false)
    } else {
        Err(invalid("ERR syntax error"))
    }
}
fn field(
    a: Args<'_>,
    pos: usize,
    action: BitAction,
    overflow: BitOverflow,
) -> io::Result<BitField> {
    let enc = a.at(pos);
    let bad = || {
        invalid(
            "ERR Invalid bitfield type. Use something like i16 u8. Note that u64 is not supported but i64 is.",
        )
    };
    let signed = match enc.first() {
        Some(b'i') => true,
        Some(b'u') => false,
        _ => return Err(bad()),
    };
    let width = integer::<u8>(&enc[1..]).map_err(|_| bad())?;
    if width == 0 || width > if signed { 64 } else { 63 } {
        return Err(bad());
    }
    let raw = a.at(pos + 1);
    let (text, multiplier) = raw
        .strip_prefix(b"#")
        .map_or((raw, 1), |v| (v, u64::from(width)));
    let offset = integer::<u64>(text)
        .ok()
        .and_then(|v| v.checked_mul(multiplier))
        .ok_or_else(|| invalid("ERR bit offset is not an integer or out of range"))?;
    Ok(BitField {
        signed,
        width,
        offset,
        action,
        overflow,
    })
}
pub(super) fn run<E: Engine>(
    db: &Native<impl NativeBackend>,
    engine: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    mut exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let work_bytes = exec.budget.value_bytes(usize::MAX);
    let n = a.len();
    if name == b"BITCONVERT" && crate::replay::replaying() {
        if n != 2 {
            resp::wrong_arity(out, name);
        } else {
            db.bitmap_convert(a.at(1))?;
            out.extend_from_slice(resp::OK);
        }
        return Ok(true);
    }
    if name == b"BITRANGEINTARRAY" {
        if n < 4 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let mut options = BitRange {
            start: integer(a.at(2))?,
            end: integer(a.at(3))?,
            ..Default::default()
        };
        let mut at = 4;
        while at < n {
            let word = a.at(at);
            if word.eq_ignore_ascii_case(b"BIT") || word.eq_ignore_ascii_case(b"BYTE") {
                options.bit_units = bit_mode(word)?;
            } else if word.eq_ignore_ascii_case(b"ZEROS") {
                options.zeros = true;
            } else if word.eq_ignore_ascii_case(b"LIMIT") && at + 1 < n {
                at += 1;
                let limit: i64 = integer(a.at(at))?;
                if limit < 0 {
                    return Err(invalid("ERR LIMIT can't be negative"));
                }
                options.limit = limit as u64;
            } else {
                return Err(invalid("ERR syntax error"));
            }
            at += 1;
        }
        #[cfg(feature = "lua")]
        if let Some(limits) = exec
            .budget
            .reply_limits()
            .or_else(|| exec.sink.is_some().then_some(super::ReplyLimits::SERVICE))
        {
            let mut offsets = Vec::new();
            db.visit_bitrangeintarray_bounded(a.at(1), options, work_bytes, |offset| {
                if offsets.len() >= limits.nodes.saturating_sub(1)
                    || offsets
                        .len()
                        .saturating_add(1)
                        .saturating_mul(24)
                        .saturating_add(8)
                        > limits.frame_bytes
                {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                offsets.push(offset as i64);
                Ok(())
            })?;
            super::numeric_slice(&mut exec.sink, out, &offsets, ver);
            return Ok(true);
        }
        let reply = Aggregate::new(out, b'*');
        let length = db.visit_bitrangeintarray(a.at(1), options, |offset| {
            let mut buffer = [0; 24];
            let line = resp::numeric_line(&mut buffer, b':', offset as i64);
            reply.room(line.len())?;
            reply.out.extend_from_slice(line);
            Ok(())
        })?;
        reply.finish(length)?;
    } else if name == b"BITFIELD" || name == b"BITFIELD_RO" {
        if n < 2 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let mut operations = Vec::new();
        let mut overflow = BitOverflow::Wrap;
        let mut at = 2;
        while at < n {
            let token = a.at(at);
            at += 1;
            let get = token.eq_ignore_ascii_case(b"GET");
            if !get && name == b"BITFIELD_RO" {
                return Err(invalid("ERR BITFIELD_RO only supports the GET subcommand"));
            }
            if token.eq_ignore_ascii_case(b"OVERFLOW") && at < n {
                let value = a.at(at);
                at += 1;
                overflow = if value.eq_ignore_ascii_case(b"WRAP") {
                    BitOverflow::Wrap
                } else if value.eq_ignore_ascii_case(b"SAT") {
                    BitOverflow::Saturate
                } else if value.eq_ignore_ascii_case(b"FAIL") {
                    BitOverflow::Fail
                } else {
                    return Err(invalid("ERR Invalid OVERFLOW type specified"));
                };
                continue;
            }
            if at + if get { 1 } else { 2 } >= n {
                return Err(invalid("ERR syntax error"));
            }
            let action = if get {
                BitAction::Get
            } else if token.eq_ignore_ascii_case(b"SET") {
                BitAction::Set(integer(a.at(at + 2))?)
            } else if token.eq_ignore_ascii_case(b"INCRBY") {
                BitAction::Increment(integer(a.at(at + 2))?)
            } else {
                return Err(invalid("ERR syntax error"));
            };
            operations.push(field(a, at, action, overflow)?);
            at += if get { 2 } else { 3 };
        }
        for field in &operations {
            if field.offset > i64::MAX as u64
                || !crate::replay::replaying()
                    && field.offset / 8 >= engine.bitmap_max_bytes() as u64
            {
                return Err(invalid("ERR bit offset is not an integer or out of range"));
            }
        }
        let result = db.bitfields_bounded(
            a.at(1),
            &operations,
            if crate::replay::replaying() {
                usize::MAX
            } else {
                engine.bitmap_max_bytes().saturating_add(8)
            },
            work_bytes,
        )?;
        super::optional_integers(&mut exec.sink, out, &result, ver);
    } else if name == b"BITCOUNT" {
        if !matches!(n, 2 | 4 | 5) {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let bit = if n == 5 { bit_mode(a.at(4))? } else { false };
        let (start, end) = if n >= 4 {
            (integer(a.at(2))?, integer(a.at(3))?)
        } else {
            (0, -1)
        };
        let result = db.bitcount_range_bounded(
            a.at(1),
            BitRange {
                start,
                end,
                bit_units: bit,
                ..Default::default()
            },
            work_bytes,
        )?;
        super::scalar_integer(&mut exec.sink, out, result as i64);
    } else if name == b"BITPOS" {
        if !(3..=6).contains(&n) {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let target = integer::<i64>(a.at(2))?;
        if !(0..=1).contains(&target) {
            return Err(invalid("ERR The bit argument must be 1 or 0."));
        }
        let bit = n == 6 && bit_mode(a.at(5))?;
        let start = a.get(3).map(integer::<i64>).transpose()?.unwrap_or(0);
        let end = a.get(4).map(integer::<i64>).transpose()?.unwrap_or(-1);
        let result = db.bitpos_bounded(
            a.at(1),
            target != 0,
            BitRange {
                start,
                end,
                bit_units: bit,
                ..Default::default()
            },
            n >= 5,
            work_bytes,
        )?;
        super::scalar_integer(&mut exec.sink, out, result);
    } else if name == b"BITOP" || name == b"BITROAROP" && crate::replay::replaying() {
        if n < 4 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let op = a.at(1).to_ascii_uppercase();
        if ![
            b"AND".as_slice(),
            b"OR",
            b"XOR",
            b"NOT",
            b"DIFF",
            b"DIFF1",
            b"ANDOR",
            b"ONE",
        ]
        .contains(&op.as_slice())
        {
            return Err(invalid("ERR syntax error"));
        }
        if op == b"NOT" && n != 4 {
            return Err(invalid(
                "ERR BITOP NOT must be called with a single source key.",
            ));
        }
        if matches!(op.as_slice(), b"DIFF" | b"DIFF1" | b"ANDOR") && n < 5 {
            return Err(invalid(
                "ERR BITOP operation requires at least two source keys.",
            ));
        }
        let source: Vec<_> = a.tail(3).collect();
        let mut keys = source.clone();
        keys.push(a.at(2));
        keys.sort_unstable();
        keys.dedup();
        if keys.len() > nazo_state::MAX_WRITE_KEYS || !engine.atomic_commands() {
            return Err(invalid(
                "ERR atomic write exceeds limits for this storage mode",
            ));
        }
        let length = engine.indexed_commit(&keys, |original| {
            let inputs = source
                .iter()
                .map(|key| original[keys.binary_search(key).unwrap()].map(|entry| entry.value))
                .collect::<Vec<_>>();
            let result = bitmap_operation_bounded(
                &inputs,
                &op,
                name == b"BITROAROP" || engine.bitmap_roaring() && !crate::replay::replaying(),
                engine.bitmap_max_bytes(),
                work_bytes,
            )?;
            let len = if let Some(raw) = &result {
                if nazo_state::native::value_type(raw)? == "bitmap" {
                    nazo_state::native::BitmapView::new(raw)?.byte_len()
                } else {
                    nazo_state::native::decode_string(raw)?.len() as u64
                }
            } else {
                0
            };
            let mut edits: Vec<_> = original.iter().map(|_| Change::Keep.into()).collect();
            edits[keys.binary_search(&a.at(2)).unwrap()] =
                result.map_or(Change::Delete, Change::set).into();
            Ok((edits, len))
        })?;
        super::scalar_integer(&mut exec.sink, out, length as i64);
    } else {
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn offset(raw: &[u8], limit: usize) -> io::Result<u64> {
    integer::<i64>(raw)
        .ok()
        .filter(|&n| n >= 0 && (crate::replay::replaying() || (n as u64 / 8) < limit as u64))
        .map(|n| n as u64)
        .ok_or_else(|| invalid("ERR bit offset is not an integer or out of range"))
}
