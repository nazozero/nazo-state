use super::{Bytes, Instant, Operation, PersistentStore, WalOp, absolute_deadline, invalid};
use crate::{ByteStore, byte_memory::MemberEdit};
use std::io;

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn sequence_operation<'a>(
        &self,
        key: &'a [u8],
        effects: &'a [u8],
        before: usize,
        after: usize,
        at: Option<Instant>,
        protect: bool,
    ) -> io::Result<WalOp<'a>> {
        let key = Bytes(key);
        if after == 0 {
            return Ok(Operation::Delete { key });
        }
        let expires_at = if let Some(at) = at {
            let (wall, mono) = self.times()?;
            if at <= mono {
                return Ok(Operation::Delete { key });
            }
            absolute_deadline(Some(at), wall, mono)?
        } else {
            None
        };
        Ok(Operation::SequenceDelta {
            key,
            before,
            after,
            log: Bytes(effects),
            expires_at,
            no_evict: protect,
        })
    }
    pub(super) fn log_members<'a>(
        &self,
        ops: &mut Vec<super::WalOp<'a>>,
        groups: &[crate::byte_memory::MemberGroup<'a>],
    ) -> io::Result<()> {
        for group in groups {
            let (key, edits, deadline, timed) =
                (group.key, &group.edits, group.deadline, group.timed);
            if edits.is_empty() && group.renew.is_none() {
                continue;
            }
            let expires_at = match deadline {
                None => None,
                Some(at) => {
                    let (wall, mono) = self.times()?;
                    if at <= mono {
                        ops.push(Operation::Delete { key: Bytes(key) });
                        continue;
                    }
                    super::absolute_deadline(Some(at), wall, mono)?
                }
            };
            // Replay may already have discarded the old, now expired
            // predecessor. Ordinary recovery resolves Renew before any
            // following member effects in this same atomic frame.
            if let Some((value_len, no_evict)) = group.renew {
                ops.push(Operation::Renew {
                    key: Bytes(key),
                    value_len,
                    expires_at,
                    no_evict,
                });
            }
            if edits.is_empty() {
                continue;
            }
            if let Some(no_evict) = timed {
                ops.push(Operation::SetDelta {
                    key: Bytes(key),
                    prior: Some(edits[0].before),
                    len: edits.last().unwrap().after,
                    expires_at,
                    no_evict,
                    edits: edits
                        .iter()
                        .map(|e| (Bytes(e.member), e.state.stamp()))
                        .collect(),
                });
                continue;
            }
            ops.extend(edits.iter().map(|op| Operation::SetMember {
                key: Bytes(key),
                member: Bytes(op.member),
                add: op.state.live(),
                before: op.before,
                after: op.after,
                expires_at,
            }));
        }
        Ok(())
    }
    fn append_members(
        &self,
        key: &[u8],
        delta: &[MemberEdit<'_>],
        deadline: Option<std::time::Instant>,
    ) -> io::Result<()> {
        let expires_at = if let Some(at) = deadline {
            let (wall, mono) = self.times()?;
            if at <= mono {
                return self.append(&[Operation::Delete { key: Bytes(key) }]);
            }
            super::absolute_deadline(Some(at), wall, mono)?
        } else {
            None
        };
        let records: smallvec::SmallVec<[_; 1]> = delta
            .iter()
            .map(|op| Operation::SetMember {
                key: Bytes(key),
                member: Bytes(op.member),
                add: op.state.live(),
                before: op.before,
                after: op.after,
                expires_at,
            })
            .collect();
        self.append(&records)
    }
}

