//! A rule and its destination live in the same datastore transaction. The
//! destination carries the open bucket separately so ordinary reads see only
//! completed buckets. Both parts survive checkpointing and WAL replay.
use super::{
    aggregate::{aggregate_samples, weighted_average},
    *,
};
use crate::{EntryRef, TransactionEdit};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub struct Rule<'a> {
    pub dest: &'a [u8],
    pub aggregation: &'a [u8],
    pub width: u64,
    pub align: u64,
    /// Samples already present when the rule is installed are not ingested.
    pub first: u64,
}
impl Rule<'_> {
    fn bucket(&self, ts: u64) -> u64 {
        let shift = i128::from(self.align);
        let width = i128::from(self.width);
        (shift + (i128::from(ts) - shift).div_euclid(width) * width).max(0) as u64
    }
    fn end(&self, bucket: u64) -> u64 {
        let phase = self.align % self.width;
        if bucket == 0 && phase != 0 {
            phase
        } else {
            bucket.saturating_add(self.width)
        }
    }
    fn result(self, rows: &[Sample], bucket: u64, since: u64) -> Option<Sample> {
        let end = self.end(bucket);
        let i = rows.partition_point(|s| s.0 < bucket.max(since));
        let j = rows.partition_point(|s| s.0 < end);
        if i >= j {
            return None;
        }
        let part = &rows[i..j];
        let nans = part.iter().filter(|s| s.1.is_nan()).count();
        let n = part.len() - nans;
        let val = match self.aggregation {
            b"countall" => part.len() as f64,
            b"countnan" => nans as f64,
            _ if n == 0 => return None,
            b"count" => n as f64,
            b"twa" => weighted_average(rows, i, j, bucket.max(since), end),
            op => aggregate_samples(op, part),
        };
        Some((bucket, val))
    }
}

#[derive(Clone, Copy)]
pub(super) enum SampleEdit {
    Add(u64),
    Delete(u64, u64),
}
enum Edit<R> {
    Applied(R),
    Discover(Vec<Vec<u8>>),
}
fn keep_ttl(entry: Option<EntryRef<'_, [u8]>>, data: Vec<u8>) -> TransactionEdit {
    Change::Put {
        value: data,
        expires_at: entry.and_then(|e| e.expires_at),
    }
    .into()
}

fn update_destination(
    rule: Rule<'_>,
    old_last: Option<Sample>,
    rows: &[Sample],
    edit: SampleEdit,
    dst: &mut TimeSeries<'_>,
) -> io::Result<Vec<u8>> {
    let mut sealed = dst.samples().collect::<io::Result<Vec<_>>>()?;
    let mut recompute = BTreeSet::new();
    let mut latest = dst.meta.latest;
    match edit {
        SampleEdit::Add(t) => {
            let bucket = rule.bucket(t);
            if old_last.is_none_or(|s| t > s.0) {
                if let Some(prev) = latest.filter(|s| s.0 != bucket) {
                    let finished = if rule.aggregation == b"twa" {
                        rule.result(rows, prev.0, rule.first)
                    } else {
                        Some(prev)
                    };
                    if rule.aggregation == b"countnan" && prev.1 == 0. {
                        set_bucket(&mut sealed, prev.0, None);
                    } else {
                        set_bucket(&mut sealed, prev.0, finished);
                    }
                }
                latest = rule.result(rows, bucket, rule.first);
            } else if latest.is_some_and(|s| s.0 == bucket)
                || old_last.is_none_or(|s| rule.bucket(s.0) == bucket)
            {
                latest = rule.result(rows, bucket, 0);
            } else {
                recompute.insert(bucket);
            }
        }
        SampleEdit::Delete(lo, hi) if lo <= hi => {
            let (a, b) = (rule.bucket(lo), rule.bucket(hi));
            for &(t, _) in &sealed {
                if t >= a && t <= b && rule.bucket(t) == t {
                    recompute.insert(t);
                }
            }
            if let Some((t, _)) = latest
                && (a..=b).contains(&t)
            {
                latest = rule.result(rows, t, 0);
            }
        }
        _ => {}
    }
    for t in recompute {
        set_bucket(&mut sealed, t, rule.result(rows, t, 0));
    }
    dst.meta.latest = latest;
    dst.store(&sealed)
}
fn set_bucket(samples: &mut Vec<Sample>, bucket: u64, value: Option<Sample>) {
    match (samples.binary_search_by_key(&bucket, |s| s.0), value) {
        (Ok(i), Some(row)) => samples[i] = row,
        (Err(i), Some(row)) => samples.insert(i, row),
        (Ok(i), None) => {
            samples.remove(i);
        }
        (Err(_), None) => {}
    }
}
fn reconcile<'a>(
    view: &mut TimeSeries<'_>,
    key: &[u8],
    keys: &[&[u8]],
    values: &[Option<&'a [u8]>],
) -> io::Result<()> {
    let get = |name: &[u8]| -> io::Result<Option<TimeSeries<'a>>> {
        let Some(i) = keys.iter().position(|k| *k == name) else {
            return Ok(None);
        };
        values[i]
            .filter(|v| v.starts_with(&[super::super::ESC, TAG]))
            .map(TimeSeries::open)
            .transpose()
    };
    if let Some(source) = view.meta.source
        && get(source)?.is_none_or(|v| !v.meta.rules.iter().any(|r| r.dest == key))
    {
        view.meta.source = None;
        view.meta.latest = None;
    }
    for rule in std::mem::take(&mut view.meta.rules) {
        if get(rule.dest)?.is_some_and(|v| v.meta.source == Some(key)) {
            view.meta.rules.push(rule);
        }
    }
    Ok(())
}

