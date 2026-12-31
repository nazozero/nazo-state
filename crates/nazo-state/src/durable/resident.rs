//! Bind resident container edits to journal admission under the shard guard.
//! The redo modules own the corresponding on-disk effects and replay checks.
use super::PersistentStore;
use crate::byte_memory::MemberEdit;
use std::io;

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
                let op = Self::sequence_operation(key, ops, before, after, at, protect, || {
                    self.times()
                })?;
                self.append(&[op])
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
                let op =
                    Self::score_operation(key, ops, before, after, at, protect, || self.times())?;
                self.append(&[op])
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
                            self.append_scope_edits(read, edits)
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
