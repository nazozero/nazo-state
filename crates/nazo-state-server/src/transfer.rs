//! Move or copy the native value and its absolute deadline under one atomic commit.
use crate::{
    database::DatabaseLimit,
    engine::Engine,
    pipeline::Rows,
    resp::{self, Args},
    session::Waiters,
    transaction::AtomicRows,
};
use nazo_state::{Change, DatabaseId};
use std::io;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Rename,
    RenameNx,
    Copy,
    Move,
}

pub(super) fn handles(raw: &[u8]) -> bool {
    [b"RENAME".as_slice(), b"RENAMENX", b"COPY", b"MOVE"]
        .iter()
        .any(|name| raw.eq_ignore_ascii_case(name))
}

pub(super) struct Transfer<'a> {
    pub(super) source: (u64, &'a [u8]),
    pub(super) destination: (u64, &'a [u8]),
    kind: Kind,
    replace: bool,
}

impl<'a> Transfer<'a> {
    pub(super) fn commit<R>(
        &self,
        db: &impl Engine,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<nazo_state::EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        if self.kind == Kind::Move {
            db.indexed_move(keys, run)
        } else if matches!(self.kind, Kind::Rename | Kind::RenameNx) {
            db.indexed_rename(keys, run)
        } else {
            #[cfg(feature = "search")]
            {
                use nazo_state::native::search::order::{BatchPlan, CATALOG};
                db.command_scope(|read| {
                    let plan = BatchPlan::from_catalog(
                        read.entry(CATALOG).map(|entry| entry.value),
                        keys,
                        db.search_indexing_options(),
                    )?;
                    if let Some(plan) = plan {
                        let plan = plan.copying();
                        let keys = plan.keys();
                        let entries: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
                        let now = crate::engine::clock()
                            .sample_at(read.command_time())
                            .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                            .map_or(0, |elapsed| elapsed.as_millis() as u64);
                        let (edits, result) = plan.apply(&entries, now, &mut Some(run))?;
                        let changes = keys
                            .into_iter()
                            .zip(edits)
                            .filter(|(_, edit)| {
                                !matches!(edit, nazo_state::TransactionEdit::Value(Change::Keep))
                            })
                            .map(|(key, edit)| (key.to_vec(), edit))
                            .collect();
                        Ok((changes, result))
                    } else {
                        let entries: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
                        let (edits, result) = run(&entries)?;
                        if edits.len() != entries.len() {
                            return Err(io::Error::other(
                                "transfer edit count differs from its source set",
                            ));
                        }
                        Ok((
                            keys.iter()
                                .zip(edits)
                                .map(|(key, edit)| (key.to_vec(), edit))
                                .collect(),
                            result,
                        ))
                    }
                })
            }
            #[cfg(not(feature = "search"))]
            {
                db.indexed_commit(keys, run)
            }
        }
    }
    pub(super) fn parse(
        a: Args<'a>,
        current: u64,
        limit: DatabaseLimit,
        cluster: bool,
    ) -> Result<Self, &'static str> {
        let kind = if a.at(0).eq_ignore_ascii_case(b"RENAME") {
            Kind::Rename
        } else if a.at(0).eq_ignore_ascii_case(b"RENAMENX") {
            Kind::RenameNx
        } else if a.at(0).eq_ignore_ascii_case(b"COPY") {
            Kind::Copy
        } else {
            Kind::Move
        };
        if cluster && kind == Kind::Move {
            return Err("-ERR MOVE is not allowed in cluster mode");
        }
        let source = (current, a.at(1));
        let mut dest_db = current;
        let mut replace = kind == Kind::Rename;
        let dest_key = if kind == Kind::Move {
            dest_db = limit.select(a.at(2))?;
            a.at(1)
        } else {
            a.at(2)
        };
        let mut opts = a.tail(3);
        while let Some(opt) = opts.next() {
            if kind == Kind::Copy && opt.eq_ignore_ascii_case(b"DB") {
                dest_db = limit.select(opts.next().ok_or("-ERR syntax error")?)?;
            } else if kind == Kind::Copy && opt.eq_ignore_ascii_case(b"REPLACE") {
                replace = true
            } else {
                return Err("-ERR syntax error");
            }
        }
        if cluster && kind == Kind::Copy && dest_db != 0 {
            return Err("-ERR Copying to another database is not allowed in cluster mode");
        }
        let destination = (dest_db, dest_key);
        if source == destination && matches!(kind, Kind::Copy | Kind::Move) {
            return Err("-ERR source and destination objects are the same");
        }
        Ok(Self {
            source,
            destination,
            kind,
            replace,
        })
    }

    pub(super) fn apply(
        &self,
        rows: &mut impl Rows,
        src: usize,
        dst: usize,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let Some(entry) = rows.entry(src) else {
            if matches!(self.kind, Kind::Rename | Kind::RenameNx) {
                resp::error(out, "-ERR no such key")
            } else {
                resp::int(out, 0)
            }
            return Ok(());
        };
        if !self.replace && rows.entry(dst).is_some() {
            resp::int(out, 0);
            return Ok(());
        }
        if self.kind == Kind::Copy && nazo_state::native::value_type(entry.value)? == "trietype0" {
            resp::error(out, "-ERR not supported for this module key");
            return Ok(());
        }
        if src != dst {
            let list = matches!(
                nazo_state::native::value_type(entry.value).ok(),
                Some("list" | "zset")
            );
            let no_evict = entry.no_evict;
            let put = Change::Put {
                value: entry.value.to_vec(),
                expires_at: entry.expires_at,
            };
            if self.kind != Kind::Copy {
                rows.set(src, Change::Delete)?
            }
            let Change::Put { value, expires_at } = put else {
                unreachable!()
            };
            rows.put_object(dst, value, expires_at, no_evict)?;
            if list {
                rows.list_pushed(dst)
            }
        }
        if self.kind == Kind::Rename {
            out.extend_from_slice(resp::OK)
        } else {
            resp::int(out, 1)
        }
        Ok(())
    }
}

