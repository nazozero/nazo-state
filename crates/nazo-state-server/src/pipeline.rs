//! Execute already buffered commands against the ordered WAL batch's private view.
use crate::{
    engine::{Engine, execute_version, string_bulk},
    resp::Args,
};
use nazo_state::{Change, EntryRef, OrderedBatch, PersistentStore};
use std::{cell::RefCell, io, time::Instant};

pub(super) trait BatchStore {
    const EARLY: bool;
    fn batch<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&mut OrderedBatch<'_>) -> io::Result<R>,
    ) -> io::Result<R>;
}
impl<const S: bool> BatchStore for PersistentStore<S> {
    const EARLY: bool = false;
    fn batch<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&mut OrderedBatch<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.ordered_batch(keys, run)
    }
}
impl<const S: bool> BatchStore for nazo_state::PublishFirstStore<S> {
    const EARLY: bool = true;
    fn batch<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&mut OrderedBatch<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.ordered_batch(keys, run)
    }
}

pub(super) fn run<'a, B: BatchStore>(
    db: &B,
    commands: impl IntoIterator<Item = Args<'a>>,
    keys: &[&[u8]],
    physical: &[&[u8]],
    out: &mut Vec<u8>,
    version: crate::resp_codec::RespVersion,
) -> io::Result<usize> {
    let mut confirmed = out.len();
    let result = db.batch(physical, |batch| {
        let mut engine = Staged::new(keys, batch);
        let mut count = 0;
        for command in commands {
            engine.at = engine.batch.get_mut().command_time();
            // Replies remain connection-owned and are sent only after commit.
            let close = execute_version(&engine, command, out, version)?;
            if close {
                return Err(io::Error::other("connection control in ordered batch"));
            }
            let batch = engine.batch.get_mut();
            batch.finish_command()?;
            // Until the first WAL frame, each completed reply is independent of I/O.
            if !B::EARLY && batch.staged_bytes() == 0 {
                confirmed = out.len();
            }
            count += 1;
            if out.len() >= crate::collect::BATCH_BYTES
                || batch.staged_working_bytes() >= crate::collect::BATCH_BYTES
            {
                break;
            }
        }
        Ok(count)
    });
    if result.is_err() {
        out.truncate(confirmed);
    }
    result
}

pub(super) trait Rows {
    fn resolve(&mut self, key: &[u8]) -> io::Result<usize> {
        Err(io::Error::other(UndeclaredKey(key.to_vec())))
    }
    fn visit(&self, _visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "staged keyspace scan",
        ))
    }
    fn command_time(&self) -> Instant {
        Instant::now()
    }
    fn list_pushed(&mut self, _index: usize) {}
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>>;
    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()>;
    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()>;
    fn representation(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<()>;
}

impl Rows for OrderedBatch<'_> {
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>> {
        self.entry(index)
    }
    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()> {
        self.set(index, change)
    }
    fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()> {
        self.expire(index, at)
    }
    fn representation(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<()> {
        self.representation(index, value, expires_at)
    }
}

#[derive(Debug)]
pub(super) struct UndeclaredKey(pub(super) Vec<u8>);
impl std::fmt::Display for UndeclaredKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("undeclared transaction key")
    }
}
impl std::error::Error for UndeclaredKey {}

pub(super) struct Staged<'a, B> {
    keys: &'a [&'a [u8]],
    batch: RefCell<&'a mut B>,
    at: Instant,
}

impl<'a, B: Rows> Staged<'a, B> {
    pub(super) fn new(keys: &'a [&'a [u8]], batch: &'a mut B) -> Self {
        Self {
            keys,
            at: batch.command_time(),
            batch: RefCell::new(batch),
        }
    }

    fn index(&self, key: &[u8]) -> io::Result<usize> {
        self.keys
            .binary_search(&key)
            .or_else(|_| self.batch.borrow_mut().resolve(key))
    }
}

