use crate::resp::{Args, NIL, OK, bulk, error, int};
use nazo_state::{Change, DurableStore, EntryRef, FixedClock, Store};
use std::io;
use std::sync::OnceLock;
use std::time::{Duration, Instant, UNIX_EPOCH};

use std::borrow::Borrow;
use std::hash::{Hash, Hasher};

// Keep short binary keys inside the record. Long keys own an exact-sized slice.
#[derive(Clone, Eq, PartialEq)]
pub enum MemoryKey {
    Inline { len: u8, data: [u8; 22] },
    Heap(Box<[u8]>),
}
impl From<&[u8]> for MemoryKey {
    fn from(bytes: &[u8]) -> Self {
        if bytes.len() > 22 {
            return Self::Heap(bytes.into());
        }
        let mut data = [0; 22];
        data[..bytes.len()].copy_from_slice(bytes);
        Self::Inline {
            len: bytes.len() as u8,
            data,
        }
    }
}
impl Borrow<[u8]> for MemoryKey {
    fn borrow(&self) -> &[u8] {
        match self {
            Self::Inline { len, data } => &data[..usize::from(*len)],
            Self::Heap(bytes) => bytes,
        }
    }
}
impl Hash for MemoryKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let bytes: &[u8] = self.borrow();
        bytes.hash(state);
    }
}
pub type Memory = Store<MemoryKey, Box<[u8]>>;
// Postcard uses the same length prefix for bytes and Vec<u8>. Serialize a
// RESP value in bulk; keep the existing Vec decoder and owned allocation.
#[derive(serde::Deserialize)]
#[serde(transparent)]
pub struct StoredBytes(Vec<u8>);

impl serde::Serialize for StoredBytes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl AsRef<[u8]> for StoredBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for StoredBytes {
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

pub type Sync = DurableStore<Vec<u8>, StoredBytes>;

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;

pub fn clock() -> FixedClock {
    static CLOCK: OnceLock<FixedClock> = OnceLock::new();
    *CLOCK.get_or_init(FixedClock::new)
}

pub trait Engine {
    type Bytes: AsRef<[u8]> + From<Vec<u8>>;
    fn barrier(&self) -> io::Result<bool> {
        Ok(false)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        Ok(false)
    }
    const MAY_BLOCK: bool = false;
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Self::Bytes>) -> R) -> io::Result<R>;
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Self::Bytes>, R),
    ) -> io::Result<R>;
    fn put(&self, key: &[u8], val: Vec<u8>, deadline: Option<Instant>) -> io::Result<()>;
    fn take(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>>;
    fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()>;
    fn remove_many(&self, keys: Vec<Vec<u8>>) -> io::Result<usize>;
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool>;
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool>;
    fn getdel(&self, key: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
        self.update(key, |old| {
            let emitted = bulk(out, old.map(|entry| entry.value.as_ref()));
            let change = if emitted && old.is_some() {
                Change::Delete
            } else {
                Change::Keep
            };
            (change, ())
        })
    }
    fn sweep(&self) -> io::Result<()>;
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&Self::Bytes>]) -> R,
    ) -> io::Result<R>;
}

impl Engine for Memory {
    type Bytes = Box<[u8]>;
    fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        self.replace_many_owned(
            entries
                .map(|(k, v)| (MemoryKey::from(k), Box::<[u8]>::from(v)))
                .collect(),
        )
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    }
    fn remove_many(&self, keys: Vec<Vec<u8>>) -> io::Result<usize> {
        self.remove_many_owned(keys.iter().map(|k| MemoryKey::from(k.as_slice())).collect())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&Self::Bytes>]) -> R,
    ) -> io::Result<R> {
        self.read_many_dyn(keys, read)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    }
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Self::Bytes>) -> R) -> io::Result<R> {
        Ok(self.read(key, f))
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Self::Bytes>, R),
    ) -> io::Result<R> {
        Ok(Store::update(self, key.into(), f))
    }
    fn put(&self, key: &[u8], val: Vec<u8>, deadline: Option<Instant>) -> io::Result<()> {
        drop(match deadline {
            Some(at) => self.insert_until(key.into(), val.into_boxed_slice(), at),
            None => self.insert(key.into(), val.into_boxed_slice()),
        });
        Ok(())
    }
    fn take(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        Ok(self.remove(key).map(|v| v.into_vec()))
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        Ok(self.set_expiration(key, deadline))
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Ok(self.set_expiration_if(key, at, accept))
    }
    fn sweep(&self) -> io::Result<()> {
        Store::sweep(self, 8);
        Ok(())
    }
}

