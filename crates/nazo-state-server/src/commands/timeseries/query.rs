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
}
fn reduce(name: &[u8], values: &[f64]) -> f64 {
    let mut n = 0u64;
    let mut sum = 0.;
    let mut m2 = 0.;
    let mut mean = 0.;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for &v in values.iter().filter(|v| !v.is_nan()) {
        n += 1;
        sum += v;
        let d = v - mean;
        mean += d / n as f64;
        m2 += d * (v - mean);
        min = min.min(v);
        max = max.max(v);
    }
    if n == 0 {
        return f64::NAN;
    }
    match name {
        b"sum" => sum,
        b"count" => n as f64,
        b"min" => min,
        b"max" => max,
        b"range" => max - min,
        b"avg" => mean,
        b"var.p" => m2 / n as f64,
        b"std.p" => (m2 / n as f64).sqrt(),
        b"var.s" if n > 1 => m2 / (n - 1) as f64,
        b"std.s" if n > 1 => (m2 / (n - 1) as f64).sqrt(),
        _ => 0.,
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
                return Err(syntax());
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
    let mut sources = BTreeMap::<Vec<u8>, Vec<u8>>::new();
    let mut previews = Vec::new();
    engine.visit_live_rows(&mut |key, value| {
        if !value.starts_with(&[0xff, nazo_state::native::timeseries::TAG]) {
            return Ok(());
        }
        let view = TimeSeries::open(value)?;
        if selection.latest {
            for rule in &view.meta.rules {
                sources.insert(rule.dest.to_vec(), key.to_vec());
            }
        }
        if matchers.iter().all(|q| q.matches(&view.meta.labels)) {
            let samples = if only {
                Vec::new()
            } else if selection.latest && view.meta.latest.is_some() {
                // Resolve both endpoints against this same logical-database snapshot.
                previews.push((hits.len(), value.to_vec()));
                Vec::new()
            } else if get {
                view.last.into_iter().collect()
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
            });
        }
        Ok(())
    })?;
    for (i, raw) in previews {
        let hit = &mut hits[i];
        let mut view = TimeSeries::open(&raw)?;
        if sources.get(&hit.key).map(Vec::as_slice) != view.meta.source {
            view.meta.latest = None;
        }
        hit.samples = if get {
            view.meta.latest.or(view.last).into_iter().collect()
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
                    let names: Vec<_> = selection.agg.iter().map(|(n, _)| n.as_slice()).collect();
                    metadata(out, b"aggregators", &names);
                }
                emit_rows(out, &hit.samples, v)?;
            }
        }
    }
    Ok(())
}