pub(super) fn replay_set(
    table: &ByteStore,
    key: &[u8],
    member: &[u8],
    add: bool,
    before: usize,
    after: usize,
) -> io::Result<()> {
    let mut verify = |ops: &[MemberEdit], _: Option<std::time::Instant>| {
        if ops.len() == 1 && (ops[0].before, ops[0].after) == (before, after) {
            Ok(())
        } else {
            Err(invalid("set redo length mismatch"))
        }
    };
    match table.edit_set_index(key, &[member], add, Some((false, &mut verify)), true, None) {
        Some(Ok(1)) => Ok(()),
        _ => Err(invalid("set redo lacks a matching predecessor")),
    }
}
#[cfg(feature = "vector")]
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn read_vector<R>(
        &self,
        read: impl FnOnce(&crate::ByteStore) -> io::Result<R>,
    ) -> io::Result<R> {
        self.healthy()?;
        let result = read(&self.inner)?;
        // A transaction may have failed while this reader waited for a shard.
        self.healthy()?;
        Ok(result)
    }
}
#[cfg(feature = "vector")]
impl<const SYNC: bool> crate::native::vector::DiskAnnBackend for PersistentStore<SYNC> {
    fn vec_vadd(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: crate::native::VectorAdd<'_>,
    ) -> io::Result<Option<bool>> {
        self.healthy()?;
        let vbytes = super::wire::vector_payload(
            vector,
            opt.reduce.unwrap_or(vector.len()),
            opt.m,
            opt.ef,
            opt.quantization as u8,
        )?;
        let res = self.inner.vec_vadd_with_wal(
            key,
            member,
            vector,
            opt,
            |deadline, no_evict| {
                let (wall, mono) = self.times()?;
                let expires_at = super::absolute_deadline(deadline, wall, mono)?;
                let op = Operation::VectorDelta {
                    key: Bytes(key),
                    op: 1,
                    member: Bytes(member),
                    vector: Bytes(&vbytes),
                    attr: opt.attr.map(Bytes),
                    expires_at,
                    no_evict,
                };
                self.append(&[op])
            },
            |_| self.journal.fence(),
        )?;
        self.healthy()?;
        Ok(res)
    }

    fn vec_vrem(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        self.healthy()?;
        let res = self.inner.vec_vrem_with_wal(
            key,
            member,
            |deadline, no_evict| {
                let (wall, mono) = self.times()?;
                let expires_at = super::absolute_deadline(deadline, wall, mono)?;
                let op = Operation::VectorDelta {
                    key: Bytes(key),
                    op: 2,
                    member: Bytes(member),
                    vector: Bytes(&[]),
                    attr: None,
                    expires_at,
                    no_evict,
                };
                self.append(&[op])
            },
            || self.append(&[Operation::Delete { key: Bytes(key) }]),
            |_| self.journal.fence(),
        )?;
        self.healthy()?;
        Ok(res)
    }

    fn vec_vsetattr(&self, key: &[u8], member: &[u8], attr: &[u8]) -> io::Result<Option<bool>> {
        self.healthy()?;
        let res = self.inner.vec_vsetattr_with_wal(
            key,
            member,
            attr,
            |deadline, no_evict| {
                let (wall, mono) = self.times()?;
                let expires_at = super::absolute_deadline(deadline, wall, mono)?;
                let op = Operation::VectorDelta {
                    key: Bytes(key),
                    op: 3,
                    member: Bytes(member),
                    vector: Bytes(&[]),
                    attr: Some(Bytes(attr)),
                    expires_at,
                    no_evict,
                };
                self.append(&[op])
            },
            |_| self.journal.fence(),
        )?;
        self.healthy()?;
        Ok(res)
    }

    fn vec_vgetattr(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<u8>>>> {
        self.read_vector(|store| store.vec_vgetattr(key, member))
    }
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>> {
        self.read_vector(|store| store.vec_vemb(key, member))
    }
    fn vec_vemb_raw(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<crate::native::VectorRaw>>> {
        self.read_vector(|store| store.vec_vemb_raw(key, member))
    }
    fn vec_vlinks(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<crate::native::VectorNeighbors>>> {
        self.read_vector(|store| store.vec_vlinks(key, member))
    }
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.read_vector(|store| store.vec_vrange(key, start, end, count))
    }
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.read_vector(|store| store.vec_vrandmember(key, count))
    }
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        self.read_vector(|store| store.vec_vismember(key, member))
    }
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<crate::native::VectorInfo>> {
        self.read_vector(|store| store.vec_vinfo(key))
    }
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>> {
        self.read_vector(|store| store.vec_vcard(key))
    }
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>> {
        self.read_vector(|store| store.vec_vdim(key))
    }
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: crate::native::VectorQuery<'_>,
        opt: &crate::native::VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<crate::native::VectorHit>>>> {
        self.read_vector(|store| store.vec_vsearch(key, query, opt))
    }
}