impl<const SYNC: bool> Engine for nazo_state::PersistentStore<Vec<u8>, StoredBytes, SYNC> {
    type Bytes = StoredBytes;
    fn barrier(&self) -> io::Result<bool> {
        self.durability_barrier()?;
        Ok(true)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        nazo_state::PersistentStore::checkpoint(self)?;
        Ok(true)
    }
    fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        self.replace_many_owned(
            entries
                .map(|(k, v)| (k.to_vec(), StoredBytes(v.to_vec())))
                .collect(),
        )
    }
    fn remove_many(&self, keys: Vec<Vec<u8>>) -> io::Result<usize> {
        self.remove_many_owned(keys)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&Self::Bytes>]) -> R,
    ) -> io::Result<R> {
        self.read_many_dyn(keys, read)
    }
    const MAY_BLOCK: bool = true;
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Self::Bytes>) -> R) -> io::Result<R> {
        self.read(key, f)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Self::Bytes>, R),
    ) -> io::Result<R> {
        nazo_state::PersistentStore::update(self, key.to_vec(), f)
    }
    fn put(&self, key: &[u8], val: Vec<u8>, deadline: Option<Instant>) -> io::Result<()> {
        drop(match deadline {
            Some(at) => self.insert_until(key.to_vec(), StoredBytes(val), at)?,
            None => self.insert(key.to_vec(), StoredBytes(val))?,
        });
        Ok(())
    }
    fn take(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        Ok(self.remove(key.to_vec())?.map(|value| value.0))
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        self.set_expiration(key, deadline)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.set_expiration_if(key, at, accept)
    }
    fn sweep(&self) -> io::Result<()> {
        nazo_state::PersistentStore::sweep(self, 8)?;
        Ok(())
    }
}

const SYNTAX: &str = "-ERR syntax error";
const ARITY: &str = "-ERR wrong number of arguments";
const INTEGER: &str = "-ERR value is not an integer or out of range";
const TIME: &str = "-ERR invalid expire time";
type Syntax<T> = Result<T, &'static str>;

fn is(word: &[u8], upper: &[u8]) -> bool {
    word.eq_ignore_ascii_case(upper)
}

fn number(bytes: &[u8]) -> Syntax<i64> {
    if bytes == b"0" {
        return Ok(0);
    }
    let digits = bytes.strip_prefix(b"-").unwrap_or(bytes);
    if !matches!(digits.first(), Some(b'1'..=b'9')) || !digits.iter().all(u8::is_ascii_digit) {
        return Err(INTEGER);
    }
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(INTEGER)
}

fn deadline(unit: &[u8], value: &[u8], now: Instant, set: bool) -> Syntax<Instant> {
    let value = number(value)?;
    if set && value <= 0 {
        return Err(TIME);
    }
    let epoch = is(unit, b"EXAT") || is(unit, b"PXAT");
    let seconds = is(unit, b"EX") || is(unit, b"EXAT");
    let millis = value
        .checked_mul(if seconds { 1000 } else { 1 })
        .ok_or(TIME)?;
    let wall_ms = clock()
        .to_wall(now)
        .ok_or(TIME)?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| TIME)?
        .as_millis();
    let wall_ms = i64::try_from(wall_ms).map_err(|_| TIME)?;
    let target = if epoch {
        millis
    } else {
        wall_ms.checked_add(millis).ok_or(TIME)?
    };
    if target <= wall_ms {
        return Ok(now);
    }
    clock()
        .to_instant(
            UNIX_EPOCH
                .checked_add(Duration::from_millis(target as u64))
                .ok_or(TIME)?,
        )
        .ok_or(TIME)
}

#[derive(Default)]
struct SetOptions {
    nx: bool,
    xx: bool,
    get: bool,
    keep: bool,
    until: Option<Instant>,
}

fn set_options(args: Args<'_>, now: Instant) -> Syntax<SetOptions> {
    let mut opt = SetOptions::default();
    let mut tail = args.tail(3);
    while let Some(arg) = tail.next() {
        if is(arg, b"NX") && !opt.xx {
            opt.nx = true;
        } else if is(arg, b"XX") && !opt.nx {
            opt.xx = true;
        } else if is(arg, b"GET") {
            opt.get = true;
        } else if is(arg, b"KEEPTTL") && opt.until.is_none() {
            opt.keep = true;
        } else if matches_time(arg) && !opt.keep && opt.until.is_none() {
            opt.until = Some(deadline(arg, tail.next().ok_or(SYNTAX)?, now, true)?);
        } else {
            return Err(SYNTAX);
        }
    }
    Ok(opt)
}

