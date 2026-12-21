//! Collection protocol options operate on the same borrowed native representations.
use super::{
    Aggregate, Args, Engine, Native, NativeBackend, RespVersion, bulk, count, int, integer,
    invalid, io, item, resp,
};
pub(super) fn list_pop<const LUA: bool>(
    db: &Native<impl NativeBackend>,
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<()> {
    let key = a.at(1);
    let left = name == b"LPOP";
    let (max_bulk, max_frame) = if LUA {
        (
            crate::script_budget::SCRIPT_VALUE_BYTES,
            crate::script_budget::SCRIPT_FRAME_BYTES,
        )
    } else {
        (resp::MAX_BULK, resp::MAX_FRAME)
    };
    if a.len() == 2 {
        let value = if left {
            db.lpop_bounded(key, max_bulk)?
        } else {
            db.rpop_bounded(key, max_bulk)?
        };
        item(out, value.as_deref(), ver);
        return Ok(());
    }
    let limit = integer::<usize>(a.at(2))
        .map_err(|_| invalid("ERR value is out of range, must be positive"))?;
    if !engine.contains_key(key)? {
        out.extend_from_slice(if ver == RespVersion::Resp2 {
            b"*-1\r\n"
        } else {
            resp::nil(ver)
        });
        return Ok(());
    }
    // The Lua bridge passes a staged engine: the length and bounded
    // mutation see the same list. One decoder item is the array header.
    if LUA
        && limit >= crate::script_budget::SCRIPT_ITEMS
        && db.llen(key)? >= crate::script_budget::SCRIPT_ITEMS
    {
        return Err(invalid("ERR script command reply exceeds budget"));
    }
    let values = db.lmpop_bounded(key, left, limit, max_bulk, max_frame - 64)?;
    count(out, b'*', values.len());
    for value in values {
        bulk(out, Some(&value));
    }
    Ok(())
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let n = a.len();
    let key = a.get(1).unwrap_or(b"");
    match name {
        b"HMGET" if n >= 3 => read::<false>(db, name, a, out, ver)?,
        b"HKEYS" | b"HVALS" if n == 2 => read::<false>(db, name, a, out, ver)?,
        b"HSTRLEN" if n == 3 => {
            db.hread(key, a.at(2), |v| int(out, v.map_or(0, |v| v.len()) as i64))?;
        }
        b"HSETNX" if n == 4 => int(out, i64::from(db.hset_nx(key, a.at(2), a.at(3))?)),
        b"HINCRBY" if n == 4 => {
            let delta = integer::<i64>(a.at(3))?;
            let mut line = [0; 24];
            let start = db.htransform(key, a.at(2), |old| {
                use nazo_state::Codec;
                let old = old
                    .map(nazo_state::DecimalI64::decode)
                    .transpose()
                    .map_err(|_| invalid("ERR hash value is not an integer"))?
                    .unwrap_or(0);
                let value = old
                    .checked_add(delta)
                    .ok_or_else(|| invalid("ERR increment or decrement would overflow"))?;
                let reply = resp::numeric_line(&mut line, b':', value);
                Ok((reply[1..reply.len() - 2].to_vec(), 24 - reply.len()))
            })?;
            out.extend_from_slice(&line[start..]);
        }
        b"HINCRBYFLOAT" if n == 4 => {
            use nazo_state::native::LongDouble;
            let delta = LongDouble::parse(a.at(3))?;
            if !delta.is_finite() {
                return Err(invalid("ERR value is NaN or Infinity"));
            }
            let value = db.htransform(key, a.at(2), |old| {
                let old = old
                    .map(LongDouble::parse)
                    .transpose()
                    .map_err(|_| invalid("ERR hash value is not a float"))?
                    .unwrap_or(LongDouble::ZERO);
                let value = old.plus(delta);
                if !value.is_finite() {
                    return Err(invalid("ERR increment would produce NaN or Infinity"));
                }
                let text = value.human();
                Ok((text.as_bytes().to_vec(), text))
            })?;
            bulk(out, Some(value.as_bytes()));
        }
        b"LPUSHX" | b"RPUSHX" if n >= 3 => {
            let values: Vec<_> = a.tail(2).collect();
            let length = db.lpush_exists(key, &values, name == b"LPUSHX")?;
            if length > 0 {
                engine.list_pushed(key)
            }
            int(out, length as i64);
        }
        b"LPOP" | b"RPOP" if n == 3 => list_pop::<false>(db, engine, name, a, out, ver)?,
        b"LSET" if n == 4 => {
            db.lset(key, integer(a.at(2))?, a.at(3))?;
            out.extend_from_slice(resp::OK)
        }
        b"LTRIM" if n == 4 => {
            db.ltrim(key, integer(a.at(2))?, integer(a.at(3))?)?;
            out.extend_from_slice(resp::OK)
        }
        b"LREM" if n == 4 => int(out, db.lrem(key, integer(a.at(2))?, a.at(3))? as i64),
        b"LINSERT" if n == 5 => {
            if !a.at(2).eq_ignore_ascii_case(b"BEFORE") && !a.at(2).eq_ignore_ascii_case(b"AFTER") {
                return Err(invalid("ERR syntax error"));
            }
            int(
                out,
                db.linsert(
                    key,
                    a.at(3),
                    a.at(4),
                    a.at(2).eq_ignore_ascii_case(b"BEFORE"),
                )?,
            );
        }
        b"LPOS" if n >= 3 => {
            let mut rank = 1i64;
            let mut limit = None;
            let mut maxlen = 0usize;
            let mut opts = a.tail(3);
            while let Some(opt) = opts.next() {
                let value = opts.next().ok_or_else(|| invalid("ERR syntax error"))?;
                if opt.eq_ignore_ascii_case(b"RANK") {
                    rank = integer(value)?;
                    if rank == 0 {
                        return Err(invalid(
                            "ERR RANK can't be zero: use 1 to start from the first match, 2 from the second ...",
                        ));
                    }
                } else if opt.eq_ignore_ascii_case(b"COUNT") {
                    limit = Some(
                        integer::<usize>(value)
                            .map_err(|_| invalid("ERR COUNT can't be negative"))?,
                    )
                } else if opt.eq_ignore_ascii_case(b"MAXLEN") {
                    maxlen = integer::<usize>(value)
                        .map_err(|_| invalid("ERR MAXLEN can't be negative"))?
                } else {
                    return Err(invalid("ERR syntax error"));
                }
            }
            let values = db.lrange(key, 0, -1)?;
            let mut found = Vec::new();
            let mut skip = rank.unsigned_abs() - 1;
            let indices: Box<dyn Iterator<Item = usize>> = if rank < 0 {
                Box::new((0..values.len()).rev())
            } else {
                Box::new(0..values.len())
            };
            for i in indices.take(if maxlen == 0 { usize::MAX } else { maxlen }) {
                if values[i] != a.at(2) {
                    continue;
                }
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                found.push(i);
                if limit.map_or(found.len() == 1, |n| n != 0 && found.len() >= n) {
                    break;
                }
            }
            if limit.is_some() {
                count(out, b'*', found.len());
                for i in found {
                    int(out, i as i64)
                }
            } else if let Some(i) = found.first() {
                int(out, *i as i64)
            } else {
                out.extend_from_slice(resp::nil(ver))
            }
        }
        b"HMGET" | b"HKEYS" | b"HVALS" | b"HSTRLEN" | b"HSETNX" | b"HINCRBY" | b"HINCRBYFLOAT"
        | b"LPUSHX" | b"RPUSHX" | b"LSET" | b"LTRIM" | b"LREM" | b"LINSERT" | b"LPOS" => {
            resp::wrong_arity(out, name)
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[inline]
pub(super) fn read<const LUA: bool>(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<()> {
    if name == b"SMISMEMBER" {
        // Lua has already bounded the command's argument count; the reply
        // contains one single-digit integer per member.
        return super::sets::membership(db, args, out);
    }
    let key = args.at(1);
    let resp3 = version == RespVersion::Resp3;
    if name == b"HMGET" {
        let fields: Vec<_> = args.tail(2).collect();
        return db.hread_fields(key, &fields, |values| {
            if LUA {
                let mut reply = Aggregate::<LUA>::start(out, b'*');
                for value in values {
                    match value {
                        Some(value) => reply.bytes(value)?,
                        None => reply.missing(version)?,
                    }
                }
                reply.finish(values.len())
            } else {
                count(out, b'*', values.len());
                for value in values {
                    item(out, *value, version);
                }
                Ok(())
            }
        })?;
    }
    let marker = match name {
        b"HGETALL" if resp3 => b'%',
        b"SMEMBERS" if resp3 => b'~',
        _ => b'*',
    };
    let mut reply = Aggregate::<LUA>::start(out, marker);
    let len = match name {
        b"HGETALL" => {
            let rows = db.visit_hgetall(key, |field, value| {
                reply.bytes(field)?;
                reply.bytes(value)
            })?;
            if resp3 { rows } else { 2 * rows }
        }
        b"HKEYS" | b"HVALS" => db.visit_hgetall(key, |field, value| {
            reply.bytes(if name == b"HKEYS" { field } else { value })
        })?,
        b"LRANGE" => db.visit_lrange(key, integer(args.at(2))?, integer(args.at(3))?, |value| {
            reply.bytes(value)
        })?,
        b"SMEMBERS" => db.visit_smembers(key, |value| reply.bytes(value))?,
        _ => unreachable!("collection read dispatch"),
    };
    reply.finish(len)
}
