//! Public-API field-storage study: query|refresh|rebuild n dim fields hash|json ms.
//! Compile this unchanged source against each frozen library. No private layout,
//! allocation counter or index statistic supplies an expected query result.
use nazo_state::{
    ByteStore,
    native::{
        DocumentPath, JsonSetMode, Native, NativeBackend,
        search::{
            Algorithm, DocumentKind, Field, FieldKind, Knn, Metric, Precision, QueryOptions,
            Schema, SearchIndex, SearchMatch, SearchValue, VectorField, order,
        },
    },
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    time::{Duration, Instant},
};

const SCALE: i64 = 1024;
const TOP_K: usize = 16;
const HISTOGRAM_BUCKETS: usize = 256 + 56 * 128;
const MIN_P99_OPERATIONS: u64 = 10_000;
// A harness allocation bound, separate from the product's admission limits.
const MAX_COORDINATES: usize = 8 * 1024 * 1024;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

struct Args {
    mode: String,
    n: usize,
    dim: usize,
    fields: usize,
    source: DocumentKind,
    millis: u64,
}
impl Args {
    fn parse() -> io::Result<Self> {
        let words: Vec<_> = std::env::args().skip(1).collect();
        if words.len() != 6 {
            return Err(invalid(
                "usage: field_driver query|refresh|rebuild n dim fields hash|json duration_ms",
            ));
        }
        let parse = |position: usize| -> io::Result<usize> {
            words[position].parse().map_err(io::Error::other)
        };
        let args = Self {
            mode: words[0].clone(),
            n: parse(1)?,
            dim: parse(2)?,
            fields: parse(3)?,
            source: match words[4].as_str() {
                "hash" => DocumentKind::Hash,
                "json" => DocumentKind::Json,
                _ => return Err(invalid("source must be hash or json")),
            },
            millis: words[5].parse().map_err(io::Error::other)?,
        };
        if !matches!(args.mode.as_str(), "query" | "refresh" | "rebuild")
            || !(1..=4096).contains(&args.n)
            || !(1..=256).contains(&args.dim)
            || args.fields > 1023
            || !(1..=60_000).contains(&args.millis)
        {
            return Err(invalid(
                "harness limits: mode query/refresh/rebuild; n 1..4096; dim 1..256; vector fields 0..1023; duration_ms 1..60000",
            ));
        }
        if args.coordinates() > MAX_COORDINATES {
            return Err(invalid(format!(
                "harness coordinate budget exceeded: {} > {MAX_COORDINATES}; reduce the input combination, not the product's limits",
                args.coordinates()
            )));
        }
        Ok(args)
    }
    fn points(&self) -> usize {
        if self.source == DocumentKind::Json {
            2
        } else {
            1
        }
    }
    fn coordinates(&self) -> usize {
        self.n * self.fields * self.dim * self.points()
    }
    fn identity(&self) -> Value {
        json!({
            "workload": "field-storage", "mode": self.mode, "n": self.n,
            "dim": self.dim, "vector_fields": self.fields, "schema_fields": self.fields + 1,
            "source": if self.source == DocumentKind::Hash { "hash" } else { "json" },
            "duration_ms": self.millis, "top_k": TOP_K.min(self.n),
            "algorithm": "FLAT", "precision": "FLOAT64", "metric": "squared L2",
            "points_per_vector_field": self.points(), "storage": "Memory", "shards": 4,
            "pid": std::process::id(), "model_version": 1, "coordinate_denominator": SCALE,
            "harness_limits": {"n":4096,"dim":256,"vector_fields":1023,
                "total_coordinates":MAX_COORDINATES,"duration_ms":60000},
        })
    }
}

fn emit(value: Value) -> io::Result<()> {
    let stdout = io::stdout();
    let mut output = stdout.lock();
    serde_json::to_writer(&mut output, &value).map_err(io::Error::other)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn barrier() -> io::Result<()> {
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "stdin barrier closed",
        ));
    }
    Ok(())
}

