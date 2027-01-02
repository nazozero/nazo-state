//! Encode and replay Set membership changes against canonical byte images.
use super::wire::{Deadline, can_reuse_preimage, write_deadline};
use super::{Bytes, Instant, Operation, PersistentStore, invalid};
use crate::{ByteStore, byte_memory::MemberEdit};
use std::io;

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn append_members(
        &self,
        key: &[u8],
        delta: &[MemberEdit<'_>],
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        let Deadline::Live(expires_at) = write_deadline(deadline, || self.times())? else {
            return self.append(&[Operation::Delete { key: Bytes(key) }]);
        };
        let records: smallvec::SmallVec<[_; 1]> = delta
            .iter()
            .map(|op| super::wire::member(key, op, expires_at))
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
    let mut verify = |ops: &[MemberEdit], _: Option<Instant>| {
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

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn set_delta<'a>(
        &self,
        old: Option<crate::EntryRef<'a, [u8]>>,
        key: Bytes<'a>,
        value: Bytes<'a>,
        expires_at: Option<super::WireStamp>,
        no_evict: bool,
        at: Option<Instant>,
    ) -> Option<super::WalOp<'a>> {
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
            .filter(|r| can_reuse_preimage(r.expires_at, at, self.fixed_deadline_mapping()))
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
    deadline: Option<Instant>,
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
    table.restore(key, Some(&value), deadline, no_evict);
    Ok(())
}
