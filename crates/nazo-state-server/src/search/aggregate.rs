//! Aggregation pipelines over the same indexed document snapshot as SEARCH.
use super::{
    Cursor,
    expression::{Expr, Value},
    header, invalid, query,
};
use crate::{
    resp::{self, bulk, int},
    resp_codec::RespVersion,
};
use nazo_state::native::search::{FieldKind, Schema, SearchIndex, SearchMatch, SearchValue};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

pub(super) type Values = Vec<(Vec<u8>, Value<'static>)>;
struct Row<'a> {
    values: Vec<(Vec<u8>, Value<'a>)>,
    visible: Vec<Vec<u8>>,
    source: Option<&'a SearchMatch<'a>>,
}
impl<'a> Row<'a> {
    fn get(&self, key: &[u8]) -> Option<&Value<'a>> {
        self.values.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn insert(&mut self, name: &[u8], value: Value<'a>, visible: bool) {
        if let Some((_, old)) = self.values.iter_mut().find(|(k, _)| k == name) {
            *old = value;
        } else {
            self.values.push((name.to_vec(), value));
        }
        if visible && !self.visible.iter().any(|k| k == name) {
            self.visible.push(name.to_vec());
        }
    }
}
pub(super) struct Reducer<'a> {
    op: &'a [u8],
    argument: Option<&'a [u8]>,
    alias: Vec<u8>,
}
pub(super) enum Step<'a> {
    Apply(Expr, &'a [u8]),
    Filter(Expr),
    LoadAll,
    Load(Vec<(&'a [u8], &'a [u8])>),
    Group(Vec<&'a [u8]>, Vec<Reducer<'a>>),
    Sort(Vec<(&'a [u8], bool)>, Option<usize>),
    Limit(usize, usize),
}
fn property(raw: &[u8]) -> io::Result<&[u8]> {
    raw.strip_prefix(b"@")
        .ok_or_else(|| invalid("ERR expected an aggregation property"))
}
pub(super) struct PageOptions {
    pub count: usize,
    pub idle: std::time::Duration,
}
pub(super) type Parameters<'a> = BTreeMap<&'a [u8], &'a [u8]>;
pub(super) type Pipeline<'a> = (Vec<Step<'a>>, Parameters<'a>, Option<PageOptions>, u8);
fn parse<'a>(c: &mut Cursor<'a>) -> io::Result<Pipeline<'a>> {
    parse_with(c, |_| Ok(false))
}
pub(super) fn parse_with<'a>(
    c: &mut Cursor<'a>,
    mut extension: impl FnMut(&mut Cursor<'a>) -> io::Result<bool>,
) -> io::Result<Pipeline<'a>> {
    let mut steps = Vec::new();
    let mut params = BTreeMap::new();
    let mut page = None;
    let mut dialect = 1;
    while c.more() {
        if extension(c)? {
            continue;
        } else if c.eat(b"LOAD") {
            if c.eat(b"*") {
                steps.push(Step::LoadAll);
            } else {
                let n = c.number()?;
                let end = c.end(n)?;
                let mut names = Vec::new();
                while c.i < end {
                    let src = property(c.get()?)?;
                    let alias = if c.i < end && c.eat(b"AS") {
                        if c.i >= end {
                            return Err(invalid("ERR missing LOAD alias"));
                        }
                        c.get()?
                    } else {
                        src
                    };
                    names.push((src, alias));
                }
                steps.push(Step::Load(names));
            }
        } else if c.eat(b"APPLY") {
            let expr = Expr::parse(c.get()?)?;
            if !c.eat(b"AS") {
                return Err(invalid("ERR APPLY requires AS"));
            }
            steps.push(Step::Apply(expr, c.get()?));
        } else if c.eat(b"FILTER") {
            steps.push(Step::Filter(Expr::parse(c.get()?)?));
        } else if c.eat(b"GROUPBY") {
            let count = c.number()?;
            c.end(count)?;
            let keys = (0..count)
                .map(|_| c.get().and_then(property))
                .collect::<io::Result<Vec<_>>>()?;
            let mut reducers = Vec::new();
            while c.eat(b"REDUCE") {
                let op = c.get()?;
                let n = c.number()?;
                if ![
                    b"COUNT".as_slice(),
                    b"SUM",
                    b"MIN",
                    b"MAX",
                    b"AVG",
                    b"STDDEV",
                    b"COUNT_DISTINCT",
                ]
                .iter()
                .any(|v| op.eq_ignore_ascii_case(v))
                {
                    return Err(invalid("ERR unsupported reducer"));
                }
                if n != usize::from(!op.eq_ignore_ascii_case(b"COUNT")) {
                    return Err(invalid("ERR invalid reducer arity"));
                }
                let argument = if n == 0 {
                    None
                } else {
                    Some(property(c.get()?)?)
                };
                let alias = if c.eat(b"AS") {
                    c.get()?.to_vec()
                } else {
                    [
                        b"__generated_alias".as_slice(),
                        &op.to_ascii_lowercase(),
                        argument.unwrap_or(b""),
                    ]
                    .concat()
                };
                reducers.push(Reducer {
                    op,
                    argument,
                    alias,
                });
            }
            steps.push(Step::Group(keys, reducers));
        } else if c.eat(b"SORTBY") {
            let n = c.number()?;
            let end = c.end(n)?;
            let mut keys = Vec::new();
            while c.i < end {
                let key = property(c.get()?)?;
                let descending = c.i < end && c.eat(b"DESC");
                if !descending && c.i < end {
                    c.eat(b"ASC");
                }
                keys.push((key, descending));
            }
            let max = if c.eat(b"MAX") {
                Some(c.number()?)
            } else {
                None
            };
            steps.push(Step::Sort(keys, max));
        } else if c.eat(b"LIMIT") {
            steps.push(Step::Limit(c.number()?, c.number()?));
        } else if c.eat(b"WITHCURSOR") {
            let (mut count, mut idle) = (1000, 300000);
            loop {
                if c.eat(b"COUNT") {
                    count = c.number()?;
                } else if c.eat(b"MAXIDLE") {
                    idle = c.number()?.min(300000);
                } else {
                    break;
                }
            }
            if count == 0 {
                return Err(invalid("ERR cursor count must be positive"));
            }
            page = Some(PageOptions {
                count,
                idle: std::time::Duration::from_millis(idle as u64),
            });
        } else if c.eat(b"PARAMS") {
            let n = c.number()?;
            let end = c.end(n)?;
            if n % 2 != 0 {
                return Err(invalid("ERR invalid PARAMS count"));
            }
            while c.i < end {
                params.insert(c.get()?, c.get()?);
            }
        } else if c.eat(b"DIALECT") {
            dialect = query::dialect(c)?;
        } else {
            return Err(invalid("ERR unsupported FT.AGGREGATE option"));
        }
        if steps.len() > 256 {
            return Err(invalid("ERR aggregation pipeline exceeds limit"));
        }
    }
    Ok((steps, params, page, dialect))
}
fn projected<'a>(
    hit: &'a SearchMatch<'a>,
    schema: &Schema,
    name: &[u8],
) -> io::Result<Option<Value<'a>>> {
    let Some(value) = hit.project_value(schema, name)? else {
        return Ok(None);
    };
    let raw = match value {
        SearchValue::Number(value) => return Ok(Some(Value::Number(value))),
        SearchValue::Bytes(value) => value,
    };
    if schema
        .fields
        .iter()
        .any(|f| f.name == name && matches!(f.kind, FieldKind::Numeric))
    {
        return std::str::from_utf8(&raw)
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .map(|v| Some(Value::Number(v)))
            .ok_or_else(|| invalid("SEARCH_NUMERIC_VALUE_INVALID Invalid numeric value"));
    }
    Ok(Some(Value::Bytes(raw)))
}
fn identity(value: &Value<'_>) -> (u8, Vec<u8>) {
    let kind = match value {
        Value::Null => 0,
        Value::Number(_) => 1,
        Value::Bytes(_) => 2,
    };
    (kind, value.borrowed().output().unwrap_or_default())
}
fn reduce(r: &Reducer<'_>, rows: &[Row<'_>]) -> Value<'static> {
    if r.op.eq_ignore_ascii_case(b"COUNT") {
        return Value::Number(rows.len() as f64);
    }
    let values = rows.iter().filter_map(|row| row.get(r.argument.unwrap()));
    if r.op.eq_ignore_ascii_case(b"COUNT_DISTINCT") {
        return Value::Number(values.map(identity).collect::<BTreeSet<_>>().len() as f64);
    }
    let mut count = 0f64;
    let (mut sum, mut mean, mut variance) = (0., 0., 0.);
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in values.filter_map(Value::number).filter(|n| n.is_finite()) {
        count += 1.;
        sum += x;
        min = min.min(x);
        max = max.max(x);
        let delta = x - mean;
        mean += delta / count;
        variance += delta * (x - mean);
    }
    if count == 0. {
        return Value::Null;
    }
    Value::Number(if r.op.eq_ignore_ascii_case(b"SUM") {
        sum
    } else if r.op.eq_ignore_ascii_case(b"MIN") {
        min
    } else if r.op.eq_ignore_ascii_case(b"MAX") {
        max
    } else if r.op.eq_ignore_ascii_case(b"AVG") {
        mean
    } else if count > 1. {
        (variance / (count - 1.)).sqrt()
    } else {
        0.
    })
}
fn charge(used: &mut usize, bytes: usize) -> io::Result<()> {
    *used = used.saturating_add(bytes);
    if *used > 256 * 1024 * 1024 {
        return Err(invalid("ERR aggregation exceeds memory budget"));
    }
    Ok(())
}
fn group<'a>(
    rows: Vec<Row<'a>>,
    keys: &[&[u8]],
    reducers: &[Reducer<'_>],
    charged: &mut usize,
) -> io::Result<Vec<Row<'a>>> {
    type GroupKey = Vec<Option<(u8, Vec<u8>)>>;
    let mut groups = BTreeMap::<GroupKey, Vec<Row<'a>>>::new();
    for row in rows {
        let key = keys
            .iter()
            .map(|key| {
                let value = row.get(key);
                charge(charged, value.map_or(0, Value::size).saturating_add(64))?;
                Ok(value.map(identity))
            })
            .collect::<io::Result<_>>()?;
        groups.entry(key).or_default().push(row);
    }
    groups
        .into_values()
        .map(|rows| {
            let mut grouped = Row {
                values: Vec::new(),
                visible: Vec::new(),
                source: None,
            };
            for &name in keys {
                let value = rows[0]
                    .get(name)
                    .map_or(Value::Null, |v| v.borrowed().into_owned());
                charge(charged, name.len() * 2 + value.size() + 96)?;
                grouped.insert(name, value, true);
            }
            for reducer in reducers {
                let value = reduce(reducer, &rows);
                charge(charged, reducer.alias.len() * 2 + value.size() + 96)?;
                grouped.insert(&reducer.alias, value, true);
            }
            Ok(grouped)
        })
        .collect()
}
pub(super) struct Results {
    pub rows: Vec<Values>,
    pub total: usize,
    pub page: Option<PageOptions>,
}
pub(super) struct Seed<'a> {
    pub hit: &'a SearchMatch<'a>,
    pub values: Vec<(Vec<u8>, Value<'a>)>,
    pub visible: Vec<Vec<u8>>,
}
pub(super) fn execute(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    mut c: Cursor<'_>,
) -> io::Result<Results> {
    let expression = c.get()?;
    let (steps, params, page, dialect) = parse(&mut c)?;
    let (filter, knn, label) = query::parse(expression, &params)?;
    let hits = index.query_with_dialect(filter, knn, dialect)?;
    let seeds = hits
        .iter()
        .map(|hit| Seed {
            hit,
            values: hit
                .distance
                .map(|distance| vec![(label.clone(), Value::Number(distance))])
                .unwrap_or_default(),
            visible: Vec::new(),
        })
        .collect();
    let names: Vec<_> = (!label.is_empty())
        .then_some(label.as_slice())
        .into_iter()
        .collect();
    evaluate(db, id, index, seeds, steps, page, &names)
}
/// Apply the shared aggregation pipeline to a borrowed document snapshot.
/// Initial values may include fused scores or other query-produced fields.
pub(super) fn evaluate(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    seeds: Vec<Seed<'_>>,
    steps: Vec<Step<'_>>,
    page: Option<PageOptions>,
    names: &[&[u8]],
) -> io::Result<Results> {
    let schema = index.schema();
    let mut charged = 0usize;
    let mut rows = seeds
        .into_iter()
        .map(|seed| {
            let hit = seed.hit;
            charge(&mut charged, 128)?;
            let mut row = Row {
                values: Vec::new(),
                visible: Vec::new(),
                source: Some(hit),
            };
            for field in &schema.fields {
                if let Some(value) = projected(hit, schema, &field.name)? {
                    charge(&mut charged, field.name.len() + value.size() + 64)?;
                    row.insert(&field.name, value, false);
                }
            }
            for (name, value) in seed.values {
                charge(&mut charged, name.len() + value.size() + 64)?;
                row.insert(&name, value, false);
            }
            row.visible = seed.visible;
            Ok(row)
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut total = rows.len();
    let mut available = schema
        .fields
        .iter()
        .filter(|f| f.options.sortable)
        .map(|f| f.name.clone())
        .collect::<BTreeSet<_>>();
    available.extend(names.iter().map(|name| name.to_vec()));
    for step in steps {
        match step {
            Step::LoadAll => {
                let mut loaded = Vec::with_capacity(rows.len());
                for mut row in rows {
                    if let Some(source) = row.source {
                        let Some(fields) = super::loader::load(db, id, schema.source, source)?
                        else {
                            continue;
                        };
                        let current = source.with_fields(&fields);
                        for (name, raw) in fields.iter()? {
                            let value = projected(&current, schema, name)?
                                .map(Value::into_owned)
                                .unwrap_or_else(|| Value::Bytes(Cow::Owned(raw.to_vec())));
                            charge(&mut charged, name.len() * 2 + value.size() + 96)?;
                            row.insert(name, value, true);
                            available.insert(name.to_vec());
                        }
                    }
                    loaded.push(row);
                }
                rows = loaded;
                total = rows.len();
            }
            Step::Apply(expr, name) => {
                expr.validate(&available)?;
                available.insert(name.to_vec());
                for row in &mut rows {
                    let value = expr
                        .evaluate(&|name| row.get(name).map(Value::borrowed))?
                        .into_owned();
                    charge(&mut charged, name.len() * 2 + value.size() + 96)?;
                    row.insert(name, value, true);
                }
            }
            Step::Filter(expr) => {
                expr.validate(&available)?;
                let mut selected = Vec::new();
                for row in rows {
                    if expr
                        .evaluate(&|name| row.get(name).map(Value::borrowed))?
                        .truth()
                    {
                        selected.push(row);
                    }
                }
                rows = selected;
                total = rows.len();
            }
            Step::Load(fields) => {
                available.extend(fields.iter().map(|(_, alias)| alias.to_vec()));
                let mut loaded = Vec::with_capacity(rows.len());
                for mut row in rows {
                    let current_fields = if let Some(source) = row.source {
                        let Some(content) = super::loader::load(db, id, schema.source, source)?
                        else {
                            continue;
                        };
                        Some(content)
                    } else {
                        None
                    };
                    for &(source, alias) in &fields {
                        let value = if names.contains(&source) {
                            row.get(source).map(|value| value.borrowed().into_owned())
                        } else if let (Some(hit), Some(content)) =
                            (row.source, current_fields.as_ref())
                        {
                            projected(&hit.with_fields(content), schema, source)?
                                .map(Value::into_owned)
                        } else {
                            row.get(source).map(|value| value.borrowed().into_owned())
                        };
                        if let Some(value) = value {
                            charge(&mut charged, alias.len() * 2 + value.size() + 96)?;
                            row.insert(alias, value, true);
                        }
                    }
                    loaded.push(row);
                }
                rows = loaded;
                total = rows.len();
            }
            Step::Group(keys, reducers) => {
                for name in keys
                    .iter()
                    .copied()
                    .chain(reducers.iter().filter_map(|r| r.argument))
                {
                    if !available.contains(name) && !schema.fields.iter().any(|f| f.name == name) {
                        return Err(property_missing(name));
                    }
                }
                available = keys
                    .iter()
                    .map(|n| n.to_vec())
                    .chain(reducers.iter().map(|r| r.alias.clone()))
                    .collect();
                rows = group(rows, &keys, &reducers, &mut charged)?;
                total = rows.len();
            }
            Step::Limit(offset, count) => {
                rows = rows.into_iter().skip(offset).take(count).collect();
            }
            Step::Sort(keys, max) => {
                for &(name, _) in &keys {
                    if !available.contains(name) {
                        if !schema.fields.iter().any(|f| f.name == name) {
                            return Err(property_missing(name));
                        }
                        available.insert(name.to_vec());
                        for row in &mut rows {
                            if row.get(name).is_some() && !row.visible.iter().any(|key| key == name)
                            {
                                row.visible.push(name.to_vec());
                            }
                        }
                    }
                }
                rows.sort_by(|a, b| {
                    keys.iter()
                        .map(|(key, descending)| {
                            let (a, b) = (a.get(key), b.get(key));
                            if a.is_none() || b.is_none() {
                                return a.is_none().cmp(&b.is_none());
                            }
                            let cmp = a
                                .unwrap()
                                .compare(b.unwrap())
                                .unwrap_or(std::cmp::Ordering::Equal);
                            if *descending { cmp.reverse() } else { cmp }
                        })
                        .find(|r| !r.is_eq())
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                if let Some(n) = max {
                    rows.truncate(n);
                }
            }
        }
    }
    let rows = rows
        .into_iter()
        .map(|mut row| {
            row.visible
                .into_iter()
                .filter_map(|name| {
                    let i = row.values.iter().position(|(key, _)| key == &name)?;
                    Some((name, row.values.swap_remove(i).1.into_owned()))
                })
                .collect()
        })
        .collect();
    Ok(Results { rows, total, page })
}
fn property_missing(name: &[u8]) -> io::Error {
    invalid(format!(
        "SEARCH_PROP_NOT_FOUND Property not loaded nor in pipeline: `{}`",
        String::from_utf8_lossy(name)
    ))
}
pub(super) fn emit(
    rows: &[Values],
    total: usize,
    v: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let modern = v == RespVersion::Resp3;
    if modern {
        out.extend_from_slice(b"%5\r\n+attributes\r\n*0\r\n+format\r\n+STRING\r\n+results\r\n");
        header(out, b'*', rows.len());
    } else {
        header(out, b'*', rows.len() + 1);
        int(out, total as i64);
    }
    for row in rows {
        if modern {
            out.extend_from_slice(b"%2\r\n+extra_attributes\r\n");
            header(out, b'%', row.len());
        } else {
            header(out, b'*', row.len() * 2);
        }
        for (key, value) in row {
            if out
                .len()
                .saturating_add(key.len())
                .saturating_add(value.size())
                > crate::limits::MAX_FRAME
            {
                return Err(invalid("ERR aggregation reply exceeds limit"));
            }
            bulk(out, Some(key));
            match value {
                Value::Null => out.extend_from_slice(resp::nil(v)),
                Value::Bytes(value) => {
                    bulk(out, Some(value));
                }
                Value::Number(number) => {
                    bulk(out, Some(&Value::Number(*number).output().unwrap()));
                }
            }
        }
        if modern {
            out.extend_from_slice(b"+values\r\n*0\r\n");
        }
    }
    if modern {
        out.extend_from_slice(b"+total_results\r\n");
        int(out, total as i64);
        out.extend_from_slice(b"+warning\r\n*0\r\n");
    }
    Ok(())
}
