use super::*;
use crate::timeseries_cluster::{Coordinator, QueryBudget, Request, Topology};
use std::collections::BTreeMap;

struct Matcher<'a> {
    label: &'a [u8],
    negative: bool,
    values: Vec<&'a [u8]>,
}
impl<'a> Matcher<'a> {
    fn parse(raw: &'a [u8]) -> io::Result<Self> {
        let i = raw
            .iter()
            .position(|&b| b == b'=')
            .ok_or_else(|| invalid("ERR TSDB: failed parsing labels"))?;
        let left = &raw[..i];
        let negative = left.ends_with(b"!");
        let label = left.strip_suffix(b"!").unwrap_or(left);
        if label.is_empty() {
            return Err(invalid("ERR TSDB: failed parsing labels"));
        }
        let raw = &raw[i + 1..];
        let values = if raw.is_empty() {
            Vec::new()
        } else if let Some(raw) = raw.strip_prefix(b"(") {
            raw.strip_suffix(b")")
                .ok_or_else(|| invalid("ERR TSDB: failed parsing labels"))?
                .split(|b| *b == b',')
                .collect()
        } else {
            vec![raw]
        };
        Ok(Self {
            label,
            negative,
            values,
        })
    }
    fn matches(&self, labels: &[(&[u8], &[u8])]) -> bool {
        let found = labels
            .iter()
            .filter(|(k, _)| *k == self.label)
            .map(|&(_, v)| v);
        let test = if self.values.is_empty() {
            found.count() == 0
        } else {
            found.into_iter().any(|v| self.values.contains(&v))
        };
        test != self.negative
    }
}
type LabelSet<'a> = Vec<(&'a [u8], Option<&'a [u8]>)>;
struct LabelSelect<'a> {
    all: bool,
    keys: Vec<&'a [u8]>,
}
impl LabelSelect<'_> {
    fn pick<'a>(&'a self, labels: &[(&'a [u8], &'a [u8])]) -> LabelSet<'a> {
        if self.all {
            labels.iter().map(|&(k, v)| (k, Some(v))).collect()
        } else {
            self.keys
                .iter()
                .map(|&k| (k, labels.iter().find(|(l, _)| *l == k).map(|&(_, v)| v)))
                .collect()
        }
    }
}
fn output_room(out: &[u8], bytes: usize) -> io::Result<()> {
    if out
        .len()
        .checked_add(bytes)
        .is_none_or(|size| size > resp::MAX_FRAME)
    {
        Err(invalid("ERR reply exceeds service limit"))
    } else {
        Ok(())
    }
}
fn emit_labels(out: &mut Vec<u8>, labels: LabelSet<'_>, v: RespVersion) -> io::Result<()> {
    let resp3 = v == RespVersion::Resp3;
    count(out, if resp3 { b'%' } else { b'*' }, labels.len());
    for (name, value) in labels {
        output_room(
            out,
            name.len()
                .saturating_add(value.map_or(0, <[u8]>::len))
                .saturating_add(64),
        )?;
        if !resp3 {
            count(out, b'*', 2);
        }
        bulk(out, Some(name));
        if value.is_some() {
            bulk(out, value);
        } else {
            out.extend_from_slice(resp::nil(v));
        }
    }
    Ok(())
}
fn metadata(out: &mut Vec<u8>, key: &[u8], values: &[&[u8]]) -> io::Result<()> {
    count(out, b'%', 1);
    bulk(out, Some(key));
    count(out, b'*', values.len());
    for &v in values {
        output_room(out, v.len().saturating_add(32))?;
        bulk(out, Some(v));
    }
    Ok(())
}