impl<B: Rows> Engine for Staged<'_, B> {
    const STAGED: bool = true;
    const ATOMIC_COMMANDS: bool = true;
    fn visit_live_rows(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        self.batch.borrow().visit(visit)
    }
    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        let mut position = 0_u64;
        let mut accepted = 0_usize;
        let mut next = None;
        self.batch.borrow().visit(&mut |key, value| {
            if position >= cursor && next.is_none() {
                accepted += 1;
                if !visit(key, value)? || accepted >= count.max(1) {
                    next = Some(position + 1);
                }
            }
            position += 1;
            Ok(())
        })?;
        Ok(next.filter(|next| *next < position).unwrap_or(0))
    }
    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let indexes = keys
            .iter()
            .map(|key| self.index(key))
            .collect::<io::Result<Vec<_>>>()?;
        let (edits, result) = {
            let batch = self.batch.borrow();
            let originals: Vec<_> = indexes.iter().map(|&i| batch.entry(i)).collect();
            run(&originals)?
        };
        if indexes.len() != edits.len() {
            return Err(io::Error::other("wrong number of staged edits"));
        }
        let mut batch = self.batch.borrow_mut();
        for (index, edit) in indexes.into_iter().zip(edits) {
            match edit {
                nazo_state::TransactionEdit::Value(change) => batch.set(index, change)?,
                nazo_state::TransactionEdit::Expiration(at) => batch.expire(index, at)?,
                nazo_state::TransactionEdit::Representation { value, expires_at } => {
                    batch.representation(index, value, expires_at)?;
                }
            }
        }
        Ok(result)
    }

    fn command_time(&self) -> Instant {
        self.at
    }

    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<std::time::Duration>>> {
        let index = self.index(key)?;
        let batch = self.batch.borrow();
        let entry = batch.entry(index);
        let Some(entry) = entry else {
            return Ok(None);
        };
        let Some(deadline) = entry.expires_at else {
            return Ok(Some(None));
        };
        // Redis subtracts two epoch-millisecond counters. Rounding the
        // duration after subtraction would lose one millisecond inside EXEC.
        let millis = |at| {
            crate::engine::clock()
                .sample_at(at)
                .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| u64::try_from(d.as_millis()).ok())
                .ok_or_else(|| io::Error::other("deadline outside epoch milliseconds"))
        };
        let remaining = millis(deadline)?.saturating_sub(millis(batch.command_time())?);
        Ok(Some(Some(std::time::Duration::from_millis(remaining))))
    }

    fn list_pushed(&self, key: &[u8]) {
        let index = self.index(key).expect("list push requires a declared key");
        self.batch.borrow_mut().list_pushed(index);
    }

    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        let index = self.index(key)?;
        Ok(read(self.batch.borrow().entry(index).map(|e| e.value)))
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        let index = self.index(key)?;
        Ok(read(self.batch.borrow().entry(index)))
    }

    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        let indexes: smallvec::SmallVec<[_; 8]> = keys
            .iter()
            .map(|key| self.index(key))
            .collect::<io::Result<_>>()?;
        let batch = self.batch.borrow();
        let values: smallvec::SmallVec<[_; 8]> = indexes
            .iter()
            .map(|&index| batch.entry(index).map(|entry| entry.value))
            .collect();
        Ok(read(&values))
    }

    fn update<R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        let index = self.index(key)?;
        let mut batch = self.batch.borrow_mut();
        let (change, result) = update(batch.entry(index));
        batch.set(index, change)?;
        Ok(result)
    }

    fn put(&self, key: &[u8], value: &[u8], expires_at: Option<Instant>) -> io::Result<()> {
        let index = self.index(key)?;
        self.batch.borrow_mut().set(
            index,
            Change::Put {
                value: value.to_vec(),
                expires_at,
            },
        )
    }

    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        // The existing single-key DEL records a tombstone even on a miss.
        self.update(key, |entry| {
            (
                if entry.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                },
                entry.is_some(),
            )
        })
    }

    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        let indexes: smallvec::SmallVec<[_; 8]> = entries
            .iter()
            .map(|(key, _)| self.index(key))
            .collect::<io::Result<_>>()?;
        let mut batch = self.batch.borrow_mut();
        for (index, (_, value)) in indexes.into_iter().zip(entries) {
            batch.set(index, Change::set(value.to_vec()))?;
        }
        Ok(())
    }

    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        let mut indexes: smallvec::SmallVec<[_; 8]> =
            keys.map(|key| self.index(key)).collect::<io::Result<_>>()?;
        indexes.sort_unstable();
        indexes.dedup();
        let mut count = 0;
        let mut batch = self.batch.borrow_mut();
        for index in indexes {
            count += usize::from(batch.entry(index).is_some());
            batch.set(index, Change::Delete)?;
        }
        Ok(count)
    }

    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, at, |_| true)
    }

    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        let index = self.index(key)?;
        let mut batch = self.batch.borrow_mut();
        if batch.entry(index).is_some_and(|e| accept(e.expires_at)) {
            batch.expire(index, at)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        let index = self.index(key)?;
        let mut batch = self.batch.borrow_mut();
        let entry = batch.entry(index);
        if string_bulk(out, entry.map(|e| e.value))
            && entry.is_some_and(|e| at.is_some() || e.expires_at.is_some())
        {
            batch.expire(index, at)?;
        }
        Ok(())
    }

    fn sweep(&self) -> io::Result<()> {
        Err(io::Error::other("maintenance in ordered batch"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resp::{Decoder, Frame};

    #[test]
    fn mixed_commands_see_prior_results_and_reopen_in_order() {
        let mut wires = Vec::new();
        for words in [
            "MSET a old b first a 2",
            "EXPIRE a 60",
            "GETEX a PERSIST",
            "PERSIST a",
            "INCR a",
            "SET a 9 NX",
            "SET b second XX GET",
            "INCR b",
            "MGET b a a missing",
            "DEL missing",
            "DEL a a missing",
            "GETDEL a",
            "GETDEL b",
            "MSET a discarded a final b complete",
        ] {
            let args = words.split_whitespace();
            let mut frame = format!("*{}\r\n", args.clone().count());
            for arg in args {
                frame.push_str(&format!("${}\r\n{}\r\n", arg.len(), arg));
            }
            let wire = frame.into_bytes();
            let mut decoder = Decoder::default();
            assert!(matches!(decoder.parse(&wire), Ok(Some(Frame::Command(n))) if n == wire.len()));
            wires.push((decoder, wire));
        }
        let commands: Vec<_> = wires.iter().map(|(d, w)| d.command(w)).collect();
        let keys: [&[u8]; 3] = [b"a", b"b", b"missing"];
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nazo-ordered-{}-{nonce}", std::process::id()));
        let db = PersistentStore::<true>::open_with_shards(&dir, 4).unwrap();
        let mut out = Vec::new();
        assert_eq!(
            run(
                &db,
                commands.iter().copied(),
                &keys,
                &keys,
                &mut out,
                crate::resp_codec::RespVersion::Resp2
            )
            .unwrap(),
            commands.len()
        );
        assert_eq!(
            out,
            concat!(
                "+OK\r\n:1\r\n$1\r\n2\r\n:0\r\n:3\r\n$-1\r\n$5\r\nfirst\r\n",
                "-ERR value is not an integer or out of range\r\n",
                "*4\r\n$6\r\nsecond\r\n$1\r\n3\r\n$1\r\n3\r\n$-1\r\n",
                ":0\r\n:1\r\n$-1\r\n$6\r\nsecond\r\n+OK\r\n",
            )
            .as_bytes()
        );
        drop(db);
        let db = PersistentStore::<true>::open_with_shards(&dir, 4).unwrap();
        db.read(b"a", |v| assert_eq!(v, Some(b"final".as_slice())))
            .unwrap();
        db.read(b"b", |v| assert_eq!(v, Some(b"complete".as_slice())))
            .unwrap();
        db.read(b"missing", |v| assert!(v.is_none())).unwrap();
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
