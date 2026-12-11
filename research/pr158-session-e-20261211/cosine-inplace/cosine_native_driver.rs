//! New E FLAT cosine driver. Existing frozen driver is never edited.
//! Usage: native_driver cosine|zero|l2|ip|update|kv n dim k hash|json duration_ms
//! Utilities and run_kv are exact source copies from the declared old native driver.
//! All query replies are verified inside timing; model work in update is included.
use nazo_state::{
    ByteStore,
    native::{
        DocumentPath, JsonSetMode, Native, NativeBackend,
        search::{
            Algorithm, DocumentKind, Field, FieldKind, Knn, Metric, Precision, QueryOptions,
            Schema, SearchIndex, VectorField, order,
        },
    },
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    error::Error,
    io::{self, Write},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const QUERY_COUNT: usize = 8;
const HISTOGRAM_BUCKETS: usize = 256 + 56 * 128;
struct Args {
    workload: String,
    n: usize,
    dim: usize,
    k: usize,
    source: String,
    duration_ms: u64,
}
impl Args {
    fn parse() -> Result<Self> {
        let values: Vec<_> = std::env::args().skip(1).collect();
        if values.len() != 6 {
            return Err(io::Error::other("expected mode n dim k source duration_ms").into());
        }
        let args = Self {
            workload: values[0].clone(),
            n: values[1].parse()?,
            dim: values[2].parse()?,
            k: values[3].parse()?,
            source: values[4].clone(),
            duration_ms: values[5].parse()?,
        };
        let valid = matches!(
            args.workload.as_str(),
            "cosine" | "zero" | "l2" | "ip" | "update" | "kv"
        ) && matches!(args.source.as_str(), "hash" | "json")
            && args.duration_ms > 0
            && if args.workload == "kv" {
                args.n > 0 && args.dim == 32
            } else {
                matches!(args.dim, 16 | 256)
                    && args.k > 0
                    && (args.n > 0 || args.workload == "cosine")
                    && (args.workload != "update" || args.source == "json")
            };
        if !valid {
            return Err(io::Error::other("outside preregistered finite cosine contract").into());
        }
        Ok(args)
    }
    fn metric(&self) -> Metric {
        match self.workload.as_str() {
            "l2" => Metric::L2,
            "ip" => Metric::Ip,
            _ => Metric::Cosine,
        }
    }
    fn identity(&self) -> Value {
        json!({"workload":self.workload,"n":self.n,"dim":self.dim,
        "k":self.k,"source":self.source,"duration_ms":self.duration_ms,"storage":"Memory","shards":4,"pid":std::process::id()})
    }
}

fn emit(value: Value) -> Result<()> {
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    serde_json::to_writer(&mut stdout, &value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}

fn barrier() -> Result<()> {
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "stdin barrier closed").into());
    }
    Ok(())
}

