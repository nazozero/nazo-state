//! Translate wire arguments and replies; all data operations run in the native API.
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, error, int},
    resp_codec::RespVersion,
};
use nazo_state::{
    Change, EntryRef,
    native::{Native, NativeBackend, StreamRange},
};
use std::io;
use std::time::{Duration, Instant};
pub(crate) mod groups;
pub(super) mod scan;
mod vector;

pub(super) struct Adapter<'a, E>(pub(super) &'a E);
impl<E: Engine> NativeBackend for Adapter<'_, E> {
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.0.read_many_dyn(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.0.replace_many(pairs)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.0.ttl(key)
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.0
            .expire_if(key, at, |old| at.is_some() || old.is_some())
    }
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0.get(key, f)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.0.update(key, f)
    }
}

fn invalid(text: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text)
}
fn integer<T: TryFrom<i64>>(v: &[u8]) -> io::Result<T> {
    use nazo_state::Codec;
    nazo_state::DecimalI64::decode(v)
        .ok()
        .and_then(|n| T::try_from(n).ok())
        .ok_or_else(|| invalid("ERR value is not an integer or out of range"))
}
fn score(v: &[u8]) -> io::Result<f64> {
    let invalid_score = || invalid("ERR value is not a valid float");
    let raw = std::str::from_utf8(v).map_err(|_| invalid_score())?;
    let number = raw.parse::<f64>().map_err(|_| invalid_score())?;
    let magnitude = raw.strip_prefix(['-', '+']).unwrap_or(raw);
    if number.is_nan()
        || number.is_infinite()
            && !(magnitude.eq_ignore_ascii_case("inf")
                || magnitude.eq_ignore_ascii_case("infinity"))
        || number == 0.0
            && magnitude
                .split(['e', 'E'])
                .next()
                .unwrap_or("")
                .bytes()
                .any(|b| matches!(b, b'1'..=b'9'))
    {
        return Err(invalid_score());
    }
    Ok(number)
}
fn count(out: &mut Vec<u8>, marker: u8, n: usize) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], marker, n as i64));
}
fn float(out: &mut Vec<u8>, v: f64, ver: RespVersion) {
    let text = v.to_string();
    if ver == RespVersion::Resp3 {
        out.push(b',');
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\r\n");
    } else {
        bulk(out, Some(text.as_bytes()));
    }
}
fn item(out: &mut Vec<u8>, value: Option<&[u8]>, ver: RespVersion) {
    if let Some(b) = value {
        bulk(out, Some(b));
    } else {
        out.extend_from_slice(resp::nil(ver));
    }
}

// The count is known after visiting the native range inside one read guard.
struct Aggregate<'a> {
    out: &'a mut Vec<u8>,
    start: usize,
}
impl<'a> Aggregate<'a> {
    fn new(out: &'a mut Vec<u8>, marker: u8) -> Self {
        let start = out.len();
        count(out, marker, 0);
        Self { out, start }
    }
    fn room(&self, n: usize) -> io::Result<()> {
        if n > resp::MAX_FRAME.saturating_sub(self.out.len() - self.start) {
            Err(invalid("ERR array reply exceeds service limit"))
        } else {
            Ok(())
        }
    }
    fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() > resp::MAX_BULK {
            return Err(invalid("ERR value exceeds service limit"));
        }
        let mut buf = [0; 24];
        let header = resp::numeric_line(&mut buf, b'$', bytes.len() as i64);
        self.room(header.len() + bytes.len() + 2)?;
        self.out.extend_from_slice(header);
        self.out.extend_from_slice(bytes);
        self.out.extend_from_slice(b"\r\n");
        Ok(())
    }
    fn header(&mut self, n: usize) -> io::Result<()> {
        let mut buf = [0; 24];
        let line = resp::numeric_line(&mut buf, b'*', n as i64);
        self.room(line.len())?;
        self.out.extend_from_slice(line);
        Ok(())
    }
    fn score(&mut self, x: f64, ver: RespVersion) -> io::Result<()> {
        let s = x.to_string();
        if ver == RespVersion::Resp2 {
            return self.bytes(s.as_bytes());
        }
        self.room(3 + s.len())?;
        self.out.push(b',');
        self.out.extend_from_slice(s.as_bytes());
        self.out.extend_from_slice(b"\r\n");
        Ok(())
    }
    fn stream_entry(
        &mut self,
        id: &[u8],
        fields: nazo_state::native::StreamFieldsRef<'_>,
    ) -> io::Result<()> {
        self.header(2)?;
        self.bytes(id)?;
        self.header(fields.len() * 2)?;
        for field in fields {
            let (name, value) = field?;
            self.bytes(name)?;
            self.bytes(value)?;
        }
        Ok(())
    }
    fn finish(mut self, n: usize) -> io::Result<()> {
        let start = self.start;
        self.finish_at(start, n)
    }
    fn finish_at(&mut self, start: usize, n: usize) -> io::Result<()> {
        if n < 10 {
            self.out[start + 1] = b'0' + n as u8;
            return Ok(());
        }
        let mut buf = [0; 24];
        let header = resp::numeric_line(&mut buf, self.out[start], n as i64);
        self.room(header.len() - 4)?;
        self.out.splice(start..start + 4, header.iter().copied());
        Ok(())
    }
}