fn matches_time(arg: &[u8]) -> bool {
    [b"EX".as_slice(), b"PX", b"EXAT", b"PXAT"]
        .iter()
        .any(|mode| is(arg, mode))
}

fn store(
    db: &impl Engine,
    out: &mut Vec<u8>,
    key: &[u8],
    value: &[u8],
    opt: SetOptions,
    now: Instant,
) -> io::Result<()> {
    if !opt.nx && !opt.xx && !opt.get && !opt.keep {
        if opt.until.is_some_and(|until| until <= now) {
            drop(db.take(key)?);
        } else {
            db.put(key, value.to_vec(), opt.until)?;
        }
        out.extend_from_slice(OK);
        return Ok(());
    }
    db.update(key, |old| {
        let accepted = !(opt.nx && old.is_some() || opt.xx && old.is_none());
        if opt.get {
            if !bulk(out, old.map(|old| old.value.as_ref())) {
                return (Change::Keep, ());
            }
        } else {
            out.extend_from_slice(if accepted { OK } else { NIL });
        }
        let change = if !accepted {
            Change::Keep
        } else if opt.until.is_some_and(|until| until <= now) {
            Change::Delete
        } else {
            let expires_at = if opt.keep {
                old.and_then(|entry| entry.expires_at)
            } else {
                opt.until
            };
            Change::Put {
                value: value.to_vec().into(),
                expires_at,
            }
        };
        (change, ())
    })
}

fn inspect(db: &impl Engine, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
    db.update(key, |old| (Change::Keep, old.map(|entry| entry.expires_at)))
}

fn exists(db: &impl Engine, args: Args<'_>) -> io::Result<i64> {
    let first = args.at(1);
    if args.len() == 2 || args.tail(2).all(|key| key == first) {
        let count = (args.len() - 1) as i64;
        return db.get(first, |v| if v.is_some() { count } else { 0 });
    }
    read_key_args(db, args, |values| {
        values.iter().filter(|v| v.is_some()).count() as i64
    })
}

fn read_key_args<R, E: Engine>(
    db: &E,
    args: Args<'_>,
    read: impl FnOnce(&[Option<&E::Bytes>]) -> R,
) -> io::Result<R> {
    let mut keys = [b"".as_slice(); nazo_state::MAX_READ_KEYS];
    let keys = &mut keys[..args.len() - 1];
    for (slot, key) in keys.iter_mut().zip(args.tail(1)) {
        *slot = key;
    }
    db.read_many_dyn(keys, read)
}

fn expire(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>, unit: &[u8]) -> io::Result<()> {
    let expire_at = match deadline(unit, args.at(2), Instant::now(), false) {
        Ok(at) => at,
        Err(msg) => {
            error(out, msg);
            return Ok(());
        }
    };
    let mut nx = false;
    let mut xx = false;
    let mut gt = false;
    let mut lt = false;
    for flag in args.tail(3) {
        if is(flag, b"NX") {
            nx = true;
        } else if is(flag, b"XX") {
            xx = true;
        } else if is(flag, b"GT") {
            gt = true;
        } else if is(flag, b"LT") {
            lt = true;
        } else {
            error(out, SYNTAX);
            return Ok(());
        }
    }
    if (nx && (xx || gt || lt)) || (gt && lt) {
        error(out, SYNTAX);
        return Ok(());
    }
    let key = args.at(1);
    let changed = if nx || xx || gt || lt {
        db.expire_if(key, Some(expire_at), |old| {
            !(nx && old.is_some()
                || xx && old.is_none()
                || gt && old.is_none_or(|at| expire_at <= at)
                || lt && old.is_some_and(|at| expire_at >= at))
        })?
    } else {
        db.expire(key, Some(expire_at))?
    };
    int(out, i64::from(changed));
    Ok(())
}

