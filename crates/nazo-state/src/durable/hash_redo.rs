//! Logical terminal effects. Replay does not run command parsing, arithmetic,
//! NX/XX decisions, or resolve a relative field deadline a second time.
use super::{
    ByteStore, Bytes, Deserialize, Instant, Operation, PersistentStore, Serialize, WalOp,
    absolute_deadline, invalid, io,
};
use crate::native::{FieldEdits, FieldState, ordered::Writer, visit_hash_fields};

type Pair<'a> = (&'a [u8], &'a [u8], u64);

// Compact rows and the initial image are already in field order. Keep that
// order for a linear diff and rebuild, without allocating a tree per frame.
fn pairs(raw: &[u8]) -> io::Result<smallvec::SmallVec<[Pair<'_>; 16]>> {
    let mut row = smallvec::SmallVec::new();
    visit_hash_fields(raw, 0, |k, v, t| {
        if row.last().is_some_and(|last: &Pair<'_>| last.0 >= k) {
            return Err(invalid("unordered hash fields"));
        }
        row.push((k, v, t.unwrap_or(0)));
        Ok(())
    })?;
    Ok(row)
}
fn encode(row: &[Pair<'_>]) -> io::Result<Vec<u8>> {
    if row.is_empty() {
        return Err(invalid("empty hash delta"));
    }
    let timed = row.iter().any(|p| p.2 != 0);
    let bytes = row
        .iter()
        .map(|(k, v, _)| k.len() + v.len() + if timed { 20 } else { 9 })
        .sum();
    let mut w = Writer::new(if timed { b'e' } else { b'h' }, row.len(), bytes)?;
    for &(k, v, t) in row {
        if timed {
            w.push([k, v, &t.to_le_bytes()])?
        } else {
            w.push([k, v])?
        }
    }
    let crate::Change::Put { value, .. } = w.finish() else {
        unreachable!()
    };
    Ok(value)
}
#[derive(Serialize, Deserialize)]
pub(super) enum ResultField<V> {
    Set(V, u64),
    Delete,
    ExpireAt(u64),
}
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn append_hash(
        &self,
        key: &[u8],
        effects: &FieldEdits,
        before: usize,
        after: usize,
        at: Option<Instant>,
        protect: bool,
    ) -> io::Result<()> {
        self.healthy()?;
        self.append(&[self.hash_operation(key, effects, before, after, at, protect)?])
    }
    pub(super) fn hash_operation<'a>(
        &self,
        key: &'a [u8],
        effects: &'a FieldEdits,
        before: usize,
        after: usize,
        at: Option<Instant>,
        protect: bool,
    ) -> io::Result<WalOp<'a>> {
        let key = Bytes(key);
        let expires_at = if let Some(at) = at {
            let (wall, mono) = self.times()?;
            if at <= mono {
                return Ok(Operation::Delete { key });
            }
            absolute_deadline(Some(at), wall, mono)?
        } else {
            None
        };
        if after == 0 {
            return Ok(Operation::Delete { key });
        }
        let edits = effects
            .iter()
            .map(|(k, v)| {
                (
                    Bytes(k),
                    match v {
                        FieldState::Value(v, t) => ResultField::Set(Bytes(v), *t),
                        FieldState::Absent => ResultField::Delete,
                        FieldState::Expiration(t) => ResultField::ExpireAt(*t),
                    },
                )
            })
            .collect();
        Ok(Operation::HashDelta {
            key,
            prior: Some(before),
            len: after,
            edits,
            expires_at,
            no_evict: protect,
        })
    }
    pub(super) fn hash_delta<'a>(
        &self,
        old: Option<crate::EntryRef<'a, [u8]>>,
        op: &WalOp<'a>,
        at: Option<Instant>,
    ) -> Option<WalOp<'a>> {
        let Operation::Put {
            key,
            value,
            expires_at,
            no_evict,
        } = *op
        else {
            return None;
        };
        let after = pairs(value.0).ok()?;
        // Compact rows have no padding or index. A timed row is
        // canonical only while at least one deadline remains.
        let compact = value.0[1] == b'h'
            || (value.0[1] == b'e'
                && crate::native::ordered::index_size(after.len()) == 0
                && after.iter().any(|p| p.2 != 0));
        if after.is_empty() || (!compact && encode(&after).ok()? != value.0) {
            return None;
        }
        let (prior, base) = old
            .filter(|r| r.expires_at == at && (at.is_none() || self.fixed_deadline_mapping()))
            .and_then(|r| Some((Some(r.value.len()), pairs(r.value).ok()?)))
            .unwrap_or_default();
        let mut edits = Vec::new();
        let mut old = base.into_iter().peekable();
        for (k, v, t) in after {
            while let Some((removed, _, _)) = old.next_if(|p| p.0 < k) {
                edits.push((Bytes(removed), ResultField::Delete));
            }
            let op = match old.next_if(|p| p.0 == k) {
                Some((_, same, at)) if same == v && at == t => continue,
                Some((_, same, _)) if same == v => ResultField::ExpireAt(t),
                _ => ResultField::Set(Bytes(v), t),
            };
            edits.push((Bytes(k), op));
        }
        edits.extend(old.map(|p| (Bytes(p.0), ResultField::Delete)));
        Some(Operation::HashDelta {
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
    edits: &[(&[u8], ResultField<&[u8]>)],
    at: Option<Instant>,
    no_evict: bool,
) -> io::Result<()> {
    if let Some(n) = prior {
        let ops = edits
            .iter()
            .map(|(k, op)| {
                (
                    k.to_vec(),
                    match op {
                        ResultField::Set(v, t) => FieldState::Value(v.to_vec(), *t),
                        ResultField::Delete => FieldState::Absent,
                        ResultField::ExpireAt(t) => FieldState::Expiration(*t),
                    },
                )
            })
            .collect();
        if table.restore_hash_fields(key, n, at, &ops, len, no_evict)? {
            return Ok(());
        }
    }
    let data = table.with_set_predecessor(key, prior, at, |old| {
        let mut base = old.map(pairs).transpose()?.unwrap_or_default();
        let mut last = None;
        if prior.is_some() && edits.len() > 1 {
            let mut seen = std::collections::BTreeSet::new();
            if edits.iter().any(|(k, _)| !seen.insert(*k)) {
                return Err(invalid("duplicate hash effects"));
            }
        }
        for &(k, ref op) in edits {
            if prior.is_none() && last.is_some_and(|p| p >= k) {
                return Err(invalid("unordered hash effects"));
            }
            last = Some(k);
            let pos = if base.last().is_none_or(|p| p.0 < k) {
                Err(base.len())
            } else {
                base.binary_search_by_key(&k, |p| p.0)
            };
            match (op, pos) {
                (ResultField::Set(v, t), Ok(i)) => base[i] = (k, v, *t),
                (ResultField::Set(v, t), Err(i)) => base.insert(i, (k, v, *t)),
                (ResultField::Delete, Ok(i)) => {
                    base.remove(i);
                }
                (ResultField::ExpireAt(t), Ok(i)) => base[i].2 = *t,
                _ => return Err(invalid("missing hash effect target")),
            }
        }
        let value = encode(&base)?;
        if value.len() != len {
            return Err(invalid("hash effect length"));
        }
        Ok(value)
    })?;
    table.restore(key, Some(&data), at);
    table.restore_no_evict(key, no_evict)
}