impl<B: NativeBackend> Native<B> {
    /// Read options, samples and both sides of each compaction relationship
    /// at one instant, including immediately after an independent DEL or expiry.
    pub fn ts_read<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(TimeSeries<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        let mut read = Some(read);
        let mut extra = Vec::<Vec<u8>>::new();
        loop {
            let mut keys = vec![key];
            keys.extend(extra.iter().map(Vec::as_slice));
            let mut visit = |values: &[Option<&[u8]>]| -> io::Result<Edit<R>> {
                let value = values[0].ok_or_else(|| invalid(NO_KEY))?;
                let mut view = TimeSeries::open(value)?;
                let more: Vec<_> = view
                    .meta
                    .rules
                    .iter()
                    .map(|r| r.dest)
                    .chain(view.meta.source)
                    .filter(|k| !keys.contains(k))
                    .map(<[u8]>::to_vec)
                    .collect();
                if !more.is_empty() {
                    return Ok(Edit::Discover(more));
                }
                reconcile(&mut view, key, &keys, values)?;
                (read.take().expect("single visit"))(view).map(Edit::Applied)
            };
            let result = if extra.is_empty() {
                self.0.native_read(key, |v| visit(&[v]))??
            } else {
                self.0.native_read_many(&keys, visit)??
            };
            match result {
                Edit::Applied(r) => return Ok(r),
                Edit::Discover(keys) => extra.extend(keys),
            }
        }
    }
    pub fn ts_rule(
        &self,
        source: &[u8],
        dest: &[u8],
        create: Option<(&[u8], u64, u64)>,
    ) -> io::Result<()> {
        if source == dest {
            return Err(invalid(
                "ERR TSDB: the source key and destination key should be different",
            ));
        }
        if create.is_some_and(|(_, w, _)| w == 0) {
            return Err(invalid(
                "ERR TSDB: bucketDuration must be greater than zero",
            ));
        }
        if create.is_some_and(|(op, _, _)| {
            !matches!(
                op,
                b"avg"
                    | b"sum"
                    | b"min"
                    | b"max"
                    | b"range"
                    | b"first"
                    | b"last"
                    | b"count"
                    | b"countall"
                    | b"countnan"
                    | b"var.p"
                    | b"var.s"
                    | b"std.p"
                    | b"std.s"
                    | b"twa"
            )
        }) {
            return Err(invalid("ERR TSDB: Unknown aggregation type"));
        }
        let mut extra = Vec::<Vec<u8>>::new();
        loop {
            let mut keys = vec![source, dest];
            keys.extend(extra.iter().map(Vec::as_slice));
            let missing = self.0.native_transaction(&keys, |entries| {
                let values: Vec<_> = entries.iter().map(|v| v.map(|e| e.value)).collect();
                let mut missing = Vec::new();
                for value in values[..2].iter().flatten() {
                    for peer in TimeSeries::related(value)? {
                        if !keys.contains(&peer) && !missing.iter().any(|k: &Vec<u8>| k == peer) {
                            missing.push(peer.to_vec());
                        }
                    }
                }
                let mut edits: Vec<TransactionEdit> =
                    (0..keys.len()).map(|_| Change::Keep.into()).collect();
                if !missing.is_empty() {
                    return Ok((edits, missing));
                }
                let mut src = TimeSeries::open(entries[0].ok_or_else(|| invalid(NO_KEY))?.value)?;
                reconcile(&mut src, source, &keys, &values)?;
                if create.is_none() && !src.meta.rules.iter().any(|r| r.dest == dest) {
                    return Err(invalid("ERR TSDB: compaction rule does not exist"));
                }
                let mut dst = TimeSeries::open(entries[1].ok_or_else(|| invalid(NO_KEY))?.value)?;
                reconcile(&mut dst, dest, &keys, &values)?;
                if let Some((op, width, align)) = create {
                    if src.meta.source.is_some() {
                        return Err(invalid(
                            "ERR TSDB: the source key already has a source rule",
                        ));
                    }
                    if dst.meta.source.is_some() {
                        return Err(invalid(
                            "ERR TSDB: the destination key already has a src rule",
                        ));
                    }
                    if !dst.meta.rules.is_empty() {
                        return Err(invalid(
                            "ERR TSDB: the destination key already has a dst rule",
                        ));
                    }
                    src.meta.rules.retain(|r| r.dest != dest);
                    src.meta.rules.push(Rule {
                        dest,
                        aggregation: op,
                        width,
                        align,
                        first: src.last.map_or(0, |s| s.0.saturating_add(1)),
                    });
                    dst.meta.source = Some(source);
                } else {
                    src.meta.rules.retain(|r| r.dest != dest);
                    dst.meta.source = None;
                    dst.meta.latest = None;
                }
                edits[0] = keep_ttl(entries[0], src.with_payload()?);
                edits[1] = keep_ttl(entries[1], dst.with_payload()?);
                Ok((edits, missing))
            })?;
            if missing.is_empty() {
                return Ok(());
            }
            extra.extend(missing);
        }
    }
    pub(super) fn ts_edit<R>(
        &self,
        key: &[u8],
        edit: SampleEdit,
        apply: impl Fn(Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, R)>,
    ) -> io::Result<R> {
        let affected = |v: Option<&[u8]>| -> io::Result<Vec<Vec<u8>>> {
            let Some(data) = v else { return Ok(Vec::new()) };
            Ok(TimeSeries::destinations(data)?
                .map(<[u8]>::to_vec)
                .collect())
        };
        let mut progress = self.edit(key, |v| {
            let dests = affected(v)?;
            if dests.is_empty() {
                let (ch, r) = apply(v)?;
                Ok((ch, Edit::Applied(r)))
            } else {
                Ok((Change::Keep, Edit::Discover(dests)))
            }
        })?;
        loop {
            let dests = match progress {
                Edit::Applied(r) => return Ok(r),
                Edit::Discover(d) => d,
            };
            let mut keys = vec![key];
            keys.extend(dests.iter().map(Vec::as_slice));
            progress = self.0.native_transaction(&keys, |old| {
                let original = old[0].map(|e| e.value);
                let destinations = affected(original)?;
                let mut changes: Vec<TransactionEdit> =
                    (0..keys.len()).map(|_| Change::Keep.into()).collect();
                if destinations != dests {
                    return Ok((changes, Edit::Discover(destinations)));
                }
                let (ch, result) = apply(original)?;
                if let Change::Put { value, .. } = ch {
                    let source = TimeSeries::open(&value)?;
                    let samples = source.samples().collect::<io::Result<Vec<_>>>()?;
                    let prev = original
                        .map(TimeSeries::open)
                        .transpose()?
                        .and_then(|s| s.last);
                    for (i, rule) in source.meta.rules.iter().enumerate() {
                        let Some(original) =
                            old[i + 1].filter(|e| e.value.starts_with(&[super::super::ESC, TAG]))
                        else {
                            continue;
                        };
                        let mut dst = TimeSeries::open(original.value)?;
                        if dst.meta.source != Some(key) {
                            continue;
                        }
                        let updated = update_destination(*rule, prev, &samples, edit, &mut dst)?;
                        changes[i + 1] = keep_ttl(Some(original), updated);
                    }
                    changes[0] = keep_ttl(old[0], value);
                }
                Ok((changes, Edit::Applied(result)))
            })?;
        }
    }
}