struct Digest(u64);
impl Digest {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    fn word(&mut self, value: u64) {
        for byte in value.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
}

fn accumulate(checksum: &mut u64, digest: u64) {
    *checksum = checksum
        .wrapping_mul(0x9e3779b185ebca87)
        .wrapping_add(digest);
}

/// Exact nanosecond buckets through 255 ns, then 128 buckets per doubling.
/// The reported percentile interval has relative width less than 1/128.
struct Histogram {
    bins: Vec<u64>,
    count: u64,
    min: u64,
    max: u64,
}
impl Histogram {
    fn new() -> Self {
        let mut bins = vec![0; HISTOGRAM_BUCKETS];
        // Commit the fixed histogram pages before the external memory/CPU
        // baseline, rather than faulting previously untouched zero pages.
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
    fn record(&mut self, elapsed: Duration) {
        let ns = elapsed.as_nanos().min(u128::from(u64::MAX)) as u64;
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
        let lo = (mantissa as u64) << shift;
        let hi = (((mantissa + 1) as u128) << shift) - 1;
        (lo, hi.min(u128::from(u64::MAX)) as u64)
    }
    fn percentile(&self, percent: u64) -> (u64, u64) {
        let target = (u128::from(self.count) * u128::from(percent)).div_ceil(100);
        let mut cumulative = 0u128;
        for (bucket, &count) in self.bins.iter().enumerate() {
            cumulative += u128::from(count);
            if cumulative >= target {
                return Self::bounds(bucket);
            }
        }
        (0, 0)
    }
    fn report(&self) -> Value {
        let (p50_lo, p50_hi) = self.percentile(50);
        let (p99_lo, p99_hi) = self.percentile(99);
        json!({
            "count": self.count, "min_ns": self.min, "max_ns": self.max,
            "p50_ns_lower": p50_lo, "p50_ns_upper": p50_hi,
            "p99_ns_lower": p99_lo, "p99_ns_upper": p99_hi,
            "format": "exact ns <256; then 128 equal bins per doubling",
            "allocated_buckets": HISTOGRAM_BUCKETS,
            "nonzero_buckets": self.bins.iter().enumerate().filter(|(_, n)| **n != 0)
                .map(|(bucket, &count)| [bucket as u64, count]).collect::<Vec<_>>(),
        })
    }
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn point(seed: u64, dim: usize) -> Vec<f32> {
    (0..dim)
        .map(|axis| {
            if mix(seed ^ (axis as u64).wrapping_mul(0x9e3779b97f4a7c15)) & 1 != 0 {
                1.0
            } else {
                -1.0
            }
        })
        .collect()
}

struct ModelDocument {
    name: Vec<u8>,
    sequence: u64,
    points: Vec<Vec<f32>>,
    identity: usize,
    phase: bool,
}
struct ExpectedHit {
    name: Vec<u8>,
    sequence: u64,
    distance: u64,
}
struct Query {
    blob: Vec<u8>,
    expected: Vec<ExpectedHit>,
    zero: bool,
}

fn source_value(document: &ModelDocument) -> Value {
    let mut points = vec![Value::Null];
    points.extend(document.points.iter().map(|point| json!(point)));
    json!({"points":points,"marker":document.identity,"phase":document.phase})
}

fn source_matches(actual: Option<&Value>, document: &ModelDocument) -> bool {
    let Some(object) = actual.and_then(Value::as_object) else {
        return false;
    };
    let Some(points) = object.get("points").and_then(Value::as_array) else {
        return false;
    };
    object.len() == 3
        && object.get("marker").and_then(Value::as_u64) == Some(document.identity as u64)
        && object.get("phase").and_then(Value::as_bool) == Some(document.phase)
        && points.len() == document.points.len() + 1
        && points.first().is_some_and(Value::is_null)
        && points
            .iter()
            .skip(1)
            .zip(&document.points)
            .all(|(actual, expected)| {
                actual.as_array().is_some_and(|values| {
                    values.len() == expected.len()
                        && values.iter().zip(expected).all(|(actual, &expected)| {
                            actual.as_f64().map(f64::to_bits) == Some(f64::from(expected).to_bits())
                        })
                })
            })
}

// Diagnostic reference only for the two zero-query controls. Preserve the
// legacy scalar reduction and f64::total_cmp ordering of NaN sign/payload;
// never assume that all NaNs compare equal. Finite cases use integer counting.
fn legacy_float32_cosine(query: &[f32], point: &[f32]) -> f64 {
    let norm = |values: &[f32]| {
        values
            .iter()
            .map(|&value| f64::from(value) * f64::from(value))
            .sum::<f64>()
            .sqrt() as f32
    };
    let x = norm(query);
    let y = norm(point);
    f64::from(
        1.0 - query
            .iter()
            .zip(point)
            .map(|(&a, &b)| (a / x) * (b / y))
            .sum::<f32>(),
    )
}

fn reference(
    documents: &[ModelDocument],
    query: &[f32],
    k: usize,
    metric: Metric,
    zero: bool,
) -> Vec<ExpectedHit> {
    let mut results: Vec<_> = documents
        .iter()
        .map(|document| {
            let distance = document
                .points
                .iter()
                .map(|point| {
                    if zero {
                        return legacy_float32_cosine(query, point);
                    }
                    let mismatches = query.iter().zip(point).filter(|(a, b)| a != b).count() as i64;
                    let dimension = query.len() as i64;
                    // Exact integer relation, not a copy of product normalization.
                    match metric {
                        Metric::Cosine => 2.0 * mismatches as f64 / dimension as f64,
                        Metric::L2 => (4 * mismatches) as f64,
                        Metric::Ip => (1 - (dimension - 2 * mismatches)) as f64,
                    }
                })
                .min_by(f64::total_cmp)
                .unwrap()
                .to_bits();
            ExpectedHit {
                name: document.name.clone(),
                sequence: document.sequence,
                distance,
            }
        })
        .collect();
    results.sort_unstable_by(|a, b| {
        f64::from_bits(a.distance)
            .total_cmp(&f64::from_bits(b.distance))
            .then(a.sequence.cmp(&b.sequence))
            .then(a.name.cmp(&b.name))
    });
    results.truncate(k);
    results
}

fn make_query(documents: &[ModelDocument], vector: &[f32], args: &Args) -> Query {
    Query {
        blob: vector
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        expected: reference(
            documents,
            vector,
            args.k,
            args.metric(),
            args.workload == "zero",
        ),
        zero: args.workload == "zero",
    }
}

fn verify_query(index: &SearchIndex, query: &Query, k: usize) -> Result<u64> {
    let hits = index.query_with_options(
        b"*",
        Some(Knn {
            field: b"v",
            blob: &query.blob,
            count: k,
            ef: None,
            range: None,
        }),
        QueryOptions {
            scores_requested: false,
            ..Default::default()
        },
    )?;
    if hits.len() != query.expected.len() {
        return Err(io::Error::other("cosine oracle count differs").into());
    }
    let mut digest = Digest::new();
    digest.word(hits.len() as u64);
    for (actual, expected) in hits.iter().zip(&query.expected) {
        let distance_matches = if query.zero {
            actual.distance.is_some_and(f64::is_nan)
        } else {
            actual.distance.map(f64::to_bits) == Some(expected.distance)
        };
        if actual.name != expected.name
            || actual.identity != expected.name
            || actual.sequence != expected.sequence
            || !distance_matches
            || actual.score.to_bits() != 0f64.to_bits()
            || actual.docscore.to_bits() != 1f64.to_bits()
            || actual.payload.is_some()
            || actual.explanation.is_some()
        {
            return Err(io::Error::other(format!(
                "cosine oracle reply differs for {:?}",
                expected.name
            ))
            .into());
        }
        digest.bytes(actual.name);
        digest.bytes(actual.identity);
        digest.word(actual.sequence);
        if query.zero {
            // Exceptional controls assert is_nan. Exact NaN bit equivalence
            // belongs to source tests; this digest records the asserted class.
            digest.bytes(b"asserted-distance-is-NaN");
        } else {
            digest.word(actual.distance.unwrap().to_bits());
        }
        digest.word(actual.score.to_bits());
        digest.word(actual.docscore.to_bits());
    }
    Ok(digest.0)
}

fn fixture(args: &Args) -> Result<(ByteStore, SearchIndex, Vec<ModelDocument>)> {
    let source = if args.source == "json" {
        DocumentKind::Json
    } else {
        DocumentKind::Hash
    };
    let schema = Schema {
        options: Default::default(),
        identity: b"session-e-cosine".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![Field {
            name: b"v".to_vec(),
            source: if source == DocumentKind::Json {
                b"$.points[*]".to_vec()
            } else {
                b"v".to_vec()
            },
            kind: FieldKind::Vector(VectorField {
                algorithm: Algorithm::Flat,
                metric: args.metric(),
                precision: Precision::Float32,
                dim: args.dim,
                m: 16,
                ef_build: 200,
                ef_search: 10,
                training: None,
            }),
            options: Default::default(),
        }],
    };
    let store = ByteStore::new(4);
    let catalog = serde_json::to_vec(&(
        vec![(schema.identity.clone(), &schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
    ))?;
    store.native_search_scope(|read| {
        Ok((
            order::catalog_changes(read, Some(&catalog), Default::default())?,
            (),
        ))
    })?;
    let root = DocumentPath::parse(b"$")?;
    let native = Native::new(&store);
    let mut documents = Vec::with_capacity(args.n);
    for id in 0..args.n {
        let document = ModelDocument {
            name: format!("d:{:08}:{}", args.n - id - 1, "x".repeat(id % 3 * 16)).into_bytes(),
            sequence: id as u64 + 1,
            identity: id,
            phase: false,
            points: (0..if source == DocumentKind::Json { 3 } else { 1 })
                .map(|row| {
                    point(
                        (id / 2) as u64 ^ (row as u64).wrapping_mul(0x632be59bd9b4e019),
                        args.dim,
                    )
                })
                .collect(),
        };
        if source == DocumentKind::Json {
            let bytes = serde_json::to_vec(&source_value(&document))?;
            if !native.json_set(&document.name, &root, &bytes, JsonSetMode::Set)? {
                return Err(io::Error::other("seed JSON write did not apply").into());
            }
        } else {
            let bytes: Vec<_> = document.points[0]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            if native.hset(&document.name, b"v", &bytes)? != 1 {
                return Err(io::Error::other("seed Hash write did not add one field").into());
            }
        }
        documents.push(document);
    }
    let mut index = SearchIndex::new(schema)?;
    index.refresh(|stamps, visit| store.index_snapshot(stamps, visit))?;
    if index.documents() != args.n {
        return Err(io::Error::other("fixture document count differs").into());
    }
    for document in &documents {
        if index.document_sequence(&document.name) != Some(document.sequence) {
            return Err(io::Error::other("sequence differs from ordered-write model").into());
        }
    }
    Ok((store, index, documents))
}

fn run_query(args: &Args) -> Result<()> {
    let (store, index, documents) = fixture(args)?;
    let queries: Vec<_> = (0..QUERY_COUNT)
        .map(|i| {
            let q = if args.workload == "zero" {
                vec![0.0; args.dim]
            } else {
                point(100_000 + i as u64, args.dim)
            };
            make_query(&documents, &q, args)
        })
        .collect();
    drop(documents);
    let mut response_digests = Vec::new();
    let mut query_digest = Digest::new();
    for query in &queries {
        query_digest.bytes(&query.blob);
        response_digests.push(format!("{:016x}", verify_query(&index, query, args.k)?));
    }
    let mut histogram = Histogram::new();
    emit(
        json!({"event":"ready","configuration":args.identity(),"query_count":QUERY_COUNT,
        "query_digest":format!("{:016x}",query_digest.0),"warmup_queries":QUERY_COUNT,
        "response_digests":response_digests,"response_counts":queries.iter().map(|q|q.expected.len()).collect::<Vec<_>>(),
        "oracle":if args.workload=="zero" { "retained legacy FLOAT32 scalar reference for NaN total-order, sequence/key; runtime NaN class check" }
            else { "signed-coordinate integer disagreement; ordered-write sequence model" },
        "zero_legacy_expected_bits":if args.workload=="zero" { Some(queries.iter().map(|q| q.expected.iter()
            .map(|hit|format!("{:016x}",hit.distance)).collect::<Vec<_>>()).collect::<Vec<_>>()) } else { None },
        "latency_scope":"query, full validation and digest, result Vec drop; histogram excluded from latency",
        "points_per_document":if args.source=="json" {3} else {1},"sequence_source":"independent ordered writes"}),
    )?;
    barrier()?;
    let mut operations = 0u64;
    let mut checksum = 0u64;
    let started = Instant::now();
    loop {
        for query in &queries {
            let begin = Instant::now();
            let digest = verify_query(&index, query, args.k)?;
            histogram.record(begin.elapsed());
            accumulate(&mut checksum, digest);
            operations += 1;
        }
        if started.elapsed() >= Duration::from_millis(args.duration_ms) {
            break;
        }
    }
    let elapsed = started.elapsed();
    emit(
        json!({"event":"measured","configuration":args.identity(),"operations":operations,
        "elapsed_ns":elapsed.as_nanos(),"histogram":histogram.report(),"response_digests":response_digests,
        "all_replies_verified":true,"checksum":format!("{checksum:016x}"),"timer_check_interval_queries":QUERY_COUNT}),
    )?;
    barrier()?;
    std::hint::black_box((&store, &index));
    Ok(())
}

fn update_once(
    args: &Args,
    store: &ByteStore,
    index: &mut SearchIndex,
    documents: &mut [ModelDocument],
    next_sequence: &mut u64,
    cursor: &mut usize,
) -> Result<u64> {
    let id = *cursor;
    documents[id].points[0][0] = -documents[id].points[0][0];
    documents[id].phase = !documents[id].phase;
    let expected = source_value(&documents[id]);
    let bytes = serde_json::to_vec(&expected)?;
    let native = Native::new(store);
    let root = DocumentPath::parse(b"$")?;
    if !native.json_set(&documents[id].name, &root, &bytes, JsonSetMode::Set)? {
        return Err(io::Error::other("changed update was not applied").into());
    }
    documents[id].sequence = *next_sequence;
    *next_sequence = next_sequence
        .checked_add(1)
        .ok_or_else(|| io::Error::other("sequence overflow"))?;
    index.refresh(|stamps, visit| store.index_snapshot(stamps, visit))?;
    if index.documents() != args.n
        || index.document_sequence(&documents[id].name) != Some(documents[id].sequence)
        || !native.json_inspect(&documents[id].name, |value| {
            source_matches(value, &documents[id])
        })?
    {
        return Err(io::Error::other("updated source/count/sequence differs").into());
    }
    let query = make_query(documents, &documents[id].points[0], args);
    let digest = verify_query(index, &query, args.k)?;
    *cursor = (id + 1) % documents.len();
    Ok(digest)
}

fn run_update(args: &Args) -> Result<()> {
    let (store, mut index, mut documents) = fixture(args)?;
    let mut next_sequence = args.n as u64 + 1;
    let mut cursor = 0usize;
    let mut warmup_digest = 0u64;
    for _ in 0..QUERY_COUNT {
        accumulate(
            &mut warmup_digest,
            update_once(
                args,
                &store,
                &mut index,
                &mut documents,
                &mut next_sequence,
                &mut cursor,
            )?,
        );
    }
    let mut histogram = Histogram::new();
    emit(
        json!({"event":"ready","configuration":args.identity(),"warmup_transactions":QUERY_COUNT,
        "warmup_digest":format!("{warmup_digest:016x}"),"oracle":"independent dynamic source and sequence model",
        "latency_scope":"changed root write, source check, index refresh, exhaustive expected-model construction and exact query validation",
        "measured_unit":"one complete maintenance transaction; model cost included"}),
    )?;
    barrier()?;
    let started = Instant::now();
    let mut operations = 0u64;
    let mut checksum = 0u64;
    loop {
        for _ in 0..QUERY_COUNT {
            let begin = Instant::now();
            let digest = update_once(
                args,
                &store,
                &mut index,
                &mut documents,
                &mut next_sequence,
                &mut cursor,
            )?;
            histogram.record(begin.elapsed());
            accumulate(&mut checksum, digest);
            operations += 1;
        }
        if started.elapsed() >= Duration::from_millis(args.duration_ms) {
            break;
        }
    }
    let elapsed = started.elapsed();
    emit(
        json!({"event":"measured","configuration":args.identity(),"operations":operations,
        "elapsed_ns":elapsed.as_nanos(),"histogram":histogram.report(),"all_replies_verified":true,
        "checksum":format!("{checksum:016x}"),"source_writes":operations,"refreshes":operations,
        "verified_source_rows":operations,"queries":operations,"timer_check_interval_transactions":QUERY_COUNT}),
    )?;
    barrier()?;
    for document in &documents {
        if index.document_sequence(&document.name) != Some(document.sequence)
            || !Native::new(&store)
                .json_inspect(&document.name, |value| source_matches(value, document))?
        {
            return Err(io::Error::other("post-run source/sequence model differs").into());
        }
    }
    emit(
        json!({"event":"done","verified":true,"operations":operations,"all_source_rows_verified":documents.len()}),
    )?;
    std::hint::black_box((&store, &index));
    Ok(())
}

fn reply_digest(tag: u64, key: &[u8], reply: &[u8]) -> u64 {
    let mut digest = Digest::new();
    digest.word(tag);
    digest.bytes(key);
    digest.bytes(reply);
    digest.0
}

fn run_kv(args: &Args) -> Result<()> {
    let store = ByteStore::new(4);
    let native = Native::new(&store);
    let keys: Vec<_> = (0..args.n)
        .map(|i| format!("kv:{i:08}").into_bytes())
        .collect();
    let values = [vec![0x55; args.dim], vec![0xaa; args.dim]];
    let mut versions = vec![false; args.n];
    for key in &keys {
        native.set(key, &values[0])?;
    }
    let mut response_digests = Vec::new();
    for i in 0..QUERY_COUNT {
        let key = &keys[i % keys.len()];
        let result = native
            .get(key)?
            .ok_or_else(|| io::Error::other("missing initial KV value"))?;
        if result != values[0] {
            return Err(io::Error::other("initial KV value differs").into());
        }
        response_digests.push(format!("{:016x}", reply_digest(0, key, &result)));
    }
    let mut histogram = Histogram::new();
    emit(json!({
        "event": "ready", "configuration": args.identity(),
        "contract": "Native SET/owned GET 50/50; each SET changes bytes and is immediately read back",
        "value_bytes": args.dim, "ignored_arguments": ["k", "source"],
        "warmup_reads": QUERY_COUNT, "response_digests": response_digests,
        "latency_scope": "one command including response validation and digest; GET allocation/drop included",
    }))?;
    barrier()?;
    let mut operations = 0u64;
    let mut checksum = 0u64;
    let mut cursor = 0usize;
    let duration = Duration::from_millis(args.duration_ms);
    let started = Instant::now();
    loop {
        for _ in 0..QUERY_COUNT / 2 {
            let key = &keys[cursor];
            let next = !versions[cursor];
            let expected = &values[usize::from(next)];
            let begin = Instant::now();
            native.set(key, expected)?;
            let digest = reply_digest(1, key, b"OK");
            histogram.record(begin.elapsed());
            accumulate(&mut checksum, digest);
            versions[cursor] = next;
            operations += 1;

            let begin = Instant::now();
            let digest = {
                let reply = native
                    .get(key)?
                    .ok_or_else(|| io::Error::other("missing written KV value"))?;
                if reply != *expected {
                    return Err(io::Error::other("KV readback differs").into());
                }
                reply_digest(0, key, &reply)
            };
            histogram.record(begin.elapsed());
            accumulate(&mut checksum, digest);
            operations += 1;
            cursor += 1;
            if cursor == keys.len() {
                cursor = 0;
            }
        }
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed = started.elapsed();
    emit(json!({
        "event": "measured", "configuration": args.identity(), "operations": operations,
        "gets": operations / 2, "sets": operations / 2,
        "elapsed_ns": elapsed.as_nanos(), "ops_per_second": operations as f64 / elapsed.as_secs_f64(),
        "histogram": histogram.report(), "checksum": format!("{checksum:016x}"),
        "response_digests": response_digests, "all_replies_verified": true,
        "timer_check_interval_commands": QUERY_COUNT,
    }))?;
    barrier()?;
    std::hint::black_box(&store);
    Ok(())
}

fn main() {
    let result = Args::parse().and_then(|args| match args.workload.as_str() {
        "kv" => run_kv(&args),
        "update" => run_update(&args),
        _ => run_query(&args),
    });
    if let Err(error) = result {
        eprintln!("cosine_native_driver: {error}");
        std::process::exit(1);
    }
}
