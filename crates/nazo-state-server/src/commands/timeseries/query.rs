use super::{
    Args, Engine, RespVersion, Sample, Selection, TimeSeries, bound, bulk, count, emit_rows, eq,
    invalid, io, read, resp, sample, syntax,
};
use crate::timeseries_cluster::{Coordinator, Hit, QueryBudget, Request, Topology};
use std::collections::BTreeMap;

pub(crate) struct Matcher<'a> {
    pub(crate) original: &'a [u8],
    pub(crate) label: &'a [u8],
    pub(crate) negative: bool,
    pub(crate) values: Vec<&'a [u8]>,
}
impl<'a> Matcher<'a> {
    fn parse(raw: &'a [u8]) -> io::Result<Self> {
        let original = raw;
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
            original,
            label,
            negative,
            values,
        })
    }
    fn require_positive(matchers: &[Self]) -> io::Result<()> {
        if !matchers.iter().any(|m| !m.negative && !m.values.is_empty()) {
            return Err(invalid("ERR TSDB: please provide at least one matcher"));
        }
        Ok(())
    }
    fn matches_all(matchers: &[Self], labels: &[(&[u8], &[u8])]) -> bool {
        matchers.iter().all(|m| m.matches(labels))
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

fn reduce(name: &[u8], values: &[f64]) -> f64 {
    nazo_state::native::timeseries::aggregate::aggregate_values(name, values.iter().copied())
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
fn visit_local(
    engine: &impl Engine,
    remote: &Option<(&Coordinator, Topology)>,
    mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if remote
        .as_ref()
        .is_some_and(|(_, topology)| !topology.local())
    {
        return Ok(());
    }
    let mut visited = 0usize;
    engine.visit_live_rows(&mut |key, value| {
        visited += 1;
        if remote.is_some() && visited.is_multiple_of(1024) {
            crate::timeseries_cluster::check_deadline()?;
        }
        if value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
            visit(key, value)?;
        }
        Ok(())
    })
}
// The coordinator supplies LOCAL only at the first option position.
// A shard request must never wait behind fan-out work on another coordinator.
pub(crate) fn shard_local(a: Args<'_>) -> bool {
    let name = a.at(0);
    let start = if eq(name, b"TS.MRANGE") || eq(name, b"TS.MREVRANGE") {
        3
    } else {
        1
    };
    a.get(start).is_some_and(|word| eq(word, b"LOCAL"))
}

pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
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
    // A coordinator already applies grouping and global label selection. Its
    // shard request must never be forwarded to another coordinator.
    let local = shard_local(a);
    let label_rows = local && only && a.get(start + 1).is_some_and(|x| eq(x, b"WITHLABELS"));
    let start = start + usize::from(local) + usize::from(label_rows);
    if a.len() <= start && !label_rows {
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
    if !label_rows || !matchers.is_empty() {
        Matcher::require_positive(&matchers)?;
    }
    let remote = if local {
        if let Some(coordinator) = engine.time_series_cluster() {
            coordinator.check_available()?;
        }
        None
    } else {
        topology(engine)?
    };
    crate::timeseries_cluster::check_deadline()?;
    let mut budget = QueryBudget::default();
    let mut hits = Vec::new();
    // Recreating a destination can leave a stale rule on its previous
    // source. Keep candidates until we know which source the destination names.
    let mut sources = BTreeMap::<Vec<u8>, smallvec::SmallVec<[(Vec<u8>, Sample); 1]>>::new();
    let mut previews = Vec::new();
    let select_samples = |hit: &mut Hit, view: &TimeSeries<'_>| -> io::Result<()> {
        if get {
            let last = if selection.latest {
                view.meta.latest.or(view.last)
            } else {
                view.last
            };
            hit.samples = last.into_iter().collect();
        } else if multi {
            hit.columns = Some(selection.columns(view, lo, hi, None, rev)?);
        } else {
            hit.samples = selection.rows(view, lo, hi, rev)?;
        }
        Ok(())
    };
    visit_local(engine, &remote, |key, value| {
        let view = TimeSeries::open(value)?;
        if selection.latest {
            for rule in &view.meta.rules {
                let Some(latest) = rule.latest() else {
                    continue;
                };
                budget.charge(
                    rule.dest
                        .len()
                        .saturating_add(key.len())
                        .saturating_add(128),
                )?;
                sources
                    .entry(rule.dest.to_vec())
                    .or_default()
                    .push((key.to_vec(), latest));
            }
        }
        if Matcher::matches_all(&matchers, &view.meta.labels) {
            if label_rows && !crate::acl::current_key_allowed(a, key, 1) {
                return Ok(());
            }
            if !only && !crate::acl::current_key_allowed(a, key, 1) {
                return Err(crate::timeseries_cluster::permission(remote.is_some()));
            }
            let mut hit = Hit {
                key: key.to_vec(),
                ..Default::default()
            };
            if selection.latest && view.meta.source.is_some() {
                // Resolve both endpoints against this same logical-database snapshot.
                budget.charge(
                    value
                        .len()
                        .saturating_add(2 * std::mem::size_of::<Vec<u8>>()),
                )?;
                previews.push((hits.len(), value.to_vec()));
            } else if !only {
                select_samples(&mut hit, &view)?;
            }
            if label_rows
                || (!only && (selector.all || !selector.keys.is_empty() || groupby.is_some()))
            {
                hit.labels = view
                    .meta
                    .labels
                    .iter()
                    .map(|&(k, v)| (k.to_vec(), v.to_vec()))
                    .collect();
            }
            budget.charge(hit.owned_bytes())?;
            hits.push(hit);
        }
        Ok(())
    })?;
    for (i, raw) in previews {
        let hit = &mut hits[i];
        let mut view = TimeSeries::open(&raw)?;
        view.meta.latest = sources
            .get(&hit.key)
            .and_then(|candidates| {
                candidates
                    .iter()
                    .find(|(source, _)| Some(source.as_slice()) == view.meta.source)
            })
            .map(|(_, latest)| *latest);
        select_samples(hit, &view)?;
        budget.charge(hit.sample_bytes())?;
    }
    if let Some((coordinator, topology)) = &remote {
        let mut command: Vec<&[u8]> = if only {
            Vec::new()
        } else if get {
            vec![b"TS.GET"]
        } else {
            vec![
                if rev { b"TS.REVRANGE" } else { b"TS.RANGE" },
                a.at(1),
                a.at(2),
            ]
        };
        command.extend_from_slice(&opts);
        let request = Request {
            database: engine.replication_database(),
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
            filters: &matchers,
            command,
        };
        for row in coordinator.collect(topology, &request, &mut budget)? {
            let mut hit = row.hit;
            if let Some(raw) = row.encoded {
                let mut view = TimeSeries::open(&raw)?;
                if selection.latest {
                    view.reconcile_source(&hit.key, row.source.as_deref())?;
                }
                select_samples(&mut hit, &view)?;
                budget.charge(hit.sample_bytes())?;
            }
            hits.push(hit);
        }
    }
    hits.sort_unstable_by(|l, r| l.key.cmp(&r.key));
    if only {
        count(out, if resp3 { b'~' } else { b'*' }, hits.len());
        for hit in hits {
            output_room(out, hit.key.len().saturating_add(32))?;
            if label_rows {
                count(out, b'*', 3);
                bulk(out, Some(&hit.key));
                emit_labels(
                    out,
                    hit.labels
                        .iter()
                        .map(|(k, v)| (k.as_slice(), Some(v.as_slice())))
                        .collect(),
                    v,
                )?;
                count(out, b'*', 0);
            } else {
                bulk(out, Some(&hit.key));
            }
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
            let sources = || members.iter().map(|h| h.key.as_slice()).collect::<Vec<_>>();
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
                metadata(out, b"sources", &sources())?;
            } else {
                let joined;
                let mut labels = selector.pick(&refs);
                if selector.all {
                    joined = sources().join(&b',');
                    labels.push((b"__reducer__", Some(&op)));
                    labels.push((b"__source__", Some(&joined)));
                }
                emit_labels(out, labels, v)?;
            }
            emit_rows(out, &rows, v)?;
        }
    } else {
        count(out, if resp3 { b'%' } else { b'*' }, hits.len());
        let aggregators: Vec<_> = selection
            .agg
            .iter()
            .filter(|_| resp3 && !get)
            .flat_map(|(name, _)| name.split(|b| *b == b','))
            .collect();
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
                    metadata(out, b"aggregators", &aggregators)?;
                }
                if let Some(mut columns) = hit.columns {
                    read::emit_aligned(out, &mut columns, rev, selection.count, false, v)?;
                } else {
                    emit_rows(out, &hit.samples, v)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn label_values<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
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
        Matcher::require_positive(&matchers)?;
    }
    let remote = topology(engine)?;
    crate::timeseries_cluster::check_deadline()?;
    let mut budget = QueryBudget::default();
    let mut words = std::collections::BTreeSet::new();
    visit_local(engine, &remote, |key, value| {
        if !crate::acl::current_key_allowed(a, key, 1) {
            return Ok(());
        }
        let view = TimeSeries::open(value)?;
        if Matcher::matches_all(&matchers, &view.meta.labels) {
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
    if let Some((coordinator, topology)) = &remote {
        let request = Request {
            database: engine.replication_database(),
            mode: 0,
            multi: false,
            labels: true,
            skip_denied: true,
            filters: &matchers,
            command: Vec::new(),
        };
        for row in coordinator.collect(topology, &request, &mut budget)? {
            for (label, value) in row.hit.labels {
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
