//! Compare the prepared-query path with the untouched scalar metric and a
//! complete-sort document oracle. No expected distance uses the new helper.
use super::*;
use crate::{
    ByteStore,
    native::{JsonSetMode, Native, NativeBackend},
};

const PRECISIONS: [Precision; 6] = [
    Precision::Float32,
    Precision::Float64,
    Precision::Float16,
    Precision::BFloat16,
    Precision::Int8,
    Precision::Uint8,
];

fn blob(precision: Precision, coordinates: &[f64]) -> Vec<u8> {
    match precision {
        Precision::Float32 => coordinates
            .iter()
            .flat_map(|&value| (value as f32).to_le_bytes())
            .collect(),
        Precision::Float64 => coordinates
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        Precision::Float16 => coordinates
            .iter()
            .flat_map(|&value| half::f16::from_f64(value).to_bits().to_le_bytes())
            .collect(),
        Precision::BFloat16 => coordinates
            .iter()
            .flat_map(|&value| half::bf16::from_f64(value).to_bits().to_le_bytes())
            .collect(),
        Precision::Int8 => coordinates.iter().map(|&value| value as i8 as u8).collect(),
        Precision::Uint8 => coordinates.iter().map(|&value| value as u8).collect(),
    }
}

fn decoded(precision: Precision, coordinates: &[f64]) -> Vec<f64> {
    precision
        .decode(&blob(precision, coordinates), coordinates.len())
        .unwrap()
}

fn patterns(dim: usize) -> Vec<Vec<f64>> {
    // Include normal half/bfloat neighbors, both zero signs, subnormals, norm
    // underflow/overflow and signed NaN payloads. Encoding and decoding applies
    // exactly the public field precision before either distance path sees it.
    let constants = [
        0.,
        -0.,
        1.,
        -1.,
        1.000_976_562_5,
        1.007_812_5,
        127.,
        255.,
        half::f16::from_bits(1).to_f64(),
        f64::from(f32::from_bits(1)),
        f64::from(f32::MIN_POSITIVE),
        f64::from(f32::MAX),
        1e-300,
        1e300,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::from_bits(0x7ff8_0000_0000_0011),
        f64::from_bits(0xfff8_0000_0000_0022),
        f64::from(f32::from_bits(0x7fc0_0011)),
        f64::from(f32::from_bits(0xffc0_0022)),
    ];
    let mut result: Vec<Vec<f64>> = constants.iter().map(|&value| vec![value; dim]).collect();
    result.push(
        (0..dim)
            .map(|i| [1., -2., 3., -4., 0.5, 1.000_976_562_5, 1.007_812_5][i % 7])
            .collect(),
    );
    result.push(
        (0..dim)
            .map(|i| constants[(i * 7 + 3) % constants.len()])
            .collect(),
    );
    result
}

#[test]
fn flat_query_norm_matches_original_distance_bits_for_every_precision() {
    for precision in PRECISIONS {
        for dim in [1, 2, 3, 7, 17] {
            let values: Vec<_> = patterns(dim)
                .iter()
                .map(|value| decoded(precision, value))
                .collect();
            for (query_id, query) in values.iter().enumerate() {
                let mut prepared_query = query.clone();
                let mut cached = None;
                // Preserve the original query for every reference distance.
                // A nonfinite row must not contaminate prepared coordinates
                // used by later finite rows, so revisit rows in reverse order.
                for (row_id, row) in values
                    .iter()
                    .enumerate()
                    .chain(values.iter().enumerate().rev())
                {
                    let expected = Metric::Cosine.distance(precision, query, row);
                    let actual = Metric::Cosine.distance_with_prepared_query(
                        precision,
                        &mut prepared_query,
                        row,
                        &mut cached,
                    );
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "precision={} dim={dim} query={query_id} row={row_id}",
                        precision as u8
                    );
                }
                if matches!(cached, Some(QueryNormalization::Legacy)) {
                    assert_eq!(
                        prepared_query
                            .iter()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>(),
                        query.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                        "legacy fallback must retain original query bits"
                    );
                }
            }
        }
    }
}

