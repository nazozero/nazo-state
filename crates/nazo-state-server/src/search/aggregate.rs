//! Aggregation pipelines over the same indexed document snapshot as SEARCH.
#[path = "aggregate/continuation.rs"]
mod continuation;
#[path = "aggregate/distributed.rs"]
pub(crate) mod distributed;
#[path = "aggregate/reducer.rs"]
mod reducer;
use super::{
    Cursor,
    expression::{Emit, Expr, Value},
    header, invalid, query,
};
use crate::{
    resp::{bulk, int},
    resp_codec::RespVersion,
};
pub(super) use continuation::Continuation;
use nazo_state::native::search::{Schema, SearchIndex, SearchMatch};
pub(super) use reducer::Reducer;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

pub(crate) type Values = Vec<(Vec<u8>, Value<'static>)>;
#[derive(Clone, Copy)]
enum Source<'a> {
    Local(&'a SearchMatch<'a>),
    #[cfg(feature = "cluster")]
    Remote(usize),
    Group,
}
impl<'a> Source<'a> {
    fn hit(self) -> Option<&'a SearchMatch<'a>> {
        match self {
            Self::Local(hit) => Some(hit),
            _ => None,
        }
    }
}
struct Row<'a> {
    values: Vec<(Vec<u8>, Value<'a>)>,
    visible: Vec<Vec<u8>>,
    source: Source<'a>,
}
impl<'a> Row<'a> {
    fn get(&self, key: &[u8]) -> Option<&Value<'a>> {
        self.values.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn expose(&mut self, name: &[u8]) {
        if !self.visible.iter().any(|key| key == name) {
            self.visible.push(name.to_vec());
        }
    }
    fn expose_existing(&mut self, name: &[u8]) {
        if self.get(name).is_some() {
            self.expose(name);
        }
    }
    fn insert(&mut self, name: &[u8], value: Value<'a>, visible: bool) {
        if let Some((_, old)) = self.values.iter_mut().find(|(k, _)| k == name) {
            *old = value;
        } else {
            self.values.push((name.to_vec(), value));
        }
        if visible {
            self.expose(name);
        }
    }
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
    pub index_limit: usize,
}
pub(super) type Parameters<'a> = BTreeMap<&'a [u8], &'a [u8]>;
pub(super) type Pipeline<'a> = (Vec<Step<'a>>, Parameters<'a>, Option<PageOptions>, u8);
fn parse<'a>(
    c: &mut Cursor<'a>,
    settings: &super::config::Settings,
) -> io::Result<(Pipeline<'a>, nazo_state::native::search::QueryOptions)> {
    let mut language = None;
    let mut query_phase = true;
    let mut options = settings.query(None);
    let (mut steps, params, page, dialect) = parse_with(
        c,
        |c| {
            if [
                b"LOAD".as_slice(),
                b"APPLY",
                b"FILTER",
                b"GROUPBY",
                b"SORTBY",
                b"LIMIT",
                b"WITHCURSOR",
            ]
            .iter()
            .any(|word| c.a.at(c.i).eq_ignore_ascii_case(word))
            {
                query_phase = false;
            }
            if query_phase && c.eat(b"LANGUAGE") {
                language = Some(query::language_argument(c)?);
                Ok(true)
            } else {
                Ok(false)
            }
        },
        settings,
    )?;
    options.language = language.map(query::parse_language).transpose()?;
    options.dialect = dialect;
    if !steps.iter().any(|step| matches!(step, Step::Limit(..))) {
        steps.push(Step::Limit(0, settings.max_aggregate));
    }
    Ok(((steps, params, page, dialect), options))
}
pub(super) fn parse_with<'a>(
    c: &mut Cursor<'a>,
    mut extension: impl FnMut(&mut Cursor<'a>) -> io::Result<bool>,
    settings: &super::config::Settings,
) -> io::Result<Pipeline<'a>> {
    let mut steps = Vec::new();
    let mut params = BTreeMap::new();
    let mut page = None;
    let mut dialect = settings.dialect;
    let mut arrange = None;
    while c.more() {
        if extension(c)? {
            continue;
        }
        if c.eat(b"LOAD") {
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
                c.end(n)?;
                let args = (0..n).map(|_| c.get()).collect::<io::Result<Vec<_>>>()?;
                let mut reducer = Reducer::parse(op, &args)?;
                if c.eat(b"AS") {
                    reducer.alias = c.get()?.to_vec();
                }
                reducers.push(reducer);
            }
            steps.push(Step::Group(keys, reducers));
            arrange = None;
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
            match arrange {
                Some(at) => match steps.get_mut(at) {
                    Some(Step::Limit(_, count)) => {
                        if let Some(max) = max {
                            *count = max;
                        }
                        steps.insert(at, Step::Sort(keys, None));
                    }
                    _ => {
                        return Err(invalid(
                            "SEARCH_PARSE_ARGS Multiple SORTBY steps are not allowed. Sort multiple fields in a single step",
                        ));
                    }
                },
                None => {
                    arrange = Some(steps.len());
                    steps.push(Step::Sort(keys, max));
                }
            }
        } else if c.eat(b"LIMIT") {
            let (offset, count) = (c.number()?, c.number()?);
            settings.limit(offset, count, true)?;
            if offset != 0 && count == 0 {
                return Err(invalid(
                    "SEARCH_LIMIT_OVER The `offset` of the LIMIT must be 0 when `num` is 0",
                ));
            }
            let limit = Step::Limit(offset, count);
            match arrange {
                Some(at) => {
                    let at = if let Step::Sort(_, max) = &mut steps[at] {
                        *max = None;
                        at + 1
                    } else {
                        at
                    };
                    if matches!(steps.get(at), Some(Step::Limit(_, _))) {
                        steps[at] = limit;
                    } else {
                        steps.insert(at, limit);
                    }
                }
                None => {
                    arrange = Some(steps.len());
                    steps.push(limit);
                }
            }
        } else if c.eat(b"WITHCURSOR") {
            let (mut count, mut idle) = (1000, settings.cursor_idle);
            loop {
                if c.eat(b"COUNT") {
                    count = c.number()?;
                } else if c.eat(b"MAXIDLE") {
                    idle = (c.number()? as u64).min(settings.cursor_idle);
                } else {
                    break;
                }
            }
            if count == 0 {
                return Err(invalid("ERR cursor count must be positive"));
            }
            page = Some(PageOptions {
                count,
                idle: std::time::Duration::from_millis(idle),
                index_limit: settings.cursor_limit,
            });
        } else if c.eat(b"PARAMS") {
            query::parameters(c, &mut params)?;
        } else if c.eat(b"DIALECT") {
            dialect = query::dialect(c)?;
        } else {
            return Err(super::unknown_argument(c.a.at(c.i), c.i));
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
    dialect: u8,
    retained: bool,
) -> io::Result<Option<Value<'a>>> {
    if name == b"__key" {
        return Ok(Some(Value::Bytes(Cow::Borrowed(hit.name))));
    }
    hit.project_expression(schema, name, dialect, retained)
}
fn loaded(value: Value<'_>) -> Value<'_> {
    match value {
        Value::Dual(value) if value.render_first => {
            if matches!(value.value, Value::Null) && value.rendered == b"null".as_slice() {
                Value::Null
            } else {
                Value::Bytes(value.rendered)
            }
        }
        value => value,
    }
}

pub(super) struct Budget {
    used: usize,
    limit: usize,
}
impl Budget {
    pub(super) fn new(script: bool) -> Self {
        Self {
            used: 0,
            limit: if script {
                4 * 1024 * 1024
            } else {
                256 * 1024 * 1024
            },
        }
    }
    fn release(&mut self, bytes: usize) {
        self.used = self.used.saturating_sub(bytes);
    }
}
fn charge(used: &mut Budget, bytes: usize) -> io::Result<()> {
    used.used = used.used.saturating_add(bytes);
    if used.used > used.limit {
        return Err(invalid("ERR aggregation exceeds memory budget"));
    }
    Ok(())
}
fn group_identity(value: &Value<'_>) -> (u8, Vec<u8>) {
    if let Value::Dual(value) = value {
        return group_identity(&value.value);
    }
    let kind = match value {
        Value::Null | Value::Missing => 0,
        Value::Number(_) => 1,
        Value::Bytes(_) => 2,
        Value::Array(_) => 3,
        Value::Map(_) => 4,
        Value::Dual(_) => unreachable!(),
    };
    let bytes = if kind < 3 {
        value.borrowed().output().unwrap_or_default()
    } else {
        reducer::identity(value)
    };
    (kind, bytes)
}
fn group<'a>(
    rows: Vec<Row<'a>>,
    keys: &[&[u8]],
    reducers: &[Reducer<'_>],
    charged: &mut Budget,
    max_groups: usize,
) -> io::Result<Vec<Row<'a>>> {
    type GroupKey = Vec<Option<(u8, Vec<u8>)>>;
    let mut groups = BTreeMap::<GroupKey, Vec<Row<'a>>>::new();
    for row in rows {
        let key = keys
            .iter()
            .map(|key| {
                let value = row.get(key);
                charge(charged, value.map_or(0, Value::size).saturating_add(64))?;
                Ok(value.map(group_identity))
            })
            .collect::<io::Result<_>>()?;
        groups.entry(key).or_default().push(row);
        if groups.len() > max_groups {
            return Err(invalid(format!(
                "SEARCH_LIMIT_OVER Aggregate GROUPBY exceeded MAX_AGGREGATE_GROUPS limit of {max_groups} groups"
            )));
        }
    }
    groups
        .into_values()
        .map(|rows| {
            let mut grouped = Row {
                values: Vec::new(),
                visible: Vec::new(),
                source: Source::Group,
            };
            for &name in keys {
                let value = rows[0]
                    .get(name)
                    .map_or(Value::Missing, |v| v.borrowed().into_owned());
                charge(charged, name.len() * 2 + value.size() + 96)?;
                grouped.insert(name, value, true);
            }
            for reducer in reducers {
                let value = reducer.apply(&rows, charged)?;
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
    pub continuation: Option<Continuation>,
    pub prefix_expansions_limited: bool,
}
pub(super) struct Seed<'a> {
    pub hit: &'a SearchMatch<'a>,
    pub values: Vec<(Vec<u8>, Value<'a>)>,
    pub visible: Vec<Vec<u8>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Input {
    Documents,
    Fused,
    #[cfg(feature = "cluster")]
    Distributed {
        candidates: Option<usize>,
        modern: bool,
    },
}
pub(super) struct Evaluation<'a> {
    pub page: Option<PageOptions>,
    pub query_fields: &'a [&'a [u8]],
    pub expose_implicit: bool,
    pub input: Input,
    pub prefix_expansions_limited: bool,
    pub settings: &'a super::config::Settings,
    pub dialect: u8,
    pub script: bool,
}
pub(super) fn execute_profile(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    settings: &super::config::Settings,
    profile: Option<&mut super::profile::Trace>,
) -> io::Result<Results> {
    execute_with_budget(db, id, index, c, settings, profile, false)
}
pub(super) fn execute_with_budget(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    mut c: Cursor<'_>,
    settings: &super::config::Settings,
    mut profile: Option<&mut super::profile::Trace>,
    script: bool,
) -> io::Result<Results> {
    let expression = c.get()?;
    let ((steps, params, page, dialect), mut options) = parse(&mut c, settings)?;
    if script {
        options.deadline = Some(std::time::Instant::now() + std::time::Duration::from_millis(50));
    }
    if profile.is_some() && page.is_some() {
        return Err(invalid("FT.PROFILE does not support cursor"));
    }
    let (filter, knn, label) = query::parse(expression, dialect, &params)?;
    if page.is_some() {
        index.enable_document_lookup()?;
    }
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Parse arguments", 0);
    }
    let report = index.query_with_parameters(&filter, knn, options, &[], Some(&params))?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.index(report.postings_read, report.prefix_expansions_limited);
        trace.mark("Filter and score", report.matches.len());
    }
    let hits = report.matches;
    if script
        && hits.len().saturating_mul(steps.len().max(1))
            > crate::script_budget::SCRIPT_COLLECTION_WORK
    {
        return Err(invalid("ERR script aggregation exceeds work budget"));
    }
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
    let result = evaluate(
        db,
        id,
        index,
        seeds,
        steps,
        Evaluation {
            page,
            query_fields: &names,
            expose_implicit: true,
            input: Input::Documents,
            prefix_expansions_limited: report.prefix_expansions_limited,
            settings,
            dialect,
            script,
        },
    )?;
    if let Some(trace) = profile {
        trace.mark("Aggregate", result.rows.len());
    }
    Ok(result)
}
/// Apply the shared aggregation pipeline to a borrowed document snapshot.
/// Initial values may include fused scores or other query-produced fields.
pub(super) fn evaluate(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    seeds: Vec<Seed<'_>>,
    steps: Vec<Step<'_>>,
    options: Evaluation<'_>,
) -> io::Result<Results> {
    let schema = index.schema();
    let dialect = options.dialect;
    let mut charged = Budget::new(options.script);
    let rows = seeds
        .into_iter()
        .map(|seed| {
            let hit = seed.hit;
            charge(&mut charged, 128)?;
            let mut row = Row {
                values: Vec::new(),
                visible: Vec::new(),
                source: Source::Local(hit),
            };
            for field in &schema.fields {
                if let Some(value) = projected(hit, schema, &field.name, dialect, true)? {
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
    pipeline(db, id, schema, rows, steps, options, charged)
}

struct PipelineStages<'a, E> {
    db: &'a E,
    id: nazo_state::DatabaseId,
    schema: &'a Schema,
    dialect: u8,
    distributed: bool,
    expose_implicit: bool,
    available: BTreeSet<Vec<u8>>,
    loaded_names: BTreeSet<Vec<u8>>,
    charged: Budget,
}
impl<E: crate::engine::Engine> PipelineStages<'_, E> {
    fn register_loaded(&mut self, name: &[u8]) {
        if !self.available.contains(name) {
            self.available.insert(name.to_vec());
        }
        if !self.loaded_names.contains(name) {
            self.loaded_names.insert(name.to_vec());
        }
    }
    fn expression_properties(&self, expr: &Expr) -> io::Result<Vec<Vec<u8>>> {
        expr.validate(&self.available)?;
        Ok(if self.expose_implicit {
            expr.properties()
        } else {
            Vec::new()
        })
    }
    fn load_all<'r>(&mut self, rows: Vec<Row<'r>>) -> io::Result<Vec<Row<'r>>> {
        let mut selected = Vec::with_capacity(rows.len());
        for mut row in rows {
            if let Some(source) = row.source.hit() {
                let Some(fields) =
                    super::loader::load(self.db, self.id, self.schema.source, source)?
                else {
                    continue;
                };
                let current = source.with_fields(&fields);
                for (name, raw) in fields.iter()? {
                    let value = projected(&current, self.schema, name, self.dialect, false)?
                        .map(Value::into_owned)
                        .unwrap_or_else(|| Value::Bytes(Cow::Owned(raw.to_vec())));
                    charge(&mut self.charged, name.len() * 2 + value.size() + 96)?;
                    row.insert(name, value, true);
                    self.register_loaded(name);
                }
            } else {
                #[cfg(feature = "cluster")]
                if matches!(row.source, Source::Remote(_)) {
                    for name in &row.visible {
                        self.register_loaded(name);
                    }
                }
            }
            selected.push(row);
        }

        Ok(selected)
    }
    fn apply(&mut self, rows: &mut [Row<'_>], expr: Expr, name: &[u8]) -> io::Result<()> {
        let properties = self.expression_properties(&expr)?;
        self.register_loaded(name);
        for row in rows {
            // A distributed projection is exposed before any implicit
            // inputs, but explicitly loaded fields retain their slots.
            #[cfg(feature = "cluster")]
            if matches!(row.source, Source::Remote(_)) {
                row.expose(name);
            }
            for property in &properties {
                row.expose(property);
            }
            let value = expr
                .evaluate(&|name| row.get(name).map(Value::borrowed))?
                .into_owned();
            charge(&mut self.charged, name.len() * 2 + value.size() + 96)?;
            row.insert(name, value, true);
        }
        Ok(())
    }
    fn filter<'r>(
        &self,
        rows: Vec<Row<'r>>,
        expr: Expr,
        names: &[&[u8]],
        has_candidates: bool,
    ) -> io::Result<Vec<Row<'r>>> {
        let properties = self.expression_properties(&expr)?;

        let mut selected = Vec::new();
        for mut row in rows {
            if self.distributed && has_candidates {
                for field in names {
                    row.expose_existing(field);
                }
            }
            for property in &properties {
                row.expose(property);
            }
            if expr
                .evaluate(&|name| row.get(name).map(Value::borrowed))?
                .truth()
            {
                selected.push(row);
            }
        }

        Ok(selected)
    }
    fn load<'r>(
        &mut self,
        rows: Vec<Row<'r>>,
        fields: &[(&[u8], &[u8])],
    ) -> io::Result<Vec<Row<'r>>> {
        let plan: Vec<_> = fields
            .iter()
            .map(|&(source, alias)| {
                let existing = if self.loaded_names.contains(alias) {
                    Some(alias)
                } else if query::sortable_value(self.schema, source) {
                    Some(source)
                } else {
                    None
                };
                (source, alias, existing)
            })
            .collect();
        for &(_, alias) in fields {
            self.register_loaded(alias);
        }
        let needs_document = plan.iter().any(|(_, _, existing)| existing.is_none());
        let mut selected = Vec::with_capacity(rows.len());
        for mut row in rows {
            let current_fields = if needs_document && let Some(source) = row.source.hit() {
                let Some(content) =
                    super::loader::load(self.db, self.id, self.schema.source, source)?
                else {
                    continue;
                };
                Some(content)
            } else {
                None
            };
            for &(source, alias, existing) in &plan {
                let value = if existing.is_none()
                    && let (Some(hit), Some(content)) = (row.source.hit(), current_fields.as_ref())
                {
                    projected(
                        &hit.with_fields(content),
                        self.schema,
                        source,
                        self.dialect,
                        false,
                    )?
                    .map(Value::into_owned)
                } else {
                    row.get(existing.unwrap_or(source))
                        .map(|value| loaded(value.borrowed()).into_owned())
                };
                if let Some(value) = value {
                    charge(&mut self.charged, alias.len() * 2 + value.size() + 96)?;
                    row.insert(alias, value, true);
                }
            }
            selected.push(row);
        }

        Ok(selected)
    }
    fn group<'r>(
        &mut self,
        rows: Vec<Row<'r>>,
        keys: &[&[u8]],
        reducers: &[Reducer<'_>],
        max_groups: usize,
    ) -> io::Result<Vec<Row<'r>>> {
        for name in keys
            .iter()
            .copied()
            .chain(reducers.iter().flat_map(Reducer::keys))
        {
            if !self.available.contains(name) && !self.schema.fields.iter().any(|f| f.name == name)
            {
                if self.distributed {
                    let property = String::from_utf8_lossy(name);
                    return Err(invalid(if keys.contains(&name) {
                        format!("SEARCH_PROP_NOT_FOUND No such property `{property}`")
                    } else {
                        format!(
                            "SEARCH_PROP_NOT_FOUND Property not loaded nor in pipeline: `{property}`"
                        )
                    }));
                }
                return Err(property_missing(name));
            }
        }
        self.available = keys
            .iter()
            .map(|n| n.to_vec())
            .chain(reducers.iter().map(|r| r.alias.clone()))
            .collect();
        self.loaded_names = self.available.clone();
        group(rows, keys, reducers, &mut self.charged, max_groups)
    }
    fn sort(
        &mut self,
        rows: &mut Vec<Row<'_>>,
        keys: &[(&[u8], bool)],
        max: Option<usize>,
    ) -> io::Result<()> {
        for &(name, _) in keys {
            if !self.available.contains(name) {
                if !self.schema.fields.iter().any(|f| f.name == name) {
                    if self.distributed {
                        return Err(invalid(format!(
                            "SEARCH_PROP_NOT_FOUND Property `{}` not loaded nor in schema",
                            String::from_utf8_lossy(name)
                        )));
                    }
                    return Err(property_missing(name));
                }
                for row in &mut *rows {
                    let Some(hit) = row.source.hit() else {
                        continue;
                    };
                    let Some(value) = super::loader::project(
                        self.db,
                        self.id,
                        self.schema,
                        hit,
                        name,
                        self.dialect,
                    )?
                    else {
                        row.values.retain(|(key, _)| key != name);
                        continue;
                    };
                    charge(&mut self.charged, name.len() * 2 + value.size() + 96)?;
                    row.insert(name, value, false);
                }
                self.register_loaded(name);
            }
            if self.expose_implicit {
                for row in &mut *rows {
                    row.expose_existing(name);
                }
            }
        }
        let mut sort_error = None;
        rows.sort_by(|a, b| {
            keys.iter()
                .map(|(key, descending)| {
                    let (a, b) = (a.get(key), b.get(key));
                    let (Some(a), Some(b)) = (a, b) else {
                        return a.is_none().cmp(&b.is_none());
                    };
                    let cmp = a.sort_compare(b).unwrap_or_else(|error| {
                        sort_error.get_or_insert(error);
                        std::cmp::Ordering::Equal
                    });
                    if *descending { cmp.reverse() } else { cmp }
                })
                .find(|r| !r.is_eq())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(error) = sort_error {
            return Err(error);
        }
        if let Some(n) = max {
            rows.truncate(n);
        }
        Ok(())
    }
}
fn pipeline(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    schema: &Schema,
    mut rows: Vec<Row<'_>>,
    mut steps: Vec<Step<'_>>,
    options: Evaluation<'_>,
    charged: Budget,
) -> io::Result<Results> {
    let Evaluation {
        page,
        query_fields: names,
        expose_implicit,
        input,
        prefix_expansions_limited,
        settings,
        dialect,
        script,
    } = options;
    #[cfg(feature = "cluster")]
    let distributed = matches!(input, Input::Distributed { .. });
    #[cfg(not(feature = "cluster"))]
    let distributed = false;
    #[cfg(feature = "cluster")]
    let candidates = match input {
        Input::Distributed { candidates, .. } => candidates,
        _ => None,
    };
    #[cfg(not(feature = "cluster"))]
    let candidates: Option<usize> = None;
    let mut materialized = input == Input::Fused || candidates.is_some();
    let mut grouped = false;
    for step in &steps {
        if matches!(step, Step::Group(_, _)) {
            grouped = true;
        }
        if grouped && matches!(step, Step::Load(_) | Step::LoadAll) {
            return Err(invalid(
                "SEARCH_QUERY_BAD LOAD cannot be applied after projectors or reducers",
            ));
        }
    }
    let count_only = steps.iter().any(|step| matches!(step, Step::Limit(0, 0)));
    // Distributed pages belong to this coordinator. Finish deferred loads
    // against the projected shard values before creating the continuation.
    let boundary = if count_only || distributed {
        steps.len().checked_sub(1)
    } else {
        steps
            .iter()
            .rposition(|step| matches!(step, Step::Sort(_, _) | Step::Group(_, _)))
    };
    let deferred = page
        .as_ref()
        .map(|_| steps.split_off(boundary.map_or(0, |at| at + 1)));
    // KNN reports all local candidates until the pipeline replaces the
    // count. Only the global neighbours enter filters, groups and pages.
    let mut total = candidates.unwrap_or(rows.len());
    let mut count_total = None;
    let mut stages = PipelineStages {
        db,
        id,
        schema,
        dialect,
        distributed,
        expose_implicit,
        available: BTreeSet::new(),
        loaded_names: BTreeSet::new(),
        charged,
    };
    for field in &schema.fields {
        if query::retains_sortable_value(schema.source, field) {
            stages.register_loaded(&field.name);
        } else if field.options.sortable {
            stages.available.insert(field.name.clone());
        }
    }
    for name in names {
        stages.register_loaded(name);
    }
    let mut steps = steps.into_iter().peekable();
    while let Some(step) = steps.next() {
        match step {
            Step::LoadAll => {
                rows = stages.load_all(rows)?;
                if !distributed {
                    total = rows.len();
                }
            }
            Step::Apply(expr, name) => {
                stages.apply(&mut rows, expr, name)?;
            }
            Step::Filter(expr) => {
                let initial = rows.len();
                rows = stages.filter(rows, expr, names, candidates.is_some())?;
                if !distributed {
                    total = rows.len();
                } else if !count_only {
                    total = total.saturating_sub(initial - rows.len());
                }
            }
            Step::Load(fields) => {
                rows = stages.load(rows, &fields)?;
                if !distributed {
                    total = rows.len();
                }
            }
            Step::Group(keys, reducers) => {
                rows = stages.group(
                    rows,
                    &keys,
                    &reducers,
                    if script {
                        settings
                            .max_groups
                            .min(crate::script_budget::SCRIPT_COLLECTION_WORK)
                    } else {
                        settings.max_groups
                    },
                )?;
                total = rows.len();
                materialized = true;
            }
            Step::Limit(offset, count) => {
                if count == 0 {
                    count_total.get_or_insert(total);
                } else if !materialized {
                    total = total.min(offset.saturating_add(count));
                }
                rows = rows.into_iter().skip(offset).take(count).collect();
            }
            Step::Sort(keys, max) => {
                // RESP3 counts the entries returned by each shard's sorted
                // page. Prior grouping or KNN has already combined the rows.
                #[cfg(feature = "cluster")]
                if !materialized
                    && matches!(input, Input::Distributed { modern: true, .. })
                    && let Some(Step::Limit(offset, count)) = steps.peek()
                    && *count != 0
                {
                    let cap = offset.saturating_add(*count);
                    total = rows.chunk_by(|a, b| {
                        matches!((a.source, b.source), (Source::Remote(x), Source::Remote(y)) if x == y)
                    }).map(|shard| shard.len().min(cap)).sum();
                }
                materialized = true;
                stages.sort(&mut rows, &keys, max)?;
            }
        }
    }
    let total = count_total.unwrap_or(total);
    if let Some(steps) = deferred {
        if distributed {
            for row in &mut rows {
                row.values.retain(|(key, _)| row.visible.contains(key));
            }
        }
        let continuation = Continuation::new(
            rows,
            schema,
            steps,
            stages.available,
            stages.loaded_names,
            boundary.map(|_| total),
            dialect,
        )?;
        return Ok(Results {
            rows: Vec::new(),
            total: 0,
            page,
            continuation: Some(continuation),
            prefix_expansions_limited,
        });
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
    Ok(Results {
        rows,
        total,
        page,
        continuation: None,
        prefix_expansions_limited,
    })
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
    prefix_expansions_limited: bool,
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
            value.emit(out, v, false)?;
        }
        if modern {
            out.extend_from_slice(b"+values\r\n*0\r\n");
        }
    }
    if modern {
        out.extend_from_slice(b"+total_results\r\n");
        int(out, total as i64);
        out.extend_from_slice(b"+warning\r\n");
        query::emit_warnings(out, prefix_expansions_limited);
    }
    Ok(())
}