pub(crate) fn execute(
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let start = out.len();
    let result = dispatch(db, args, out, ver);
    if out.len() - start > resp::MAX_FRAME {
        out.truncate(start);
        error(out, "-ERR reply exceeds service limit");
    }
    match result {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            out.truncate(start);
            native_error(out, &e);
            Ok(true)
        }
        other => other,
    }
}

pub(crate) fn native_error(out: &mut Vec<u8>, e: &io::Error) {
    let msg = e.to_string();
    if msg.starts_with("WRONGTYPE ") {
        error(out, crate::engine::WRONGTYPE);
    } else {
        out.extend_from_slice(
            if ["ERR ", "NOGROUP ", "BUSYGROUP "]
                .iter()
                .any(|prefix| msg.starts_with(prefix))
            {
                b"-"
            } else {
                b"-ERR "
            },
        );
        error(out, &msg);
    }
}

fn dispatch(db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>, v: RespVersion) -> io::Result<bool> {
    let raw = a.at(0);
    let mut name = [0; 16];
    let Some(name) = name.get_mut(..raw.len()) else {
        return Ok(false);
    };
    name.copy_from_slice(raw);
    name.make_ascii_uppercase();
    let adapter = Adapter(db);
    let db = Native::new(&adapter);
    let n = a.len();
    let key = || a.at(1);
    let tail = || a.tail(2).collect::<Vec<_>>();
    let resp3 = v == RespVersion::Resp3;
    match &*name {
        b"APPEND" if n == 3 => int(
            out,
            db.write_range_bounded(key(), None, a.at(2), resp::MAX_BULK)? as i64,
        ),
        b"SETRANGE" if n == 4 => int(
            out,
            db.write_range_bounded(key(), Some(integer(a.at(2))?), a.at(3), resp::MAX_BULK)? as i64,
        ),
        b"GETRANGE" if n == 4 => {
            db.read_range(key(), integer(a.at(2))?, integer(a.at(3))?, |value| {
                item(out, Some(value), v)
            })?
        }
        b"SETNX" if n == 3 => int(out, i64::from(db.set_nx(key(), a.at(2))?)),
        b"XDEL" if n >= 3 => int(out, db.xdel(key(), &tail())? as i64),
        b"TYPE" if n == 2 => {
            out.push(b'+');
            error(out, db.key_type(key())?);
        }
        b"HSET" | b"HMSET" if n >= 4 && n.is_multiple_of(2) => {
            let fields: Vec<_> = (2..n).step_by(2).map(|i| (a.at(i), a.at(i + 1))).collect();
            let changed = db.hset_multiple(key(), &fields)?;
            if name == b"HMSET" {
                out.extend_from_slice(resp::OK)
            } else {
                int(out, changed as i64)
            }
        }
        b"HGET" if n == 3 => db.hread(key(), a.at(2), |value| item(out, value, v))?,
        b"HEXISTS" if n == 3 => int(out, i64::from(db.hexists(key(), a.at(2))?)),
        b"HDEL" if n >= 3 => int(out, db.hdel(key(), &tail())? as i64),
        b"HLEN" if n == 2 => int(out, db.hlen(key())? as i64),
        b"HGETALL" if n == 2 => {
            let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
            let count = db.visit_hgetall(key(), |field, value| {
                reply.bytes(field)?;
                reply.bytes(value)
            })?;
            reply.finish(if resp3 { count } else { 2 * count })?;
        }
        b"LPUSH" if n >= 3 => {
            let len = db.lpush(key(), &tail())?;
            adapter.0.list_pushed(key());
            int(out, len as i64);
        }
        b"RPUSH" if n >= 3 => {
            let len = db.rpush(key(), &tail())?;
            adapter.0.list_pushed(key());
            int(out, len as i64);
        }
        b"LPOP" if n == 2 => item(out, db.lpop_bounded(key(), resp::MAX_BULK)?.as_deref(), v),
        b"RPOP" if n == 2 => item(out, db.rpop_bounded(key(), resp::MAX_BULK)?.as_deref(), v),
        b"LINDEX" if n == 3 => {
            let index = integer(a.at(2))?;
            let count = db.visit_lrange(key(), index, index, |val| {
                item(out, Some(val), v);
                Ok(())
            })?;
            if count == 0 {
                item(out, None, v);
            }
        }
        b"LLEN" if n == 2 => int(out, db.llen(key())? as i64),
        b"LRANGE" if n == 4 => {
            let mut reply = Aggregate::new(out, b'*');
            let n = db.visit_lrange(key(), integer(a.at(2))?, integer(a.at(3))?, |val| {
                reply.bytes(val)
            })?;
            reply.finish(n)?;
        }
        b"SADD" if n >= 3 => int(out, db.sadd(key(), &tail())? as i64),
        b"SREM" if n >= 3 => int(out, db.srem(key(), &tail())? as i64),
        b"SCARD" if n == 2 => int(out, db.scard(key())? as i64),
        b"SISMEMBER" if n == 3 => int(out, i64::from(db.sismember(key(), a.at(2))?)),
        b"SMEMBERS" if n == 2 => {
            let mut reply = Aggregate::new(out, if resp3 { b'~' } else { b'*' });
            let n = db.visit_smembers(key(), |val| reply.bytes(val))?;
            reply.finish(n)?;
        }
        b"ZADD" if n >= 4 && n.is_multiple_of(2) => {
            let mut pairs = Vec::with_capacity((n - 2) / 2);
            for i in (2..n).step_by(2) {
                pairs.push((score(a.at(i))?, a.at(i + 1)));
            }
            int(out, db.zadd_multiple(key(), &pairs)? as i64)
        }
        b"ZSCORE" if n == 3 => match db.zscore(key(), a.at(2))? {
            Some(s) => float(out, s, v),
            None => item(out, None, v),
        },
        b"ZCARD" if n == 2 => int(out, db.zcard(key())? as i64),
        b"ZREM" if n >= 3 => int(out, db.zrem(key(), &tail())? as i64),
        b"ZRANGE" if n == 4 || n == 5 && a.at(4).eq_ignore_ascii_case(b"WITHSCORES") => {
            let scores = n == 5;
            let mut reply = Aggregate::new(out, b'*');
            let count = db.visit_zrange(
                key(),
                integer(a.at(2))?,
                integer(a.at(3))?,
                |member, score| {
                    if scores && resp3 {
                        reply.header(2)?;
                    }
                    reply.bytes(member)?;
                    if scores {
                        reply.score(score, v)?;
                    }
                    Ok(())
                },
            )?;
            reply.finish(if scores && !resp3 { 2 * count } else { count })?;
        }
        b"XADD" if n >= 5 && !n.is_multiple_of(2) => {
            let fields: Vec<_> = (3..n).step_by(2).map(|i| (a.at(i), a.at(i + 1))).collect();
            item(out, Some(&db.xadd(key(), a.at(2), &fields)?), v);
        }
        b"XLEN" if n == 2 => int(out, db.xlen(key())? as i64),
        b"XRANGE" | b"XREVRANGE" => {
            let descending = name == b"XREVRANGE";
            if n < 4 {
                return Err(invalid(if descending {
                    "ERR wrong number of arguments for 'xrevrange' command"
                } else {
                    "ERR wrong number of arguments for 'xrange' command"
                }));
            }
            let (min, max) = if descending {
                (a.at(3), a.at(2))
            } else {
                (a.at(2), a.at(3))
            };
            let range = StreamRange::parse(min, max)?;
            let mut limit = None;
            let mut options = a.tail(4);
            while let Some(option) = options.next() {
                if !option.eq_ignore_ascii_case(b"COUNT") {
                    return Err(invalid("ERR syntax error"));
                }
                let raw = options.next().ok_or_else(|| invalid("ERR syntax error"))?;
                let count = integer::<i64>(raw)?.max(0);
                limit = Some(usize::try_from(count).unwrap_or(usize::MAX));
            }
            let mut reply = Aggregate::new(out, b'*');
            let count = db.visit_stream_range(key(), range, limit, descending, |id, fields| {
                reply.stream_entry(id, fields)
            })?;
            if let Some(count) = count {
                reply.finish(count)?;
            } else {
                reply.out.truncate(reply.start);
                reply
                    .out
                    .extend_from_slice(if resp3 { b"_\r\n" } else { b"*-1\r\n" });
            }
        }
        b"XREAD" => {
            let mut i = 1;
            let mut count = None;
            while a
                .get(i)
                .is_some_and(|arg| arg.eq_ignore_ascii_case(b"COUNT"))
            {
                let raw = a.get(i + 1).ok_or_else(|| invalid("ERR syntax error"))?;
                count = Some(integer::<i64>(raw)?.max(0) as usize);
                i += 2;
            }
            if !a
                .get(i)
                .is_some_and(|arg| arg.eq_ignore_ascii_case(b"STREAMS"))
                || n < i + 3
                || !(n - i - 1).is_multiple_of(2)
            {
                return Err(invalid("ERR syntax error"));
            }
            let arguments: Vec<_> = a.tail(i + 1).collect();
            let (keys, ids) = arguments.split_at(arguments.len() / 2);
            let mut reply = Aggregate::new(out, if resp3 { b'%' } else { b'*' });
            let streams = db.visit_xread(keys, ids, count, |key, records| {
                if !resp3 {
                    reply.header(2)?;
                }
                reply.bytes(key)?;
                let at = reply.out.len();
                reply.header(0)?;
                let mut entries = 0;
                for record in records {
                    let (id, fields) = record?;
                    reply.stream_entry(&id, fields)?;
                    entries += 1;
                }
                reply.finish_at(at, entries)
            })?;
            if streams == 0 {
                reply.out.truncate(reply.start);
                reply
                    .out
                    .extend_from_slice(if resp3 { b"_\r\n" } else { b"*-1\r\n" });
            } else {
                reply.finish(streams)?;
            }
        }
        b"GETBIT" if n == 3 => int(out, i64::from(db.getbit(key(), integer(a.at(2))?)?)),
        b"SETBIT" if n == 4 => {
            let bit = match a.at(3) {
                b"0" => false,
                b"1" => true,
                _ => return Err(invalid("ERR bit is not an integer or out of range")),
            };
            let offset = integer::<u64>(a.at(2))?;
            if offset / 8 >= resp::MAX_BULK as u64 {
                return Err(invalid("ERR bit offset exceeds service limit"));
            }
            int(
                out,
                i64::from(db.setbit_bounded(key(), offset, bit, resp::MAX_BULK)?),
            );
        }
        b"XREADGROUP" => groups::read(adapter.0, a, out, v)?,
        b"XGROUP" | b"XACK" | b"XACKDEL" | b"XDELEX" | b"XPENDING" | b"XCLAIM" | b"XAUTOCLAIM"
        | b"XINFO" => groups::execute(adapter.0, name, a, out, v)?,
        b"VADD" | b"VREM" | b"VCARD" | b"VDIM" | b"VSIM" => vector::execute(&db, name, a, out, v)?,
        b"BITCOUNT" if n == 2 => int(out, db.bitcount(key())? as i64),
        b"APPEND" | b"SETRANGE" | b"GETRANGE" | b"SETNX" | b"XDEL" | b"TYPE" | b"HSET"
        | b"HMSET" | b"HGET" | b"HEXISTS" | b"HDEL" | b"HLEN" | b"HGETALL" | b"LPUSH"
        | b"RPUSH" | b"LPOP" | b"RPOP" | b"LLEN" | b"LINDEX" | b"LRANGE" | b"SADD" | b"SREM"
        | b"SCARD" | b"SISMEMBER" | b"SMEMBERS" | b"ZADD" | b"ZSCORE" | b"ZCARD" | b"ZREM"
        | b"ZRANGE" | b"XADD" | b"XLEN" | b"GETBIT" | b"SETBIT" | b"BITCOUNT" => {
            error(out, "-ERR invalid arguments for command")
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn scores_allow_explicit_infinity_and_representable_subnormals() {
        assert_eq!(score(b"+infinity").unwrap(), f64::INFINITY);
        assert_eq!(score(b"-inf").unwrap(), f64::NEG_INFINITY);
        assert_eq!(score(b"5e-324").unwrap().to_bits(), 1);
        assert_eq!(score(b"0e-99999").unwrap(), 0.0);
        for invalid in [b"1e99999".as_slice(), b"-1e-99999", b"NaN", b" 1", b"12x"] {
            assert!(score(invalid).is_err());
        }
    }
}