struct Hit {
    key: Vec<u8>,
    labels: Vec<(Vec<u8>, Vec<u8>)>,
    samples: Vec<Sample>,
    columns: Option<Vec<Vec<Sample>>>,
}
impl Hit {
    fn owned_bytes(&self) -> usize {
        let mut size = 2 * std::mem::size_of::<Self>() + self.key.capacity();
        size =
            size.saturating_add(self.labels.capacity() * std::mem::size_of::<(Vec<u8>, Vec<u8>)>());
        for (key, value) in &self.labels {
            size = size
                .saturating_add(key.capacity())
                .saturating_add(value.capacity());
        }
        size.saturating_add(self.sample_bytes())
    }
    fn sample_bytes(&self) -> usize {
        let mut size = self.samples.capacity() * std::mem::size_of::<Sample>();
        if let Some(columns) = &self.columns {
            size = size.saturating_add(columns.capacity() * std::mem::size_of::<Vec<Sample>>());
            for column in columns {
                size = size.saturating_add(column.capacity() * std::mem::size_of::<Sample>());
            }
        }
        size
    }
}
fn reduce(name: &[u8], values: &[f64]) -> f64 {
    let rows: Vec<_> = values.iter().copied().map(|v| (0, v)).collect();
    let n = values.iter().filter(|v| !v.is_nan()).count();
    if n == 0 {
        return f64::NAN;
    }
    if name == b"count" {
        n as f64
    } else {
        aggregate_samples(name, &rows)
    }
}