struct Digest(u64);
impl Digest {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    fn bytes(&mut self, value: &[u8]) {
        for &byte in value {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    fn word(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }
}

struct Histogram {
    bins: Vec<u64>,
    count: u64,
    min: u64,
    max: u64,
}
impl Histogram {
    fn new() -> Self {
        let mut bins = vec![0; HISTOGRAM_BUCKETS];
        for bin in &mut bins {
            *bin = std::hint::black_box(0);
        }
        Self {
            bins,
            count: 0,
            min: u64::MAX,
            max: 0,
        }
    }
    fn record(&mut self, duration: Duration) {
        let ns = duration.as_nanos().min(u128::from(u64::MAX)) as u64;
        let bucket = if ns < 256 {
            ns as usize
        } else {
            let shift = 63 - ns.leading_zeros() as usize - 7;
            256 + (shift - 1) * 128 + ((ns >> shift) as usize - 128)
        };
        self.bins[bucket] += 1;
        self.count += 1;
        self.min = self.min.min(ns);
        self.max = self.max.max(ns);
    }
    fn bounds(bucket: usize) -> (u64, u64) {
        if bucket < 256 {
            return (bucket as u64, bucket as u64);
        }
        let shift = (bucket - 256) / 128 + 1;
        let mantissa = (bucket - 256) % 128 + 128;
        let lower = (mantissa as u64) << shift;
        let upper = (((mantissa + 1) as u128) << shift) - 1;
        (lower, upper.min(u128::from(u64::MAX)) as u64)
    }
    fn percentile(&self, percent: u64) -> (u64, u64) {
        let rank = (u128::from(self.count) * u128::from(percent)).div_ceil(100);
        let mut seen = 0u128;
        for (bucket, &count) in self.bins.iter().enumerate() {
            seen += u128::from(count);
            if seen >= rank {
                return Self::bounds(bucket);
            }
        }
        unreachable!("nonempty histogram required")
    }
    fn report(&self) -> Value {
        let (p50_lower, p50_upper) = self.percentile(50);
        let (p99_lower, p99_upper) = self.percentile(99);
        let raw: Vec<_> = self
            .bins
            .iter()
            .enumerate()
            .filter(|(_, n)| **n != 0)
            .map(|(bucket, &count)| [bucket as u64, count])
            .collect();
        json!({
            "count":self.count, "min_ns":self.min, "max_ns":self.max,
            "p50_ns_lower":p50_lower, "p50_ns_upper":p50_upper,
            "p99_ns_lower":p99_lower, "p99_ns_upper":p99_upper,
            "allocated_buckets":HISTOGRAM_BUCKETS,
            "format":"exact ns <256; then 128 equal bins per doubling",
            "nonzero_buckets":raw,
        })
    }
}

#[derive(Default)]
struct Counts {
    queries: u64,
    source_writes: u64,
    source_fields_written: u64,
    refreshes: u64,
    rebuilds: u64,
    verified_hits: u64,
    verified_projection_fields: u64,
    verified_source_rows: u64,
    distance_evaluations: u64,
}
impl Counts {
    fn report(&self) -> Value {
        json!({"queries":self.queries,"source_writes":self.source_writes,
            "source_fields_written":self.source_fields_written,"refresh_calls":self.refreshes,
            "whole_index_rebuilds":self.rebuilds,"verified_hits":self.verified_hits,
            "verified_projection_fields":self.verified_projection_fields,
            "verified_source_rows":self.verified_source_rows,
            "independent_distance_evaluations":self.distance_evaluations})
    }
}

fn field_name(field: usize) -> String {
    format!("v{field:04}")
}
fn tag(id: usize, phase: u8) -> String {
    format!("d{id:08}p{phase}")
}

// All coordinates are nonzero exact binary fractions. JSON's closest point
// changes from point 0 to point 1 with phase; both points remain in the source.
fn numerator(id: usize, field: usize, phase: u8, point: usize, axis: usize) -> i64 {
    if axis == 0 {
        4096 * id as i64
            + field as i64
            + 512 * i64::from(phase)
            + if point == usize::from(phase) {
                128
            } else {
                384
            }
    } else {
        ((axis % 13 + 1) * 64 + (field % 7 + 1) * 4) as i64 + 16 * i64::from(phase)
    }
}
fn query_numerator(axis: usize) -> i64 {
    if axis == 0 {
        -256
    } else {
        -(((axis % 5 + 1) * 32) as i64)
    }
}
fn coordinate(id: usize, field: usize, phase: u8, point: usize, axis: usize) -> f64 {
    numerator(id, field, phase, point, axis) as f64 / SCALE as f64
}
fn distance_units(args: &Args, id: usize, field: usize, phase: u8) -> u64 {
    (0..args.points())
        .map(|point| {
            (0..args.dim)
                .map(|axis| {
                    let difference = (numerator(id, field, phase, point, axis)
                        - query_numerator(axis))
                    .unsigned_abs();
                    difference * difference
                })
                .sum::<u64>()
        })
        .min()
        .unwrap()
}
fn distance_bits(units: u64) -> u64 {
    (units as f64 / (SCALE * SCALE) as f64).to_bits()
}

fn make_schema(args: &Args) -> Schema {
    let mut fields = Vec::with_capacity(args.fields + 1);
    fields.push(Field {
        name: b"id".to_vec(),
        source: if args.source == DocumentKind::Json {
            b"$.id".to_vec()
        } else {
            b"id".to_vec()
        },
        kind: FieldKind::Tag(b','),
        options: Default::default(),
    });
    for field in 0..args.fields {
        let name = field_name(field);
        fields.push(Field {
            name: name.as_bytes().to_vec(),
            source: if args.source == DocumentKind::Json {
                format!("$.{name}[*]").into_bytes()
            } else {
                name.into_bytes()
            },
            kind: FieldKind::Vector(VectorField {
                algorithm: Algorithm::Flat,
                metric: Metric::L2,
                precision: Precision::Float64,
                dim: args.dim,
                m: 16,
                ef_build: 200,
                ef_search: 10,
                training: None,
            }),
            options: Default::default(),
        });
    }
    Schema {
        options: Default::default(),
        identity: b"session-e-field-storage".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: args.source,
        prefixes: vec![b"fdoc:".to_vec()],
        fields,
    }
}

struct Document {
    name: Vec<u8>,
    phase: u8,
    sequence: u64,
    source_payload_bytes: usize,
}
struct Study {
    args: Args,
    store: ByteStore,
    schema: Schema,
    index: Option<SearchIndex>,
    documents: Vec<Document>,
    next_sequence: u64,
    root: DocumentPath,
    query_blob: Vec<u8>,
}

impl Study {
    fn new(args: Args, counts: &mut Counts) -> io::Result<Self> {
        let schema = make_schema(&args);
        let catalog = serde_json::to_vec(&(
            vec![(schema.identity.clone(), &schema)],
            Vec::<(Vec<u8>, Vec<u8>)>::new(),
            Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
        ))
        .map_err(io::Error::other)?;
        let store = ByteStore::new(4);
        store.native_search_scope(|read| {
            Ok((
                order::catalog_changes(read, Some(&catalog), Default::default())?,
                (),
            ))
        })?;
        let documents = (0..args.n)
            .map(|id| Document {
                // Both insertion and lexical order oppose the distance order.
                name: format!("fdoc:{:08}", args.n - 1 - id).into_bytes(),
                phase: (id & 1) as u8,
                sequence: 0,
                source_payload_bytes: 0,
            })
            .collect();
        let query_blob = (0..args.dim)
            .flat_map(|axis| (query_numerator(axis) as f64 / SCALE as f64).to_le_bytes())
            .collect();
        let mut study = Self {
            args,
            store,
            schema,
            index: None,
            documents,
            next_sequence: 1,
            root: DocumentPath::parse(b"$")?,
            query_blob,
        };
        for id in (0..study.args.n).rev() {
            study.write_source(id, study.documents[id].phase, true, counts)?;
        }
        let mut index = SearchIndex::new(study.schema.clone())?;
        index.refresh(|stamps, visit| study.store.index_snapshot(stamps, visit))?;
        counts.refreshes += 1;
        study.index = Some(index);
        Ok(study)
    }