#[test]
fn flat_query_norm_preserves_large_dimension_accumulation_and_other_metrics() {
    for precision in PRECISIONS {
        for dim in [31, 65, super::super::MAX_VECTOR_DIMENSIONS] {
            let query = decoded(
                precision,
                &(0..dim)
                    .map(|i| [1., -2., 3., 0.5, 1.007_812_5][i % 5])
                    .collect::<Vec<_>>(),
            );
            let row = decoded(
                precision,
                &(0..dim)
                    .map(|i| [2., 3., -1., 1.000_976_562_5, 0.][i % 5])
                    .collect::<Vec<_>>(),
            );
            for metric in [Metric::Cosine, Metric::L2, Metric::Ip] {
                let mut prepared_query = query.clone();
                let mut cached = None;
                for row in [&row, &query, &row] {
                    let expected = metric.distance(precision, &query, row);
                    let actual = metric.distance_with_prepared_query(
                        precision,
                        &mut prepared_query,
                        row,
                        &mut cached,
                    );
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "precision={} metric={} dim={dim}",
                        precision as u8,
                        metric as u8
                    );
                }
                if metric != Metric::Cosine {
                    assert!(cached.is_none(), "L2/IP must not prepare a cosine query");
                    assert_eq!(
                        prepared_query
                            .iter()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>(),
                        query.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                        "L2/IP must not mutate query coordinates"
                    );
                }
            }
        }
    }
}

#[test]
fn flat_cosine_preparation_reuses_query_allocation_once() {
    for precision in PRECISIONS {
        let query = decoded(precision, &[3., 4., -0.]);
        let mut prepared_query = query.clone();
        let allocation = prepared_query.as_ptr();
        let length = prepared_query.len();
        let capacity = prepared_query.capacity();
        let original_bits: Vec<_> = query.iter().map(|v| v.to_bits()).collect();
        let mut prepared_bits = None;
        let mut cached = None;
        // The first point has zero norm. Preparation depends only on the
        // query, and later exceptional rows must not rewrite its buffer.
        for coordinates in [
            [0., -0., 0.],
            [1., 2., 3.],
            [-1., 0., 1.],
            [f64::INFINITY, 1., 2.],
            [f64::NAN, 1., 2.],
            [1., 2., 3.],
        ] {
            let row = decoded(precision, &coordinates);
            let expected = Metric::Cosine.distance(precision, &query, &row);
            let actual = Metric::Cosine.distance_with_prepared_query(
                precision,
                &mut prepared_query,
                &row,
                &mut cached,
            );
            assert_eq!(actual.to_bits(), expected.to_bits());
            assert!(matches!(
                cached,
                Some(QueryNormalization::Float32 | QueryNormalization::Float64)
            ));
            assert_eq!(prepared_query.as_ptr(), allocation);
            assert_eq!(prepared_query.len(), length);
            assert_eq!(prepared_query.capacity(), capacity);
            let current_bits: Vec<_> = prepared_query.iter().map(|v| v.to_bits()).collect();
            assert_ne!(current_bits, original_bits, "finite query must be prepared");
            assert_eq!(current_bits[2], original_bits[2], "preserve zero sign");
            if let Some(prepared_bits) = &prepared_bits {
                assert_eq!(&current_bits, prepared_bits, "prepare each query only once");
            } else {
                prepared_bits = Some(current_bits);
            }
        }
    }
}

