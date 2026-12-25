use super::{
    Args, Engine, RespVersion, Sample, Selection, aggregate_samples, bound, bulk, count, emit_rows,
    eq, invalid, io, read, resp, sample, syntax,
};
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

#[cfg(feature = "lua")]
#[derive(Default)]
pub struct QueryPage {
    pub(crate) rows: Vec<QueryRow>,
}
#[cfg(feature = "lua")]
pub struct QueryRow {
    pub(crate) key: Vec<u8>,
    pub(crate) labels: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    pub(crate) metadata: Vec<(&'static [u8], Vec<Vec<u8>>)>,
    pub(crate) samples: QuerySamples,
}
#[cfg(feature = "lua")]
pub enum QuerySamples {
    Single(Option<Sample>),
    Rows(Vec<Sample>),
    Aligned(super::AlignedPage),
}
#[cfg(feature = "lua")]
impl QueryPage {
    pub(crate) fn wire_bound(&self, limits: super::ReplyLimits) -> Option<usize> {
        let mut items = 1usize;
        let mut bytes = 8usize;
        for r in &self.rows {
            items = items
                .checked_add(3)?
                .checked_add(r.labels.len().checked_mul(3)?)?;
            if r.key.len() > limits.value_bytes {
                return None;
            }
            bytes = bytes.checked_add(r.key.len())?;
            for (k, val) in &r.labels {
                if k.len() > limits.value_bytes
                    || val.as_ref().is_some_and(|v| v.len() > limits.value_bytes)
                {
                    return None;
                }
                bytes = bytes
                    .checked_add(k.len())?
                    .checked_add(val.as_ref().map_or(0, Vec::len))?;
            }
            for (k, vals) in &r.metadata {
                items = items.checked_add(3)?.checked_add(vals.len())?;
                bytes = bytes.checked_add(k.len())?;
                for val in vals {
                    if val.len() > limits.value_bytes {
                        return None;
                    }
                    bytes = bytes.checked_add(val.len())?;
                }
            }
            match &r.samples {
                QuerySamples::Single(s) => {
                    items = items.checked_add(if s.is_some() { 3 } else { 1 })?;
                }
                QuerySamples::Rows(rows) => {
                    items = items.checked_add(1 + rows.len().checked_mul(3)?)?;
                }
                QuerySamples::Aligned(page) => {
                    let n = page.limit.unwrap_or(usize::MAX).min(page.rows.len());
                    let width = page.rows.values().next().map_or(0, Vec::len);
                    items = items.checked_add(1 + n.checked_mul(2 + width)?)?;
                    bytes = bytes.checked_add(page.wire_bound(limits)?)?;
                }
            }
        }
        if items > limits.nodes {
            return None;
        }
        bytes = bytes.checked_add(items.checked_mul(40)?)?;
        (bytes <= limits.frame_bytes).then_some(bytes)
    }
    pub(crate) fn wire(&self, out: &mut Vec<u8>, v: RespVersion) -> io::Result<()> {
        let modern = v == RespVersion::Resp3;
        count(out, if modern { b'%' } else { b'*' }, self.rows.len());
        for row in &self.rows {
            if !modern {
                count(out, b'*', 3);
            }
            bulk(out, Some(&row.key));
            if modern {
                count(out, b'*', 2 + row.metadata.len());
            }
            let labels = row
                .labels
                .iter()
                .map(|(k, v)| (k.as_slice(), v.as_deref()))
                .collect();
            emit_labels(out, labels, v)?;
            for (key, vals) in &row.metadata {
                let refs: Vec<_> = vals.iter().map(Vec::as_slice).collect();
                metadata(out, key, &refs)?;
            }
            match &row.samples {
                QuerySamples::Single(s) => sample(out, *s, v),
                QuerySamples::Rows(rows) => emit_rows(out, rows, v)?,
                QuerySamples::Aligned(page) => page.wire(out, v)?,
            }
        }
        Ok(())
    }
}
fn check_names<'a>(
    policy: impl crate::commands::CommandBudget,
    names: impl Iterator<Item = &'a [u8]>,
) -> io::Result<()> {
    if let Some(limits) = policy.reply_limits() {
        let mut items = 1usize;
        let mut bytes = 8usize;
        for name in names {
            items += 1;
            bytes = bytes.saturating_add(name.len()).saturating_add(16);
            if items > limits.nodes || bytes > limits.frame_bytes || name.len() > limits.value_bytes
            {
                return Err(invalid("ERR command reply exceeds budget"));
            }
        }
    }
    Ok(())
}
#[cfg(feature = "lua")]
fn own_labels(labels: LabelSet<'_>) -> Vec<(Vec<u8>, Option<Vec<u8>>)> {
    labels
        .into_iter()
        .map(|(k, v)| (k.to_vec(), v.map(<[u8]>::to_vec)))
        .collect()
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
    if engine.is_staged() {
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
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let start = out.len();
    let result = execute_inner(engine, verb, a, out, v, exec);
    finish(result, out, start)
}
fn execute_inner<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let policy = exec.budget;
    let sink = &mut exec.sink;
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
    let remote = topology(engine)?;
    crate::timeseries_cluster::check_deadline()?;
    let work = policy.collection_work().map(super::RangeBudget::new);
    let mut budget = QueryBudget::default();
    let mut hits = Vec::new();
    let mut sources = BTreeMap::<Vec<u8>, (Vec<u8>, Option<Sample>)>::new();
    let mut previews = Vec::new();
    let mut visited = 0usize;
    if remote.as_ref().is_none_or(|(_, topology)| topology.local()) {
        engine.visit_live_rows(&mut |key, value| {
            visited += 1;
            if let Some(work) = &work {
                work.charge(1)?;
            }
            if remote.is_some() && visited.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
                return Ok(());
            }
            if let Some(work) = &work {
                work.charge(value.len().div_ceil(64))?;
            }
            let view = super::RangeBudget::open(work.as_ref(), value)?;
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
                if policy
                    .reply_items()
                    .is_some_and(|limit| hits.len() >= limit)
                {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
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
                    columns = Some(selection.columns_with_budget(&view, lo, hi, work.as_ref())?);
                    Vec::new()
                } else {
                    selection.rows_with_budget(&view, lo, hi, rev, work.as_ref())?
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
        let mut view = super::RangeBudget::open(work.as_ref(), &raw)?;
        view.meta.latest = sources
            .get(&hit.key)
            .filter(|(source, _)| Some(source.as_slice()) == view.meta.source)
            .and_then(|(_, latest)| *latest);
        hit.samples = if get {
            view.meta.latest.or(view.last).into_iter().collect()
        } else if multi {
            hit.columns = Some(selection.columns_with_budget(&view, lo, hi, work.as_ref())?);
            Vec::new()
        } else {
            selection.rows_with_budget(&view, lo, hi, rev, work.as_ref())?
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
            mode: if only {
                0
            } else if get {
                1
            } else {
                2
            },
            multi,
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
                let mut view = super::RangeBudget::open(work.as_ref(), &raw)?;
                if selection.latest {
                    view.meta.latest = if let Some(source) = row.source {
                        super::RangeBudget::open(work.as_ref(), &source)?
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
                    hit.columns =
                        Some(selection.columns_with_budget(&view, lo, hi, work.as_ref())?);
                    Vec::new()
                } else {
                    selection.rows_with_budget(&view, lo, hi, rev, work.as_ref())?
                };
                budget.charge(hit.sample_bytes())?;
            }
            hits.push(hit);
        }
    }
    hits.sort_unstable_by(|l, r| l.key.cmp(&r.key));
    if only {
        check_names(policy, hits.iter().map(|hit| hit.key.as_slice()))?;
        #[cfg(feature = "lua")]
        if let Some(emit) = sink.as_deref_mut() {
            let items: smallvec::SmallVec<[Option<&[u8]>; 8]> =
                hits.iter().map(|h| Some(h.key.as_slice())).collect();
            emit(out, crate::engine::ReadReply::Set(&items));
            return Ok(());
        }
        count(out, if resp3 { b'~' } else { b'*' }, hits.len());
        for hit in hits {
            output_room(out, hit.key.len().saturating_add(32))?;
            bulk(out, Some(&hit.key));
        }
        return Ok(());
    }
    let want_projection =
        cfg!(feature = "lua") && (sink.is_some() || policy.reply_limits().is_some());
    #[cfg(feature = "lua")]
    let mut projected = want_projection.then(|| QueryPage { rows: Vec::new() });
    if let Some((label, op)) = groupby {
        let mut groups: BTreeMap<Vec<u8>, Vec<&Hit>> = BTreeMap::new();
        for hit in &hits {
            if let Some((_, val)) = hit.labels.iter().find(|(k, _)| *k == label) {
                budget.charge(val.len().saturating_add(64))?;
                groups.entry(val.clone()).or_default().push(hit);
            }
        }
        if !want_projection {
            count(out, if resp3 { b'%' } else { b'*' }, groups.len());
        }
        for (value, members) in groups {
            let sources: Vec<_> = members.iter().map(|h| h.key.as_slice()).collect();
            let mut grouped: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
            for member in &members {
                for &(ts, val) in &member.samples {
                    budget.charge(64)?;
                    if let Some(work) = &work {
                        work.charge(1)?;
                    }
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
            let key = [label, b"=", &value].concat();
            #[cfg(feature = "lua")]
            if let Some(page) = &mut projected {
                let refs = [(label, value.as_slice())];
                let mut labels = own_labels(selector.pick(&refs));
                let mut metadata = Vec::new();
                if resp3 {
                    metadata.push((b"reducers".as_slice(), vec![op.clone()]));
                    metadata.push((
                        b"sources".as_slice(),
                        sources.iter().map(|s| s.to_vec()).collect(),
                    ));
                } else if selector.all {
                    labels.push((b"__reducer__".to_vec(), Some(op.clone())));
                    labels.push((b"__source__".to_vec(), Some(sources.join(&b','))));
                }
                page.rows.push(QueryRow {
                    key,
                    labels,
                    metadata,
                    samples: QuerySamples::Rows(rows),
                });
                if page
                    .wire_bound(policy.reply_limits().unwrap_or(super::ReplyLimits::SERVICE))
                    .is_none()
                {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                continue;
            }
            if !resp3 {
                count(out, b'*', 3);
            }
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
        if !want_projection {
            count(out, if resp3 { b'%' } else { b'*' }, hits.len());
        }
        for hit in hits {
            #[cfg(feature = "lua")]
            if let Some(page) = &mut projected {
                let labels = if selector.all {
                    hit.labels.into_iter().map(|(k, v)| (k, Some(v))).collect()
                } else {
                    let refs: Vec<_> = hit
                        .labels
                        .iter()
                        .map(|(k, v)| (k.as_slice(), v.as_slice()))
                        .collect();
                    own_labels(selector.pick(&refs))
                };
                let metadata = if resp3 && !get {
                    vec![(
                        b"aggregators".as_slice(),
                        selection
                            .agg
                            .iter()
                            .flat_map(|(names, _)| names.split(|b| *b == b','))
                            .map(<[u8]>::to_vec)
                            .collect(),
                    )]
                } else {
                    Vec::new()
                };
                let samples = if get {
                    QuerySamples::Single(hit.samples.first().copied())
                } else if let Some(columns) = hit.columns {
                    QuerySamples::Aligned(super::AlignedPage {
                        rows: read::aligned_with_budget(&columns, work.as_ref())?,
                        reverse: rev,
                        limit: selection.count,
                        nested: false,
                    })
                } else {
                    QuerySamples::Rows(hit.samples)
                };
                page.rows.push(QueryRow {
                    key: hit.key,
                    labels,
                    metadata,
                    samples,
                });
                if page
                    .wire_bound(policy.reply_limits().unwrap_or(super::ReplyLimits::SERVICE))
                    .is_none()
                {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                continue;
            }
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
    #[cfg(feature = "lua")]
    if let Some(mut page) = projected {
        if let Some(emit) = sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::SeriesQuery(&mut page));
        } else {
            page.wire(out, v)?;
        }
    }
    Ok(())
}

pub(super) fn label_values<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let start = out.len();
    let result = label_values_inner(engine, a, out, v, exec);
    finish(result, out, start)
}
fn label_values_inner<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let policy = exec.budget;
    #[cfg(feature = "lua")]
    let sink = &mut exec.sink;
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
    let remote = topology(engine)?;
    crate::timeseries_cluster::check_deadline()?;
    let work = policy.collection_work().map(super::RangeBudget::new);
    let mut budget = QueryBudget::default();
    let mut words = std::collections::BTreeSet::new();
    let mut visited = 0usize;
    if remote.as_ref().is_none_or(|(_, topology)| topology.local()) {
        engine.visit_live_rows(&mut |key, value| {
            visited += 1;
            if let Some(work) = &work {
                work.charge(1)?;
            }
            if remote.is_some() && visited.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
                return Ok(());
            }
            if !crate::acl::current_key_allowed(a, key, 1) {
                return Ok(());
            }
            if let Some(work) = &work {
                work.charge(value.len().div_ceil(64))?;
            }
            let view = super::RangeBudget::open(work.as_ref(), value)?;
            if matchers.iter().all(|m| m.matches(&view.meta.labels)) {
                for (label, val) in view.meta.labels {
                    if let Some(word) = if all {
                        Some(label)
                    } else {
                        (label == a.at(2)).then_some(val)
                    } && !words.contains(word)
                    {
                        if policy
                            .reply_items()
                            .is_some_and(|limit| words.len() >= limit)
                        {
                            return Err(invalid("ERR command reply exceeds budget"));
                        }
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
            mode: 0,
            multi: false,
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
    check_names(policy, words.iter().map(Vec::as_slice))?;
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
            words.iter().map(|w| Some(w.as_slice())).collect();
        emit(out, crate::engine::ReadReply::Set(&values));
        return Ok(());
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
