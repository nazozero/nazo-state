use crate::resp::{Args, NIL, OK, bulk, error, int};
use crate::sync_group::SyncGroup;
use nazo_state::{Change, EntryRef, FixedClock, PersistentStore};
use std::io;
use std::sync::OnceLock;
use std::time::{Duration, Instant, UNIX_EPOCH};

pub use crate::memory::Memory;
// Postcard uses the same length prefix for bytes and Vec<u8>.
pub struct StoredBytes(Vec<u8>);

impl serde::Serialize for StoredBytes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> serde::Deserialize<'de> for StoredBytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Bytes;

        impl serde::de::Visitor<'_> for Bytes {
            type Value = StoredBytes;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a byte string")
            }

            fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<StoredBytes, E> {
                Ok(StoredBytes(bytes.to_vec()))
            }
        }

        deserializer.deserialize_byte_buf(Bytes)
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

impl From<StoredBytes> for Vec<u8> {
    fn from(value: StoredBytes) -> Self {
        value.0
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;

pub fn clock() -> FixedClock {
    static CLOCK: OnceLock<FixedClock> = OnceLock::new();
    *CLOCK.get_or_init(FixedClock::new)
}

pub trait Engine {
    type Bytes: AsRef<[u8]> + ?Sized;
    fn barrier(&self) -> io::Result<bool> {
        Ok(false)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        Ok(false)
    }
    const MAY_BLOCK: bool = false;
    const SYNC_EACH_WRITE: bool = false;
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Self::Bytes>) -> R) -> io::Result<R>;
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R>;
    fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update(key, |old| {
            let (change, result) = f(old);
            let owned = match change {
                Change::Keep => Change::Keep,
                Change::Delete => Change::Delete,
                Change::Put { value, expires_at } => Change::Put {
                    value: value.to_vec(),
                    expires_at,
                },
            };
            (owned, result)
        })
    }
    fn put(&self, key: &[u8], val: &[u8], deadline: Option<Instant>) -> io::Result<()>;
    fn delete(&self, key: &[u8]) -> io::Result<bool>;
    fn replace_pair(&self, pairs: [(&[u8], &[u8]); 2]) -> io::Result<()> {
        self.replace_many(pairs.into_iter())
    }
    fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()>;
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize>;
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        let deadline = self.update(key, |old| (Change::Keep, old.map(|entry| entry.expires_at)))?;
        Ok(deadline.map(|d| d.map(|at| at.saturating_duration_since(Instant::now()))))
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool>;
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool>;
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.get(key, |v| v.is_some())
    }
    fn replace_if_present(&self, key: &[u8], value: &[u8]) -> io::Result<bool> {
        self.update(key, |old| {
            if old.is_some() {
                (Change::set(value.to_vec()), true)
            } else {
                (Change::Keep, false)
            }
        })
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        self.update(key, |entry| {
            if !bulk(out, entry.map(|entry| entry.value.as_ref())) {
                return (Change::Keep, ());
            }
            let change = match entry {
                None => Change::Keep,
                Some(entry) if at.is_none() && entry.expires_at.is_none() => Change::Keep,
                Some(_) if at.is_some_and(|at| at <= Instant::now()) => Change::Delete,
                Some(entry) => Change::Put {
                    value: entry.value.as_ref().to_vec(),
                    expires_at: at,
                },
            };
            (change, ())
        })
    }
    fn getdel(
        &self,
        key: &[u8],
        out: &mut Vec<u8>,
        _emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
    ) -> io::Result<()> {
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

pub(super) struct Persisted<const SYNC: bool> {
    store: PersistentStore<Vec<u8>, StoredBytes, SYNC>,
    group: Option<Box<SyncGroup>>,
}
impl<const SYNC: bool> Persisted<SYNC> {
    pub(super) fn open(path: std::path::PathBuf, clients: usize) -> io::Result<Self> {
        let store = PersistentStore::open_with_shards_and_clock(
            path,
            nazo_state::default_shard_count(),
            clock(),
        )?;
        let group = (SYNC
            && clients > 1
            && store.supports_independent_puts()
            && std::env::var_os("NAZO_TEST_DISABLE_GROUP").is_none())
        .then(|| {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(clients)
        })
        .filter(|&workers| workers > 1)
        .map(|workers| Box::new(SyncGroup::new(workers)));
        Ok(Self { store, group })
    }
}

impl<const SYNC: bool> Engine for Persisted<SYNC> {
    type Bytes = StoredBytes;
    fn barrier(&self) -> io::Result<bool> {
        self.store.durability_barrier()?;
        Ok(true)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        PersistentStore::checkpoint(&self.store)?;
        Ok(true)
    }
    fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        self.store.replace_many_owned(
            entries
                .map(|(k, v)| (k.to_vec(), StoredBytes(v.to_vec())))
                .collect(),
        )
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        self.store
            .remove_many_owned(keys.map(<[u8]>::to_vec).collect())
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&Self::Bytes>]) -> R,
    ) -> io::Result<R> {
        self.store.read_many_dyn(keys, read)
    }
    const MAY_BLOCK: bool = true;
    const SYNC_EACH_WRITE: bool = SYNC;
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Self::Bytes>) -> R) -> io::Result<R> {
        self.store.read(key, f)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        PersistentStore::update(&self.store, key.to_vec(), |old| {
            let (change, result) = f(old);
            let change = match change {
                Change::Keep => Change::Keep,
                Change::Delete => Change::Delete,
                Change::Put { value, expires_at } => Change::Put {
                    value: StoredBytes(value),
                    expires_at,
                },
            };
            (change, result)
        })
    }
    fn put(&self, key: &[u8], val: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        if SYNC
            && deadline.is_none()
            && (4096..=65536).contains(&val.len())
            && key.len() <= 256
            && let Some(group) = &self.group
        {
            return group.put(&self.store, key, val);
        }
        drop(match deadline {
            Some(at) => self
                .store
                .insert_until(key.to_vec(), StoredBytes(val.to_vec()), at)?,
            None => self.store.insert(key.to_vec(), StoredBytes(val.to_vec()))?,
        });
        Ok(())
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Ok(self.store.remove(key.to_vec())?.is_some())
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        self.store.set_expiration(key, deadline)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.store.set_expiration_if(key, at, accept)
    }
    fn sweep(&self) -> io::Result<()> {
        PersistentStore::sweep(&self.store, 8)?;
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
    let (negative, digits) = match bytes {
        [b'1'..=b'9', ..] => (false, bytes),
        [b'-', b'1'..=b'9', ..] => (true, &bytes[1..]),
        _ => return Err(INTEGER),
    };
    if digits.len() > 19 {
        return Err(INTEGER);
    }
    let mut magnitude = 0_u64;
    for &byte in digits {
        let digit = byte.wrapping_sub(b'0');
        if digit > 9 {
            return Err(INTEGER);
        }
        // Even nineteen decimal digits fit u64.
        magnitude = magnitude * 10 + u64::from(digit);
    }
    if negative && magnitude == i64::MIN.unsigned_abs() {
        return Ok(i64::MIN);
    }
    let value = i64::try_from(magnitude).map_err(|_| INTEGER)?;
    Ok(if negative { -value } else { value })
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
    let anchor = clock();
    let wall_ms = anchor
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
    anchor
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
            db.delete(key)?;
        } else {
            db.put(key, value, opt.until)?;
        }
        out.extend_from_slice(OK);
        return Ok(());
    }
    if opt.xx && !opt.get && !opt.keep && opt.until.is_none() {
        let changed = db.replace_if_present(key, value)?;
        out.extend_from_slice(if changed { OK } else { NIL });
        return Ok(());
    }
    db.update_borrowed(key, |old| {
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
            Change::Put { value, expires_at }
        };
        (change, ())
    })
}