fn getex(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let at = match args.len() {
        2 => {
            return db.get(args.at(1), |value| {
                bulk(out, value.map(AsRef::as_ref));
            });
        }
        3 if is(args.at(2), b"PERSIST") => None,
        4 if matches_time(args.at(2)) => {
            match deadline(args.at(2), args.at(3), Instant::now(), true) {
                Ok(at) => Some(at),
                Err(msg) => {
                    error(out, msg);
                    return Ok(());
                }
            }
        }
        _ => {
            error(out, SYNTAX);
            return Ok(());
        }
    };
    let key = args.at(1);
    db.update(key, |entry| {
        if !bulk(out, entry.map(|entry| entry.value.as_ref())) {
            return (Change::Keep, ());
        }
        let change = match entry {
            None => Change::Keep,
            Some(entry) if at.is_none() && entry.expires_at.is_none() => Change::Keep,
            Some(_) if at.is_some_and(|at| at <= Instant::now()) => Change::Delete,
            Some(entry) => Change::Put {
                value: entry.value.as_ref().to_vec().into(),
                expires_at: at,
            },
        };
        (change, ())
    })
}

fn counter(
    db: &impl Engine,
    out: &mut Vec<u8>,
    key: &[u8],
    delta: i64,
    subtract: bool,
) -> io::Result<()> {
    db.update(key, |old| {
        let current = old.map_or(Ok(0), |entry| number(entry.value.as_ref()));
        let next = current.map(|value| {
            if subtract {
                value.checked_sub(delta)
            } else {
                value.checked_add(delta)
            }
        });
        let change = match next {
            Ok(Some(value)) => {
                int(out, value);
                Change::Put {
                    value: value.to_string().into_bytes().into(),
                    expires_at: old.and_then(|entry| entry.expires_at),
                }
            }
            Ok(None) => {
                error(out, "-ERR increment or decrement would overflow");
                Change::Keep
            }
            Err(msg) => {
                error(out, msg);
                Change::Keep
            }
        };
        (change, ())
    })
}

