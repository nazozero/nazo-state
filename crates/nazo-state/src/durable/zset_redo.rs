//! Terminal scores are stored by bit pattern. Neither ZINCRBY arithmetic
//! nor selection of a rank for ZPOP is repeated during recovery.
use super::{
    ByteStore, Bytes, Change, Instant, Operation, PersistentStore, WalOp, absolute_deadline,
    invalid, io,
};
use crate::native::sorted_set::compact_scores;
use crate::native::{encode_sorted_set, sorted_set_members};
fn canonical(raw: &[u8]) -> Option<std::collections::BTreeMap<&[u8], f64>> {
    let m = sorted_set_members(Some(raw), false).ok()?;
    if m.values().any(|s| s.to_bits() == (-0.0f64).to_bits()) {
        return None;
    }
    let Change::Put { value, .. } = encode_sorted_set(m.clone()).ok()? else {
        return None;
    };
    (value == raw).then_some(m)
}
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn score_operation<'a>(
        &self,
        key: &'a [u8],
        effects: &'a [(Vec<u8>, Option<f64>)],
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
            .map(|(k, s)| (Bytes(k), s.map(f64::to_bits)))
            .collect();
        Ok(Operation::ScoreDelta {
            key,
            prior: Some(before),
            len: after,
            edits,
            expires_at,
            no_evict: protect,
        })
    }
    pub(super) fn score_delta<'a>(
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
        if old.is_none()
            && let Some(index) = crate::native::sorted_set::index::validated(value.0)
        {
            let mut edits = Vec::with_capacity(index.count());
            for i in 0..index.count() {
                let (k, score) = index.row(i).ok()?;
                edits.push((Bytes(k), Some(score.to_bits())));
            }
            return Some(Operation::ScoreDelta {
                key,
                prior: None,
                len: value.0.len(),
                edits,
                expires_at,
                no_evict,
            });
        }
        let rows =
            |raw| compact_scores(raw).or_else(|| Some(canonical(raw)?.into_iter().collect()));
        let after = rows(value.0)?;
        let (prior, base) = old
            .filter(|v| v.expires_at == at && (at.is_none() || self.fixed_deadline_mapping()))
            .and_then(|v| Some((Some(v.value.len()), rows(v.value)?)))
            .unwrap_or_default();
        let mut edits = Vec::new();
        let mut old = base.iter().copied().peekable();
        for &(k, s) in &after {
            while let Some((removed, _)) = old.next_if(|p| p.0 < k) {
                edits.push((Bytes(removed), None));
            }
            if old
                .next_if(|p| p.0 == k)
                .is_none_or(|(_, score)| score != s)
            {
                edits.push((Bytes(k), Some(s.to_bits())));
            }
        }
        edits.extend(old.map(|(k, _)| (Bytes(k), None)));
        Some(Operation::ScoreDelta {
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
    at: Option<Instant>,
    no_evict: bool,
) -> io::Result<()> {
    if let Some(n) = prior {
        let ops = edits
            .iter()
            .map(|(k, v)| (k.to_vec(), v.map(f64::from_bits)))
            .collect();
        if table.restore_scores(key, n, at, &ops, len, no_evict)? {
            return Ok(());
        }
    }
    let data = table.with_set_predecessor(key, prior, at, |old| {
        let mut m = if let Some(v) = old {
            canonical(v).ok_or_else(|| invalid("invalid sorted set predecessor"))?
        } else {
            Default::default()
        };
        let mut seen = std::collections::BTreeSet::new();
        for &(k, v) in edits {
            if !seen.insert(k) {
                return Err(invalid("duplicate score effect"));
            }
            if let Some(bits) = v {
                let s = f64::from_bits(bits);
                if s.is_nan() || bits == (-0.0f64).to_bits() {
                    return Err(invalid("invalid score"));
                }
                m.insert(k, s);
            } else if m.remove(k).is_none() {
                return Err(invalid("missing member"));
            }
        }
        let Change::Put { value, .. } = encode_sorted_set(m)? else {
            return Err(invalid("empty score effect"));
        };
        if value.len() != len {
            return Err(invalid("score result length"));
        }
        Ok(value)
    })?;
    table.restore(key, Some(&data), at);
    table.restore_no_evict(key, no_evict)
}