    fn write_source(
        &mut self,
        id: usize,
        phase: u8,
        initial: bool,
        counts: &mut Counts,
    ) -> io::Result<()> {
        let native = Native::new(&self.store);
        let name = &self.documents[id].name;
        let payload_bytes = if self.args.source == DocumentKind::Hash {
            let mut fields = vec![(b"id".to_vec(), tag(id, phase).into_bytes())];
            for field in 0..self.args.fields {
                let bytes = (0..self.args.dim)
                    .flat_map(|axis| coordinate(id, field, phase, 0, axis).to_le_bytes())
                    .collect();
                fields.push((field_name(field).into_bytes(), bytes));
            }
            let pairs: Vec<_> = fields
                .iter()
                .map(|(key, value)| (key.as_slice(), value.as_slice()))
                .collect();
            let added = native.hset_multiple(name, &pairs)?;
            if added != if initial { self.args.fields + 1 } else { 0 } {
                return Err(invalid(format!(
                    "HSET field count differs for document {id}: {added}"
                )));
            }
            fields
                .iter()
                .map(|(key, value)| key.len() + value.len())
                .sum()
        } else {
            let mut object = serde_json::Map::new();
            object.insert("id".into(), Value::String(tag(id, phase)));
            for field in 0..self.args.fields {
                let points: Vec<Vec<f64>> = (0..2)
                    .map(|point| {
                        (0..self.args.dim)
                            .map(|axis| coordinate(id, field, phase, point, axis))
                            .collect()
                    })
                    .collect();
                object.insert(field_name(field), json!(points));
            }
            let bytes = serde_json::to_vec(&Value::Object(object)).map_err(io::Error::other)?;
            if !native.json_set(name, &self.root, &bytes, JsonSetMode::Set)? {
                return Err(invalid(format!(
                    "JSON source write did not apply for document {id}"
                )));
            }
            bytes.len()
        };
        // This fixture installs one catalog before the first source write, then
        // performs one real source mutation per sequence. No index observation
        // is used to manufacture these expected identifiers.
        self.documents[id].phase = phase;
        self.documents[id].sequence = self.next_sequence;
        self.documents[id].source_payload_bytes = payload_bytes;
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or_else(|| invalid("model sequence exhausted"))?;
        counts.source_writes += 1;
        counts.source_fields_written += (self.args.fields + 1) as u64;
        Ok(())
    }

