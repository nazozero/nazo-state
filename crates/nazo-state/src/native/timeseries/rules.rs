//! A rule and its destination live in the same datastore transaction. The
//! destination carries the open bucket separately so ordinary reads see only
//! completed buckets. Both parts survive checkpointing and WAL replay.
use super::{
    Change, Context, NO_KEY, NOT_SERIES, Native, NativeBackend, OpenBucket, Sample, SeriesOptions,
    TAG, TimeSeries, corrupt, invalid, io,
};
use crate::{EntryRef, TransactionEdit};
use std::collections::BTreeSet;

enum Recompute {
    Range,
    Open,
    ThroughEnd,
}

#[derive(Clone, Copy)]
pub struct Rule<'a> {
    pub dest: &'a [u8],
    pub aggregation: &'a [u8],
    pub width: u64,
    pub align: u64,
    /// Samples already present when the rule is installed are not ingested.
    pub first: u64,
    pub state: OpenBucket,
}
impl Rule<'_> {
    pub(super) fn bucket(&self, ts: u64) -> u64 {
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
    pub fn latest(&self) -> Option<Sample> {
        self.state
            .start
            .map(|t| (t, self.state.context.value(self.aggregation)))
    }
    fn calculate(
        &self,
        rows: &[Sample],
        bucket: u64,
        cutoff: u64,
        mode: Recompute,
    ) -> io::Result<OpenBucket> {
        // A correction must see the same source window as incremental ingestion.
        // Exclude old rows before selecting either neighbour for TWA.
        let rows = &rows[rows.partition_point(|s| s.0 < self.first)..];
        let unbounded = matches!(mode, Recompute::ThroughEnd);
        let end = if unbounded { 0 } else { self.end(bucket) };
        let mut state = OpenBucket {
            start: None,
            valid: false,
            context: Context::new(self.aggregation)?,
        };
        state.context.set_bounds(bucket, end);
        let i = rows.partition_point(|s| s.0 < bucket.max(cutoff));
        let j = if unbounded {
            rows.len()
        } else {
            rows.partition_point(|s| s.0 < end)
        };
        if self.aggregation == b"twa" && i > 0 && rows[i - 1].0 >= cutoff {
            state.context.seed_previous(rows[i - 1]);
        }
        if i < j {
            // An open window may contain rows but no samples accepted by this
            // rule. Keep it open without sealing a spurious value. Completed
            // ranges retain Redis's direct aggregation (notably COUNTNAN).
            state.start = Some(bucket);
            for &sample in &rows[i..j] {
                if matches!(mode, Recompute::Range) || Context::accepts(self.aggregation, sample.1)
                {
                    state.context.append(self.aggregation, sample);
                    state.valid = true;
                }
            }
        }
        if self.aggregation == b"twa"
            && let Some(&sample) = rows.get(if unbounded {
                rows.partition_point(|s| s.0 < cutoff)
            } else {
                j
            })
        {
            state.context.finish_with_next(sample);
        }
        Ok(state)
    }
    fn result(&self, rows: &[Sample], bucket: u64, cutoff: u64) -> io::Result<Option<Sample>> {
        let state = self.calculate(rows, bucket, cutoff, Recompute::Range)?;
        Ok(state
            .valid
            .then(|| (bucket, state.context.value(self.aggregation))))
    }
}

#[derive(Clone, Copy)]
pub(super) enum SampleEdit {
    Add(u64),
    Delete(u64, u64),
}
impl SampleEdit {
    fn open<'a>(
        self,
        value: Option<&'a [u8]>,
        create: Option<&'a SeriesOptions>,
    ) -> io::Result<TimeSeries<'a>> {
        match (self, value) {
            (Self::Delete(..), value) => TimeSeries::open(value.ok_or_else(|| invalid(NO_KEY))?),
            (Self::Add(_), Some(value)) => TimeSeries::open(value).map_err(|e| match e.kind() {
                io::ErrorKind::InvalidInput => invalid(NOT_SERIES),
                _ => e,
            }),
            (Self::Add(_), None) => TimeSeries::empty(create.ok_or_else(|| invalid(NOT_SERIES))?),
        }
    }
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

// Dependency discovery extends a snapshot. Only newly locked keys count as
// logical reads when a previous attempt already observed the source.
fn observe_linked(entries: &[Option<EntryRef<'_, [u8]>>]) {
    for access in entries.iter().flatten().filter_map(|entry| entry.access) {
        access.observe();
    }
}

// A destination may have expired or been replaced independently of its source.
pub(super) fn destination<'a>(
    source: &[u8],
    entry: Option<EntryRef<'a, [u8]>>,
) -> io::Result<Option<TimeSeries<'a>>> {
    let Some(entry) = entry.filter(|e| e.value.starts_with(&[super::super::ESC, TAG])) else {
        return Ok(None);
    };
    let dst = TimeSeries::open(entry.value)?;
    Ok((dst.meta.source == Some(source)).then_some(dst))
}

