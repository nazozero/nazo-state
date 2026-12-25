//! A rule and its destination live in the same datastore transaction. The
//! destination carries the open bucket separately so ordinary reads see only
//! completed buckets. Both parts survive checkpointing and WAL replay.
use super::{
    Change, Context, NO_KEY, Native, NativeBackend, OpenBucket, Sample, TAG, TimeSeries, corrupt,
    invalid, io,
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
        unbounded: bool,
    ) -> io::Result<OpenBucket> {
        // Redis's range recomputation invokes the aggregation directly; its
        // streaming NaN predicate is not applied here. This distinction is
        // observable for COUNTNAN after a backfill or deletion.
        let end = if unbounded { 0 } else { self.end(bucket) };
        let mut state = OpenBucket {
            start: Some(bucket),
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
            for &sample in &rows[i..j] {
                state.context.append(self.aggregation, sample);
                state.valid = true;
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
        let state = self.calculate(rows, bucket, cutoff, false)?;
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
    rule: &mut Rule<'_>,
    old_last: Option<Sample>,
    rows: &[Sample],
    cutoff: u64,
    edit: SampleEdit,
    dst: &mut TimeSeries<'_>,
) -> io::Result<Vec<u8>> {
    let mut sealed = dst.samples().collect::<io::Result<Vec<_>>>()?;
    let mut recompute = BTreeSet::new();
    match edit {
        SampleEdit::Add(t) => {
            let bucket = rule.bucket(t);
            if old_last.is_none_or(|s| t > s.0) {
                let incoming = rows
                    .binary_search_by_key(&t, |s| s.0)
                    .ok()
                    .map(|i| rows[i])
                    .ok_or_else(corrupt)?;
                if let Some(previous) = rule.state.start.filter(|&start| bucket > start) {
                    let had_valid = rule.state.valid;
                    if had_valid {
                        if Context::accepts(rule.aggregation, incoming.1) {
                            rule.state.context.finish_with_next(incoming);
                        }
                        set_bucket(
                            &mut sealed,
                            previous,
                            Some((previous, rule.state.context.value(rule.aggregation))),
                        );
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
            } else if old_last.is_none_or(|s| bucket >= rule.bucket(s.0)) {
                rule.state.context = rule.calculate(rows, bucket, cutoff, false)?.context;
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
                let state = rule.calculate(rows, open, cutoff, lo < open)?;
                rule.state.context = state.context;
                if !state.valid {
                    // Deleting the current window turns the last completed
                    // source window back into the unfinished one.
                    let previous = sealed
                        .iter()
                        .rposition(|s| old_last.is_some_and(|last| s.0 < last.0));
                    let bucket = previous.map_or(0, |i| sealed.remove(i).0);
                    recompute.remove(&bucket);
                    let state = rule.calculate(rows, rule.bucket(bucket), cutoff, false)?;
                    rule.state.context = state.context;
                    rule.state.start = state.valid.then_some(rule.bucket(bucket));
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
fn open_linked<'a>(
    value: Option<&'a [u8]>,
    work: Option<&std::cell::Cell<usize>>,
) -> io::Result<Option<TimeSeries<'a>>> {
    value
        .filter(|v| v.starts_with(&[super::super::ESC, TAG]))
        .map(|v| TimeSeries::open_with_work(v, work))
        .transpose()
}

fn incoming_rule<'a>(
    value: Option<&'a [u8]>,
    key: &[u8],
    work: Option<&std::cell::Cell<usize>>,
) -> io::Result<Option<Rule<'a>>> {
    Ok(open_linked(value, work)?
        .and_then(|source| source.meta.rules.into_iter().find(|rule| rule.dest == key)))
}

fn reconcile(
    view: &mut TimeSeries<'_>,
    key: &[u8],
    keys: &[&[u8]],
    values: &[Option<&[u8]>],
    work: Option<&std::cell::Cell<usize>>,
) -> io::Result<()> {
    let get = |name: &[u8]| keys.iter().position(|k| *k == name).and_then(|i| values[i]);
    if let Some(source) = view.meta.source {
        let rule = incoming_rule(get(source), key, work)?;
        view.meta.latest = rule.as_ref().and_then(Rule::latest);
        if rule.is_none() {
            view.meta.source = None;
        }
    }
    for rule in std::mem::take(&mut view.meta.rules) {
        if open_linked(get(rule.dest), work)?.is_some_and(|v| v.meta.source == Some(key)) {
            view.meta.rules.push(rule);
        }
    }
    Ok(())
}

fn project_latest(
    key: &[u8],
    value: Option<&[u8]>,
    source: Option<(&[u8], Option<&[u8]>)>,
) -> io::Result<Result<Option<Sample>, Vec<u8>>> {
    let view = TimeSeries::open(value.ok_or_else(|| invalid(NO_KEY))?)?;
    let Some(incoming) = view.meta.source else {
        return Ok(Ok(view.last));
    };
    if let Some((checked, row)) = source
        && incoming == checked
    {
        let latest = incoming_rule(row, key, None)?
            .as_ref()
            .and_then(Rule::latest);
        return Ok(Ok(latest.or(view.last)));
    }
    Ok(Err(incoming.to_vec()))
}

impl<B: NativeBackend> Native<B> {
    /// Project the latest sample without traversing outgoing compaction rules.
    /// Reopen the destination with its source to verify the relationship in
    /// the same read, which may be a staged transaction rather than live rows.
    pub fn ts_latest_sample(&self, key: &[u8]) -> io::Result<Option<Sample>> {
        let mut result = self
            .0
            .native_read(key, |row| project_latest(key, row, None))??;
        loop {
            match result {
                Ok(sample) => return Ok(sample),
                Err(source) => {
                    result = self.0.native_read_many(&[key, &source], |rows| {
                        project_latest(key, rows[0], Some((&source, rows[1])))
                    })??;
                }
            }
        }
    }

    /// A sample projection needs only the incoming compaction relationship.
    /// Outgoing rules affect metadata, not the selected series samples.
    pub fn ts_read_range<R>(
        &self,
        key: &[u8],
        latest: bool,
        work: Option<&std::cell::Cell<usize>>,
        read: impl FnOnce(TimeSeries<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        let mut read = Some(read);
        let mut source = None::<Vec<u8>>;
        loop {
            let mut visit = |row: Option<&[u8]>,
                             checked: Option<(&[u8], Option<&[u8]>)>|
             -> io::Result<Edit<R>> {
                let row = row.ok_or_else(|| invalid(NO_KEY))?;
                let mut view = TimeSeries::open_with_work(row, work)?;
                if latest && let Some(incoming) = view.meta.source {
                    if let Some((name, value)) = checked
                        && name == incoming
                    {
                        view.meta.latest = incoming_rule(value, key, work)?
                            .as_ref()
                            .and_then(Rule::latest);
                    } else {
                        return Ok(Edit::Discover(vec![incoming.to_vec()]));
                    }
                }
                (read.take().expect("single visit"))(view).map(Edit::Applied)
            };
            let result = if let Some(name) = source.as_deref() {
                self.0.native_read_many(&[key, name], |rows| {
                    visit(rows[0], Some((name, rows[1])))
                })??
            } else if work.is_some() {
                self.0
                    .native_read_projected(key, |row| visit(row, None))??
            } else {
                self.0.native_read(key, |row| visit(row, None))??
            };
            match result {
                Edit::Applied(v) => return Ok(v),
                Edit::Discover(mut keys) => source = keys.pop(),
            }
        }
    }

    /// Read options, samples and both sides of each compaction relationship
    /// at one instant, including immediately after an independent DEL or expiry.
    pub fn ts_read<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(TimeSeries<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.ts_read_with_work(key, None, read)
    }
    pub fn ts_read_with_work<R>(
        &self,
        key: &[u8],
        work: Option<&std::cell::Cell<usize>>,
        read: impl FnOnce(TimeSeries<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        let mut read = Some(read);
        let mut extra = Vec::<Vec<u8>>::new();
        loop {
            let mut keys = vec![key];
            keys.extend(extra.iter().map(Vec::as_slice));
            let mut visit = |values: &[Option<&[u8]>]| -> io::Result<Edit<R>> {
                let value = values[0].ok_or_else(|| invalid(NO_KEY))?;
                let mut view = TimeSeries::open_with_work(value, work)?;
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
                reconcile(&mut view, key, &keys, values, work)?;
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
                reconcile(&mut src, source, &keys, &values, None)?;
                if create.is_none() && !src.meta.rules.iter().any(|r| r.dest == dest) {
                    return Err(invalid("ERR TSDB: compaction rule does not exist"));
                }
                let mut dst = TimeSeries::open(entries[1].ok_or_else(|| invalid(NO_KEY))?.value)?;
                reconcile(&mut dst, dest, &keys, &values, None)?;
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
                        state: OpenBucket {
                            start: None,
                            valid: false,
                            context: Context::new(op)?,
                        },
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
        work: Option<usize>,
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
                    let mut source = TimeSeries::open(&value)?;
                    let prev = original
                        .map(TimeSeries::open)
                        .transpose()?
                        .and_then(|s| s.last);
                    let append = matches!(edit, SampleEdit::Add(t) if prev.is_none_or(|s| t > s.0));
                    let mut charged = if append { 1 } else { source.len };
                    if work.is_some_and(|limit| charged > limit) {
                        return Err(crate::resource_limit("time-series work exceeds budget"));
                    }
                    let samples = if append {
                        source.last.into_iter().collect::<Vec<_>>()
                    } else {
                        source.samples().collect::<io::Result<Vec<_>>>()?
                    };
                    let cutoff = source.cutoff();
                    for (i, rule) in source.meta.rules.iter_mut().enumerate() {
                        let Some(original) =
                            old[i + 1].filter(|e| e.value.starts_with(&[super::super::ESC, TAG]))
                        else {
                            continue;
                        };
                        let mut dst = TimeSeries::open(original.value)?;
                        if dst.meta.source != Some(key) {
                            continue;
                        }
                        if let Some(limit) = work {
                            // This kernel materializes and reconciles the sealed destination.
                            // Backfills/deletes can recompute multiple windows in source rows.
                            let scan_rows = samples.len().saturating_add(dst.len);
                            let edits = if matches!(edit, SampleEdit::Delete(..)) {
                                dst.len.saturating_add(2)
                            } else {
                                2
                            };
                            charged = charged
                                .saturating_add(scan_rows)
                                .saturating_add(dst.len.saturating_mul(edits));
                            if charged > limit {
                                return Err(crate::resource_limit(
                                    "time-series work exceeds budget",
                                ));
                            }
                        }
                        let updated =
                            update_destination(rule, prev, &samples, cutoff, edit, &mut dst)?;
                        changes[i + 1] = keep_ttl(Some(original), updated);
                    }
                    changes[0] = keep_ttl(old[0], source.encode()?);
                }
                Ok((changes, Edit::Applied(result)))
            })?;
        }
    }
}