fn topology<E: Engine>(engine: &E) -> io::Result<Option<(&Coordinator, Topology)>> {
    let Some(coordinator) = engine.time_series_cluster() else {
        return Ok(None);
    };
    let topology = coordinator.topology()?;
    if !topology.distributed() {
        return Ok(None);
    }
    if E::STAGED || engine.script_mode() {
        return Err(crate::timeseries_cluster::denied_context());
    }
    Ok(Some((coordinator, topology)))
}
fn filters(matchers: &[Matcher<'_>]) -> Vec<(Vec<u8>, bool, Vec<Vec<u8>>)> {
    matchers
        .iter()
        .map(|matcher| {
            (
                matcher.label.to_vec(),
                matcher.negative,
                matcher.values.iter().map(|value| value.to_vec()).collect(),
            )
        })
        .collect()
}
fn finish(result: io::Result<()>, out: &mut Vec<u8>, start: usize) -> io::Result<()> {
    match result {
        Err(error) if crate::timeseries_cluster::is_reply(&error) => {
            out.truncate(start);
            resp::error(out, &format!("-{error}"));
            Ok(())
        }
        result => result,
    }
}
pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    local: Option<WireFormat>,
) -> io::Result<()> {
    let start = out.len();
    let result = execute_inner(engine, verb, a, out, v, local);
    finish(result, out, start)
}
fn execute_inner<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    local: Option<WireFormat>,
) -> io::Result<()> {
    let only = verb == b"TS.QUERYINDEX";
    let get = verb == b"TS.MGET";
    let rev = verb == b"TS.MREVRANGE";
    let resp3 = v == RespVersion::Resp3;
    let (lo, hi, start) = if only || get {
        (0, u64::MAX, 1)
    } else {
        (
            bound(a.get(1).ok_or_else(syntax)?)?,
            bound(a.get(2).ok_or_else(syntax)?)?,
            3,
        )
    };
    if a.len() <= start {
        return Err(syntax());
    }
    let filter = if only {
        start
    } else {
        start
            + a.tail(start)
                .position(|o| eq(o, b"FILTER"))
                .ok_or_else(syntax)?
    };
    let mut selector = LabelSelect {
        all: false,
        keys: Vec::new(),
    };
    let mut opts = Vec::new();
    let mut i = start;
    while i < filter {
        let option = a.at(i);
        i += 1;
        if eq(option, b"WITHLABELS") {
            selector.all = true;
        } else if eq(option, b"SELECTED_LABELS") {
            while i < filter
                && ![
                    b"LATEST".as_slice(),
                    b"FILTER_BY_TS",
                    b"FILTER_BY_VALUE",
                    b"COUNT",
                    b"ALIGN",
                    b"AGGREGATION",
                    b"BUCKETTIMESTAMP",
                    b"EMPTY",
                    b"WITHLABELS",
                ]
                .iter()
                .any(|k| eq(a.at(i), k))
            {
                selector.keys.push(a.at(i));
                i += 1;
            }
        } else {
            opts.push(option);
        }
    }
    if selector.all && !selector.keys.is_empty() {
        return Err(syntax());
    }
    let selection = Selection::parse_options(&opts, lo, hi)?;
    let multi = selection
        .agg
        .as_ref()
        .is_some_and(|(name, _)| name.contains(&b','));
    let mut matchers = Vec::new();
    let mut groupby = None;
    let mut i = filter + usize::from(!only);
    while i < a.len() {
        if eq(a.at(i), b"GROUPBY") && !only && !get {
            if i + 4 != a.len() || !eq(a.at(i + 2), b"REDUCE") {
                return Err(syntax());
            }
            let op = a.at(i + 3).to_ascii_lowercase();
            if !matches!(
                op.as_slice(),
                b"avg"
                    | b"sum"
                    | b"min"
                    | b"max"
                    | b"range"
                    | b"count"
                    | b"std.p"
                    | b"std.s"
                    | b"var.p"
                    | b"var.s"
            ) {
                return Err(invalid("ERR TSDB: Invalid reducer type"));
            }
            if multi {
                return Err(invalid(
                    "ERR TSDB: GROUPBY is not allowed when multiple aggregators are specified",
                ));
            }
            groupby = Some((a.at(i + 1), op));
            break;
        }
        matchers.push(Matcher::parse(a.at(i))?);
        i += 1;
    }
    if !matchers.iter().any(|m| !m.negative && !m.values.is_empty()) {
        return Err(invalid("ERR TSDB: please provide at least one matcher"));
    }
    let remote = if local.is_some() {
        None
    } else {
        topology(engine)?
    };
    crate::timeseries_cluster::check_deadline()?;
    let mut budget = QueryBudget::default();
    let mut hits = Vec::new();
    let mut sources = BTreeMap::<Vec<u8>, (Vec<u8>, Option<Sample>)>::new();
    let mut previews = Vec::new();
    let mut visited = 0usize;
    if remote.as_ref().is_none_or(|(_, topology)| topology.local()) {
        engine.visit_live_rows(&mut |key, value| {
            visited += 1;
            if visited.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
                return Ok(());
            }
            let view = TimeSeries::open(value)?;
            if selection.latest {
                for rule in &view.meta.rules {
                    budget.charge(
                        rule.dest
                            .len()
                            .saturating_add(key.len())
                            .saturating_add(128),
                    )?;
                    sources.insert(rule.dest.to_vec(), (key.to_vec(), rule.latest()));
                }
            }
            if matchers.iter().all(|q| q.matches(&view.meta.labels)) {
                if !only && !crate::acl::current_key_allowed(a, key, 1) {
                    return Err(crate::timeseries_cluster::permission(remote.is_some()));
                }
                let mut columns = None;
                let samples = if only {
                    Vec::new()
                } else if selection.latest && view.meta.source.is_some() {
                    // Resolve both endpoints against this same logical-database snapshot.
                    budget.charge(
                        value
                            .len()
                            .saturating_add(2 * std::mem::size_of::<Vec<u8>>()),
                    )?;
                    previews.push((hits.len(), value.to_vec()));
                    Vec::new()
                } else if get {
                    view.last.into_iter().collect()
                } else if multi {
                    let mut values = selection.columns(&view, lo, hi)?;
                    if local.is_some() {
                        trim_columns(&mut values, selection.count, rev)?;
                    }
                    columns = Some(values);
                    Vec::new()
                } else {
                    selection.rows(&view, lo, hi, rev)?
                };
                let labels =
                    if only || !selector.all && selector.keys.is_empty() && groupby.is_none() {
                        Vec::new()
                    } else {
                        view.meta
                            .labels
                            .iter()
                            .map(|&(k, v)| (k.to_vec(), v.to_vec()))
                            .collect()
                    };
                let hit = Hit {
                    key: key.to_vec(),
                    labels,
                    samples,
                    columns,
                };
                budget.charge(hit.owned_bytes())?;
                hits.push(hit);
            }
            Ok(())
        })?;
    }
    for (i, raw) in previews {
        let hit = &mut hits[i];
        let mut view = TimeSeries::open(&raw)?;
        view.meta.latest = sources
            .get(&hit.key)
            .filter(|(source, _)| Some(source.as_slice()) == view.meta.source)
            .and_then(|(_, latest)| *latest);
        hit.samples = if get {
            view.meta.latest.or(view.last).into_iter().collect()
        } else if multi {
            let mut columns = selection.columns(&view, lo, hi)?;
            if local.is_some() {
                trim_columns(&mut columns, selection.count, rev)?;
            }
            hit.columns = Some(columns);
            Vec::new()
        } else {
            selection.rows(&view, lo, hi, rev)?
        };
        budget.charge(hit.sample_bytes())?;
    }
    if let Some((coordinator, topology)) = &remote {
        let mut command = if only {
            Vec::new()
        } else if get {
            vec![b"TS.GET".to_vec()]
        } else {
            vec![
                if rev {
                    b"TS.REVRANGE".to_vec()
                } else {
                    b"TS.RANGE".to_vec()
                },
                a.at(1).to_vec(),
                a.at(2).to_vec(),
            ]
        };
        command.extend(opts.iter().map(|option| option.to_vec()));
        let request = Request {
            operation: a,
            database: engine.replication_database(),
            mode: if only {
                0
            } else if get {
                1
            } else {
                2
            },
            multi,
            column_count: if multi {
                selection
                    .agg
                    .as_ref()
                    .unwrap()
                    .0
                    .split(|&byte| byte == b',')
                    .count()
            } else {
                0
            },
            labels: !only && (selector.all || !selector.keys.is_empty() || groupby.is_some()),
            skip_denied: false,
            filters: filters(&matchers),
            command,
        };
        for row in coordinator.collect(topology, &request, &mut budget)? {
            let mut hit = Hit {
                key: row.key,
                labels: row.labels,
                samples: row.samples,
                columns: row.columns,
            };
            if let Some(raw) = row.encoded {
                let mut view = TimeSeries::open(&raw)?;
                if selection.latest {
                    view.meta.latest = if let Some(source) = row.source {
                        TimeSeries::open(&source)?
                            .meta
                            .rules
                            .iter()
                            .find(|rule| rule.dest == hit.key)
                            .and_then(|rule| rule.latest())
                    } else {
                        None
                    };
                }
                hit.samples = if get {
                    view.meta.latest.or(view.last).into_iter().collect()
                } else if multi {
                    hit.columns = Some(selection.columns(&view, lo, hi)?);
                    Vec::new()
                } else {
                    selection.rows(&view, lo, hi, rev)?
                };
                budget.charge(hit.sample_bytes())?;
            }
            hits.push(hit);
        }
    }
    if let Some(format) = local {
        return emit_local(out, &hits, format);
    }
    hits.sort_unstable_by(|l, r| l.key.cmp(&r.key));
    if only {
        count(out, if resp3 { b'~' } else { b'*' }, hits.len());
        for hit in hits {
            output_room(out, hit.key.len().saturating_add(32))?;
            bulk(out, Some(&hit.key));
        }
        return Ok(());
    }
    if let Some((label, op)) = groupby {
        let mut groups: BTreeMap<Vec<u8>, Vec<&Hit>> = BTreeMap::new();
        for hit in &hits {
            if let Some((_, val)) = hit.labels.iter().find(|(k, _)| *k == label) {
                budget.charge(val.len().saturating_add(64))?;
                groups.entry(val.clone()).or_default().push(hit);
            }
        }
        count(out, if resp3 { b'%' } else { b'*' }, groups.len());
        for (value, members) in groups {
            let sources: Vec<_> = members.iter().map(|h| h.key.as_slice()).collect();
            let mut grouped: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
            for member in &members {
                for &(ts, val) in &member.samples {
                    budget.charge(64)?;
                    grouped.entry(ts).or_default().push(val);
                }
            }
            let mut rows: Vec<_> = grouped
                .into_iter()
                .map(|(t, vals)| (t, reduce(&op, &vals)))
                .collect();
            if rev {
                rows.reverse();
            }
            if let Some(limit) = selection.count {
                rows.truncate(limit);
            }
            if !resp3 {
                count(out, b'*', 3);
            }
            let key = [label, b"=", &value].concat();
            output_room(out, key.len().saturating_add(32))?;
            bulk(out, Some(&key));
            let refs = [(label, value.as_slice())];
            if resp3 {
                count(out, b'*', 4);
                emit_labels(out, selector.pick(&refs), v)?;
                metadata(out, b"reducers", &[&op])?;
                metadata(out, b"sources", &sources)?;
            } else {
                let joined = sources.join(&b',');
                let mut labels = selector.pick(&refs);
                if selector.all {
                    labels.push((b"__reducer__", Some(&op)));
                    labels.push((b"__source__", Some(&joined)));
                }
                emit_labels(out, labels, v)?;
            }
            emit_rows(out, &rows, v)?;
        }
    } else {
        count(out, if resp3 { b'%' } else { b'*' }, hits.len());
        for hit in hits {
            output_room(out, hit.key.len().saturating_add(32))?;
            if !resp3 {
                count(out, b'*', 3);
            }
            bulk(out, Some(&hit.key));
            if resp3 {
                count(out, b'*', if get { 2 } else { 3 });
            }
            let refs: Vec<_> = hit
                .labels
                .iter()
                .map(|(k, v)| (k.as_slice(), v.as_slice()))
                .collect();
            emit_labels(out, selector.pick(&refs), v)?;
            if get {
                sample(out, hit.samples.first().copied(), v);
            } else {
                if resp3 {
                    let names: Vec<_> = selection
                        .agg
                        .iter()
                        .flat_map(|(n, _)| n.split(|b| *b == b','))
                        .collect();
                    metadata(out, b"aggregators", &names)?;
                }
                if let Some(columns) = hit.columns {
                    read::emit_aligned(
                        out,
                        &read::aligned(&columns),
                        rev,
                        selection.count,
                        false,
                        v,
                    )?;
                } else {
                    emit_rows(out, &hit.samples, v)?;
                }
            }
        }
    }
    Ok(())
}

