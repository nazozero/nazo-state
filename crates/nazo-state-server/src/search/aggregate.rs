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

pub(super) type Values = Vec<(Vec<u8>, Value<'static>)>;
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
struct Row<'a, S = Source<'a>> {
    values: Vec<(Vec<u8>, Value<'a>)>,
    visible: Vec<Vec<u8>>,
    source: S,
}
impl<'a, S> Row<'a, S> {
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
    // The index validates unique column names. Only later stages and
    // query-produced fields can replace a value in this initial row.
    fn push_schema_field(
        &mut self,
        charged: &mut usize,
        name: &[u8],
        value: Value<'a>,
    ) -> io::Result<()> {
        charge(charged, name.len() + value.size() + 64)?;
        self.values.push((name.to_vec(), value));
        Ok(())
    }
    fn insert_charged(
        &mut self,
        charged: &mut usize,
        name: &[u8],
        value: Value<'a>,
        visible: bool,
    ) -> io::Result<()> {
        charge_column(charged, name, &value)?;
        self.insert(name, value, visible);
        Ok(())
    }
    fn evaluate<'r>(&'r mut self, expr: &'r Expr, properties: &[Vec<u8>]) -> io::Result<Value<'r>> {
        for name in properties {
            self.expose(name);
        }
        expr.evaluate(&|name| self.get(name).map(Value::borrowed))
    }
    fn load_field(
        &self,
        name: &[u8],
        document: Option<&SearchMatch<'_>>,
        schema: &Schema,
        dialect: u8,
    ) -> io::Result<Option<Value<'a>>> {
        if let Some(hit) = document {
            return Ok(projected(hit, schema, name, dialect, false)?.map(Value::into_owned));
        }
        Ok(self.get(name).map(|value| match value {
            Value::Dual(value) if value.render_first => {
                if matches!(value.value, Value::Null) && value.rendered == b"null".as_slice() {
                    Value::Null
                } else {
                    Value::Bytes(value.rendered.clone())
                }
            }
            value => value.clone(),
        }))
    }
    fn into_visible(mut self) -> impl Iterator<Item = (Vec<u8>, Value<'a>)> {
        self.visible.into_iter().filter_map(move |name| {
            let i = self.values.iter().position(|(key, _)| key == &name)?;
            Some((name, self.values.swap_remove(i).1))
        })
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
fn projected_field<'a>(
    hit: &'a SearchMatch<'a>,
    schema: &Schema,
    name: &[u8],
    raw: &'a [u8],
    dialect: u8,
) -> io::Result<Value<'a>> {
    Ok(projected(hit, schema, name, dialect, false)?.unwrap_or(Value::Bytes(Cow::Borrowed(raw))))
}

fn charge_column(used: &mut usize, name: &[u8], value: &Value<'_>) -> io::Result<()> {
    charge(used, name.len() * 2 + value.size() + 96)
}

fn charge(used: &mut usize, bytes: usize) -> io::Result<()> {
    *used = used.saturating_add(bytes);
    if *used > 256 * 1024 * 1024 {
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
    charged: &mut usize,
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
                grouped.insert_charged(charged, name, value, true)?;
            }
            for reducer in reducers {
                let value = reducer.apply(&rows, charged)?;
                grouped.insert_charged(charged, &reducer.alias, value, true)?;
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
    pub timed_out: bool,
}

impl Results {
    // Incomplete groups and fused rankings are not valid result rows. Signal
    // a partial empty page and close any requested cursor without installing it.
    pub(super) fn timeout(
        settings: &super::config::Settings,
        page: Option<PageOptions>,
    ) -> io::Result<Self> {
        settings.on_timeout.exhausted()?;
        Ok(Self {
            rows: Vec::new(),
            total: 0,
            page,
            continuation: None,
            prefix_expansions_limited: false,
            timed_out: true,
        })
    }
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
    pub deadline: Option<std::time::Instant>,
    pub prefix_expansions_limited: bool,
    pub settings: &'a super::config::Settings,
    pub dialect: u8,
}
pub(super) fn execute(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    settings: &super::config::Settings,
) -> io::Result<Results> {
    execute_profile(db, id, index, c, settings, None)
}
pub(super) fn execute_profile(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    mut c: Cursor<'_>,
    settings: &super::config::Settings,
    mut profile: Option<&mut super::profile::Trace>,
) -> io::Result<Results> {
    let expression = c.get()?;
    let ((steps, params, page, dialect), mut options) = parse(&mut c, settings)?;
    options.deadline = settings.deadline(std::time::Instant::now(), None);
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
    let report = match index.query_with_parameters(&filter, knn, options, &[], Some(&params)) {
        Ok(report) => report,
        Err(error) if error.kind() == io::ErrorKind::TimedOut => {
            return Results::timeout(settings, page);
        }
        Err(error) => return Err(error),
    };
    if let Some(trace) = profile.as_deref_mut() {
        trace.index(report.postings_read, report.prefix_expansions_limited);
        trace.mark("Filter and score", report.matches.len());
    }
    let hits = report.matches;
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
            deadline: options.deadline,
            prefix_expansions_limited: report.prefix_expansions_limited,
            settings,
            dialect,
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
    let (mut names, all) = distributed::inputs(&steps);
    // LOAD may reuse a sortable column already registered under its alias.
    for step in &steps {
        if let Step::Load(fields) = step {
            names.extend(fields.iter().map(|(_, alias)| alias.to_vec()));
        }
    }
    let columns: Vec<_> = schema
        .fields
        .iter()
        .filter(|field| all || names.contains(&field.name))
        .map(|field| field.name.as_slice())
        .collect();
    let mut charged = 0usize;
    let mut rows = Vec::with_capacity(seeds.len());
    for seed in seeds {
        if rows.len().is_multiple_of(256)
            && options
                .deadline
                .is_some_and(|d| std::time::Instant::now() >= d)
        {
            return Results::timeout(options.settings, options.page);
        }
        let hit = seed.hit;
        charge(&mut charged, 128)?;
        let mut row = Row {
            values: Vec::new(),
            visible: Vec::new(),
            source: Source::Local(hit),
        };
        if hit.needs_content() && !columns.is_empty() {
            super::loader::project_schema(
                db,
                schema,
                hit.identity,
                dialect,
                &columns,
                |name, value| row.push_schema_field(&mut charged, name, value),
            )?;
        } else {
            for &name in &columns {
                if let Some(value) = projected(hit, schema, name, dialect, true)? {
                    row.push_schema_field(&mut charged, name, value)?;
                }
            }
        }
        for (name, value) in seed.values {
            charge(&mut charged, name.len() + value.size() + 64)?;
            row.insert(&name, value, false);
        }
        row.visible = seed.visible;
        rows.push(row);
    }
    pipeline(db, id, schema, rows, steps, options, charged)
}

// LOAD * returns document contents, but only schema fields enter the expression
// namespace. A non-schema field needs an explicit LOAD even if a row contains it.
fn register_load_all(
    schema: &Schema,
    available: &mut BTreeSet<Vec<u8>>,
    loaded: &mut BTreeSet<Vec<u8>>,
) {
    for field in &schema.fields {
        available.insert(field.name.clone());
        loaded.insert(field.name.clone());
    }
}

// Resolve an entire LOAD against the names from earlier stages. Within
// one LOAD, aliases become visible together, even when an alias is repeated.
fn load_plan<'a>(
    schema: &Schema,
    loaded: &BTreeSet<Vec<u8>>,
    fields: &[(&'a [u8], &'a [u8])],
) -> impl Iterator<Item = (&'a [u8], &'a [u8], Option<&'a [u8]>)> {
    fields.iter().map(move |&(source, alias)| {
        let existing = if loaded.contains(alias) {
            Some(alias)
        } else if query::sortable_value(schema, source) {
            Some(source)
        } else {
            None
        };
        (source, alias, existing)
    })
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
    charged: usize,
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
        register_load_all(self.schema, &mut self.available, &mut self.loaded_names);
        let mut selected = Vec::with_capacity(rows.len());
        for mut row in rows {
            if let Some(source) = row.source.hit() {
                let Some(fields) =
                    super::loader::load(self.db, self.id, self.schema.source, source, None)?
                else {
                    continue;
                };
                let current = source.with_fields(&fields);
                for (name, raw) in fields.iter()? {
                    let value = projected_field(&current, self.schema, name, raw, self.dialect)?;
                    row.insert_charged(&mut self.charged, name, value.into_owned(), true)?;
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
            let value = row.evaluate(&expr, &properties)?.into_owned();
            row.insert_charged(&mut self.charged, name, value, true)?;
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
            if row.evaluate(&expr, &properties)?.truth() {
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
        let plan: Vec<_> = load_plan(self.schema, &self.loaded_names, fields).collect();
        for &(_, alias) in fields {
            self.register_loaded(alias);
        }
        let needs_document = plan.iter().any(|(_, _, existing)| existing.is_none());
        let mut selected = Vec::with_capacity(rows.len());
        for mut row in rows {
            let current_fields = if needs_document && let Some(source) = row.source.hit() {
                let Some(content) =
                    super::loader::load(self.db, self.id, self.schema.source, source, None)?
                else {
                    continue;
                };
                Some((source, content))
            } else {
                None
            };
            let current = current_fields
                .as_ref()
                .map(|(hit, fields)| hit.with_fields(fields));
            for &(source, alias, existing) in &plan {
                let name = existing.unwrap_or(source);
                let document = current.as_ref().filter(|_| existing.is_none());
                if let Some(value) = row.load_field(name, document, self.schema, self.dialect)? {
                    row.insert_charged(&mut self.charged, alias, value, true)?;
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
                    row.insert_charged(&mut self.charged, name, value, false)?;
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
    charged: usize,
) -> io::Result<Results> {
    let Evaluation {
        page,
        query_fields: names,
        expose_implicit,
        input,
        deadline,
        prefix_expansions_limited,
        settings,
        dialect,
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
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            return Results::timeout(settings, page);
        }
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
                rows = stages.group(rows, &keys, &reducers, settings.max_groups)?;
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
    if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
        return Results::timeout(settings, page);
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
            timed_out: false,
            prefix_expansions_limited,
        });
    }
    let rows = rows
        .into_iter()
        .map(|row| {
            row.into_visible()
                .map(|(name, value)| (name, value.into_owned()))
                .collect()
        })
        .collect();
    Ok(Results {
        rows,
        total,
        page,
        continuation: None,
        timed_out: false,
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
    timed_out: bool,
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
        crate::search_cluster::query::emit_warnings(out, prefix_expansions_limited, timed_out);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/search/aggregate.rs"]
mod tests;
