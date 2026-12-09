use super::*;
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
fn emit_labels(out: &mut Vec<u8>, labels: LabelSet<'_>, v: RespVersion) {
    let resp3 = v == RespVersion::Resp3;
    count(out, if resp3 { b'%' } else { b'*' }, labels.len());
    for (name, value) in labels {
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
}
fn metadata(out: &mut Vec<u8>, key: &[u8], values: &[&[u8]]) {
    count(out, b'%', 1);
    bulk(out, Some(key));
    count(out, b'*', values.len());
    for &v in values {
        bulk(out, Some(v));
    }
}

struct Hit {
    key: Vec<u8>,
    labels: Vec<(Vec<u8>, Vec<u8>)>,
    samples: Vec<Sample>,
    columns: Option<Vec<Vec<Sample>>>,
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

pub(super) fn execute(
    engine: &impl Engine,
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
    let mut hits = Vec::new();
    let mut sources = BTreeMap::<Vec<u8>, (Vec<u8>, Option<Sample>)>::new();
    let mut previews = Vec::new();
    engine.visit_live_rows(&mut |key, value| {
        if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
            return Ok(());
        }
        let view = TimeSeries::open(value)?;
        if selection.latest {
            for rule in &view.meta.rules {
                sources.insert(rule.dest.to_vec(), (key.to_vec(), rule.latest()));
            }
        }
        if matchers.iter().all(|q| q.matches(&view.meta.labels)) {
            let mut columns = None;
            let samples = if only {
                Vec::new()
            } else if selection.latest && view.meta.source.is_some() {
                // Resolve both endpoints against this same logical-database snapshot.
                previews.push((hits.len(), value.to_vec()));
                Vec::new()
            } else if get {
                view.last.into_iter().collect()
            } else if multi {
                columns = Some(selection.columns(&view, lo, hi)?);
                Vec::new()
            } else {
                selection.rows(&view, lo, hi, rev)?
            };
            let labels = if only || !selector.all && selector.keys.is_empty() && groupby.is_none() {
                Vec::new()
            } else {
                view.meta
                    .labels
                    .iter()
                    .map(|&(k, v)| (k.to_vec(), v.to_vec()))
                    .collect()
            };
            hits.push(Hit {
                key: key.to_vec(),
                labels,
                samples,
                columns,
            });
        }
        Ok(())
    })?;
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
            hit.columns = Some(selection.columns(&view, lo, hi)?);
            Vec::new()
        } else {
            selection.rows(&view, lo, hi, rev)?
        };
    }
    hits.sort_unstable_by(|l, r| l.key.cmp(&r.key));
    if only {
        count(out, if resp3 { b'~' } else { b'*' }, hits.len());
        for hit in hits {
            bulk(out, Some(&hit.key));
        }
        return Ok(());
    }
    if let Some((label, op)) = groupby {
        let mut groups: BTreeMap<Vec<u8>, Vec<&Hit>> = BTreeMap::new();
        for hit in &hits {
            if let Some((_, val)) = hit.labels.iter().find(|(k, _)| *k == label) {
                groups.entry(val.clone()).or_default().push(hit);
            }
        }
        count(out, if resp3 { b'%' } else { b'*' }, groups.len());
        for (value, members) in groups {
            let sources: Vec<_> = members.iter().map(|h| h.key.as_slice()).collect();
            let mut grouped: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
            for member in &members {
                for &(ts, val) in &member.samples {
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
            bulk(out, Some(&key));
            let refs = [(label, value.as_slice())];
            if resp3 {
                count(out, b'*', 4);
                emit_labels(out, selector.pick(&refs), v);
                metadata(out, b"reducers", &[&op]);
                metadata(out, b"sources", &sources);
            } else {
                let joined = sources.join(&b',');
                let mut labels = selector.pick(&refs);
                if selector.all {
                    labels.push((b"__reducer__", Some(&op)));
                    labels.push((b"__source__", Some(&joined)));
                }
                emit_labels(out, labels, v);
            }
            emit_rows(out, &rows, v)?;
        }
    } else {
        count(out, if resp3 { b'%' } else { b'*' }, hits.len());
        for hit in hits {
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
            emit_labels(out, selector.pick(&refs), v);
            if get {
                sample(out, hit.samples.first().copied(), v);
            } else {
                if resp3 {
                    let names: Vec<_> = selection
                        .agg
                        .iter()
                        .flat_map(|(n, _)| n.split(|b| *b == b','))
                        .collect();
                    metadata(out, b"aggregators", &names);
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

pub(super) fn label_values(
    engine: &impl Engine,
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
        if !matchers.iter().any(|m| !m.negative && !m.values.is_empty()) {
            return Err(invalid("ERR TSDB: please provide at least one matcher"));
        }
    }
    let mut words = std::collections::BTreeSet::new();
    engine.visit_live_rows(&mut |_, value| {
        if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
            return Ok(());
        }
        let view = TimeSeries::open(value)?;
        if matchers.iter().all(|m| m.matches(&view.meta.labels)) {
            for (label, val) in view.meta.labels {
                if all {
                    words.insert(label.to_vec());
                } else if label == a.at(2) {
                    words.insert(val.to_vec());
                }
            }
        }
        Ok(())
    })?;
    count(
        out,
        if v == RespVersion::Resp3 { b'~' } else { b'*' },
        words.len(),
    );
    for word in words {
        bulk(out, Some(&word));
    }
    Ok(())
}