fn emit_local(out: &mut Vec<u8>, hits: &[Hit], format: WireFormat) -> io::Result<()> {
    crate::timeseries_cluster::native::begin(out, hits.len(), format)?;
    for hit in hits {
        crate::timeseries_cluster::native::row(
            out,
            &hit.key,
            &hit.labels,
            &hit.samples,
            hit.columns.as_deref(),
            format,
        )?;
    }
    Ok(())
}

/// COUNT applies to the aligned union, not independently to each aggregation.
/// Find its boundary with O(number of columns) temporary storage, then retain
/// the selected timestamps. Normalizing duplicate timestamps keeps the last
/// value, exactly as read::aligned does. Release discarded storage before a
/// Hit enters the retained-result budget, not just before its wire encoding.
fn trim_columns(
    columns: &mut [Vec<Sample>],
    count: Option<usize>,
    reverse: bool,
) -> io::Result<()> {
    crate::timeseries_cluster::check_deadline()?;
    if count == Some(0) {
        for column in columns {
            *column = Vec::new();
        }
        return Ok(());
    }
    for column in columns.iter_mut() {
        let mut ascending = true;
        for (i, pair) in column.windows(2).enumerate() {
            if i.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            ascending &= pair[0].0 < pair[1].0;
        }
        if !ascending {
            // Decodable imported data need not have been produced by the
            // normal append path. Stable sorting preserves the last value
            // for duplicate timestamps, just as read::aligned does.
            column.sort_by_key(|sample| sample.0);
            let mut keep = 0usize;
            for at in 0..column.len() {
                if at.is_multiple_of(1024) {
                    crate::timeseries_cluster::check_deadline()?;
                }
                let sample = column[at];
                if keep > 0 && column[keep - 1].0 == sample.0 {
                    column[keep - 1] = sample;
                } else {
                    column[keep] = sample;
                    keep += 1;
                }
            }
            if keep < column.len() {
                column.truncate(keep);
                *column = std::mem::take(column).into_boxed_slice().into_vec();
            }
        }
    }
    let Some(limit) = count else {
        return crate::timeseries_cluster::check_deadline();
    };
    let total = columns
        .iter()
        .fold(0usize, |total, column| total.saturating_add(column.len()));
    if limit >= total {
        return crate::timeseries_cluster::check_deadline();
    }
    let priority = |timestamp: u64| {
        if reverse {
            timestamp
        } else {
            u64::MAX - timestamp
        }
    };
    let mut heap = std::collections::BinaryHeap::with_capacity(columns.len());
    for (column, values) in columns.iter().enumerate() {
        if !values.is_empty() {
            let at = if reverse { values.len() - 1 } else { 0 };
            heap.push((priority(values[at].0), column, at));
        }
    }
    let (mut previous, mut distinct, mut visited, mut boundary) = (None, 0usize, 0usize, None);
    while let Some((_, column, at)) = heap.pop() {
        if visited.is_multiple_of(1024) {
            crate::timeseries_cluster::check_deadline()?;
        }
        visited += 1;
        let timestamp = columns[column][at].0;
        if previous != Some(timestamp) {
            distinct += 1;
            if distinct == limit {
                boundary = Some(timestamp);
                break;
            }
            previous = Some(timestamp);
        }
        let next = if reverse {
            at.checked_sub(1)
        } else {
            (at + 1 < columns[column].len()).then_some(at + 1)
        };
        if let Some(next) = next {
            heap.push((priority(columns[column][next].0), column, next));
        }
    }
    if let Some(boundary) = boundary {
        for column in columns {
            let previous = column.len();
            column.retain(|&(timestamp, _)| {
                if reverse {
                    timestamp >= boundary
                } else {
                    timestamp <= boundary
                }
            });
            if column.len() < previous {
                *column = std::mem::take(column).into_boxed_slice().into_vec();
            }
        }
    }
    crate::timeseries_cluster::check_deadline()
}

