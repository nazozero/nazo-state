//! Copy live values from a stable prefix, then catch up the exact committed
//! suffix under the writer guard. The old root remains authoritative until rename.
use super::super::{Bytes, Operation, absolute_deadline};
use super::{Clock, DiskStore, Index, MAGIC, State, WAL_NAME, fresh, invalid, journal};
use parking_lot::RwLockUpgradableReadGuard;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

impl DiskStore {
    /// Reclaim obsolete versions. The bulk copy runs without holding the store
    /// lock. Concurrent writes are copied and validated before installing the file.
    pub fn compact(&self) -> io::Result<()> {
        let _compaction = self.compaction.lock();
        self.rewrite()
    }

    pub(super) fn rewrite(&self) -> io::Result<()> {
        self.copy_and_install().inspect_err(|_| {
            let _ = super::remove_temporary(&self.dir);
        })
    }

    fn copy_and_install(&self) -> io::Result<()> {
        let root = self.dir.join(WAL_NAME);
        let mut source = File::open(&root)?;
        let state = self.state.read();
        let old = state.healthy()?;
        let clock = Clock::now();
        let mut cut = state.end;
        let keys = bumpalo::Bump::new();
        let expire = self.expiry.active(self);
        let mut live: Vec<_> = old
            .rows
            .table
            .iter()
            .filter(|(key, pos)| !expire || old.live_or_notify(key, pos, clock.mono))
            .map(|(key, pos)| (keys.alloc_slice_copy(key.as_ref()) as &[u8], pos.clone()))
            .collect();
        let budget = old.cache_limit();
        let hash = old.rows.hash.clone();
        drop(state);

        let (temp, file) = fresh(&self.dir)?;
        let mut index = Index::new(&temp, budget)?;
        index.rows.hash = hash;
        index.rows.table = hashbrown::HashTable::with_capacity(live.len());
        let mut file = BufWriter::with_capacity(128 * 1024, file);
        let mut end = MAGIC.len() as u64;
        live.sort_unstable_by_key(|(_, pos)| pos.offset);
        let mut value = Vec::new();
        let mut frame = Vec::new();
        for (key, pos) in live {
            value.resize(pos.len, 0);
            pos.read(&source, &mut value)?;
            // The snapshot already decided which rows to retain. While expiry
            // is paused a due key still owns its pending invalidation.
            let op = Operation::Put {
                key: Bytes(key),
                value: Bytes(&value),
                expires_at: absolute_deadline(pos.deadline, clock.wall, clock.mono)?,
                no_evict: false,
            };
            super::encode_into(&[op], &mut frame)?;
            journal::seal_frame(&mut frame);
            file.write_all(&frame)?;
            index.apply(&frame, end, clock, false)?;
            end += frame.len() as u64;
        }
        drop((keys, value, frame));
        let mut file = file.into_inner().map_err(|e| e.into_error())?;
        // Copy the writes accumulated during the bulk pass before excluding
        // writers. Only the last delta and root installation need the gate.
        let mut catch_up =
            |target: u64, file: &mut File, locked: Option<&Index>| -> io::Result<()> {
                let tail = target - cut;
                if tail != 0 {
                    source.seek(SeekFrom::Start(cut))?;
                    if io::copy(&mut (&source).take(tail), file)? != tail {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    file.seek(SeekFrom::Start(end))?;
                    // Tail writes used their own wall-clock samples. Preserve their
                    // monotonic deadlines even if the wall clock stepped during copying.
                    let deadline = |key: &[u8], _| {
                        let lookup = |index: &Index| index.rows.get(key).and_then(|p| p.deadline);
                        let at = match locked {
                            Some(index) => lookup(index),
                            None => lookup(&self.state.read().index),
                        };
                        Ok(at.unwrap_or(clock.mono))
                    };
                    if index.replay(file, end, end + tail, deadline)?.is_some() {
                        return Err(invalid("incomplete disk compaction suffix"));
                    }
                    end += tail;
                    cut = target;
                }
                Ok(())
            };
        let mut copied = self.state.read().end;
        catch_up(copied, &mut file, None)?;
        file.sync_all()?;
        // Pre-copy large sync-time deltas without excluding appenders.
        // Bound the passes even when writers outpace the copy.
        for _ in 0..2 {
            let target = self.state.read().end;
            if target - copied <= 128 * 1024 {
                break;
            }
            catch_up(target, &mut file, None)?;
            file.sync_all()?;
            copied = target;
        }

        let guard = self.state.upgradable_read();
        guard.healthy()?;
        if guard.end != copied {
            catch_up(guard.end, &mut file, Some(&guard.index))?;
            file.sync_all()?;
        }
        let mut state = RwLockUpgradableReadGuard::upgrade(guard);
        fs::rename(temp, root)?;
        state.failed = true;
        #[cfg(feature = "key-watch")]
        index.take_watches_from(&mut state.index);
        index.rows.expiry = Some(self.expiry.clone());
        let next = State::install(&self.dir, file, index)?;
        let retired = std::mem::replace(&mut *state, next);
        drop(state);
        drop(retired);
        Ok(())
    }
}
