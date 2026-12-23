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
pub(crate) enum Kind {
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
    pub(super) kind: Kind,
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
            db.indexed_copy(keys, run)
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
        self.apply_result(rows, src, dst)?.append(out);
        Ok(())
    }

    pub(super) fn apply_result(
        &self,
        rows: &mut impl Rows,
        src: usize,
        dst: usize,
    ) -> io::Result<Outcome> {
        let Some(entry) = rows.entry(src) else {
            return Ok(if matches!(self.kind, Kind::Rename | Kind::RenameNx) {
                Outcome::Error("-ERR no such key")
            } else {
                Outcome::Integer(0)
            });
        };
        if !self.replace && rows.entry(dst).is_some() {
            return Ok(Outcome::Integer(0));
        }
        if self.kind == Kind::Copy && nazo_state::native::value_type(entry.value)? == "trietype0" {
            return Ok(Outcome::Error("-ERR not supported for this module key"));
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
        Ok(if self.kind == Kind::Rename {
            Outcome::Status
        } else {
            Outcome::Integer(1)
        })
    }
}

pub(super) enum Outcome {
    Status,
    Integer(i64),
    Error(&'static str),
}
impl Outcome {
    fn append(self, out: &mut Vec<u8>) {
        match self {
            Self::Status => out.extend_from_slice(resp::OK),
            Self::Integer(n) => resp::int(out, n),
            Self::Error(error) => resp::error(out, error),
        }
    }
}

#[cfg(feature = "lua")]
pub(crate) fn script_run(
    db: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    emit: impl FnOnce(&mut Vec<u8>, crate::engine::ReadReply<'_>),
) -> io::Result<()> {
    let current = db.replication_database();
    if a.len() < 3 || (a.len() != 3 && !a.at(0).eq_ignore_ascii_case(b"COPY")) {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let op = match Transfer::parse(a, current, DatabaseLimit::current(), db.cluster_mode()) {
        Ok(op) => op,
        Err(error) => {
            resp::error(out, error);
            return Ok(());
        }
    };
    let outcome = if op.destination.0 != current {
        db.script_cross_transfer(&op)?
    } else {
        let pair = [op.source.1, op.destination.1];
        let keys = if pair[0] == pair[1] {
            &pair[..1]
        } else {
            &pair[..]
        };
        let (outcome, pushed) = op.commit(db, keys, |entries| {
            let mut rows = AtomicRows::new(entries, db.command_time());
            let reply = op.apply_result(&mut rows, 0, keys.len() - 1)?;
            Ok((rows.changes, (reply, !rows.list_pushes.is_empty())))
        })?;
        if pushed {
            db.list_pushed(op.destination.1);
        }
        outcome
    };
    match outcome {
        Outcome::Status => emit(out, crate::engine::ReadReply::Status(b"OK")),
        Outcome::Integer(n) => emit(out, crate::engine::ReadReply::Integer(n)),
        Outcome::Error(error) => resp::error(out, error),
    }
    Ok(())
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