/// The aggregate pipeline already owns its materialized rows. A scripting
/// caller consumes that result, never a RESP serialization of it.
#[cfg(feature = "lua")]
pub struct AggregatePage {
    pub(crate) rows: Vec<Values>,
    pub(crate) total: usize,
    pub(crate) prefix_expansions_limited: bool,
    pub(crate) cursor: Option<u64>,
    pub(crate) bound: usize,
}

#[cfg(feature = "lua")]
impl AggregatePage {
    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) -> io::Result<()> {
        if self.cursor.is_some() {
            header(out, b'*', 2);
        }
        emit(
            &self.rows,
            self.total,
            self.prefix_expansions_limited,
            version,
            out,
        )?;
        if let Some(cursor) = self.cursor {
            int(out, cursor as i64);
        }
        Ok(())
    }
}

#[cfg(feature = "lua")]
pub(super) fn reply_bound(
    rows: &[Values],
    version: RespVersion,
    cursor: bool,
) -> io::Result<usize> {
    fn value(v: &Value<'_>, depth: usize, nodes: &mut usize, bytes: &mut usize) -> Option<()> {
        if depth > 16 {
            return None;
        }
        *nodes = nodes.checked_add(1)?;
        *bytes = bytes.checked_add(48)?;
        match v {
            Value::Bytes(s) => {
                if s.len() > crate::script_budget::SCRIPT_VALUE_BYTES {
                    return None;
                }
                *bytes = bytes.checked_add(s.len())?;
            }
            Value::Dual(v) if v.render_first => value(&v.value, depth + 1, nodes, bytes)?,
            Value::Dual(v) => {
                if v.rendered.len() > crate::script_budget::SCRIPT_VALUE_BYTES {
                    return None;
                }
                *bytes = bytes.checked_add(v.rendered.len())?;
            }
            Value::Array(values) => {
                for v in values {
                    value(v, depth + 1, nodes, bytes)?;
                }
            }
            Value::Map(values) => {
                for (key, v) in values {
                    if key.len() > crate::script_budget::SCRIPT_VALUE_BYTES {
                        return None;
                    }
                    *nodes = nodes.checked_add(1)?;
                    *bytes = bytes.checked_add(key.len() + 32)?;
                    value(v, depth + 1, nodes, bytes)?;
                }
            }
            _ => {}
        }
        if *nodes > crate::script_budget::SCRIPT_ITEMS
            || *bytes > crate::script_budget::SCRIPT_FRAME_BYTES
        {
            return None;
        }
        Some(())
    }
    let mut nodes = if version == RespVersion::Resp3 {
        16usize
    } else {
        2
    };
    nodes += if cursor { 2 } else { 0 };
    let mut bytes = 256usize;
    for row in rows {
        nodes = nodes.saturating_add(if version == RespVersion::Resp3 { 5 } else { 1 });
        for (key, v) in row {
            nodes += 1;
            bytes = bytes.saturating_add(key.len() + 32);
            if value(v, 0, &mut nodes, &mut bytes).is_none() {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
        }
    }
    if nodes > crate::script_budget::SCRIPT_ITEMS
        || bytes > crate::script_budget::SCRIPT_FRAME_BYTES
    {
        return Err(invalid("ERR script command reply exceeds budget"));
    }
    Ok(bytes)
}

pub(super) fn emit_page(
    rows: Vec<Values>,
    total: usize,
    limited: bool,
    cursor: Option<u64>,
    v: RespVersion,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    #[cfg(feature = "lua")]
    if let Some(project) = execution.sink.as_deref_mut() {
        let bound = reply_bound(&rows, v, cursor.is_some())?;
        let mut page = Some(AggregatePage {
            rows,
            total,
            prefix_expansions_limited: limited,
            cursor,
            bound,
        });
        project(out, crate::engine::ReadReply::SearchAggregate(&mut page));
        return Ok(());
    }
    let _ = execution;
    if cursor.is_some() {
        header(out, b'*', 2);
    }
    emit(&rows, total, limited, v, out)?;
    if let Some(cursor) = cursor {
        int(out, cursor as i64);
    }
    Ok(())
}
