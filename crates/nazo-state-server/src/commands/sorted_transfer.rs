use super::{
    Adapter, Args, Change, Engine, Native, NativeExecution, RespVersion, integer, invalid, io,
    resp, score, sorted,
};
use nazo_state::native::{ZMoveCondition, ZMoveSelection, encode_sorted_set};

fn positive(raw: &[u8], message: &'static str) -> io::Result<usize> {
    integer::<i64>(raw)
        .ok()
        .filter(|value| *value > 0)
        .map(|value| value as usize)
        .ok_or_else(|| invalid(message))
}

fn reverse(raw: &[u8]) -> io::Result<bool> {
    if raw.eq_ignore_ascii_case(b"MIN") {
        Ok(false)
    } else if raw.eq_ignore_ascii_case(b"MAX") {
        Ok(true)
    } else {
        Err(invalid("ERR syntax error"))
    }
}

fn take(a: Args<'_>, start: usize, default: usize) -> io::Result<usize> {
    if a.len() == start {
        return Ok(default);
    }
    if a.len() != start + 2 || !a.at(start).eq_ignore_ascii_case(b"COUNT") {
        return Err(invalid("ERR syntax error"));
    }
    positive(a.at(start + 1), "ERR count should be greater than 0")
}

fn bound(raw: &[u8]) -> io::Result<(f64, bool)> {
    let (raw, exclusive) = raw
        .strip_prefix(b"(")
        .map_or((raw, false), |raw| (raw, true));
    Ok((
        score(raw).map_err(|_| invalid("ERR min or max is not a float"))?,
        exclusive,
    ))
}

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    mut exec: NativeExecution<'_>,
) -> io::Result<bool> {
    let minimum = match name {
        b"ZRANGESTORE" => 5,
        b"ZMOVE" | b"ZMPOP" => 4,
        b"ZMOVEMEMBER" => 6,
        _ => return Ok(false),
    };
    if a.len() < minimum {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
    if name == b"ZRANGESTORE" {
        let selection = sorted::RangeSelection::parse(name, a, 3, true)?;
        let mut keys = vec![a.at(1), a.at(2)];
        keys.sort_unstable();
        keys.dedup();
        let source = keys.binary_search(&a.at(2)).unwrap();
        let target = keys.binary_search(&a.at(1)).unwrap();
        let size = engine.indexed_commit(&keys, |entries| {
            let value = entries[source].map(|entry| entry.value);
            #[cfg(feature = "lua")]
            let rows = if exec.budget.script() {
                selection.rows_bounded(value)?
            } else {
                selection.rows(value)?
            };
            #[cfg(not(feature = "lua"))]
            let rows = selection.rows(value)?;
            let size = rows.len();
            let mut edits: Vec<nazo_state::TransactionEdit> =
                keys.iter().map(|_| Change::Keep.into()).collect();
            if size != 0 || entries[target].is_some() {
                edits[target] = encode_sorted_set(rows.into_iter().collect())?.into();
            }
            Ok((edits, size))
        })?;
        if size != 0 {
            engine.list_pushed(a.at(1));
        }
        super::scalar_integer(&mut exec.sink, out, size as i64);
        return Ok(true);
    }
    if name == b"ZMPOP" {
        let number = positive(a.at(1), "ERR numkeys should be greater than 0")?;
        if number >= a.len() - 2 {
            return Err(invalid("ERR syntax error"));
        }
        let max = reverse(a.at(number + 2))?;
        let count = take(a, number + 3, 1)?;
        let source: Vec<_> = a.tail(2).take(number).collect();
        let max_results = if exec.budget.script() {
            (crate::script_budget::SCRIPT_ITEMS - 3) / 3
        } else {
            usize::MAX
        };
        db.zmpop_projected(&source, count, max, max_results, |selection| {
            if let Some((key, members)) = selection {
                super::scored_selection(&mut exec, out, Some(&key), members, false, ver)?;
            } else {
                super::selection_empty(&mut exec, out, ver);
            }
            Ok(())
        })?;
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
                lower: bound(a.at(4))?,
                upper: bound(a.at(5))?,
                count: take(a, 6, usize::MAX)?,
            }
        } else {
            ZMoveSelection::Rank {
                reverse: reverse(a.at(3))?,
                count: take(a, 4, 1)?,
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
                let number = positive(a.at(i), "ERR Number of members must be a positive integer")?;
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
    let limits = if exec.budget.script() {
        (
            (crate::script_budget::SCRIPT_ITEMS - 1) / 3,
            crate::script_budget::SCRIPT_COLLECTION_WORK,
        )
    } else {
        (usize::MAX, usize::MAX)
    };
    let moved = db.zmove_projected(a.at(1), a.at(2), selection, condition, limits, |members| {
        if members.is_empty() {
            super::selection_empty(&mut exec, out, ver);
            Ok(false)
        } else {
            super::scored_selection(&mut exec, out, None, members, false, ver)?;
            Ok(true)
        }
    })?;
    if moved {
        engine.list_pushed(a.at(2));
    }
    Ok(true)
}
