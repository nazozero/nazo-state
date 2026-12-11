//! Usage: native_driver knn|kv|vector n dim k hash|json|dense|sparse duration_ms
//! Build this same driver against each frozen nazo_state rlib. The benchmark
//! process retains the source store, index and bounded validation state. Native
//! CPU/RSS/PSS therefore include this driver. Each measured query/command also
//! includes full reply validation and histogram recording in total throughput;
//! its latency includes validation, but excludes histogram recording.
use nazo_state::{
    ByteStore,
    native::{
        DocumentPath, JsonSetMode, Native, NativeBackend, Quantization, VectorFilter, VectorQuery,
        VectorSearch, VectorSnapshotConfig, VectorSnapshotNode, encode_vector_snapshot,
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
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.len() != 6 {
            return Err(io::Error::other(
                "usage: native_driver knn|kv|vector n dim k hash|json|dense|sparse duration_ms",
            )
            .into());
        }
        let parsed = Self {
            workload: args[0].clone(),
            n: args[1].parse()?,
            dim: args[2].parse()?,
            k: args[3].parse()?,
            source: args[4].clone(),
            duration_ms: args[5].parse()?,
        };
        if !matches!(parsed.workload.as_str(), "knn" | "kv" | "vector")
            || if parsed.workload == "vector" {
                !matches!(parsed.source.as_str(), "dense" | "sparse")
                    || !parsed.dim.is_power_of_two()
                    || !parsed.dim.trailing_zeros().is_multiple_of(2)
                    || parsed.k == 0
            } else {
                !matches!(parsed.source.as_str(), "hash" | "json")
            }
            || parsed.n == 0
            || !(1..=nazo_state::native::MAX_VECTOR_DIMENSIONS).contains(&parsed.dim)
            || parsed.duration_ms == 0
        {
            return Err(io::Error::other("invalid benchmark arguments").into());
        }
        Ok(parsed)
    }

    fn identity(&self) -> Value {
        json!({
            "workload": self.workload, "n": self.n, "dim": self.dim,
            "k": self.k, "source": self.source, "duration_ms": self.duration_ms,
            "storage": "Memory", "shards": 4, "pid": std::process::id(),
        })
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
            let bits = mix(seed ^ (axis as u64).wrapping_mul(0x9e3779b97f4a7c15));
            ((bits % 2049) as i32 - 1024) as f32 / 64.0
        })
        .collect()
}

struct ModelDocument {
    name: Vec<u8>,
    sequence: u64,
    points: Vec<Vec<f32>>,
}
struct ExpectedHit {
    name: Vec<u8>,
    sequence: u64,
    distance: u64,
}
struct Query {
    blob: Vec<u8>,
    expected: Vec<ExpectedHit>,
}

fn reference(documents: &[ModelDocument], query: &[f32], k: usize) -> Vec<ExpectedHit> {
    let mut results = documents
        .iter()
        .map(|document| {
            let distance = document
                .points
                .iter()
                .map(|point| {
                    query
                        .iter()
                        .zip(point)
                        .map(|(a, b)| (a - b) * (a - b))
                        .sum::<f32>()
                })
                .min_by(f32::total_cmp)
                .unwrap();
            ExpectedHit {
                name: document.name.clone(),
                sequence: document.sequence,
                distance: f64::from(distance).to_bits(),
            }
        })
        .collect::<Vec<_>>();
    results.sort_unstable_by(|a, b| {
        f64::from_bits(a.distance)
            .total_cmp(&f64::from_bits(b.distance))
            .then(a.sequence.cmp(&b.sequence))
            .then(a.name.cmp(&b.name))
    });
    results.truncate(k);
    results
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
        return Err(io::Error::other("KNN result count differs from full-sort oracle").into());
    }
    let mut digest = Digest::new();
    digest.word(hits.len() as u64);
    for (actual, expected) in hits.iter().zip(&query.expected) {
        if actual.name != expected.name
            || actual.identity != expected.name
            || actual.sequence != expected.sequence
            || actual.distance.map(f64::to_bits) != Some(expected.distance)
            || actual.score.to_bits() != 0f64.to_bits()
            || actual.docscore.to_bits() != 1f64.to_bits()
            || actual.payload.is_some()
            || actual.explanation.is_some()
        {
            return Err(io::Error::other("KNN reply differs from full-sort oracle").into());
        }
        digest.bytes(actual.identity);
        digest.bytes(actual.name);
        digest.word(actual.sequence);
        digest.word(actual.distance.unwrap().to_bits());
        digest.word(actual.score.to_bits());
    }
    Ok(digest.0)
}