pub(super) fn label_values<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    local: Option<WireFormat>,
) -> io::Result<()> {
    let start = out.len();
    let result = label_values_inner(engine, a, out, v, local);
    finish(result, out, start)
}
fn label_values_inner<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    local: Option<WireFormat>,
) -> io::Result<()> {
    let all = eq(a.at(1), b"LABELS");
    if !all && !eq(a.at(1), b"VALUES") {
        return Err(invalid(
            "ERR TSDB: unknown subtype, must be one of LABELS|VALUES",
        ));
    }
    let start = if all { 2 } else { 3 };
    if a.len() < start {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let mut matchers = Vec::new();
    if a.len() > start {
        if !eq(a.at(start), b"FILTER") {
            return Err(invalid("ERR TSDB: unknown argument, expected FILTER"));
        }
        if a.len() == start + 1 {
            return Err(invalid("ERR TSDB: FILTER given with no filter expressions"));
        }
        for token in a.tail(start + 1) {
            matchers.push(Matcher::parse(token)?);
        }
        if !matchers.iter().any(|m| !m.negative && !m.values.is_empty()) {
            return Err(invalid("ERR TSDB: please provide at least one matcher"));
        }
    }
    let remote = if local.is_some() {
        None
    } else {
        topology(engine)?
    };
    crate::timeseries_cluster::check_deadline()?;
    let mut budget = QueryBudget::default();
    let mut words = std::collections::BTreeSet::new();
    let mut hits = Vec::new();
    let mut visited = 0usize;
    if remote.as_ref().is_none_or(|(_, topology)| topology.local()) {
        engine.visit_live_rows(&mut |key, value| {
            visited += 1;
            if visited.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
                return Ok(());
            }
            if !crate::acl::current_key_allowed(a, key, 1) {
                return Ok(());
            }
            let view = TimeSeries::open(value)?;
            if matchers.iter().all(|m| m.matches(&view.meta.labels)) {
                if local.is_some() {
                    let hit = Hit {
                        key: key.to_vec(),
                        labels: view
                            .meta
                            .labels
                            .iter()
                            .map(|&(name, value)| (name.to_vec(), value.to_vec()))
                            .collect(),
                        samples: Vec::new(),
                        columns: None,
                    };
                    budget.charge(hit.owned_bytes())?;
                    hits.push(hit);
                    return Ok(());
                }
                for (label, val) in view.meta.labels {
                    if let Some(word) = if all {
                        Some(label)
                    } else {
                        (label == a.at(2)).then_some(val)
                    } && !words.contains(word)
                    {
                        budget.charge(word.len().saturating_add(64))?;
                        words.insert(word.to_vec());
                    }
                }
            }
            Ok(())
        })?;
    }
    if let Some((coordinator, topology)) = &remote {
        let request = Request {
            operation: a,
            database: engine.replication_database(),
            mode: 0,
            multi: false,
            column_count: 0,
            labels: true,
            skip_denied: true,
            filters: filters(&matchers),
            command: Vec::new(),
        };
        for row in coordinator.collect(topology, &request, &mut budget)? {
            for (label, value) in row.labels {
                if let Some(word) = if all {
                    Some(label)
                } else {
                    (label == a.at(2)).then_some(value)
                } && !words.contains(&word)
                {
                    budget.charge(64)?;
                    words.insert(word);
                }
            }
        }
    }
    if let Some(format) = local {
        return emit_local(out, &hits, format);
    }
    count(
        out,
        if v == RespVersion::Resp3 { b'~' } else { b'*' },
        words.len(),
    );
    for word in words {
        output_room(out, word.len().saturating_add(32))?;
        bulk(out, Some(&word));
    }
    Ok(())
}

#[cfg(test)]
mod native_tests;
