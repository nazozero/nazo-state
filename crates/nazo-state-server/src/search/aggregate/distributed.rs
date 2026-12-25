//! Shards project the inputs to the aggregation pipeline. Group, sort and
//! pagination run once, at the coordinator. A cursor retains projected values,
//! never a remote document handle or a shard-local sequence number.
use super::{
    BTreeSet, Cow, Cursor, Reducer, SearchIndex, Step, Value, bulk, header, int, io, parse,
    projected, query,
};
#[cfg(feature = "cluster")]
use super::{Budget, Evaluation, Input, RespVersion, Row, Source, charge, invalid, pipeline};
#[cfg(feature = "cluster")]
use crate::commands::CommandBudget as _;
use crate::{
    engine::Engine,
    search::{config::Settings, loader},
    search_cluster::query::encode_value,
};
#[cfg(feature = "cluster")]
use crate::{
    resp::Args,
    resp_codec::{Decoder, Frame},
    search::{Catalog, cursor, missing, permitted},
    search_cluster::query::decode_value,
};
use nazo_state::DatabaseId;
use std::time::Instant;

fn inputs(steps: &[Step<'_>]) -> (BTreeSet<Vec<u8>>, bool) {
    let mut names = BTreeSet::new();
    let mut all = false;
    for step in steps {
        match step {
            Step::LoadAll => all = true,
            Step::Load(fields) => names.extend(fields.iter().map(|(n, _)| n.to_vec())),
            Step::Filter(expr) | Step::Apply(expr, _) => names.extend(expr.properties()),
            Step::Sort(keys, _) => names.extend(keys.iter().map(|(k, _)| k.to_vec())),
            Step::Group(keys, reducers) => {
                names.extend(keys.iter().map(|k| k.to_vec()));
                names.extend(reducers.iter().flat_map(Reducer::keys).map(<[u8]>::to_vec));
                break;
            }
            Step::Limit(..) => {}
        }
    }
    (names, all)
}

pub(in crate::search) fn shard(
    db: &impl Engine,
    id: DatabaseId,
    index: &SearchIndex,
    mut c: Cursor<'_>,
    settings: &Settings,
    deadline: Option<Instant>,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let expression = c.get()?;
    let ((steps, params, _, dialect), mut options) = parse(&mut c, settings)?;
    let (filter, knn, label) = query::parse(expression, dialect, &params)?;
    let (mut names, all) = inputs(&steps);
    let schema = index.schema();
    names.retain(|name| name != &label);
    let load = all
        || names
            .iter()
            .any(|name| !query::sortable_value(schema, name) && name != b"__key");
    if let Some(end) = deadline {
        options.deadline = Some(options.deadline.map_or(end, |current| current.min(end)));
    }
    let report = index.query_with_parameters(&filter, knn, options, &[], Some(&params))?;
    let mut rows = Vec::new();
    let mut count = 0;
    for (ordinal, hit) in report.matches.iter().enumerate() {
        if ordinal % 256 == 0 {
            options.check_deadline()?;
        }
        let fields = if load {
            let Some(fields) = loader::load(db, id, schema.source, hit)? else {
                continue;
            };
            Some(fields)
        } else {
            None
        };
        let current = fields.as_ref().map(|fields| hit.with_fields(fields));
        let mut values = Vec::new();
        if all && let Some(fields) = &fields {
            for (key, raw) in fields.iter()? {
                let value = projected(current.as_ref().unwrap(), schema, key, dialect, false)?
                    .unwrap_or(Value::Bytes(Cow::Borrowed(raw)));
                values.push((key.to_vec(), value));
            }
        }
        let visible = values.len();
        for name in &names {
            if all && values.iter().any(|(k, _)| k == name) {
                continue;
            }
            let retained = query::sortable_value(schema, name);
            let source = if retained {
                hit
            } else {
                current.as_ref().unwrap_or(hit)
            };
            if let Some(value) = projected(source, schema, name, dialect, retained)? {
                values.push((name.clone(), value));
            }
        }
        if let Some(d) = hit.distance {
            values.push((label.clone(), Value::Number(d)));
        }
        header(&mut rows, b'*', 3);
        int(&mut rows, visible as i64);
        bulk(
            &mut rows,
            Some(if hit.distance.is_some() {
                hit.name
            } else {
                b""
            }),
        );
        encode_value(&Value::Map(values), &mut rows)?;
        count += 1;
    }
    header(out, b'*', 2);
    int(out, i64::from(report.prefix_expansions_limited));
    header(out, b'*', count);
    out.extend_from_slice(&rows);
    Ok(())
}

#[cfg(feature = "cluster")]
pub(crate) struct Plan {
    name: Vec<u8>,
    instance: (u64, u64),
    settings: Settings,
    limited: bool,
    shard: usize,
    charged: Budget,
    rows: Vec<Row<'static>>,
    neighbours: Vec<(f64, Vec<u8>)>,
    k: Option<usize>,
    label: Vec<u8>,
}

#[cfg(feature = "cluster")]
impl Plan {
    pub(crate) fn new(catalog: &Catalog, db: &impl Engine, args: Args<'_>) -> io::Result<Self> {
        if args.len() < 3 {
            return Err(invalid(
                "ERR wrong number of arguments for 'FT.AGGREGATE' command",
            ));
        }
        let mut state = catalog.state.lock().unwrap_or_else(|p| p.into_inner());
        state.reload(db)?;
        if !permitted(&state, args) {
            return Err(invalid(
                "NOPERM User does not have the required permissions to query the index",
            ));
        }
        let name = state.resolve(args.at(1)).to_vec();
        let instance = state.instance(&name).ok_or_else(|| missing(args.at(1)))?;
        drop(state);
        let settings = *catalog.settings.lock().unwrap_or_else(|p| p.into_inner());
        let ((_, params, _, dialect), _) = parse(&mut Cursor { a: args, i: 3 }, &settings)?;
        let (_, knn, label) = query::parse(args.at(2), dialect, &params)?;
        let k = knn.filter(|v| v.range.is_none()).map(|v| v.count);
        Ok(Self {
            name,
            instance,
            settings,
            limited: false,
            shard: 0,
            charged: Budget::new(crate::commands::ExecutionBudget::Service.aggregation_bytes()),
            rows: vec![],
            neighbours: vec![],
            k,
            label,
        })
    }
    pub(crate) fn append(&mut self, wire: &[u8]) -> io::Result<()> {
        let bad = || invalid("ERR invalid aggregate shard reply");
        let Some((Frame::Array(mut fields), size)) = Decoder::default()
            .decode(
                wire,
                RespVersion::Resp2,
                crate::search_cluster::transport::limits(),
            )
            .map_err(io::Error::other)?
        else {
            return Err(bad());
        };
        if size != wire.len() || fields.len() != 2 {
            return Err(bad());
        }
        let (Some(Frame::Array(rows)), Some(Frame::Integer(flag @ 0..=1))) =
            (fields.pop(), fields.pop())
        else {
            return Err(bad());
        };
        self.limited |= flag == 1;
        self.shard += 1;
        for row in rows {
            let Frame::Array(mut parts) = row else {
                return Err(bad());
            };
            if parts.len() != 3 {
                return Err(bad());
            }
            let (Value::Map(values), Some(Frame::Bulk(key)), Some(Frame::Integer(n))) = (
                decode_value(parts.pop().unwrap())?,
                parts.pop(),
                parts.pop(),
            ) else {
                return Err(bad());
            };
            let n = usize::try_from(n).map_err(|_| bad())?;
            if n > values.len() {
                return Err(bad());
            }
            charge(&mut self.charged, 128 + key.len())?;
            for (name, value) in &values {
                charge(&mut self.charged, name.len() * 2 + value.size() + 96)?;
            }
            let visible = values
                .iter()
                .take(n)
                .map(|(name, _)| name.clone())
                .collect();
            let row = Row {
                source: Source::Remote(self.shard),
                values,
                visible,
            };
            if self.k.is_some() {
                let Some(Value::Number(distance)) = row.get(&self.label) else {
                    return Err(bad());
                };
                self.neighbours.push((*distance, key.to_vec()));
            }
            self.rows.push(row);
        }
        Ok(())
    }
    pub(crate) fn render(
        mut self,
        catalog: &Catalog,
        db: &impl Engine,
        args: Args<'_>,
        version: RespVersion,
    ) -> io::Result<Vec<u8>> {
        let ((mut steps, _, page, dialect), _) =
            parse(&mut Cursor { a: args, i: 3 }, &self.settings)?;
        // KNN is itself a global selection stage. Before a subsequent
        // filter or reducer, the reported count is the shard candidate count.
        let candidates = self.rows.len();
        if let Some(k) = self.k {
            let mut ranked = self
                .neighbours
                .into_iter()
                .zip(self.rows)
                .collect::<Vec<_>>();
            ranked
                .sort_unstable_by(|((a, x), _), ((b, y), _)| a.total_cmp(b).then_with(|| x.cmp(y)));
            self.rows = ranked.into_iter().take(k).map(|(_, row)| row).collect();
        }
        // A distributed AVG is a final projection of a reduced sum and
        // count, so its column follows the direct reducers. An upstream
        // global sort or page prevents this decomposition.
        for step in &mut steps {
            if self.k.is_some() {
                break;
            }
            match step {
                Step::Sort(..) | Step::Limit(..) => break,
                Step::Group(_, reducers) => {
                    Reducer::prepare_distributed(reducers)?;
                    break;
                }
                _ => {}
            }
        }
        let state = &mut *catalog.state.lock().unwrap_or_else(|p| p.into_inner());
        state.reload(db)?;
        if state.resolve(args.at(1)) != self.name
            || state.instance(&self.name) != Some(self.instance)
        {
            return Err(invalid(
                "SEARCH_INDEX_DROPPED_BG The index was dropped during aggregation",
            ));
        }
        let index = &state.indices[&self.name];
        let schema = index.schema();
        let names: Vec<_> = (!self.label.is_empty())
            .then_some(self.label.as_slice())
            .into_iter()
            .collect();
        let result = pipeline(
            db,
            DatabaseId(0),
            schema,
            self.rows,
            steps,
            Evaluation {
                page,
                query_fields: &names,
                expose_implicit: true,
                input: Input::Distributed {
                    candidates: self.k.map(|_| candidates),
                    modern: version == RespVersion::Resp3,
                },
                prefix_expansions_limited: self.limited,
                dialect,
                memory_bytes: crate::commands::ExecutionBudget::Service.aggregation_bytes(),
                group_limit: self.settings.max_groups,
            },
            self.charged,
        )?;
        let mut out = Vec::new();
        cursor::start(
            cursor::Context {
                db,
                id: DatabaseId(0),
                index,
            },
            &catalog.cursors,
            &self.name,
            self.instance,
            result,
            version,
            &mut out,
            &mut crate::commands::NativeExecution {
                budget: crate::commands::ExecutionBudget::Service,
                sink: None,
            },
        )?;
        Ok(out)
    }
}
