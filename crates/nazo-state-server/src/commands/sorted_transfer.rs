use super::{
    Adapter, Args, Change, Engine, Native, RespVersion, bulk, count, float, int, invalid, io, resp,
    sorted,
};
use crate::blocking_list::{pop_options, positive, sorted_side, take};
use nazo_state::native::{ZMoveCondition, ZMoveSelection, encode_sorted_set};

fn parse_error(message: &'static str) -> io::Error {
    invalid(message.trim_start_matches('-'))
}

pub(super) fn replace(
    engine: &impl Engine,
    source: &[u8],
    target: &[u8],
    out: &mut Vec<u8>,
    select: impl for<'a> FnOnce(
        Option<&'a [u8]>,
    ) -> io::Result<std::collections::BTreeMap<&'a [u8], f64>>,
) -> io::Result<()> {
    let mut keys = [source, target];
    keys.sort_unstable();
    let keys = &keys[..if source == target { 1 } else { 2 }];
    let source_index = usize::from(source > target);
    let target_index = usize::from(target > source);
    let size = engine.indexed_commit(keys, |entries| {
        let rows = select(entries[source_index].map(|entry| entry.value))?;
        let size = rows.len();
        let mut edits: Vec<nazo_state::TransactionEdit> =
            keys.iter().map(|_| Change::Keep.into()).collect();
        if size != 0 || entries[target_index].is_some() {
            edits[target_index] = encode_sorted_set(rows)?.into();
        }
        Ok((edits, size))
    })?;
    stored(engine, target, size, out);
    Ok(())
}

pub(super) fn stored(engine: &impl Engine, target: &[u8], size: usize, out: &mut Vec<u8>) {
    if size != 0 {
        engine.list_pushed(target);
    }
    int(out, size as i64);
}

fn pairs(out: &mut Vec<u8>, members: &[(Vec<u8>, f64)], ver: RespVersion) {
    count(out, b'*', members.len());
    for (member, value) in members {
        count(out, b'*', 2);
        bulk(out, Some(member));
        float(out, *value, ver);
    }
}

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    if !super::metadata::accepts_arity(name, a.len()) {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
    if name == b"ZRANGESTORE" {
        let selection = sorted::RangeSelection::parse(name, a, 3, true)?;
        replace(engine, a.at(2), a.at(1), out, |value| {
            Ok(selection.rows(value)?.into_iter().collect())
        })?;
        return Ok(true);
    }
    if name == b"ZMPOP" {
        let (number, max, count) = pop_options(a, 1, true).map_err(parse_error)?;
        let source: Vec<_> = a.tail(2).take(number).collect();
        if let Some((key, members)) = db.zmpop(&source, count, max)? {
            count_reply(out, &key, &members, ver);
        } else {
            out.extend_from_slice(resp::nil_array(ver));
        }
        return Ok(true);
    }
    let mut members = Vec::new();
    let mut condition = ZMoveCondition::Always;
    let selection = if name == b"ZMOVE" {
        if a.at(3).eq_ignore_ascii_case(b"BYSCORE") {
            if a.len() < 6 {
                resp::wrong_arity(out, name);
                return Ok(true);
            }
            ZMoveSelection::Score {
                lower: sorted::score_bound(a.at(4))?,
                upper: sorted::score_bound(a.at(5))?,
                count: take(a, 6, usize::MAX).map_err(parse_error)?,
            }
        } else {
            ZMoveSelection::Rank {
                reverse: sorted_side(a.at(3)).map_err(parse_error)?,
                count: take(a, 4, 1).map_err(parse_error)?,
            }
        }
    } else {
        let (mut nx, mut xx, mut seen) = (false, false, false);
        let mut i = 3;
        while i < a.len() {
            let token = a.at(i);
            i += 1;
            if token.eq_ignore_ascii_case(b"NX") && !nx {
                nx = true;
            } else if token.eq_ignore_ascii_case(b"XX") && !xx {
                xx = true;
            } else if token.eq_ignore_ascii_case(b"MEMBERS") && !seen && i < a.len() {
                let number = positive(a.at(i), "ERR Number of members must be a positive integer")
                    .map_err(invalid)?;
                i += 1;
                if number > a.len() - i {
                    return Err(invalid(
                        "ERR The `num-members` parameter must match the number of arguments",
                    ));
                }
                members.extend(a.tail(i).take(number));
                i += number;
                seen = true;
            } else {
                return Err(invalid("ERR syntax error"));
            }
        }
        if !seen {
            return Err(invalid("ERR Mandatory argument MEMBERS is missing"));
        }
        if nx && xx {
            return Err(invalid(
                "ERR XX and NX options at the same time are not compatible",
            ));
        }
        condition = if nx {
            ZMoveCondition::Absent
        } else if xx {
            ZMoveCondition::Present
        } else {
            ZMoveCondition::Always
        };
        ZMoveSelection::Members(&members)
    };
    let moved = db.zmove(a.at(1), a.at(2), selection, condition)?;
    if moved.is_empty() {
        out.extend_from_slice(resp::nil_array(ver));
    } else {
        pairs(out, &moved, ver);
        engine.list_pushed(a.at(2));
    }
    Ok(true)
}

fn count_reply(out: &mut Vec<u8>, key: &[u8], members: &[(Vec<u8>, f64)], ver: RespVersion) {
    count(out, b'*', 2);
    bulk(out, Some(key));
    pairs(out, members, ver);
}