fn run_knn(args: &Args) -> Result<()> {
    let source = if args.source == "json" {
        DocumentKind::Json
    } else {
        DocumentKind::Hash
    };
    let schema = Schema {
        options: Default::default(),
        identity: b"session-e-knn".to_vec(),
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
                metric: Metric::L2,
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
    let native = Native::new(&store);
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
    let mut model = Vec::with_capacity(args.n);
    for id in 0..args.n {
        let name = format!("d:{:08}:{}", args.n - id - 1, "x".repeat((id % 3) * 16)).into_bytes();
        // Neighboring insertions share points so the document sequence tie
        // breaker is exercised with names in the reverse order.
        let seed = (id / 2) as u64;
        let points: Vec<_> = (0..if source == DocumentKind::Json { 3 } else { 1 })
            .map(|row| {
                point(
                    seed ^ (row as u64).wrapping_mul(0x632be59bd9b4e019),
                    args.dim,
                )
            })
            .collect();
        if source == DocumentKind::Json {
            let mut values = vec![Value::Null];
            values.extend(points.iter().map(|point| json!(point)));
            let json = serde_json::to_vec(&json!({"points": values, "marker": id}))?;
            native.json_set(&name, &root, &json, JsonSetMode::Set)?;
        } else {
            let bytes: Vec<_> = points[0]
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            native.hset(&name, b"v", &bytes)?;
        }
        model.push(ModelDocument {
            name,
            sequence: 0,
            points,
        });
    }
    let mut index = SearchIndex::new(schema)?;
    index.refresh(|stamps, visit| store.index_snapshot(stamps, visit))?;
    if index.documents() != args.n {
        return Err(io::Error::other("not all benchmark documents were indexed").into());
    }
    for document in &mut model {
        document.sequence = index
            .document_sequence(&document.name)
            .ok_or_else(|| io::Error::other("missing indexed document sequence"))?;
    }
    let queries: Vec<_> = (0..QUERY_COUNT)
        .map(|i| {
            let vector = point(0x7a19000000000000 ^ i as u64, args.dim);
            Query {
                expected: reference(&model, &vector, args.k),
                blob: vector
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect(),
            }
        })
        .collect();
    // Release the independent construction model before ready. The allocator
    // may retain its freed pages; process RSS/PSS still include those pages.
    drop(model);
    let mut query_digest = Digest::new();
    let mut response_digests = Vec::new();
    for query in &queries {
        query_digest.bytes(&query.blob);
        response_digests.push(format!("{:016x}", verify_query(&index, query, args.k)?));
    }
    let mut histogram = Histogram::new();
    emit(json!({
        "event": "ready", "configuration": args.identity(),
        "contract": "FLAT FLOAT32 L2, wildcard, ordered document KNN prefix, no content load",
        "points_per_document": if source == DocumentKind::Json { 3 } else { 1 },
        "query_count": QUERY_COUNT, "warmup_queries": QUERY_COUNT,
        "query_digest": format!("{:016x}", query_digest.0),
        "response_digests": response_digests,
        "response_counts": queries.iter().map(|query| query.expected.len()).collect::<Vec<_>>(),
        "oracle": "independent FP32 exhaustive scan and complete sort; every reply checked field by field",
        "sequence_source": "committed index metadata after ordered native insertions",
        "memory_scope": "source store, index, bounded harness and allocator-retained pages",
        "latency_scope": "one query including complete result validation and digest; result Vec drop included",
    }))?;
    barrier()?;
    let mut operations = 0u64;
    let mut checksum = 0u64;
    let duration = Duration::from_millis(args.duration_ms);
    let started = Instant::now();
    loop {
        for query in &queries {
            let begin = Instant::now();
            let digest = verify_query(&index, query, args.k)?;
            let latency = begin.elapsed();
            histogram.record(latency);
            accumulate(&mut checksum, digest);
            operations += 1;
        }
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed = started.elapsed();
    emit(json!({
        "event": "measured", "configuration": args.identity(), "operations": operations,
        "elapsed_ns": elapsed.as_nanos(), "ops_per_second": operations as f64 / elapsed.as_secs_f64(),
        "histogram": histogram.report(), "checksum": format!("{checksum:016x}"),
        "response_digests": response_digests, "all_replies_verified": true,
        "verified_hits": operations as u128 * args.k.min(args.n) as u128,
        "timer_check_interval_queries": QUERY_COUNT,
    }))?;
    barrier()?;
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

// Powers-of-four dimensions make the signed unit coordinates and all dot
// products exactly representable. An integer agreement-count oracle therefore
// validates complete FP32 cosine scores independently of the vector kernel.
fn vector_sign(seed: usize, axis: usize) -> bool {
    let mut value = (seed as u64) ^ (axis as u64).wrapping_mul(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    (value ^ (value >> 31)) & 1 != 0
}

fn unit_vector(seed: usize, dim: usize, dense: bool) -> Vec<f32> {
    if dense {
        let scale = 1.0 / (dim as f32).sqrt();
        (0..dim)
            .map(|axis| {
                if vector_sign(seed, axis) {
                    scale
                } else {
                    -scale
                }
            })
            .collect()
    } else {
        let mut vector = vec![0.0; dim];
        vector[seed % dim] = if seed / dim % 2 == 0 { 1.0 } else { -1.0 };
        vector
    }
}

fn vector_score(seed: usize, member_seed: usize, dim: usize, dense: bool) -> f64 {
    if dense {
        (0..dim)
            .filter(|&axis| vector_sign(seed, axis) == vector_sign(member_seed, axis))
            .count() as f64
            / dim as f64
    } else if seed % dim != member_seed % dim {
        0.5
    } else if seed / dim % 2 == member_seed / dim % 2 {
        1.0
    } else {
        0.0
    }
}

fn run_vector(args: &Args) -> Result<()> {
    let dense = args.source == "dense";
    let names: Vec<_> = (0..args.n)
        .map(|i| format!("member:{:08}:{}", args.n - i - 1, "x".repeat(i % 3 * 16)).into_bytes())
        .collect();
    let attrs: Vec<_> = (0..args.n)
        .map(|i| format!("{{\"row\":{i}}}").into_bytes())
        .collect();
    let encoded: Vec<Vec<u8>> = (0..args.n)
        .map(|i| {
            unit_vector(i / 2, args.dim, dense)
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect()
        })
        .collect();
    let nodes: Vec<_> = (0..args.n)
        .map(|i| VectorSnapshotNode {
            id: i as u64 + 1,
            member: &names[i],
            attributes: (i % 3 != 0).then_some(attrs[i].as_slice()),
            vector: &encoded[i],
            norm: 1.0,
            range: 0.0,
            links: vec![
                [i.checked_sub(1), i.checked_add(1).filter(|&j| j < args.n)]
                    .into_iter()
                    .flatten()
                    .map(|j| j as u64 + 1)
                    .collect(),
            ],
        })
        .collect();
    let image = encode_vector_snapshot(
        VectorSnapshotConfig {
            encoding: Quantization::Float,
            dimensions: args.dim,
            input_dimensions: 0,
            m: 4,
            projection: None,
        },
        &nodes,
    )?;
    let store = ByteStore::new(4);
    store.insert(b"vectors", &image);
    drop(nodes);
    drop(image);
    drop(encoded);
    let native = Native::new(&store);
    if native.vcard(b"vectors")? != args.n {
        return Err(io::Error::other("incomplete imported vector fixture").into());
    }
    let options = VectorSearch {
        count: args.k,
        truth: true,
        attributes: true,
        ..Default::default()
    };
    let mut queries = Vec::new();
    for query_id in 0..QUERY_COUNT {
        let seed = 100_000 + query_id;
        let query = unit_vector(seed, args.dim, dense);
        let mut expected: Vec<_> = (0..args.n)
            .map(|i| (i, vector_score(seed, i / 2, args.dim, dense)))
            .collect();
        expected.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(names[a.0].cmp(&names[b.0])));
        expected.truncate(args.k);
        queries.push((query, expected));
    }
    let verify = |query: &(Vec<f32>, Vec<(usize, f64)>)| -> Result<u64> {
        let hits = native
            .vsearch(b"vectors", VectorQuery::Values(&query.0), &options)?
            .ok_or_else(|| io::Error::other("vector set missing"))?;
        if hits.len() != query.1.len() {
            return Err(io::Error::other("vector hit count differs").into());
        }
        let mut digest = Digest::new();
        for (hit, &(id, score)) in hits.iter().zip(&query.1) {
            let expected_attr = (id % 3 != 0).then_some(attrs[id].as_slice());
            if hit.member != names[id]
                || hit.score.to_bits() != score.to_bits()
                || hit.attr.as_deref() != expected_attr
            {
                return Err(io::Error::other(format!(
                    "vector hit differs for row {id}: score {} expected {score}",
                    hit.score
                ))
                .into());
            }
            digest.bytes(&hit.member);
            digest.word(hit.score.to_bits());
            digest.word(u64::from(hit.attr.is_some()));
            digest.bytes(hit.attr.as_deref().unwrap_or_default());
        }
        Ok(digest.0)
    };
    let response_digests: Vec<_> = queries
        .iter()
        .map(|q| verify(q).map(|v| format!("{v:016x}")))
        .collect::<Result<_>>()?;
    // These bounded, untimed checks exercise the branches outside the measured
    // default-epsilon/no-filter contract. The oracle filters integer fixture
    // identities directly; it never evaluates the engine's filter program.
    let preflight = {
        const FILTER: &str = ".row > 1";
        let filter = VectorFilter::parse(FILTER.as_bytes())?;
        let accepts = |id: usize| id % 3 != 0 && id > 1;
        let mut reference: Vec<_> = (0..args.n)
            .map(|i| (i, vector_score(100_000, i / 2, args.dim, dense)))
            .collect();
        reference.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(names[a.0].cmp(&names[b.0])));
        let check = |label: &str, filtered: bool, epsilon: f64, count: usize| -> Result<Value> {
            let expected: Vec<_> = reference
                .iter()
                .copied()
                .filter(|&(id, score)| (!filtered || accepts(id)) && 1.0 - score <= epsilon)
                .take(count)
                .collect();
            let options = VectorSearch {
                count,
                truth: true,
                epsilon,
                filter: filtered.then_some(&filter),
                attributes: true,
                ..Default::default()
            };
            let hits = native
                .vsearch(b"vectors", VectorQuery::Values(&queries[0].0), &options)?
                .ok_or_else(|| io::Error::other("vector preflight set missing"))?;
            if hits.len() != expected.len() {
                return Err(io::Error::other(format!(
                    "vector preflight {label}: expected {} hits, got {}",
                    expected.len(),
                    hits.len(),
                ))
                .into());
            }
            for (hit, &(id, score)) in hits.iter().zip(&expected) {
                let attr = (id % 3 != 0).then_some(attrs[id].as_slice());
                if hit.member != names[id]
                    || hit.score.to_bits() != score.to_bits()
                    || hit.attr.as_deref() != attr
                {
                    return Err(io::Error::other(format!(
                        "vector preflight {label}: identity/score/attributes differ for row {id}",
                    ))
                    .into());
                }
            }
            Ok(json!({"case":label, "filtered":filtered, "epsilon":epsilon,
                "count":count, "verified_hits":hits.len()}))
        };
        let mut cases = vec![
            check("filter-default-epsilon", true, 2.0, args.k)?,
            check("filter-top-one", true, 2.0, 1)?,
        ];
        for filtered in [false, true] {
            // Use the best eligible score so moving epsilon one representable
            // step below the boundary excludes every eligible tied best hit.
            // Tiny fixtures may have no filter matches; the unfiltered cases
            // still test the inclusive boundary with at least one real hit.
            let boundary = 1.0
                - reference
                    .iter()
                    .find(|&&(id, _)| !filtered || accepts(id))
                    .unwrap_or(&reference[0])
                    .1;
            for (relation, epsilon) in [
                ("below", boundary.next_down()),
                ("equal", boundary),
                ("above", boundary.next_up()),
            ] {
                let label = format!("epsilon-{relation}-filter-{filtered}");
                cases.push(check(&label, filtered, epsilon, args.k)?);
            }
        }
        let success_queries = cases.len();
        let wrong_dim = if args.dim == 1 { 2 } else { args.dim - 1 };
        let wrong_query = vec![0.0; wrong_dim];
        let dimension_error = format!(
            "ERR Vector dimension mismatch - got {wrong_dim} but set has {}",
            args.dim,
        );
        for (label, query, count, message) in [
            (
                "count-zero",
                queries[0].0.as_slice(),
                0,
                "ERR invalid COUNT",
            ),
            (
                "query-dimension",
                wrong_query.as_slice(),
                args.k,
                dimension_error.as_str(),
            ),
            (
                "dimension-before-count-zero",
                wrong_query.as_slice(),
                0,
                dimension_error.as_str(),
            ),
        ] {
            let invalid = VectorSearch {
                count,
                truth: true,
                ..Default::default()
            };
            match native.vsearch(b"vectors", VectorQuery::Values(query), &invalid) {
                Err(error)
                    if error.kind() == io::ErrorKind::InvalidInput
                        && error.to_string() == message => {}
                Err(error) => {
                    return Err(io::Error::other(format!(
                        "vector preflight {label}: wrong error: {error}",
                    ))
                    .into());
                }
                Ok(_) => {
                    return Err(io::Error::other(format!(
                        "vector preflight {label}: expected validation error",
                    ))
                    .into());
                }
            }
            cases.push(json!({"case":label, "expected_error":message,
                "expected_error_kind":"InvalidInput"}));
        }
        json!({"checks":cases.len(), "success_queries":success_queries,
            "expected_errors":cases.len() - success_queries, "excluded_from_timing":true,
            "filter_expression":FILTER, "filter_matching_rows":(0..args.n).filter(|&id| accepts(id)).count(),
            "oracle":"integer identity predicate plus exact cosine score; epsilon equality is inclusive",
            "cases":cases})
    };
    let mut histogram = Histogram::new();
    emit(json!({"event":"ready", "configuration":args.identity(),
        "contract":"Vector FLOAT TRUTH cosine, exact scores/name ordering/attributes",
        "fixture":"public immutable snapshot import with reciprocal chain; adjacent member pairs share vectors",
        "oracle":"independent integer sign agreement or signed basis vector relation; all FP32 operations exact",
        "memory_scope":"source store, expected replies, names/attributes and allocator-retained fixture pages",
        "warmup_queries":QUERY_COUNT, "preflight":preflight,
        "response_digests":response_digests,
        "response_counts":queries.iter().map(|q| q.1.len()).collect::<Vec<_>>() }))?;
    barrier()?;
    let started = Instant::now();
    let mut operations = 0u64;
    let mut checksum = 0u64;
    loop {
        for query in &queries {
            let begin = Instant::now();
            accumulate(&mut checksum, verify(query)?);
            histogram.record(begin.elapsed());
            operations += 1;
        }
        if started.elapsed() >= Duration::from_millis(args.duration_ms) {
            break;
        }
    }
    let elapsed = started.elapsed();
    emit(
        json!({"event":"measured", "configuration":args.identity(), "operations":operations,
        "elapsed_ns":elapsed.as_nanos(), "ops_per_second":operations as f64 / elapsed.as_secs_f64(),
        "histogram":histogram.report(), "response_digests":response_digests,
        "checksum":format!("{checksum:016x}"), "all_replies_verified":true,
        "verified_hits":operations as u128 * args.k.min(args.n) as u128,
        "preflight_checks":preflight["checks"],
        "timer_check_interval_queries":QUERY_COUNT}),
    )?;
    barrier()?;
    std::hint::black_box((&store, &queries, &names, &attrs));
    Ok(())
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
    let result = Args::parse().and_then(|args| {
        if args.workload == "knn" {
            run_knn(&args)
        } else if args.workload == "vector" {
            run_vector(&args)
        } else {
            run_kv(&args)
        }
    });
    if let Err(error) = result {
        eprintln!("native_driver: {error}");
        std::process::exit(1);
    }
}