    fn check_blob(&self, id: usize, field: usize, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() != self.args.dim * 8 {
            return Err(invalid(format!(
                "HASH vector length differs: document {id}, field {field}"
            )));
        }
        for (axis, bytes) in bytes.chunks_exact(8).enumerate() {
            let actual = u64::from_le_bytes(bytes.try_into().unwrap());
            let expected = coordinate(id, field, self.documents[id].phase, 0, axis).to_bits();
            if actual != expected {
                return Err(invalid(format!(
                    "HASH vector bits differ: document {id}, field {field}, axis {axis}, {actual:016x} != {expected:016x}"
                )));
            }
        }
        Ok(())
    }

    fn check_point(&self, id: usize, field: usize, point: usize, value: &Value) -> io::Result<()> {
        let values = value
            .as_array()
            .ok_or_else(|| invalid("JSON vector is not an array"))?;
        if values.len() != self.args.dim {
            return Err(invalid("JSON vector dimension differs"));
        }
        for (axis, value) in values.iter().enumerate() {
            let actual = value
                .as_f64()
                .ok_or_else(|| invalid("JSON vector element is not numeric"))?
                .to_bits();
            let expected = coordinate(id, field, self.documents[id].phase, point, axis).to_bits();
            if actual != expected {
                return Err(invalid(format!(
                    "JSON vector bits differ: document {id}, field {field}, point {point}, axis {axis}, {actual:016x} != {expected:016x}"
                )));
            }
        }
        Ok(())
    }

