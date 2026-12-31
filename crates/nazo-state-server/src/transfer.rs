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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Rename,
    RenameNx,
    Copy,
    Move,
}

impl Kind {
    /// Callers have already canonicalized the command word.
    #[inline]
    pub(super) fn from_word(word: &[u8]) -> Option<Self> {
        Some(match word {
            b"RENAME" => Self::Rename,
            b"RENAMENX" => Self::RenameNx,
            b"COPY" => Self::Copy,
            b"MOVE" => Self::Move,
            _ => return None,
        })
    }

    pub(super) fn valid_arity(self, len: usize) -> bool {
        len == 3 || (self == Self::Copy && len > 3)
    }
}

fn with_pair<R>(source: &[u8], destination: &[u8], run: impl FnOnce(&[&[u8]]) -> R) -> R {
    let pair = [source, destination];
    run(if source == destination {
        &pair[..1]
    } else {
        &pair[..]
    })
}

pub(super) struct Transfer<'a> {
    pub(super) source: (u64, &'a [u8]),
    pub(super) destination: (u64, &'a [u8]),
    pub(super) kind: Kind,
    replace: bool,
}

impl<'a> Transfer<'a> {
    /// Produce the native edits and typed outcome once, irrespective of which
    /// command entry point owns the transaction or reply.
    pub(super) fn stage(
        &self,
        entries: &[Option<nazo_state::EntryRef<'_, [u8]>>],
        at: std::time::Instant,
    ) -> io::Result<(Vec<nazo_state::TransactionEdit>, (Outcome, bool))> {
        let mut rows = AtomicRows::new(entries, at);
        let outcome = self.apply_result(&mut rows, 0, entries.len() - 1)?;
        Ok((rows.changes, (outcome, !rows.list_pushes.is_empty())))
    }

    pub(super) fn commit(
        &self,
        db: &(impl Engine + ?Sized),
        keys: &[&[u8]],
    ) -> io::Result<(Outcome, bool)> {
        // Staging source and destination is a metadata read, as in EXEC.
        let _peek = nazo_state::AccessNoTouch::enter();
        let run = |entries: &[Option<nazo_state::EntryRef<'_, [u8]>>]| {
            self.stage(entries, db.command_time())
        };
        if self.kind == Kind::Move {
            db.indexed_move(keys, run)
        } else if matches!(self.kind, Kind::Rename | Kind::RenameNx) {
            db.indexed_rename(keys, run)
        } else {
            db.indexed_copy(keys, run)
        }
    }

    pub(super) fn physical_keys<R>(&self, run: impl FnOnce(&[&[u8]]) -> R) -> R {
        DatabaseId(self.source.0).with_key(self.source.1, |source| {
            DatabaseId(self.destination.0).with_key(self.destination.1, |destination| {
                with_pair(source, destination, run)
            })
        })
    }

    pub(super) fn logical_keys<R>(&self, run: impl FnOnce(&[&[u8]]) -> R) -> R {
        with_pair(self.source.1, self.destination.1, run)
    }

    pub(super) fn parse(
        kind: Kind,
        a: Args<'a>,
        current: u64,
        limit: DatabaseLimit,
        cluster: bool,
    ) -> Result<Self, &'static str> {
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
                rows.set(src, Change::Delete);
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
    pub(super) fn append(self, out: &mut Vec<u8>) {
        match self {
            Self::Status => out.extend_from_slice(resp::OK),
            Self::Integer(n) => resp::int(out, n),
            Self::Error(error) => resp::error(out, error),
        }
    }
}

pub(super) fn run<E: Engine>(
    db: &E,
    current: u64,
    kind: Kind,
    a: Args<'_>,
    out: &mut Vec<u8>,
    waiters: &Waiters,
) -> io::Result<bool> {
    if !kind.valid_arity(a.len()) {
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
    let op = match Transfer::parse(kind, a, current, waiters.databases, waiters.cluster_mode()) {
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
    let (outcome, pushed) = db.transfer(&op)?;
    outcome.append(out);
    if pushed {
        waiters.lists.pushed(dest, op.destination.1)
    }
    #[cfg(feature = "replication")]
    effects.finish(&effects_db, current, a, &out[reply_start..]);
    Ok(true)
}
