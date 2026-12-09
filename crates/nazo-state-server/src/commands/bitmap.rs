use super::*;
use nazo_state::native::{
    BitAction, BitField, BitOverflow, BitRange, decode_string, encode_owned_string,
};
fn bounds(len: usize, start: i64, end: i64) -> std::ops::Range<usize> {
    let n = len as i128;
    let rel = |i: i64| {
        if i < 0 {
            n + i128::from(i)
        } else {
            i128::from(i)
        }
    };
    let first = rel(start).clamp(0, n) as usize;
    let last = (rel(end).max(0) + 1).min(n) as usize;
    first..last.max(first)
}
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
) -> io::Result<bool> {
    let n = a.len();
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
        let result = db.bitfields(a.at(1), &operations, resp::MAX_BULK)?;
        count(out, b'*', result.len());
        for value in result {
            if let Some(value) = value {
                int(out, value)
            } else {
                out.extend_from_slice(resp::nil(ver))
            }
        }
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
        let result = db.read(a.at(1), |v| {
            let bytes = v.unwrap_or_default();
            if start < 0 && end < 0 && start > end {
                return 0;
            }
            if bit {
                let range = bounds(bytes.len() * 8, start, end);
                range
                    .filter(|&i| bytes[i / 8] & (0x80 >> (i % 8)) != 0)
                    .count() as u64
            } else {
                bytes[bounds(bytes.len(), start, end)]
                    .iter()
                    .map(|b| u64::from(b.count_ones()))
                    .sum()
            }
        })?;
        int(out, result as i64);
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
        let result = db.read(a.at(1), |v| {
            if v.is_none() {
                return if target == 0 { 0 } else { -1 };
            }
            let bytes = v.unwrap_or_default();
            let multiplier = if bit { 1 } else { 8 };
            let range = bounds(bytes.len() * 8 / multiplier, start, end);
            let mut bits = range.start * multiplier..range.end * multiplier;
            if let Some(i) =
                bits.find(|&i| i64::from(bytes[i / 8] & (0x80 >> (i % 8)) != 0) == target)
            {
                i as i64
            } else if target == 0 && n < 5 && !range.is_empty() {
                (bytes.len() * 8) as i64
            } else {
                -1
            }
        })?;
        int(out, result);
    } else if name == b"BITOP" {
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
        if keys.len() > nazo_state::MAX_WRITE_KEYS || !E::ATOMIC_COMMANDS {
            return Err(invalid(
                "ERR atomic write exceeds limits for this storage mode",
            ));
        }
        let length = engine.commit_commands(&keys, |original| {
            let inputs = source
                .iter()
                .map(|key| {
                    original[keys.binary_search(key).unwrap()]
                        .map(|e| decode_string(e.value))
                        .transpose()
                        .map(|v| v.unwrap_or_default())
                })
                .collect::<io::Result<Vec<_>>>()?;
            let len = inputs.iter().map(|v| v.len()).max().unwrap_or(0);
            let mut result = vec![0; len];
            for (i, result) in result.iter_mut().enumerate() {
                let first = inputs[0].get(i).copied().unwrap_or(0);
                let mut union = 0u8;
                let mut intersect = 255u8;
                let mut xor = 0u8;
                let mut repeated = 0u8;
                for input in &inputs {
                    let v = input.get(i).copied().unwrap_or(0);
                    repeated |= union & v;
                    union |= v;
                    intersect &= v;
                    xor ^= v;
                }
                let others = inputs[1..]
                    .iter()
                    .fold(0u8, |sum, v| sum | v.get(i).copied().unwrap_or(0));
                *result = match op.as_slice() {
                    b"AND" => intersect,
                    b"OR" => union,
                    b"XOR" => xor,
                    b"NOT" => !first,
                    b"DIFF" => first & !others,
                    b"DIFF1" => !first & others,
                    b"ANDOR" => first & others,
                    _ => union & !repeated,
                };
            }
            let mut edits: Vec<_> = original.iter().map(|_| Change::Keep.into()).collect();
            edits[keys.binary_search(&a.at(2)).unwrap()] = if len == 0 {
                Change::Delete
            } else {
                Change::set(encode_owned_string(result))
            }
            .into();
            Ok((edits, len))
        })?;
        int(out, length as i64);
    } else {
        return Ok(false);
    }
    Ok(true)
}
