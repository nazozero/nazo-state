//! Committed command effects, in execution order. A scope owns its tentative
//! frames until its storage commit succeeds; the key observer identifies the
//! writes that those frames cover without reading storage under a shard guard.
use crate::{engine::Engine, resp::Args};
#[cfg(any(feature = "lua", test))]
use std::cell::Cell;
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io,
    sync::atomic::{AtomicU64, Ordering},
    time::UNIX_EPOCH,
};

#[cfg(test)]
#[path = "effects_tests.rs"]
mod tests;

#[derive(Default)]
struct Context {
    owner: u64,
    keys: Option<BTreeSet<Vec<u8>>>,
    replacement: Option<Replacement>,
}
enum Replacement {
    Command(Vec<u8>),
    ForcedCommand(Vec<u8>),
    #[cfg(feature = "search")]
    DropIndex(Vec<u8>),
}
type SavedCommand = (Option<BTreeSet<Vec<u8>>>, Option<Replacement>);
thread_local! {
    static CURRENT: RefCell<Context> = RefCell::default();
    #[cfg(feature = "lua")]
    static PROPAGATION: Cell<u8> = const { Cell::new(3) };
}
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A Lua command's explicit propagation policy. The guard is confined to the
/// executing thread and restores the enclosing invocation on errors or unwind.
#[cfg(feature = "lua")]
pub(crate) struct Propagation(u8, std::marker::PhantomData<std::rc::Rc<()>>);
#[cfg(feature = "lua")]
impl Propagation {
    pub(crate) fn enter(mask: u8) -> Self {
        Self(PROPAGATION.replace(mask), Default::default())
    }
}
#[cfg(feature = "lua")]
impl Drop for Propagation {
    fn drop(&mut self) {
        PROPAGATION.set(self.0);
    }
}
pub(crate) fn replicate_enabled() -> bool {
    #[cfg(feature = "lua")]
    {
        PROPAGATION.get() & 2 != 0
    }
    #[cfg(not(feature = "lua"))]
    {
        true
    }
}

pub(crate) struct Owner(Option<u64>, std::marker::PhantomData<std::rc::Rc<()>>);
impl Owner {
    pub(crate) fn enter(enabled: bool) -> Self {
        if !enabled {
            return Self(None, Default::default());
        }
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        assert_ne!(token, 0, "replication effect identity exhausted");
        Self(
            Some(CURRENT.with_borrow_mut(|current| std::mem::replace(&mut current.owner, token))),
            Default::default(),
        )
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if let Some(previous) = self.0 {
            CURRENT.with_borrow_mut(|current| current.owner = previous);
        }
    }
}

pub(crate) fn key(physical: &[u8]) -> bool {
    physical.first() != Some(&0xff)
        || physical.len() >= 9
        || physical == crate::function_catalog::KEY
        || physical == nazo_state::native::catalog::SEARCH
}

/// Called only for a real value/deadline publication, or its private staged
/// equivalent. The storage observer must never re-enter the storage engine.
pub(crate) fn written(physical: &[u8]) -> u64 {
    CURRENT.with_borrow_mut(|current| {
        if key(physical)
            && let Some(keys) = &mut current.keys
        {
            keys.insert(physical.to_vec());
        }
        current.owner
    })
}

pub(crate) fn collecting() -> bool {
    CURRENT.with_borrow(|current| current.keys.is_some())
}

#[cfg(any(feature = "lua", test))]
pub(crate) fn owner() -> u64 {
    CURRENT.with_borrow(|current| current.owner)
}

/// Supply the deterministic command that produced this command's accepted
/// writes (for example a random algorithm's actual seed and accepted prefix).
/// SELECT, physical-key coverage, durability and ordering remain owned here.
pub(crate) fn canonical(args: &[&[u8]]) {
    canonical_sequence(&[args]);
}
pub(crate) fn canonical_sequence(commands: &[&[&[u8]]]) {
    CURRENT.with_borrow_mut(|current| {
        if current.keys.is_some() {
            let mut frame = Vec::new();
            for args in commands {
                crate::resp::command(&mut frame, args);
            }
            current.replacement = Some(Replacement::Command(frame));
        }
    });
}
/// Commands such as TRIMSLOTS propagate even when their range is empty.
pub(crate) fn force(args: &[&[u8]]) {
    CURRENT.with_borrow_mut(|current| {
        if current.keys.is_some() {
            let mut frame = Vec::new();
            crate::resp::command(&mut frame, args);
            current.replacement = Some(Replacement::ForcedCommand(frame));
        }
    });
}

#[cfg(feature = "search")]
pub(crate) fn drop_index(canonical: &[u8]) {
    CURRENT.with_borrow_mut(|current| {
        if current.keys.is_some() {
            current.replacement = Some(Replacement::DropIndex(canonical.to_vec()));
        }
    });
}