fn update_destination(
    rule: &mut Rule<'_>,
    old_last: Option<Sample>,
    rows: &[Sample],
    cutoff: u64,
    edit: SampleEdit,
    dst: &mut TimeSeries<'_>,
) -> io::Result<Vec<u8>> {
    if matches!(edit, SampleEdit::Add(t) if t < rule.first)
        || matches!(edit, SampleEdit::Delete(_, hi) if hi < rule.first)
    {
        return dst.encode();
    }
    // Forward ingestion touches at most one sealed bucket. Only historical
    // corrections and deletion need the existing buckets for reconciliation.
    if let SampleEdit::Add(t) = edit
        && old_last.is_none_or(|s| t > s.0)
    {
        let bucket = rule.bucket(t);
        let incoming = *rows.last().filter(|s| s.0 == t).ok_or_else(corrupt)?;
        if let Some(previous) = rule.state.start.filter(|&start| bucket > start) {
            let had_valid = rule.state.valid;
            if had_valid {
                if Context::accepts(rule.aggregation, incoming.1) {
                    rule.state.context.finish_with_next(incoming);
                }
                dst.upsert((previous, rule.state.context.value(rule.aggregation)))?;
            }
            let seed = if had_valid {
                rule.state.context.previous()
            } else {
                None
            };
            rule.state.context.reset(rule.aggregation)?;
            rule.state.context.set_bounds(bucket, rule.end(bucket));
            if let Some(sample) = seed {
                rule.state.context.seed_previous(sample);
            }
            rule.state.valid = false;
            rule.state.start = Some(bucket);
        } else if rule.state.start.is_none() {
            rule.state.start = Some(bucket);
            rule.state.context.set_bounds(bucket, rule.end(bucket));
        }
        if Context::accepts(rule.aggregation, incoming.1) {
            rule.state.context.append(rule.aggregation, incoming);
            rule.state.valid = true;
        }
        dst.meta.latest = rule.latest();
        return dst.encode();
    }
    let mut recompute = BTreeSet::new();
    let mut sealed = dst.samples().collect::<io::Result<Vec<_>>>()?;
    match edit {
        SampleEdit::Add(t) => {
            let bucket = rule.bucket(t);
            if old_last.is_some_and(|s| bucket >= rule.bucket(s.0)) {
                // A correction can turn a skipped NaN into the first valid sample.
                // Keep the seal decision and LATEST on the same recomputed state.
                rule.state = rule.calculate(rows, bucket, cutoff, Recompute::Open)?;
            } else {
                recompute.insert(bucket);
            }
        }
        SampleEdit::Delete(lo, hi) if lo <= hi => {
            let (a, b) = (rule.bucket(lo), rule.bucket(hi));
            for &(t, _) in &sealed {
                if (a..=b).contains(&t) && rule.bucket(t) == t {
                    recompute.insert(t);
                }
            }
            if rule.state.start.is_some_and(|open| a < open) {
                // The boundary bucket can have been omitted by the streaming
                // predicate (notably COUNTNAN). Range recomputation may create
                // it before deletion promotes the preceding sealed bucket.
                set_bucket(&mut sealed, a, rule.result(rows, a, cutoff)?);
                recompute.remove(&a);
                if rule.state.start.is_some_and(|open| b < open) {
                    set_bucket(&mut sealed, b, rule.result(rows, b, cutoff)?);
                    recompute.remove(&b);
                }
            }
            if let Some(open) = rule.state.start.filter(|t| (a..=b).contains(t)) {
                // A deletion spanning the current bucket uses an inclusive
                // UINT64_MAX endpoint. Its wrapping successor is part of the
                // reference TWA result; model it with defined Rust arithmetic.
                let mode = if lo < open {
                    Recompute::ThroughEnd
                } else {
                    Recompute::Open
                };
                rule.state = rule.calculate(rows, open, cutoff, mode)?;
                if rule.state.start.is_none() {
                    // Deleting the current window turns the last completed
                    // source window back into the unfinished one.
                    let previous = sealed
                        .iter()
                        .rposition(|s| old_last.is_some_and(|last| s.0 < last.0));
                    let bucket = previous.map_or(0, |i| sealed.remove(i).0);
                    recompute.remove(&bucket);
                    rule.state =
                        rule.calculate(rows, rule.bucket(bucket), cutoff, Recompute::Range)?;
                }
            }
        }
        _ => {}
    }
    for bucket in recompute {
        set_bucket(&mut sealed, bucket, rule.result(rows, bucket, cutoff)?);
    }
    dst.meta.latest = rule.latest();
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
    if let Some(source) = view.meta.source {
        let source = get(source)?;
        let rule = source
            .as_ref()
            .and_then(|s| s.meta.rules.iter().find(|r| r.dest == key));
        view.meta.latest = rule.and_then(Rule::latest);
        if rule.is_none() {
            view.meta.source = None;
        }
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
                // Defer the first observation until we know whether a linked
                // read will already observe this key in its complete snapshot.
                let probe = crate::AccessNoTouch::enter();
                self.0.native_entry(key, |entry| {
                    drop(probe);
                    let result = visit(&[entry.map(|v| v.value)]);
                    if !matches!(result, Ok(Edit::Discover(_)))
                        && let Some(access) = entry.and_then(|v| v.access)
                    {
                        access.observe();
                    }
                    result
                })??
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
        let create = if let Some((op, width, align)) = create {
            let context =
                Context::new(op).map_err(|_| invalid("ERR TSDB: Unknown aggregation type"))?;
            Some((op, width, align, context))
        } else {
            None
        };
        let mut extra = Vec::<Vec<u8>>::new();
        let mut observed = 0;
        loop {
            let mut keys = vec![source, dest];
            keys.extend(extra.iter().map(Vec::as_slice));
            let retry = (observed != 0).then(crate::AccessNoTouch::enter);
            let missing = self.0.native_transaction(&keys, |entries| {
                if let Some(retry) = retry {
                    drop(retry);
                    observe_linked(&entries[observed..]);
                }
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
                if let Some((op, width, align, context)) = create {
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
                        state: OpenBucket {
                            start: None,
                            valid: false,
                            context,
                        },
                    });
                    dst.meta.source = Some(source);
                } else {
                    src.meta.rules.retain(|r| r.dest != dest);
                    dst.meta.source = None;
                    dst.meta.latest = None;
                }
                edits[0] = keep_ttl(entries[0], src.encode()?);
                edits[1] = keep_ttl(entries[1], dst.encode()?);
                Ok((edits, missing))
            })?;
            if missing.is_empty() {
                return Ok(());
            }
            observed = keys.len();
            extra.extend(missing);
        }
    }
    pub(super) fn ts_edit<R>(
        &self,
        key: &[u8],
        edit: SampleEdit,
        create: Option<&SeriesOptions>,
        apply: impl Fn(&mut TimeSeries<'_>, &[Option<EntryRef<'_, [u8]>>]) -> io::Result<(bool, R)>,
    ) -> io::Result<R> {
        let destinations =
            |source: &TimeSeries<'_>| source.meta.rules.iter().map(|r| r.dest.to_vec()).collect();
        let mut progress = self.edit(key, |v| {
            let mut source = edit.open(v, create)?;
            if !source.meta.rules.is_empty() {
                return Ok((Change::Keep, Edit::Discover(destinations(&source))));
            }
            let (changed, result) = apply(&mut source, &[])?;
            let change = if changed {
                Change::set(source.encode()?)
            } else {
                Change::Keep
            };
            Ok((change, Edit::Applied(result)))
        })?;
        loop {
            let dests = match progress {
                Edit::Applied(r) => return Ok(r),
                Edit::Discover(d) => d,
            };
            let mut keys = vec![key];
            keys.extend(dests.iter().map(Vec::as_slice));
            // The initial edit already observed the source. A destination
            // counts only once the locked rule set matches this attempt.
            let retry = crate::AccessNoTouch::enter();
            progress = self.0.native_transaction(&keys, |old| {
                drop(retry);
                let mut source = edit.open(old[0].map(|e| e.value), create)?;
                let mut changes: Vec<TransactionEdit> =
                    (0..keys.len()).map(|_| Change::Keep.into()).collect();
                if !source.meta.rules.iter().map(|r| r.dest).eq(keys[1..].iter().copied()) {
                    return Ok((changes, Edit::Discover(destinations(&source))));
                }
                observe_linked(&old[1..]);
                // The locked destinations now follow the source's rule order.
                let prev = source.last;
                let (changed, result) = apply(&mut source, &old[1..])?;
                if changed {
                    let collected;
                    let samples = if matches!(edit, SampleEdit::Add(t) if prev.is_none_or(|s| t > s.0)) {
                        source.last.as_slice()
                    } else {
                        collected = source.samples().collect::<io::Result<Vec<_>>>()?;
                        &collected
                    };
                    let cutoff = source.cutoff();
                    for (i, rule) in source.meta.rules.iter_mut().enumerate() {
                        let Some(mut dst) = destination(key, old[i + 1])? else {
                            continue;
                        };
                        let updated =
                            update_destination(rule, prev, samples, cutoff, edit, &mut dst)?;
                        changes[i + 1] = keep_ttl(old[i + 1], updated);
                    }
                    changes[0] = keep_ttl(old[0], source.encode()?);
                }
                Ok((changes, Edit::Applied(result)))
            })?;
        }
    }
}