pub(super) fn run<E: Engine>(
    db: &E,
    current: u64,
    a: Args<'_>,
    out: &mut Vec<u8>,
    waiters: &Waiters,
) -> io::Result<bool> {
    if !handles(a.at(0)) {
        return Ok(false);
    }
    if a.len() < 3 || (a.len() != 3 && !a.at(0).eq_ignore_ascii_case(b"COPY")) {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    if !E::ATOMIC_COMMANDS {
        resp::error(
            out,
            "-ERR atomic commands unavailable in this persistence mode",
        );
        return Ok(true);
    }
    let op = match Transfer::parse(a, current, waiters.databases, waiters.cluster_mode()) {
        Ok(op) => op,
        Err(e) => {
            resp::error(out, e);
            return Ok(true);
        }
    };
    let dest = DatabaseId(op.destination.0);
    #[cfg(feature = "replication")]
    let effects_db = crate::database::Database::new(db, 0).with_waiters(waiters);
    #[cfg(feature = "replication")]
    let mut effects = crate::replication::effects::Command::begin(&effects_db, current, a);
    #[cfg(feature = "replication")]
    DatabaseId(op.destination.0)
        .with_key(op.destination.1, |key| effects.observe(&effects_db, key));
    #[cfg(feature = "replication")]
    let reply_start = out.len();
    let pushed = DatabaseId(current).with_key(op.source.1, |s| {
        dest.with_key(op.destination.1, |d| {
            let pair = [s, d];
            let keys = if s == d { &pair[..1] } else { &pair[..] };
            op.commit(db, keys, |entries| {
                let mut rows = AtomicRows::new(entries, db.command_time());
                op.apply(&mut rows, 0, keys.len() - 1, out)?;
                Ok((rows.changes, !rows.list_pushes.is_empty()))
            })
        })
    })?;
    if pushed {
        waiters.lists.pushed(dest, op.destination.1)
    }
    #[cfg(feature = "replication")]
    effects.finish(&effects_db, current, a, &out[reply_start..]);
    Ok(true)
}