pub(crate) struct Command {
    previous: Option<SavedCommand>,
    owner: Owner,
    absent: BTreeSet<Vec<u8>>,
}
impl Command {
    pub(crate) fn observe(&mut self, db: &impl Engine, physical: &[u8]) {
        if self.previous.is_some()
            && db
                .replication_entry(physical, |row| row.is_none())
                .unwrap_or(false)
        {
            self.absent.insert(physical.to_vec());
        }
    }
    /// Both wire and nested dispatch own independent effect boundaries.
    /// Sample each one, but only construct and unwind a live capture.
    #[inline]
    pub(crate) fn capture(db: &impl Engine, id: u64, args: Args<'_>) -> Option<Self> {
        db.replication_active()
            .then(|| Self::begin_enabled(db, id, args, true))
    }
    pub(crate) fn begin(db: &impl Engine, id: u64, args: Args<'_>) -> Self {
        Self::begin_enabled(db, id, args, db.replication_active())
    }
    pub(crate) fn begin_enabled(db: &impl Engine, id: u64, args: Args<'_>, enabled: bool) -> Self {
        let owner = Owner::enter(enabled && CURRENT.with_borrow(|c| c.owner == 0));
        let previous = enabled.then(|| {
            CURRENT.with_borrow_mut(|current| {
                (
                    current.keys.replace(BTreeSet::new()),
                    current.replacement.take(),
                )
            })
        });
        // Own restoration before consulting the engine: metadata callbacks can
        // unwind while an enclosing command already owns accepted effects.
        let mut command = Self {
            previous,
            owner,
            absent: BTreeSet::new(),
        };
        if enabled && verbatim(args.at(0)) {
            // Observation only: a declared but unaccessed key must not expire.
            // An expired predecessor needs DEL before replaying a creation on
            // Redis, whose replication client can still see physical rows.
            if let Ok(keys) = crate::commands::key_arguments(args, 0) {
                for (logical, _) in keys {
                    let physical = nazo_state::DatabaseId(id).with_key(logical, <[u8]>::to_vec);
                    if db
                        .replication_entry(&physical, |entry| entry.is_none())
                        .unwrap_or(false)
                    {
                        command.absent.insert(physical);
                    }
                }
            }
        }
        command
    }

    pub(crate) fn finish(self, db: &impl Engine, id: u64, args: Args<'_>, reply: &[u8]) {
        self.finish_to(db, id, args, reply, None);
    }
    pub(crate) fn finish_to(
        mut self,
        db: &impl Engine,
        id: u64,
        args: Args<'_>,
        reply: &[u8],
        primary: Option<&super::primary::Primary>,
    ) {
        let Some(previous) = self.previous.take() else {
            return;
        };
        let (keys, replacement, owner) = CURRENT.with_borrow_mut(|current| {
            (
                std::mem::replace(&mut current.keys, previous.0).unwrap(),
                std::mem::replace(&mut current.replacement, previous.1),
                current.owner,
            )
        });
        // These commands publish their individual commands through Pending.
        // Their final physical commit must not replay a second afterimage.
        if (keys.is_empty() && !matches!(&replacement, Some(Replacement::ForcedCommand(_))))
            || [
                b"EXEC".as_slice(),
                b"EVAL",
                b"EVALSHA",
                b"FCALL",
                b"EVAL_RO",
                b"EVALSHA_RO",
                b"FCALL_RO",
            ]
            .iter()
            .any(|name| args.at(0).eq_ignore_ascii_case(name))
        {
            return;
        }
        let frame = if !replicate_enabled() {
            // Coverage still belongs to this accepted command: otherwise the
            // storage observer would publish an unwanted fallback afterimage.
            Ok(Vec::new())
        } else {
            match replacement {
                Some(
                    Replacement::Command(replacement) | Replacement::ForcedCommand(replacement),
                ) => {
                    let mut frame = Vec::new();
                    select(&mut frame, id);
                    frame.extend(replacement);
                    Ok(frame)
                }
                #[cfg(feature = "search")]
                Some(Replacement::DropIndex(index)) => {
                    let mut frame = Vec::new();
                    drop_frame(&mut frame, id, &index, &keys).map(|()| frame)
                }
                None => encode(db, id, args, reply, &keys, &self.absent),
            }
        };
        match frame {
            Ok(frame) => {
                let keys = keys.into_iter().collect();
                if let Some(primary) = primary {
                    primary.effect(frame, keys, owner);
                } else {
                    db.replicate_effect(frame, keys, owner);
                }
            }
            Err(_) => {
                if let Some(primary) = primary {
                    primary.effect_failed();
                } else {
                    db.replication_failed();
                }
            }
        }
    }
}
impl Drop for Command {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            CURRENT.with_borrow_mut(|current| {
                current.keys = previous.0;
                current.replacement = previous.1;
            });
        }
        // Keep the owner alive until after restoring the enclosing collector.
        let _ = &self.owner;
    }
}