/// Returns true to close the connection once this reply is sent.
#[cfg(test)]
pub fn execute(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<bool> {
    execute_with_get(db, args, out, |out, v| {
        bulk(out, v);
    })
}

pub fn execute_with_get(
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
) -> io::Result<bool> {
    let verb = args.at(0);
    let n = args.len();
    let exact = |size| n == size;
    let unary = || args.at(1);
    if is(verb, b"GET") {
        if exact(2) {
            return db.get(unary(), |value| {
                emit(out, value.map(AsRef::as_ref));
                false
            });
        }
    } else if is(verb, b"SET") {
        if exact(3) {
            db.put(unary(), args.at(2).to_vec(), None)?;
            out.extend_from_slice(OK);
            return Ok(false);
        }
        if n > 3 {
            let now = Instant::now();
            match set_options(args, now) {
                Ok(opt) => store(db, out, unary(), args.at(2), opt, now)?,
                Err(msg) => error(out, msg),
            }
            return Ok(false);
        }
    } else if is(verb, b"PING") {
        match n {
            1 => out.extend_from_slice(b"+PONG\r\n"),
            2 => {
                bulk(out, Some(unary()));
            }
            _ => error(out, ARITY),
        }
        return Ok(false);
    } else if is(verb, b"ECHO") {
        if exact(2) {
            bulk(out, Some(unary()));
            return Ok(false);
        }
    } else if is(verb, b"STRLEN") {
        if exact(2) {
            db.get(unary(), |value| {
                int(out, value.map_or(0, |value| value.as_ref().len() as i64))
            })?;
            return Ok(false);
        }
    } else if is(verb, b"DEL") || is(verb, b"GETDEL") {
        if exact(2) {
            if is(verb, b"DEL") {
                int(out, i64::from(db.take(unary())?.is_some()));
            } else {
                db.getdel(unary(), out)?;
            }
            return Ok(false);
        }
        if n > 2 && is(verb, b"DEL") {
            let count = db.remove_many(args.tail(1).map(<[u8]>::to_vec).collect())?;
            int(out, count as i64);
            return Ok(false);
        }
    } else if is(verb, b"EXISTS") {
        if n >= 2 {
            int(out, exists(db, args)?);
            return Ok(false);
        }
    } else if is(verb, b"TTL") || is(verb, b"PTTL") {
        if exact(2) {
            let result = match inspect(db, unary())? {
                None => -2,
                Some(None) => -1,
                Some(Some(at)) => {
                    let ms = at.saturating_duration_since(Instant::now()).as_millis();
                    let units = if is(verb, b"TTL") {
                        (ms + 500) / 1000
                    } else {
                        ms
                    };
                    let Ok(value) = i64::try_from(units) else {
                        error(out, "-ERR TTL exceeds protocol integer range");
                        return Ok(false);
                    };
                    value
                }
            };
            int(out, result);
            return Ok(false);
        }
    } else if is(verb, b"PERSIST") {
        if exact(2) {
            int(
                out,
                i64::from(db.expire_if(unary(), None, |old| old.is_some())?),
            );
            return Ok(false);
        }
    } else if is(verb, b"EXPIRE")
        || is(verb, b"PEXPIRE")
        || is(verb, b"EXPIREAT")
        || is(verb, b"PEXPIREAT")
    {
        if n >= 3 {
            let unit: &[u8] = if is(verb, b"EXPIRE") {
                b"EX"
            } else if is(verb, b"PEXPIRE") {
                b"PX"
            } else if is(verb, b"EXPIREAT") {
                b"EXAT"
            } else {
                b"PXAT"
            };
            expire(db, args, out, unit)?;
            return Ok(false);
        }
    } else if is(verb, b"GETEX") {
        if n >= 2 {
            getex(db, args, out)?;
            return Ok(false);
        }
    } else if is(verb, b"GETSET") {
        if exact(3) {
            let options = SetOptions {
                get: true,
                ..SetOptions::default()
            };
            store(db, out, unary(), args.at(2), options, Instant::now())?;
            return Ok(false);
        }
    } else if is(verb, b"SETEX") || is(verb, b"PSETEX") {
        if exact(4) {
            let now = Instant::now();
            let unit = if is(verb, b"SETEX") { b"EX" } else { b"PX" };
            match deadline(unit, args.at(2), now, true) {
                Ok(until) => store(
                    db,
                    out,
                    unary(),
                    args.at(3),
                    SetOptions {
                        until: Some(until),
                        ..SetOptions::default()
                    },
                    now,
                )?,
                Err(msg) => error(out, msg),
            }
            return Ok(false);
        }
    } else if is(verb, b"INCR") || is(verb, b"DECR") || is(verb, b"INCRBY") || is(verb, b"DECRBY") {
        let by = is(verb, b"INCRBY") || is(verb, b"DECRBY");
        if n == if by { 3 } else { 2 } {
            match if by { number(args.at(2)) } else { Ok(1) } {
                Ok(i64::MIN) if is(verb, b"DECRBY") => {
                    error(out, "-ERR increment or decrement would overflow")
                }
                Ok(delta) => counter(
                    db,
                    out,
                    unary(),
                    delta,
                    is(verb, b"DECR") || is(verb, b"DECRBY"),
                )?,
                Err(msg) => error(out, msg),
            }
            return Ok(false);
        }
    } else if is(verb, b"MULTI") || is(verb, b"WATCH") {
        // Unsupported transaction entry must not reinterpret already-pipelined
        // transaction commands as independent writes. No transaction is started.
        error(
            out,
            "-ERR transactions are not supported; closing connection",
        );
        return Ok(true);
    } else if is(verb, b"CLIENT") {
        if exact(4)
            && is(unary(), b"SETINFO")
            && (is(args.at(2), b"LIB-NAME") || is(args.at(2), b"LIB-VER"))
        {
            out.extend_from_slice(OK);
        } else {
            error(out, "-ERR unsupported CLIENT subcommand");
        }
        return Ok(false);
    } else if is(verb, b"SELECT") {
        if exact(2) {
            if unary() == b"0" {
                out.extend_from_slice(OK);
            } else {
                error(out, "-ERR DB index is out of range");
            }
            return Ok(false);
        }
    } else if is(verb, b"MGET") {
        if n >= 2 {
            read_key_args(db, args, |values| crate::resp::bulk_array(out, values))?;
            return Ok(false);
        }
    } else if is(verb, b"MSET") {
        if n >= 3 && !n.is_multiple_of(2) {
            let pairs = (1..n).step_by(2).map(|i| (args.at(i), args.at(i + 1)));
            db.replace_many(pairs)?;
            out.extend_from_slice(OK);
            return Ok(false);
        }
    } else if is(verb, b"QUIT") {
        if exact(1) {
            out.extend_from_slice(OK);
            return Ok(true);
        }
    } else if is(verb, b"NZSYNC") || is(verb, b"NZCHECKPOINT") {
        if exact(1) {
            let enabled = if is(verb, b"NZSYNC") {
                db.barrier()?
            } else {
                db.checkpoint()?
            };
            if enabled {
                out.extend_from_slice(b"+OK\r\n");
            } else {
                error(out, "-ERR persistence is disabled");
            }
            return Ok(false);
        }
    } else {
        error(out, "-ERR unknown command");
        return Ok(false);
    }
    error(out, ARITY);
    Ok(false)
}