fn fixture(source: DocumentKind, precision: Precision) -> (ByteStore, SearchIndex) {
    let store = ByteStore::new(4);
    let schema = Schema {
        options: Default::default(),
        identity: b"cosine-query-norm".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![
            Field {
                name: b"group".to_vec(),
                source: if source == DocumentKind::Json {
                    b"$.group".to_vec()
                } else {
                    b"group".to_vec()
                },
                kind: FieldKind::Tag(b','),
                options: Default::default(),
            },
            Field {
                name: b"v".to_vec(),
                source: if source == DocumentKind::Json {
                    b"$.points[*]".to_vec()
                } else {
                    b"v".to_vec()
                },
                kind: FieldKind::Vector(VectorField {
                    algorithm: Algorithm::Flat,
                    metric: Metric::Cosine,
                    precision,
                    dim: 2,
                    m: 16,
                    ef_build: 200,
                    ef_search: 10,
                    training: None,
                }),
                options: Default::default(),
            },
        ],
    };
    let image = serde_json::to_vec(&(
        vec![(schema.identity.clone(), &schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
    ))
    .unwrap();
    store
        .native_search_scope(|read| {
            Ok((
                order::catalog_changes(read, Some(&image), Default::default())?,
                (),
            ))
        })
        .unwrap();
    (store, SearchIndex::new(schema).unwrap())
}

fn refresh(store: &ByteStore, index: &mut SearchIndex) {
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
}

fn write_document(
    store: &ByteStore,
    source: DocumentKind,
    precision: Precision,
    name: &[u8],
    points: &[[i64; 2]],
    group: &str,
) {
    let native = Native::new(store);
    if source == DocumentKind::Json {
        native
            .json_set(
                name,
                &DocumentPath::parse(b"$").unwrap(),
                &serde_json::to_vec(&serde_json::json!({
                    "points": points,
                    "group": group,
                }))
                .unwrap(),
                JsonSetMode::Set,
            )
            .unwrap();
    } else {
        let coordinates = blob(precision, &[points[0][0] as f64, points[0][1] as f64]);
        native
            .hset_multiple(name, &[(b"v", &coordinates), (b"group", group.as_bytes())])
            .unwrap();
    }
}

type Hit = (Vec<u8>, u64, u64);

fn legacy_full_sort(index: &SearchIndex, filter: &[u8], knn: &Knn<'_>) -> Vec<Hit> {
    let plan = index
        .filter(filter, QueryOptions::default(), &[], None)
        .unwrap();
    let field = index.field(knn.field).unwrap();
    let FieldKind::Vector(vector) = index.schema.fields[field].kind else {
        unreachable!();
    };
    let query = vector.precision.decode(knn.blob, vector.dim).unwrap();
    let mut results = Vec::new();
    for (identity, document) in &index.data.docs {
        if plan
            .hits
            .as_ref()
            .is_some_and(|hits| !hits.contains(identity.as_slice()))
        {
            continue;
        }
        let Some(coordinates) = document.vectors.get(&field) else {
            continue;
        };
        let mut rows = coordinates.chunks_exact(vector.dim);
        let mut best = Metric::Cosine.distance(vector.precision, &query, rows.next().unwrap());
        for row in rows {
            let next = Metric::Cosine.distance(vector.precision, &query, row);
            if next.total_cmp(&best).is_lt() {
                best = next;
            }
        }
        if knn.range.is_none_or(|(radius, _)| best <= radius) {
            results.push((identity.clone(), document.order, best));
        }
    }
    results.sort_unstable_by(|a, b| a.2.total_cmp(&b.2).then(a.1.cmp(&b.1)).then(a.0.cmp(&b.0)));
    results
        .into_iter()
        .take(knn.count)
        .map(|(identity, sequence, distance)| (identity, sequence, distance.to_bits()))
        .collect()
}

fn check_query(
    index: &SearchIndex,
    filter: &[u8],
    query: &[u8],
    count: usize,
    range: Option<(f64, f64)>,
) -> Vec<Hit> {
    let knn = Knn {
        field: b"v",
        blob: query,
        count,
        ef: None,
        range,
    };
    let expected = legacy_full_sort(index, filter, &knn);
    let actual: Vec<_> = index
        .query_with_options(filter, Some(knn), QueryOptions::default())
        .unwrap()
        .into_iter()
        .map(|hit| {
            (
                hit.identity.to_vec(),
                hit.sequence,
                hit.distance.unwrap().to_bits(),
            )
        })
        .collect();
    assert_eq!(
        actual, expected,
        "count={count}, filter={filter:?}, range={range:?}"
    );
    actual
}

#[test]
fn flat_cosine_document_order_matches_old_metric_through_updates() {
    for precision in PRECISIONS {
        for source in [DocumentKind::Hash, DocumentKind::Json] {
            let (store, mut index) = fixture(source, precision);
            for i in 0..17 {
                write_document(
                    &store,
                    source,
                    precision,
                    format!("d:{:02}", (i * 7) % 17).as_bytes(),
                    &[[i % 5, 1], [1, 2], [3, i % 7]],
                    if i % 3 == 0 { "drop" } else { "keep" },
                );
            }
            write_document(&store, source, precision, b"d:zero", &[[0, 0]], "keep");
            if source == DocumentKind::Json {
                Native::new(&store)
                    .json_set(
                        b"d:missing",
                        &DocumentPath::parse(b"$").unwrap(),
                        br#"{"points":[null],"group":"keep"}"#,
                        JsonSetMode::Set,
                    )
                    .unwrap();
            } else {
                Native::new(&store)
                    .hset(b"d:missing", b"group", b"keep")
                    .unwrap();
            }
            for phase in 0..4 {
                match phase {
                    1 => write_document(
                        &store,
                        source,
                        precision,
                        b"d:03",
                        &[[9, 0], [1, 2], [1, 2], [0, 7]],
                        "keep",
                    ),
                    2 => {
                        Native::new(&store).del(b"d:03").unwrap();
                    }
                    3 => write_document(
                        &store,
                        source,
                        precision,
                        b"d:03",
                        &[[1, 2], [3, 8]],
                        "keep",
                    ),
                    _ => {}
                }
                refresh(&store, &mut index);
                if phase == 0 {
                    // Exercise physical-key ties independently of insertion order.
                    for document in index.data.docs.values_mut() {
                        document.order = 7;
                    }
                }
                for coordinates in [[1., 2.], [-1., 1.], [0., -0.]] {
                    let query = blob(precision, &coordinates);
                    for filter in [b"*".as_slice(), b"@group:{keep}", b"@group:{missing}"] {
                        for range in [
                            None,
                            Some((0., 0.01)),
                            Some((f64::INFINITY, 0.01)),
                            Some((f64::NAN, 0.01)),
                        ] {
                            for count in [0, 1, 7, 16, 17, 18, 19, usize::MAX] {
                                check_query(&index, filter, &query, count, range);
                            }
                        }
                    }
                }
                assert!(
                    !check_query(&index, b"*", &blob(precision, &[1., 2.]), usize::MAX, None)
                        .is_empty()
                );
            }
        }
    }
}

#[test]
fn flat_cosine_nonfinite_hash_rows_keep_full_result_bits() {
    for precision in [
        Precision::Float32,
        Precision::Float64,
        Precision::Float16,
        Precision::BFloat16,
    ] {
        let (store, mut index) = fixture(DocumentKind::Hash, precision);
        for (i, coordinates) in patterns(2).iter().enumerate() {
            Native::new(&store)
                .hset(
                    format!("d:{i:03}").as_bytes(),
                    b"v",
                    &blob(precision, coordinates),
                )
                .unwrap();
        }
        refresh(&store, &mut index);
        for coordinates in [[1., 2.], [0., -0.], [f64::INFINITY, 1.], [f64::NAN, 0.]] {
            let query = blob(precision, &coordinates);
            for range in [None, Some((0., 0.)), Some((f64::INFINITY, 0.))] {
                for count in [0, 1, 3, 21, 22, 23, usize::MAX] {
                    check_query(&index, b"*", &query, count, range);
                }
            }
        }
    }
}

#[test]
fn flat_cosine_empty_paths_keep_blob_validation_and_deadlines() {
    let (store, mut index) = fixture(DocumentKind::Hash, Precision::Float64);
    let query = blob(Precision::Float64, &[1., 2.]);
    for phase in 0..3 {
        match phase {
            1 => {
                Native::new(&store)
                    .hset(b"d:missing", b"group", b"keep")
                    .unwrap();
            }
            2 => write_document(
                &store,
                DocumentKind::Hash,
                Precision::Float64,
                b"d:filtered",
                &[[1, 2]],
                "drop",
            ),
            _ => {}
        }
        refresh(&store, &mut index);
        for filter in [b"@group:{keep}".as_slice(), b"@group:{missing}"] {
            for count in [0, 1, usize::MAX] {
                assert!(check_query(&index, filter, &query, count, None).is_empty());
                let error = index
                    .query_with_options(
                        filter,
                        Some(Knn {
                            field: b"v",
                            blob: &query,
                            count,
                            ef: None,
                            range: None,
                        }),
                        QueryOptions {
                            deadline: Some(Instant::now()),
                            ..Default::default()
                        },
                    )
                    .err()
                    .unwrap();
                assert_eq!(error.kind(), io::ErrorKind::TimedOut);
                assert_eq!(
                    error.to_string(),
                    "SEARCH_TIMEOUT Timeout limit was reached"
                );
            }
        }
    }
    let error = index
        .query(
            b"*",
            Some(Knn {
                field: b"v",
                blob: &[0],
                count: 0,
                ef: None,
                range: None,
            }),
        )
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        "SEARCH_QUERY_BAD Error parsing vector similarity query: query vector blob size (1) does not match index's expected size (16)."
    );
}