fn verbatim(name: &[u8]) -> bool {
    const NAMES: &[&[u8]] = &[
        b"SET",
        b"GETSET",
        b"APPEND",
        b"SETRANGE",
        b"INCR",
        b"DECR",
        b"INCRBY",
        b"DECRBY",
        b"MSET",
        b"MSETNX",
        b"DEL",
        b"UNLINK",
        b"GETDEL",
        b"PERSIST",
        b"BLESS",
        b"HSET",
        b"HMSET",
        b"HSETNX",
        b"HDEL",
        b"HINCRBY",
        b"HINCRBYFLOAT",
        b"HGETDEL",
        b"HGETEX",
        b"HSETEX",
        b"HPERSIST",
        b"HEXPIRE",
        b"HPEXPIRE",
        b"HEXPIREAT",
        b"HPEXPIREAT",
        b"LPUSH",
        b"RPUSH",
        b"LPUSHX",
        b"RPUSHX",
        b"LPOP",
        b"RPOP",
        b"LSET",
        b"LINSERT",
        b"LTRIM",
        b"LREM",
        b"LMOVE",
        b"RPOPLPUSH",
        b"SADD",
        b"SREM",
        b"SADDEX",
        b"SPERSIST",
        b"SEXPIRE",
        b"SPEXPIRE",
        b"SEXPIREAT",
        b"SPEXPIREAT",
        b"SMOVE",
        b"SDIFFSTORE",
        b"SINTERSTORE",
        b"SUNIONSTORE",
        b"ZADD",
        b"ZREM",
        b"ZINCRBY",
        b"ZPOPMIN",
        b"ZPOPMAX",
        b"ZRANGESTORE",
        b"ZREMRANGEBYRANK",
        b"ZREMRANGEBYSCORE",
        b"ZREMRANGEBYLEX",
        b"ZUNIONSTORE",
        b"ZINTERSTORE",
        b"ZDIFFSTORE",
        b"GEOADD",
        b"GEOSEARCHSTORE",
        #[cfg(feature = "json")]
        b"JSON.SET",
        #[cfg(feature = "json")]
        b"JSON.MSET",
        #[cfg(feature = "json")]
        b"JSON.DEL",
        #[cfg(feature = "json")]
        b"JSON.FORGET",
        #[cfg(feature = "json")]
        b"JSON.CLEAR",
        #[cfg(feature = "json")]
        b"JSON.TOGGLE",
        #[cfg(feature = "json")]
        b"JSON.STRAPPEND",
        #[cfg(feature = "json")]
        b"JSON.ARRAPPEND",
        #[cfg(feature = "json")]
        b"JSON.ARRINSERT",
        #[cfg(feature = "json")]
        b"JSON.ARRPOP",
        #[cfg(feature = "json")]
        b"JSON.ARRTRIM",
        #[cfg(feature = "json")]
        b"JSON.NUMINCRBY",
        #[cfg(feature = "json")]
        b"JSON.NUMMULTBY",
        #[cfg(feature = "json")]
        b"JSON.NUMPOWBY",
        #[cfg(feature = "json")]
        b"JSON.MERGE",
        #[cfg(feature = "vector")]
        b"VADD",
        #[cfg(feature = "vector")]
        b"VSETATTR",
        #[cfg(feature = "vector")]
        b"VREM",
        b"RENAME",
        b"RENAMENX",
        b"COPY",
        b"MOVE",
        b"FLUSHDB",
        b"FLUSHALL",
        b"SWAPDB",
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.CREATE",
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.ADD",
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.RESET",
        #[cfg(feature = "probabilistic")]
        b"TDIGEST.MERGE",
    ];
    NAMES.iter().any(|known| name.eq_ignore_ascii_case(known))
}