impl<const SYNC: bool> crate::native::SetBackend for PersistentStore<SYNC> {
    #[cfg(feature = "vector")]
    fn vector_backend(&self) -> Option<&dyn crate::native::vector::DiskAnnBackend> {
        Some(self)
    }
    fn edit_sequence(
        &self,
        key: &[u8],
        edit: crate::native::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        if let Err(e) = self.healthy() {
            return Some(Err(e));
        }
        self.inner.edit_sequence_index(
            key,
            self.fixed_deadline_mapping(),
            Some(&|| self.healthy()),
            edit,
            |ops, before, after, at, protect| {
                self.healthy()?;
                self.append(&[self.sequence_operation(key, ops, before, after, at, protect)?])
            },
        )
    }
    fn edit_scores(
        &self,
        key: &[u8],
        edit: &mut crate::native::ScoreEdit<'_>,
    ) -> Option<io::Result<()>> {
        if let Err(e) = self.healthy() {
            return Some(Err(e));
        }
        self.inner.edit_zset_index(
            key,
            self.fixed_deadline_mapping(),
            &mut |v, at| {
                self.healthy()?;
                edit(v, at)
            },
            |ops, before, after, at, protect| {
                self.healthy()?;
                self.append(&[self.score_operation(key, ops, before, after, at, protect)?])
            },
        )
    }
    fn read_hash(
        &self,
        key: &[u8],
        read: &mut dyn FnMut(crate::native::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        self.inner.read_hash_index(key, |h| {
            self.healthy()?;
            read(h);
            Ok(())
        })
    }
    fn edit_hash(
        &self,
        key: &[u8],
        edit: &mut crate::native::HashEdit<'_>,
    ) -> Option<io::Result<()>> {
        if let Err(e) = self.healthy() {
            return Some(Err(e));
        }
        self.inner
            .edit_hash_index::<true>(
                key,
                self.fixed_deadline_mapping(),
                &mut |h, at| {
                    self.healthy()?;
                    edit(h, at)
                },
                |effects, before, after, at, protect| {
                    self.append_hash(key, effects, before, after, at, protect)
                },
                #[cfg(feature = "search")]
                |edit| {
                    self.inner.edit_document(
                        key,
                        self.fixed_deadline_mapping(),
                        edit,
                        || crate::native::NativeBackend::native_time_millis(self),
                        |read, edits| {
                            self.healthy()?;
                            self.append_transaction_edits(
                                edits.iter().map(|(k, e)| {
                                    ((k.as_slice(), e.scope_predecessor(read, k)), e)
                                }),
                            )
                        },
                    )
                },
            )
            .map(|r| r.and_then(|()| self.healthy()))
    }
    fn stages_deadlines(&self) -> bool {
        self.fixed_deadline_mapping()
    }
    fn stage_set(
        &self,
        plan: crate::native::SetPlan<'_>,
        run: &mut crate::native::SetRun<'_>,
    ) -> Option<io::Result<()>> {
        let physical = plan.physical;
        self.inner.stage_members(
            plan,
            self.fixed_deadline_mapping(),
            || self.journal.fence(),
            &mut |view, rows| {
                self.healthy()?;
                run(view, rows)
            },
            |original, bytes| {
                self.healthy()?;
                self.append_transaction_edits(
                    physical
                        .iter()
                        .copied()
                        .zip(original.iter().copied())
                        .zip(bytes),
                )
            },
        )
    }
    fn intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        visit: Option<crate::native::SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>> {
        self.healthy()?;
        self.inner
            .resident_intersection(keys, limit, || self.healthy(), visit)
    }
    fn pop_resident(
        &self,
        key: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>> {
        if let Err(e) = self.healthy() {
            return Some(Err(e));
        }
        let mut commit = |ops: &[MemberEdit], at| self.append_members(key, ops, at);
        self.inner
            .edit_set_index(
                key,
                &[],
                false,
                Some((self.fixed_deadline_mapping(), &mut commit)),
                false,
                Some((random, out)),
            )
            .map(|r| r.and_then(|n| self.healthy().map(|()| n)))
    }
    fn visit_resident(
        &self,
        key: &[u8],
        visit: &mut dyn FnMut(crate::native::SetView),
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner
            .visit_set_index(key, |s| self.healthy().map(|()| visit(s)))
            .transpose()?;
        Ok(())
    }
    fn change_set_index(&self, key: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>> {
        if let Err(e) = self.healthy() {
            return Some(Err(e));
        }
        let mut commit = |ops: &[MemberEdit], at| self.append_members(key, ops, at);
        self.inner
            .edit_set_index(
                key,
                xs,
                add,
                Some((self.fixed_deadline_mapping(), &mut commit)),
                false,
                None,
            )
            .map(|r| r.and_then(|n| self.healthy().map(|()| n)))
    }
}

// Only canonical Set images can be replaced by logical effects. Raw byte
// updates (including unrecognized encodings) must round-trip byte for byte.
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn set_delta<'a>(
        &self,
        old: Option<crate::EntryRef<'a, [u8]>>,
        op: &super::WalOp<'a>,
        at: Option<std::time::Instant>,
    ) -> Option<super::WalOp<'a>> {
        let Operation::Put {
            key,
            value,
            expires_at,
            no_evict,
        } = *op
        else {
            return None;
        };
        if matches!(value.0, [crate::native::ESC, b'h' | b'H' | b'e' | b'E', ..]) {
            return self.hash_delta(old, op, at);
        }
        if matches!(value.0, [crate::native::ESC, b'z', ..]) {
            return self.score_delta(old, op, at);
        }
        if !matches!(value.0, [crate::native::ESC, b's' | b'S' | b'u' | b'U', ..]) {
            return None;
        }
        let after = crate::native::set_expirations(Some(value.0)).ok()?;
        let crate::Change::Put {
            value: canonical, ..
        } = crate::native::encode_set_expirations(&after).ok()?
        else {
            return None;
        };
        if canonical != value.0 {
            return None;
        }
        let before = old
            .filter(|r| r.expires_at == at && (at.is_none() || self.fixed_deadline_mapping()))
            .and_then(|r| {
                crate::native::set_expirations(Some(r.value))
                    .ok()
                    .map(|m| (r.value.len(), m))
            });
        let (prior, base) =
            before.map_or_else(|| (None, Default::default()), |(n, b)| (Some(n), b));
        let mut edits = Vec::new();
        for (&name, &stamp) in &after {
            if base.get(name) != Some(&stamp) {
                edits.push((Bytes(name), Some(stamp)));
            }
        }
        for &name in base.keys() {
            if !after.contains_key(name) {
                edits.push((Bytes(name), None));
            }
        }
        Some(Operation::SetDelta {
            key,
            prior,
            len: value.0.len(),
            edits,
            expires_at,
            no_evict,
        })
    }
}
pub(super) fn apply_delta(
    table: &mut ByteStore,
    key: &[u8],
    prior: Option<usize>,
    len: usize,
    edits: &[(&[u8], Option<u64>)],
    deadline: Option<std::time::Instant>,
    no_evict: bool,
) -> io::Result<()> {
    if let Some(before) = prior
        && table.restore_set_delta(key, before, deadline, edits, len, no_evict)?
    {
        return Ok(());
    }
    let value = table.with_set_predecessor(key, prior, deadline, |old| {
        let mut members = crate::native::set_expirations(old)?;
        for &(name, stamp) in edits {
            match stamp {
                Some(ms) => {
                    if members.insert(name, ms) == Some(ms) {
                        return Err(invalid("unchanged set member"));
                    }
                }
                None => {
                    if members.remove(name).is_none() {
                        return Err(invalid("absent set member"));
                    }
                }
            }
        }
        let crate::Change::Put { value, .. } = crate::native::encode_set_expirations(&members)?
        else {
            return Err(invalid("empty set delta"));
        };
        if value.len() != len {
            return Err(invalid("set delta length mismatch"));
        }
        Ok(value)
    })?;
    table.restore(key, Some(&value), deadline);
    table.restore_no_evict(key, no_evict)
}