fn exists(db: &impl Engine, args: Args<'_>) -> io::Result<i64> {
    let first = args.at(1);
    if args.tail(2).all(|key| key == first) {
        let count = (args.len() - 1) as i64;
        return Ok(if db.contains_key(first)? { count } else { 0 });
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
    db.getex(args.at(1), at, out)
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
                    value: value.to_string().into_bytes(),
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
            db.put(unary(), args.at(2), None)?;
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
                int(out, i64::from(db.delete(unary())?));
            } else {
                db.getdel(unary(), out, emit)?;
            }
            return Ok(false);
        }
        if n > 2 && is(verb, b"DEL") {
            let count = db.remove_many(args.tail(1))?;
            int(out, count as i64);
            return Ok(false);
        }
    } else if is(verb, b"EXISTS") {
        if exact(2) {
            out.extend_from_slice(if db.contains_key(unary())? {
                b":1\r\n"
            } else {
                b":0\r\n"
            });
            return Ok(false);
        }
        if n >= 2 {
            int(out, exists(db, args)?);
            return Ok(false);
        }
    } else if is(verb, b"TTL") || is(verb, b"PTTL") {
        if exact(2) {
            let result = match db.ttl(unary())? {
                None => -2,
                Some(None) => -1,
                Some(Some(remaining)) => {
                    let ms = remaining.as_millis();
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
            if n == 5 {
                db.replace_pair([(args.at(1), args.at(2)), (args.at(3), args.at(4))])?;
            } else {
                db.replace_many(pairs)?;
            }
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