    fn check_points(&self, id: usize, field: usize, value: &Value) -> io::Result<()> {
        let points = value
            .as_array()
            .ok_or_else(|| invalid("JSON multi-vector field is not an array"))?;
        if points.len() != 2 {
            return Err(invalid("JSON field must retain both vectors"));
        }
        for (point, value) in points.iter().enumerate() {
            self.check_point(id, field, point, value)?;
        }
        Ok(())
    }

    fn verify_source(&self, id: usize, counts: &mut Counts) -> io::Result<()> {
        let native = Native::new(&self.store);
        let document = &self.documents[id];
        let expected_tag = tag(id, document.phase);
        if self.args.source == DocumentKind::Hash {
            let fields = native.hgetall(&document.name)?;
            if fields.len() != self.args.fields + 1
                || fields[0] != (b"id".to_vec(), expected_tag.into_bytes())
            {
                return Err(invalid(format!(
                    "HASH complete field set or id differs for document {id}"
                )));
            }
            for (field, (name, value)) in fields[1..].iter().enumerate() {
                if name != &self.schema.fields[field + 1].name {
                    return Err(invalid("HASH source field order/name differs"));
                }
                self.check_blob(id, field, value)?;
            }
        } else {
            native.json_inspect(&document.name, |value| -> io::Result<()> {
                let object = value
                    .and_then(Value::as_object)
                    .ok_or_else(|| invalid("JSON root missing or not an object"))?;
                if object.len() != self.args.fields + 1
                    || object.get("id").and_then(Value::as_str) != Some(expected_tag.as_str())
                {
                    return Err(invalid(format!(
                        "JSON complete field set or id differs for document {id}"
                    )));
                }
                for field in 0..self.args.fields {
                    let value = object
                        .get(&field_name(field))
                        .ok_or_else(|| invalid("JSON source vector field missing"))?;
                    self.check_points(id, field, value)?;
                }
                Ok(())
            })??;
        }
        counts.verified_source_rows += 1;
        Ok(())
    }

    fn verify_hit(
        &self,
        hit: &SearchMatch<'_>,
        id: usize,
        field: Option<usize>,
        distance: Option<u64>,
        counts: &mut Counts,
    ) -> io::Result<u64> {
        let document = &self.documents[id];
        if hit.identity != document.name
            || hit.name != document.name
            || hit.sequence != document.sequence
            || hit.distance.map(f64::to_bits) != distance
            || hit.score.to_bits() != 0f64.to_bits()
            || hit.docscore.to_bits() != 1f64.to_bits()
            || hit.payload.is_some()
            || hit.explanation.is_some()
            || hit.load_failed()
            || hit.fields.len() != self.args.fields + 1
        {
            return Err(invalid(format!(
                "complete hit metadata differs for document {id}: sequence {} != {}, distance {:?} != {:?}",
                hit.sequence,
                document.sequence,
                hit.distance.map(f64::to_bits),
                distance
            )));
        }
        let expected_tag = tag(id, document.phase);
        if hit.fields[0].0 != self.schema.fields[0].source
            || hit.fields[0].1 != expected_tag.as_bytes()
        {
            return Err(invalid(format!(
                "indexed TAG field differs for document {id}"
            )));
        }
        counts.verified_projection_fields += 1;
        if let Some(field) = field {
            let selected = &hit.fields[field + 1];
            if selected.0 != self.schema.fields[field + 1].source {
                return Err(invalid("selected projection field identity differs"));
            }
            if self.args.source == DocumentKind::Hash {
                self.check_blob(id, field, &selected.1)?;
            } else {
                let first: Value = serde_json::from_slice(&selected.1).map_err(io::Error::other)?;
                self.check_point(id, field, 0, &first)?;
                let projected =
                    hit.project_multiple(&self.schema, &self.schema.fields[field + 1].name)?;
                let Some(SearchValue::Bytes(bytes)) = projected else {
                    return Err(invalid("multi-vector projection missing or not bytes"));
                };
                let points: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                self.check_points(id, field, &points)?;
            }
            counts.verified_projection_fields += 1;
        }
        let mut digest = Digest::new();
        digest.bytes(hit.identity);
        digest.bytes(hit.name);
        digest.word(hit.sequence);
        digest.word(distance.unwrap_or(u64::MAX));
        digest.word(hit.score.to_bits());
        digest.word(hit.docscore.to_bits());
        digest.bytes(expected_tag.as_bytes());
        counts.verified_hits += 1;
        Ok(digest.0)
    }