fn encode(
    db: &impl Engine,
    id: u64,
    args: Args<'_>,
    reply: &[u8],
    keys: &BTreeSet<Vec<u8>>,
    absent: &BTreeSet<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let mut frame = Vec::new();
    let success = !reply.starts_with(b"-");
    let name = args.at(0);
    // SET's relative deadlines and conditions need the accepted afterimage.
    let raw = verbatim(name) && !(name.eq_ignore_ascii_case(b"SET") && args.len() != 3);
    if success && raw {
        for physical in keys.intersection(absent) {
            let (database, logical) = crate::database::unpack(physical)?;
            select(&mut frame, database);
            crate::resp::command(&mut frame, &[b"DEL", logical]);
        }
        select(&mut frame, id);
        crate::resp::command(&mut frame, &args.tail(0).collect::<Vec<_>>());
        return Ok(frame);
    }
    #[cfg(feature = "search")]
    if success && search(&mut frame, id, args, keys)? {
        return Ok(frame);
    }
    for physical in keys {
        if physical == crate::function_catalog::KEY {
            // FUNCTION owns its source/policy frame in the same publication log.
            continue;
        }
        afterimage(db, physical, &mut frame)?;
    }
    Ok(frame)
}

#[cfg(feature = "search")]
fn search(
    out: &mut Vec<u8>,
    id: u64,
    args: Args<'_>,
    keys: &BTreeSet<Vec<u8>>,
) -> io::Result<bool> {
    let name = args.at(0);
    let canonical: Option<&[u8]> = [
        (b"FT.CREATE".as_slice(), b"_FT._CREATEIFNX".as_slice()),
        (b"FT._CREATEIFNX", b"_FT._CREATEIFNX"),
        (b"FT.ALTER", b"_FT._ALTERIFNX"),
        (b"FT._ALTERIFNX", b"_FT._ALTERIFNX"),
        (b"FT.ALIASADD", b"_FT._ALIASADDIFNX"),
        (b"FT._ALIASADDIFNX", b"_FT._ALIASADDIFNX"),
        (b"FT.ALIASDEL", b"_FT._ALIASDELIFX"),
        (b"FT._ALIASDELIFX", b"_FT._ALIASDELIFX"),
        (b"FT.ALIASUPDATE", b"_FT.ALIASUPDATE"),
        (b"FT.SYNUPDATE", b"_FT.SYNUPDATE"),
        (b"FT.DICTADD", b"_FT.DICTADD"),
        (b"FT.DICTDEL", b"_FT.DICTDEL"),
    ]
    .into_iter()
    .find_map(|(from, to)| name.eq_ignore_ascii_case(from).then_some(to));
    let drop = [
        b"FT.DROPINDEX".as_slice(),
        b"FT.DROP",
        b"FT._DROPINDEXIFX",
        b"FT._DROPIFX",
    ]
    .iter()
    .any(|word| name.eq_ignore_ascii_case(word));
    if drop {
        drop_frame(out, id, args.at(1), keys)?;
        return Ok(true);
    }
    if let Some(name) = canonical {
        select(out, id);
        let mut words = vec![name];
        words.extend(args.tail(1));
        crate::resp::command(out, &words);
        return Ok(true);
    }
    Ok(false)
}

#[cfg(feature = "search")]
fn drop_frame(
    out: &mut Vec<u8>,
    id: u64,
    index: &[u8],
    keys: &BTreeSet<Vec<u8>>,
) -> io::Result<()> {
    for key in keys
        .iter()
        .filter(|key| key.as_slice() != nazo_state::native::search::order::CATALOG)
    {
        let (database, logical) = crate::database::unpack(key)?;
        select(out, database);
        crate::resp::command(out, &[b"DEL", logical]);
    }
    select(out, id);
    crate::resp::command(out, &[b"_FT._DROPINDEXIFX", index, b"_FORCEKEEPDOCS"]);
    Ok(())
}

fn select(out: &mut Vec<u8>, id: u64) {
    crate::resp::command(out, &[b"SELECT", id.to_string().as_bytes()]);
}

fn afterimage(db: &impl Engine, physical: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let (id, key) = crate::database::unpack(physical)?;
    select(out, id);
    db.replication_entry(physical, |entry| -> io::Result<()> {
        if let Some(entry) = entry {
            let ttl = entry
                .expires_at
                .map(|at| {
                    crate::engine::clock()
                        .sample_at(at)
                        .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                        .and_then(|time| u64::try_from(time.as_millis()).ok())
                        .ok_or_else(|| io::Error::other("invalid replication TTL"))
                })
                .transpose()?
                .unwrap_or(0);
            let body = crate::rdb::object_at(entry.value, key, true)?;
            let dump = crate::rdb::dump(&body);
            crate::resp::command(
                out,
                &[
                    b"RESTORE",
                    key,
                    ttl.to_string().as_bytes(),
                    &dump,
                    b"REPLACE",
                    b"ABSTTL",
                ],
            );
            crate::resp::command(
                out,
                &[
                    b"BLESS",
                    if entry.no_evict { b"SET" } else { b"CLEAR" },
                    key,
                    b"NO-EVICT",
                ],
            );
        } else {
            crate::resp::command(out, &[b"DEL", key]);
        }
        Ok(())
    })?
}
