//! Collection protocol options operate on the same borrowed native representations.
use super::{
    Aggregate, Args, Engine, Native, NativeBackend, NativeExecution, ReadReply, RespVersion, bulk,
    count, integer, invalid, io, item, resp,
};
pub(super) fn list_pop<const LUA: bool>(
    db: &Native<impl NativeBackend>,
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_>,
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
        super::scalar_item(&mut exec.sink, out, value.as_deref(), ver);
        return Ok(());
    }
    let limit = integer::<usize>(a.at(2))
        .map_err(|_| invalid("ERR value is out of range, must be positive"))?;
    if !engine.contains_key(key)? {
        #[cfg(feature = "lua")]
        if let Some(emit) = exec.sink.as_deref_mut() {
            emit(out, ReadReply::Null);
            return Ok(());
        }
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
    #[cfg(feature = "lua")]
    if exec.sink.is_some() {
        let refs: smallvec::SmallVec<[Option<&[u8]>; 8]> =
            values.iter().map(|value| Some(value.as_slice())).collect();
        return super::projected_array(exec, out, &refs, ver);
    }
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
    exec: &mut NativeExecution<'_>,
) -> io::Result<bool> {
    let budget = exec.budget;
    let n = a.len();
    let key = a.get(1).unwrap_or(b"");
    if budget.script() && matches!(name, b"LSET" | b"LTRIM" | b"LREM" | b"LINSERT") {
        // The staged view keeps this check and its edit on the same list.
        match db.llen(key) {
            Ok(len) if len > crate::script_budget::SCRIPT_COLLECTION_WORK => {
                return Err(invalid("ERR script list edit exceeds work budget"));
            }
            Ok(_) => {}
            // Leave normal parser/type error precedence intact.
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {}
            Err(error) => return Err(error),
        }
    }
    match name {
        b"HMGET" if n >= 3 => {
            let fields: Vec<_> = a.tail(2).collect();
            db.hread_fields(key, &fields, |values| {
                if let Some(emit) = exec.sink.as_deref_mut() {
                    emit(out, ReadReply::Array(values));
                } else {
                    count(out, b'*', values.len());
                    for value in values {
                        item(out, *value, ver);
                    }
                }
            })?;
        }
        b"HKEYS" | b"HVALS" if n == 2 => read_scoped(db, name, a, out, ver, exec)?,
        b"HSTRLEN" if n == 3 => {
            db.hread(key, a.at(2), |v| {
                super::scalar_integer(&mut exec.sink, out, v.map_or(0, |v| v.len()) as i64)
            })?;
        }
        b"HSETNX" if n == 4 => super::scalar_integer(
            &mut exec.sink,
            out,
            i64::from(db.hset_nx(key, a.at(2), a.at(3))?),
        ),
        b"HINCRBY" if n == 4 => {
            let delta = integer::<i64>(a.at(3))?;
            let mut line = [0; 24];
            let (start, number) = db.htransform(key, a.at(2), |old| {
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
                Ok((
                    reply[1..reply.len() - 2].to_vec(),
                    (24 - reply.len(), value),
                ))
            })?;
            #[cfg(feature = "lua")]
            if let Some(emit) = exec.sink.as_deref_mut() {
                emit(out, ReadReply::Integer(number));
                return Ok(true);
            }
            let _ = number;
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
            super::scalar_item(&mut exec.sink, out, Some(value.as_bytes()), ver);
        }
        b"LPUSHX" | b"RPUSHX" if n >= 3 => {
            let values: Vec<_> = a.tail(2).collect();
            let length = db.lpush_exists(key, &values, name == b"LPUSHX")?;
            if length > 0 {
                engine.list_pushed(key)
            }
            super::scalar_integer(&mut exec.sink, out, length as i64);
        }
        b"LPOP" | b"RPOP" if n == 3 => {
            if budget.script() {
                list_pop::<true>(db, engine, name, a, out, ver, exec)?;
            } else {
                list_pop::<false>(db, engine, name, a, out, ver, exec)?;
            }
        }
        b"LSET" if n == 4 => {
            db.lset(key, integer(a.at(2))?, a.at(3))?;
            super::scalar_ok(&mut exec.sink, out)
        }
        b"LTRIM" if n == 4 => {
            db.ltrim(key, integer(a.at(2))?, integer(a.at(3))?)?;
            super::scalar_ok(&mut exec.sink, out)
        }
        b"LREM" if n == 4 => super::scalar_integer(
            &mut exec.sink,
            out,
            db.lrem(key, integer(a.at(2))?, a.at(3))? as i64,
        ),
        b"LINSERT" if n == 5 => {
            if !a.at(2).eq_ignore_ascii_case(b"BEFORE") && !a.at(2).eq_ignore_ascii_case(b"AFTER") {
                return Err(invalid("ERR syntax error"));
            }
            super::scalar_integer(
                &mut exec.sink,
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
            let script = budget.script();
            let found = db.lpositions(
                key,
                a.at(2),
                nazo_state::native::ListPosition {
                    rank,
                    count: limit,
                    maxlen,
                    work_limit: if script {
                        crate::script_budget::SCRIPT_COLLECTION_WORK
                    } else {
                        usize::MAX
                    },
                    reply_limit: if script {
                        crate::script_budget::SCRIPT_ITEMS - 1
                    } else {
                        usize::MAX
                    },
                },
            )?;
            if limit.is_some() {
                super::numeric_slice(&mut exec.sink, out, &found, ver);
            } else if let Some(&i) = found.first() {
                super::scalar_integer(&mut exec.sink, out, i);
            } else {
                super::scalar_item(&mut exec.sink, out, None, ver);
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

/// One packed byte buffer for the bounded native visitor. No protocol frames;
/// FCALL transfers the buffer to its VM owner, EVAL reads it immediately.
#[cfg(feature = "lua")]
pub struct CollectionPage {
    marker: u8,
    bytes: Vec<u8>,
    spans: Vec<std::ops::Range<usize>>,
    bound: usize,
}
#[cfg(feature = "lua")]
impl CollectionPage {
    fn new(marker: u8) -> Self {
        Self {
            marker,
            bytes: Vec::new(),
            spans: Vec::new(),
            bound: 16,
        }
    }
    fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        let cost = bytes
            .len()
            .saturating_add(resp::decimal_digits(bytes.len()) + 5);
        if self.spans.len() + 1 >= crate::script_budget::SCRIPT_ITEMS
            || bytes.len() > crate::script_budget::SCRIPT_VALUE_BYTES
            || cost > crate::script_budget::SCRIPT_FRAME_BYTES.saturating_sub(self.bound)
        {
            return Err(invalid("ERR script command reply exceeds budget"));
        }
        self.bound += cost;
        let start = self.bytes.len();
        self.bytes.extend_from_slice(bytes);
        self.spans.push(start..self.bytes.len());
        Ok(())
    }
    pub(crate) fn marker(&self) -> u8 {
        self.marker
    }
    pub(crate) fn items(&self) -> impl Iterator<Item = &[u8]> {
        self.spans.iter().map(|range| &self.bytes[range.clone()])
    }
    pub(crate) fn wire_bound(&self) -> usize {
        self.bound
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>) {
        count(
            out,
            self.marker,
            self.spans.len() / if self.marker == b'%' { 2 } else { 1 },
        );
        for bytes in self.items() {
            bulk(out, Some(bytes));
        }
    }
}

#[inline]
pub(super) fn read_scoped(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    exec: &mut NativeExecution<'_>,
) -> io::Result<()> {
    let marker = match name {
        b"HGETALL" if version == RespVersion::Resp3 => b'%',
        b"SMEMBERS" if version == RespVersion::Resp3 => b'~',
        _ => b'*',
    };
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        let mut page = CollectionPage::new(marker);
        read_items(db, name, args, marker, |bytes| page.push(bytes))?;
        emit(out, ReadReply::Collection(&mut Some(page)));
        return Ok(());
    }
    let _ = exec;
    let mut reply = Aggregate::<false>::start(out, marker);
    let len = read_items(db, name, args, marker, |bytes| reply.bytes(bytes))?;
    reply.finish(len)
}

fn read_items(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    args: Args<'_>,
    marker: u8,
    mut visit: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<usize> {
    let key = args.at(1);
    Ok(match name {
        b"HGETALL" => {
            let rows = db.visit_hgetall(key, |field, value| {
                visit(field)?;
                visit(value)
            })?;
            if marker == b'%' { rows } else { 2 * rows }
        }
        b"HKEYS" | b"HVALS" => db.visit_hgetall(key, |field, value| {
            visit(if name == b"HKEYS" { field } else { value })
        })?,
        b"LRANGE" => db.visit_lrange(key, integer(args.at(2))?, integer(args.at(3))?, visit)?,
        b"SMEMBERS" => db.visit_smembers(key, visit)?,
        _ => unreachable!("collection read dispatch"),
    })
}