    fn query(
        &self,
        field: Option<usize>,
        count: usize,
        selected: Option<(usize, u8)>,
        counts: &mut Counts,
    ) -> io::Result<u64> {
        let filter = selected.map(|(id, phase)| format!("@id:{{{}}}", tag(id, phase)));
        let mut expected: Vec<_> = self
            .documents
            .iter()
            .enumerate()
            .filter(|(id, document)| {
                selected.is_none_or(|(wanted, phase)| *id == wanted && document.phase == phase)
            })
            .map(|(id, document)| {
                let units =
                    field.map(|field| distance_units(&self.args, id, field, document.phase));
                (id, units)
            })
            .collect();
        if field.is_some() {
            counts.distance_evaluations += (expected.len() * self.args.points()) as u64;
            expected.sort_unstable_by_key(|&(_, distance)| distance.unwrap());
            if expected.windows(2).any(|pair| pair[0].1 == pair[1].1) {
                return Err(invalid(
                    "independent fixture has an unexpected distance tie",
                ));
            }
            expected.truncate(count);
        } else {
            expected.sort_unstable_by_key(|&(id, _)| self.documents[id].sequence);
        }
        let knn = field.map(|field| Knn {
            field: &self.schema.fields[field + 1].name,
            blob: &self.query_blob,
            count,
            ef: None,
            range: None,
        });
        let hits = self.index.as_ref().unwrap().query_with_options(
            filter.as_deref().unwrap_or("*").as_bytes(),
            knn,
            QueryOptions {
                dialect: 4,
                optimize: Some(true),
                scores_requested: false,
                ..Default::default()
            },
        )?;
        if hits.len() != expected.len() {
            return Err(invalid(format!(
                "query hit count differs: field {field:?}, filter {selected:?}, {} != {}",
                hits.len(),
                expected.len()
            )));
        }
        let mut digest = Digest::new();
        digest.word(hits.len() as u64);
        for (hit, &(id, distance)) in hits.iter().zip(&expected) {
            digest.word(self.verify_hit(hit, id, field, distance.map(distance_bits), counts)?);
        }
        counts.queries += 1;
        Ok(digest.0)
    }

    fn verify_all(&self, counts: &mut Counts) -> io::Result<u64> {
        let index = self.index.as_ref().unwrap();
        if index.documents() != self.args.n {
            return Err(invalid("not all documents are indexed"));
        }
        for id in 0..self.args.n {
            self.verify_source(id, counts)?;
            if index.document_sequence(&self.documents[id].name)
                != Some(self.documents[id].sequence)
            {
                return Err(invalid(format!(
                    "committed sequence differs from write model for document {id}"
                )));
            }
        }
        let mut digest = Digest::new();
        if self.args.fields == 0 {
            for id in 0..self.args.n {
                let phase = self.documents[id].phase;
                digest.word(self.query(None, 0, Some((id, phase)), counts)?);
                digest.word(self.query(None, 0, Some((id, phase ^ 1)), counts)?);
            }
        } else {
            // Every field and every document is covered, with all coordinates
            // and both JSON points checked through public projection methods.
            for field in 0..self.args.fields {
                digest.word(self.query(Some(field), self.args.n, None, counts)?);
            }
            for field in [0, self.args.fields - 1] {
                digest.word(self.query(Some(field), 0, None, counts)?);
                digest.word(self.query(Some(field), self.args.n + 1, None, counts)?);
            }
        }
        Ok(digest.0)
    }

