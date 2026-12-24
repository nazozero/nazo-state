//! Committed command effects, in execution order. A scope owns its tentative
//! frames until its storage commit succeeds; the key observer identifies the
//! writes that those frames cover without reading storage under a shard guard.
use crate::{engine::Engine, resp::Args};
#[cfg(test)]
use std::cell::Cell;
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io,
    sync::atomic::{AtomicU64, Ordering},
    time::UNIX_EPOCH,
};

#[cfg(test)]
#[path = "../../tests/unit/replication/effects_tests.rs"]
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
    #[cfg(feature = "lua")]
    Script(ScriptImages),
    #[cfg(feature = "search")]
    DropIndex(Vec<u8>),
}
type SavedCommand = (Option<BTreeSet<Vec<u8>>>, Option<Replacement>);
thread_local! {
    static CURRENT: RefCell<Context> = RefCell::default();
}
static NEXT: AtomicU64 = AtomicU64::new(1);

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
    #[cfg(feature = "lua")]
    if physical == crate::rdb::function_payload::KEY {
        return true;
    }
    physical.first() != Some(&0xff)
        || physical.len() >= 9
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

#[cfg(any(test, feature = "lua"))]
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

/// Bounded afterimages of a private script scope. Append after the storage commit
/// and use only the physical keys confirmed by the publication observer.
#[cfg(feature = "lua")]
#[derive(Default)]
pub(crate) struct ScriptImages {
    rows: std::collections::BTreeMap<Vec<u8>, (u64, Vec<u8>)>,
    bytes: usize,
}

#[cfg(feature = "lua")]
impl ScriptImages {
    // Leave room for transaction argument/command metadata and framing on replay.
    const LIMIT: usize = crate::limits::MAX_FRAME / 4;

    pub(crate) fn push(
        &mut self,
        physical: &[u8],
        row: Option<nazo_state::EntryRef<'_, [u8]>>,
    ) -> io::Result<()> {
        let (database, key) = crate::database::unpack(physical)?;
        let too_large = || io::Error::other(crate::scripting::KeyRejection::ReplicationBudget);
        if self
            .bytes
            .saturating_add(row.map_or(0, |entry| entry.value.len()))
            > Self::LIMIT
        {
            return Err(too_large());
        }
        let mut frame = Vec::new();
        encode_afterimage(&mut frame, key, row)?;
        self.bytes = self
            .bytes
            .checked_add(frame.len())
            .filter(|&len| len <= Self::LIMIT)
            .ok_or_else(too_large)?;
        self.rows.insert(physical.to_vec(), (database, frame));
        Ok(())
    }

    pub(crate) fn committed(self) {
        CURRENT.with_borrow_mut(|current| {
            // A committed scope may contain only semantic catalog effects
            // already captured by the ordinary command executor. Even with
            // zero data afterimages, suppress the enclosing generic replay:
            // private catalog keys are not Redis RESTORE-able data keys.
            if current.keys.is_some() {
                current.replacement = Some(Replacement::Script(self));
            }
        });
    }

    fn assemble(mut self, confirmed: BTreeSet<Vec<u8>>) -> (Vec<u8>, Vec<Vec<u8>>) {
        let mut frame = Vec::new();
        let mut covered = Vec::new();
        let mut selected = None;
        // Primary::refresh wraps publications and fallback effects together.
        for key in confirmed {
            if let Some((database, part)) = self.rows.remove(&key) {
                if Some(database) != selected {
                    select(&mut frame, database);
                    selected = Some(database);
                }
                covered.push(key);
                frame.extend(part);
            }
        }
        (frame, covered)
    }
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

    /// Finalize a script child inside EXEC from the staged rows it wrote.
    /// The enclosing Pending keeps this effect tentative until native commit.
    #[cfg(feature = "lua")]
    pub(crate) fn finish_staged_script(mut self, db: &impl Engine) -> io::Result<bool> {
        let Some(previous) = self.previous.take() else {
            return Ok(false);
        };
        let (keys, owner) = CURRENT.with_borrow_mut(|current| {
            let keys = std::mem::replace(&mut current.keys, previous.0).unwrap();
            current.replacement = previous.1;
            (keys, current.owner)
        });
        if keys.is_empty() {
            return Ok(false);
        }
        let mut images = ScriptImages::default();
        for physical in &keys {
            db.replication_entry(physical, |row| images.push(physical, row))??;
        }
        let (frame, covered) = images.assemble(keys);
        db.replicate_effect(frame, covered, owner);
        Ok(true)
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
        // EXEC publishes individual commands through Pending.
        // The final physical commit must not replay a second afterimage.
        if (keys.is_empty() && !matches!(&replacement, Some(Replacement::ForcedCommand(_))))
            || args.at(0).eq_ignore_ascii_case(b"EXEC")
        {
            return;
        }
        #[cfg(feature = "lua")]
        let replacement = match replacement {
            Some(Replacement::Script(images)) => {
                let (frame, covered) = images.assemble(keys);
                if !covered.is_empty() {
                    if let Some(primary) = primary {
                        primary.effect(frame, covered, owner);
                    } else {
                        db.replicate_effect(frame, covered, owner);
                    }
                }
                return;
            }
            other => other,
        };
        let frame = {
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
                #[cfg(feature = "lua")]
                Some(Replacement::Script(_)) => unreachable!("script effects handled above"),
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
        afterimage(db, physical, &mut frame)?;
    }
    Ok(frame)
}

#[cfg(feature = "search")]
pub(crate) fn catalog_replay_name(name: &[u8]) -> Option<&'static [u8]> {
    [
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
    .find_map(|(from, to)| name.eq_ignore_ascii_case(from).then_some(to))
}
#[cfg(feature = "search")]
pub(crate) fn catalog_drop(name: &[u8]) -> bool {
    [
        b"FT.DROPINDEX".as_slice(),
        b"FT.DROP",
        b"FT._DROPINDEXIFX",
        b"FT._DROPIFX",
    ]
    .iter()
    .any(|word| name.eq_ignore_ascii_case(word))
}

#[cfg(feature = "search")]
fn search(
    out: &mut Vec<u8>,
    id: u64,
    args: Args<'_>,
    keys: &BTreeSet<Vec<u8>>,
) -> io::Result<bool> {
    let name = args.at(0);
    let canonical = catalog_replay_name(name);
    let drop = catalog_drop(name);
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
    db.replication_entry(physical, |entry| encode_afterimage(out, key, entry))?
}

fn encode_afterimage(
    out: &mut Vec<u8>,
    key: &[u8],
    entry: Option<nazo_state::EntryRef<'_, [u8]>>,
) -> io::Result<()> {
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
        let body =
            crate::rdb::object_at(entry.value, key, true, crate::rdb::ObjectBudget::UNBOUNDED)?;
        let dump = crate::rdb::dump(body);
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
}