    fn operation(&mut self, ordinal: u64, counts: &mut Counts) -> io::Result<u64> {
        let id = (ordinal % self.args.n as u64) as usize;
        let field = (self.args.fields != 0).then(|| (ordinal % self.args.fields as u64) as usize);
        let mut digest = Digest::new();
        let mut previous = None;
        if self.args.mode == "refresh" {
            let old = self.documents[id].phase;
            previous = Some(old);
            self.write_source(id, old ^ 1, false, counts)?;
            self.index
                .as_mut()
                .unwrap()
                .refresh(|stamps, visit| self.store.index_snapshot(stamps, visit))?;
            counts.refreshes += 1;
            self.verify_source(id, counts)?;
        } else if self.args.mode == "rebuild" {
            // No second live index, retained graph, catalog edit or source edit.
            drop(self.index.take());
            let mut index = SearchIndex::new(self.schema.clone())?;
            index.refresh(|stamps, visit| self.store.index_snapshot(stamps, visit))?;
            self.index = Some(index);
            counts.refreshes += 1;
            counts.rebuilds += 1;
        }
        if self.index.as_ref().unwrap().documents() != self.args.n {
            return Err(invalid("operation lost indexed documents"));
        }
        if field.is_some() {
            digest.word(self.query(field, TOP_K.min(self.args.n), None, counts)?);
        } else {
            digest.word(self.query(None, 0, Some((id, self.documents[id].phase)), counts)?);
        }
        if let Some(old) = previous {
            if field.is_some() {
                // Verify the changed document even when it lies outside top-K.
                digest.word(self.query(field, 1, Some((id, self.documents[id].phase)), counts)?);
            }
            digest.word(self.query(field, 1, Some((id, old)), counts)?);
        }
        Ok(digest.0)
    }

    fn model_digest(&self) -> String {
        let mut digest = Digest::new();
        for document in &self.documents {
            digest.bytes(&document.name);
            digest.word(u64::from(document.phase));
            digest.word(document.sequence);
        }
        format!("{:016x}", digest.0)
    }
    fn memory_description(&self) -> Value {
        json!({
            "scope":"whole driver process: ByteStore sources and committed catalog/projections, one live SearchIndex, model, histogram, transient buffers, allocator-retained pages; no subtraction",
            "model_documents":self.documents.len(),
            "retained_source_images":0,
            "retained_expected_result_sets":0,
            "maximum_expected_hits_in_one_query":self.args.n,
            "coordinate_values_in_fixture":self.args.coordinates(),
            "histogram_allocated_bytes":HISTOGRAM_BUCKETS * std::mem::size_of::<u64>(),
            "source_input_payload_bytes":self.documents.iter().map(|document| document.source_payload_bytes).sum::<usize>(),
            "payload_counter_scope":"HASH input field names+values or serialized JSON roots; excludes keys/catalog/projections/index/allocator and is not RSS",
            "memory_measurement":"external process RSS/PSS at ready and measured; not an index-layout estimate",
        })
    }
}

fn main() -> io::Result<()> {
    let args = Args::parse()?;
    let seed_start = Instant::now();
    let mut seed = Counts::default();
    let mut study = Study::new(args, &mut seed)?;
    let seed_elapsed = seed_start.elapsed();
    let mut preflight = Counts::default();
    let initial_digest = study.verify_all(&mut preflight)?;
    let warmup_operations = if study.args.mode == "refresh" { 2 } else { 1 };
    for ordinal in 0..warmup_operations {
        study.operation(ordinal, &mut preflight)?;
    }
    let mut histogram = Histogram::new();
    let ready_model = study.model_digest();
    emit(json!({
        "event":"ready", "configuration":study.args.identity(),
        "seed":{"elapsed_ns":seed_elapsed.as_nanos(),"work":seed.report()},
        "preflight":{"work":preflight.report(),"full_field_document_matrix_verified":true,
            "initial_query_digest":format!("{initial_digest:016x}"),"warmup_operations":warmup_operations},
        "ready_model_digest":ready_model, "memory":study.memory_description(),
        "oracle":"independent integer squared-distance sums / 2^20; complete sort; exact public hit metadata and selected projection bits; full source/field/document matrix before and after measurement",
        "sequence_oracle":"one monotonically numbered real source commit in the single installed index; reverse document insertion order",
        "query_contract":"dialect 4, unranked exact TAG or FLAT FLOAT64 L2; every returned hit checked; JSON both selected vectors checked",
        "measurement_unit":match study.args.mode.as_str() {
            "refresh"=>"one real whole-document source change + refresh + full changed-source read/validation + global top-K + changed-document TAG KNN + retired-TAG empty query (zero-vector control has two TAG queries)",
            "rebuild"=>"drop whole SearchIndex + new(schema clone) + refresh from unchanged committed snapshot + one verified query; not FT.DROP/CREATE or persistence recovery",
            _=>"one verified top-K query rotating vector field, or exact TAG query rotating document when vector_fields=0",
        },
        "latency_scope":"one complete operation, including source serialization where applicable, independent model, complete reply validation/digest and temporary result drops; histogram recording excluded",
        "throughput_scope":"all measured-loop work including validation, digest, histogram and per-operation timer checks; external harness computes throughput/CPU",
    }))?;
    barrier()?;
    let mut measured = Counts::default();
    let mut checksum = Digest::new();
    let mut operations = 0u64;
    let duration = Duration::from_millis(study.args.millis);
    let start = Instant::now();
    loop {
        let begin = Instant::now();
        let digest = study.operation(operations, &mut measured)?;
        histogram.record(begin.elapsed());
        checksum.word(digest);
        operations += 1;
        if start.elapsed() >= duration {
            break;
        }
    }
    let elapsed = start.elapsed();
    emit(json!({
        "event":"measured", "configuration":study.args.identity(),
        "operations":operations,"elapsed_ns":elapsed.as_nanos(),
        "histogram":histogram.report(),"work":measured.report(),
        "checksum":format!("{:016x}",checksum.0),"all_replies_verified":true,"verified":true,
        "ready_model_digest":ready_model,"measured_model_digest":study.model_digest(),
        "memory":study.memory_description(),
        "rotation":{"vector_fields_queried":if study.args.fields == 0 {0} else {operations.min(study.args.fields as u64)},
            "complete_field_rounds":operations / study.args.fields.max(1) as u64,
            "document_positions_visited":operations.min(study.args.n as u64),
            "timer_check_interval_operations":1,"stops_on_complete_field_round":false},
        "p99_interpretation":{"minimum_operations_for_study_comparison":MIN_P99_OPERATIONS,
            "meets_operation_threshold":operations >= MIN_P99_OPERATIONS,
            "claim":"bucketed empirical percentile only; bucket width is not a sampling confidence interval; below threshold do not claim stable P99 improvement"},
    }))?;
    barrier()?;
    let mut postflight = Counts::default();
    let final_digest = study.verify_all(&mut postflight)?;
    std::hint::black_box((&study.store, &study.index, &histogram));
    emit(json!({
        "event":"done","verified":true,"all_replies_verified":true,
        "operations":operations,"full_field_document_matrix_verified":true,
        "postflight":postflight.report(),"final_query_digest":format!("{final_digest:016x}"),
        "final_model_digest":study.model_digest(),
    }))
}
