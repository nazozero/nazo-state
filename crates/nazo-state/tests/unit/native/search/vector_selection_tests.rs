//! Full-sort oracle for the bounded vector result prefix. The oracle retains
//! the former owned-name and complete-sort path, independently of selection.
use super::*;
use crate::{
    ByteStore,
    native::{JsonSetMode, Native},
};

fn fixture(kind: DocumentKind, metric: Metric, precision: Precision) -> (ByteStore, SearchIndex) {
    fixture_with_algorithm(kind, metric, precision, Algorithm::Flat)
}

fn fixture_with_algorithm(
    kind: DocumentKind,
    metric: Metric,
    precision: Precision,
    algorithm: Algorithm,
) -> (ByteStore, SearchIndex) {
    let store = ByteStore::new(4);
    let schema = Schema {
        options: Default::default(),
        identity: b"vector-selection".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: kind,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![
            Field {
                name: b"group".to_vec(),
                source: if kind == DocumentKind::Json {
                    b"$.group".to_vec()
                } else {
                    b"group".to_vec()
                },
                kind: FieldKind::Tag(b','),
                options: Default::default(),
            },
            Field {
                name: b"v".to_vec(),
                source: if kind == DocumentKind::Json {
                    b"$.points[*]".to_vec()
                } else {
                    b"v".to_vec()
                },
                kind: FieldKind::Vector(VectorField {
                    algorithm,
                    metric,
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
    crate::native::search::test_support::install(&store, &schema);
    (store, SearchIndex::new(schema).unwrap())
}

fn blob(precision: Precision, values: &[f64]) -> Vec<u8> {
    match precision {
        Precision::Float32 => values
            .iter()
            .flat_map(|&value| (value as f32).to_le_bytes())
            .collect(),
        Precision::Float64 => values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        _ => unreachable!(),
    }
}

#[test]
fn sparse_tag_knn_uses_live_document_minima_before_and_after_promotion() {
    for algorithm in [Algorithm::Hnsw, Algorithm::Vamana, Algorithm::Flat] {
        let (store, mut index) = fixture_with_algorithm(
            DocumentKind::Json,
            Metric::L2,
            Precision::Float32,
            algorithm,
        );
        let query = blob(Precision::Float32, &[0., 0.]);
        write_json(
            &store,
            b"d:a",
            serde_json::json!([[100, 0], [4, 0], [4, 0]]),
            "keep",
        );
        write_json(&store, b"d:b", serde_json::json!([[3, 0]]), "keep");
        write_json(&store, b"d:none", serde_json::json!([null]), "keep");
        for phase in 0..3 {
            if phase == 1 {
                for i in 0..256 {
                    write_json(
                        &store,
                        format!("d:reject{i}").as_bytes(),
                        serde_json::json!([[0, i as f64 / 100.]]),
                        "drop",
                    );
                }
            }
            if phase == 2 {
                Native::new(&store).del(b"d:b").unwrap();
                write_json(&store, b"d:c", serde_json::json!([[2, 0]]), "keep");
            }
            refresh(&store, &mut index);
            let search = |range| {
                index
                    .query(
                        b"@group:{keep}",
                        Some(Knn {
                            field: b"v",
                            blob: &query,
                            count: 10,
                            ef: Some(10),
                            range,
                        }),
                    )
                    .unwrap()
                    .into_iter()
                    .map(|hit| (hit.identity.to_vec(), hit.distance.unwrap()))
                    .collect::<Vec<_>>()
            };
            let closest = if phase == 2 {
                (b"d:c".to_vec(), 4.)
            } else {
                (b"d:b".to_vec(), 9.)
            };
            assert_eq!(search(None), [closest.clone(), (b"d:a".to_vec(), 16.)]);
            assert_eq!(search(Some((9., 0.))), [closest]);
        }
    }
}

fn refresh(store: &ByteStore, index: &mut SearchIndex) {
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
}

type Hit = (Vec<u8>, u64, u64);

fn full_sort(store: &ByteStore, index: &SearchIndex, filter: &[u8], knn: &Knn<'_>) -> Vec<Hit> {
    let plan = index
        .filter(filter, QueryOptions::default(), &[], None)
        .unwrap();
    let field = index.field(knn.field).unwrap();
    let FieldKind::Vector(vector) = index.schema.fields[field].kind else {
        unreachable!()
    };
    let query = vector.precision.decode(knn.blob, vector.dim).unwrap();
    let mut candidates = Vec::new();
    let score = |row: &[f64]| {
        let expected = vector.metric.distance(vector.precision, &query, row);
        if !expected.is_nan() {
            return expected;
        }
        // Rust does not specify which operand's NaN payload survives arithmetic.
        // Check classification independently, then sort the actual score bits.
        let point = |v: &[f64]| quantized::Point::from_slice(vector, v);
        let actual = point(&query).distance(&point(row), vector.metric, vector.precision, None);
        assert!(actual.is_nan());
        actual
    };
    for name in index.data.docs.keys() {
        if plan
            .hits
            .as_ref()
            .is_some_and(|hits| !hits.contains(name.as_ref()))
        {
            continue;
        }
        // Re-read the source independently of the packed index and its slots.
        let native = Native::new(store);
        let coordinates = match index.schema.source {
            DocumentKind::Hash => {
                let Some(raw) = native.hget(name, b"v").unwrap() else {
                    continue;
                };
                vector.precision.decode(&raw, vector.dim).unwrap()
            }
            DocumentKind::Json => {
                let raw = native
                    .json_get_paths_raw(name, &[b"$.points[*]"])
                    .unwrap()
                    .unwrap();
                let values: Vec<Value> = serde_json::from_slice(&raw).unwrap();
                vector.json_vectors(field, &values).unwrap()
            }
        };
        if coordinates.is_empty() {
            continue;
        }
        let mut rows = coordinates.chunks_exact(vector.dim);
        let mut distance = score(rows.next().unwrap());
        for row in rows {
            let next = score(row);
            if next.total_cmp(&distance).is_lt() {
                distance = next;
            }
        }
        candidates.push((name.clone(), distance));
    }
    let mut scored = candidates
        .into_iter()
        .filter_map(|(name, distance)| {
            let (name, document) = index.data.docs.get_key_value(&name)?;
            knn.range
                .is_none_or(|(radius, _)| distance <= radius)
                .then_some((name, document, distance))
        })
        .collect::<Vec<_>>();
    scored.sort_unstable_by(|a, b| {
        a.2.total_cmp(&b.2)
            .then(a.1.order.cmp(&b.1.order))
            .then(a.0.cmp(b.0))
    });
    scored
        .into_iter()
        .take(knn.count)
        .map(|(name, document, distance)| (name.to_vec(), document.order, distance.to_bits()))
        .collect()
}

fn check_query(
    store: &ByteStore,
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
    let expected = full_sort(store, index, filter, &knn);
    let actual = index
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
        .collect::<Vec<_>>();
    assert_eq!(
        actual, expected,
        "count={count}, range={range:?}, filter={filter:?}"
    );
    actual
}

#[test]
fn flat_vector_prefix_matches_full_sort_with_filters_and_ranges() {
    for precision in [Precision::Float32, Precision::Float64] {
        for metric in [Metric::L2, Metric::Ip, Metric::Cosine] {
            let (store, mut index) = fixture(DocumentKind::Hash, metric, precision);
            let native = Native::new(&store);
            for i in 0..65 {
                // Insertion order differs from both name and distance order;
                // repeated coordinates place ties across many selected cuts.
                let key = format!("d:{:03}:{}", (i * 37) % 65, "long-name".repeat(i % 4));
                let values = blob(precision, &[(i % 7) as f64 - 3., (i % 5) as f64 + 1.]);
                let group = if i % 3 == 0 { b"drop" } else { b"keep" };
                native
                    .hset_multiple(key.as_bytes(), &[(b"v", &values), (b"group", group)])
                    .unwrap();
            }
            native.hset(b"d:no-vector", b"group", b"keep").unwrap();
            refresh(&store, &mut index);
            let query = blob(precision, &[1., -2.]);
            for filter in [b"*".as_slice(), b"@group:{keep}", b"@group:{missing}"] {
                for range in [
                    None,
                    Some((0., 0.01)),
                    Some((9., 0.01)),
                    Some((f64::INFINITY, 0.01)),
                ] {
                    for count in [0, 1, 2, 7, 31, 63, 64, 65, 66, usize::MAX] {
                        check_query(&store, &index, filter, &query, count, range);
                    }
                }
            }
        }
    }
}

#[test]
fn flat_tag_masks_follow_deleted_and_reused_slots() {
    let (store, schema) = fixture(DocumentKind::Hash, Metric::L2, Precision::Float32);
    let mut index = SearchIndex::with_content_loader(schema.schema().clone()).unwrap();
    let native = Native::new(&store);
    let q = blob(Precision::Float32, &[0., 1.]);
    for i in 0..257 {
        let key = format!("d:{i}");
        let values = blob(Precision::Float32, &[i as f64, 1.]);
        let tag = if i % 64 == 0 { b"keep" } else { b"drop" };
        native
            .hset_multiple(key.as_bytes(), &[(b"v", &values), (b"group", tag)])
            .unwrap();
    }
    for phase in 0..3 {
        if phase == 1 {
            native.del(b"d:0").unwrap();
        } else if phase == 2 {
            native
                .hset_multiple(b"d:new", &[(b"v", &q), (b"group", b"keep")])
                .unwrap();
        }
        refresh(&store, &mut index);
        for tag in [b"@group:{keep}".as_slice(), b"@group:{drop}"] {
            check_query(&store, &index, tag, &q, 65, None);
        }
    }
}

#[test]
fn flat_vector_selection_retains_nonfinite_total_order_and_key_ties() {
    for metric in [Metric::L2, Metric::Ip, Metric::Cosine] {
        let (store, mut index) = fixture(DocumentKind::Hash, metric, Precision::Float64);
        let native = Native::new(&store);
        let values = [
            0.,
            -0.,
            1.,
            -1.,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from_bits(0x7ff8_0000_0000_0011),
            f64::from_bits(0xfff8_0000_0000_0022),
            1e300,
            -1e300,
        ];
        for i in 0..40 {
            let vector = blob(Precision::Float64, &[values[i % values.len()], 0.]);
            native
                .hset(format!("d:{:03}", 39 - i).as_bytes(), b"v", &vector)
                .unwrap();
        }
        refresh(&store, &mut index);
        // Equal sequences also exercise the final physical-key tie breaker.
        for (name, document) in &mut index.data.docs {
            index
                .data
                .mutable_graphs
                .get_mut(&1)
                .unwrap()
                .set_sequence(name, 7);
            document.order = 7;
        }
        for values in [[0., 0.], [1., -1.], [f64::INFINITY, 1.], [f64::NAN, 0.]] {
            let query = blob(Precision::Float64, &values);
            for range in [
                None,
                Some((0., 0.)),
                Some((f64::INFINITY, 0.)),
                Some((f64::NAN, 0.)),
            ] {
                for count in [0, 1, 3, 9, 20, 39, 40, 41, usize::MAX] {
                    check_query(&store, &index, b"*", &query, count, range);
                }
            }
        }
    }
}

fn write_json(store: &ByteStore, name: &[u8], points: Value, group: &str) {
    Native::new(store)
        .json_set(
            name,
            &DocumentPath::parse(b"$").unwrap(),
            &serde_json::to_vec(&serde_json::json!({"points": points, "group": group})).unwrap(),
            JsonSetMode::Set,
        )
        .unwrap();
}

#[test]
fn flat_json_selection_uses_document_minima_through_updates_and_reinsertion() {
    let (store, mut index) = fixture(DocumentKind::Json, Metric::L2, Precision::Float64);
    write_json(
        &store,
        b"d:z",
        serde_json::json!([[9, 0], [1, 0], [1, 0], [1, 0]]),
        "keep",
    );
    write_json(&store, b"d:a", serde_json::json!([[1, 0]]), "keep");
    write_json(
        &store,
        b"d:b",
        serde_json::json!([null, [3, 0], [2, 0], null]),
        "keep",
    );
    write_json(&store, b"d:drop", serde_json::json!([[0, 0]]), "drop");
    write_json(&store, b"d:null", serde_json::json!([null]), "keep");
    let query = blob(Precision::Float64, &[0., 0.]);
    let mut original_order = 0;
    for phase in 0..4 {
        match phase {
            1 => write_json(&store, b"d:z", serde_json::json!([[5, 0], [1, 0]]), "keep"),
            2 => {
                Native::new(&store).del(b"d:a").unwrap();
            }
            3 => write_json(&store, b"d:a", serde_json::json!([[1, 0], [8, 0]]), "keep"),
            _ => {}
        }
        refresh(&store, &mut index);
        for filter in [b"*".as_slice(), b"@group:{keep}", b"@group:{drop}"] {
            for range in [None, Some((1., 0.01)), Some((4., 0.01))] {
                for count in [0, 1, 2, 3, 4, 5, usize::MAX] {
                    check_query(&store, &index, filter, &query, count, range);
                }
            }
        }
        let kept = check_query(&store, &index, b"@group:{keep}", &query, 3, None);
        let names: Vec<_> = kept.iter().map(|hit| hit.0.as_slice()).collect();
        match phase {
            0 => {
                assert_eq!(names, [b"d:z".as_slice(), b"d:a", b"d:b"]);
                original_order = kept[0].1;
            }
            1 => {
                assert_eq!(names, [b"d:a".as_slice(), b"d:z", b"d:b"]);
                assert!(kept[1].1 > original_order);
            }
            2 => assert_eq!(names, [b"d:z".as_slice(), b"d:b"]),
            3 => assert_eq!(names, [b"d:z".as_slice(), b"d:a", b"d:b"]),
            _ => unreachable!(),
        }
        assert!(
            kept.iter()
                .all(|hit| hit.2 == 1f64.to_bits() || hit.2 == 4f64.to_bits())
        );
    }
}

#[test]
fn zero_vector_prefix_keeps_blob_validation_and_deadline_errors() {
    let (_, index) = fixture(DocumentKind::Hash, Metric::L2, Precision::Float64);
    let invalid_blob = Knn {
        field: b"v",
        blob: &[0],
        count: 0,
        ef: None,
        range: None,
    };
    let error = index.query(b"*", Some(invalid_blob)).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        "SEARCH_QUERY_BAD Error parsing vector similarity query: query vector blob size (1) does not match index's expected size (16)."
    );
    assert!(Precision::Float64.decode(&[], usize::MAX).is_none());
    let valid_blob = blob(Precision::Float64, &[0., 0.]);
    let error = index
        .query_with_options(
            b"*",
            Some(Knn {
                field: b"v",
                blob: &valid_blob,
                count: 0,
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
}

// Preserve the old graph candidate workflow before its complete sort. A FLAT
// oracle would be incorrect here: approximate candidates, point-window growth,
// document deduplication and radius stopping belong to the graph contract.
fn graph_full_sort(index: &SearchIndex, filter: &[u8], knn: &Knn<'_>) -> (Vec<Hit>, usize, usize) {
    let options = QueryOptions::default();
    let plan = index.filter(filter, options, &[], None).unwrap();
    let include = |key: &[u8]| plan.hits.as_ref().is_none_or(|hits| hits.contains(key));
    let field = index.field(knn.field).unwrap();
    let FieldKind::Vector(vector) = index.schema.fields[field].kind else {
        unreachable!()
    };
    let query = vector.precision.decode(knn.blob, vector.dim).unwrap();
    let graph = &index.data.mutable_graphs[&field];
    let size = graph.len();
    let mut candidates = Vec::new();
    let mut windows = 0;
    let mut limit = if knn.range.is_some() {
        vector.ef_search
    } else {
        knn.count
    }
    .min(size);
    while limit > 0 {
        options.check_deadline().unwrap();
        let window = knn.ef.unwrap_or(vector.ef_search);
        candidates = graph
            .nearest_with_deadline(
                &quantized::Point::from_slice(vector, &query),
                limit,
                window,
                None,
                options,
            )
            .unwrap();
        windows += 1;
        let outside = knn.range.is_some_and(|(radius, epsilon)| {
            candidates
                .last()
                .is_some_and(|(_, distance)| *distance > radius + radius.abs() * epsilon)
        });
        candidates.retain(|(name, _)| include(name));
        if limit == size || outside || (knn.range.is_none() && candidates.len() >= knn.count) {
            break;
        }
        limit = limit.saturating_mul(2).min(size);
    }
    let mut scored = candidates
        .into_iter()
        .filter_map(|(name, distance)| {
            let (name, document) = index.data.docs.get_key_value(name)?;
            knn.range
                .is_none_or(|(radius, _)| distance <= radius)
                .then_some((name, document, distance))
        })
        .collect::<Vec<_>>();
    let eligible = scored.len();
    scored.sort_unstable_by(|a, b| {
        a.2.total_cmp(&b.2)
            .then(a.1.order.cmp(&b.1.order))
            .then(a.0.cmp(b.0))
    });
    let hits = scored
        .into_iter()
        .take(knn.count)
        .map(|(name, document, distance)| (name.to_vec(), document.order, distance.to_bits()))
        .collect();
    (hits, windows, eligible)
}

#[test]
fn graph_vector_prefix_matches_old_candidates_after_filter_growth_and_ranges() {
    for algorithm in [Algorithm::Hnsw, Algorithm::Vamana] {
        let (store, mut index) = fixture_with_algorithm(
            DocumentKind::Json,
            Metric::L2,
            Precision::Float64,
            algorithm,
        );
        for i in 0..48 {
            let coordinate = (i / 2) as f64;
            let group = if i % 3 == 2 { "keep" } else { "drop" };
            // Two documents share a minimum, and three points share each
            // document identity. The last point repeats the minimum exactly.
            write_json(
                &store,
                format!("d:{:03}", 47 - i).as_bytes(),
                serde_json::json!([[coordinate, 0], [coordinate + 3., 0], [coordinate, 0]]),
                group,
            );
        }
        refresh(&store, &mut index);
        let field = index.field(b"v").unwrap();
        let documents = index.data.docs.len();
        let points = index.data.mutable_graphs[&field].len();
        assert_eq!(documents, 48);
        assert_eq!(points, documents * 3);
        let query = blob(Precision::Float64, &[0., 0.]);
        let mut saw_filtered_growth = false;
        let mut saw_partial_prefix = false;
        for equal_orders in [false, true] {
            if equal_orders {
                // Candidate generation retains its node sequences; this only
                // stresses the physical-key tiebreak in final result ordering.
                for document in index.data.docs.values_mut() {
                    document.order = 7;
                }
            }
            for filter in [b"*".as_slice(), b"@group:{keep}", b"@group:{missing}"] {
                for range in [
                    None,
                    Some((0., 0.01)),
                    Some((25., 0.01)),
                    Some((f64::INFINITY, 0.01)),
                ] {
                    for count in [
                        0,
                        1,
                        2,
                        7,
                        15,
                        16,
                        17,
                        documents - 1,
                        documents,
                        documents + 1,
                        points - 1,
                        points,
                        points + 1,
                        usize::MAX,
                    ] {
                        let knn = Knn {
                            field: b"v",
                            blob: &query,
                            count,
                            ef: None,
                            range,
                        };
                        let (expected, windows, eligible) = graph_full_sort(&index, filter, &knn);
                        saw_filtered_growth |= filter == b"@group:{keep}"
                            && range.is_none()
                            && count > 0
                            && windows > 1;
                        saw_partial_prefix |= count > 0 && count < eligible;
                        let actual = index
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
                            .collect::<Vec<_>>();
                        assert_eq!(
                            actual,
                            expected,
                            "hnsw={}, equal_orders={equal_orders}, count={count}, range={range:?}, filter={filter:?}",
                            algorithm == Algorithm::Hnsw,
                        );
                        assert_eq!(
                            actual
                                .iter()
                                .map(|hit| &hit.0)
                                .collect::<BTreeSet<_>>()
                                .len(),
                            actual.len(),
                            "one result per document even when the graph stores multiple points",
                        );
                    }
                }
            }
        }
        assert!(
            saw_filtered_growth,
            "the fixture must exercise graph window growth"
        );
        assert!(
            saw_partial_prefix,
            "the fixture must exercise selection before sorting"
        );
    }
}

#[test]
fn committed_hash_columns_share_storage_and_follow_their_shard_cut() {
    let (store, mut index) = fixture_with_algorithm(
        DocumentKind::Hash,
        Metric::L2,
        Precision::Float32,
        Algorithm::Hnsw,
    );
    let native = Native::new(&store);
    let cache = store.search_cache();
    let update = |index: &mut SearchIndex| {
        index
            .refresh_in(Some(cache), |stamps, visit| {
                store.index_snapshot(stamps, visit)
            })
            .unwrap();
    };
    assert!(!index.is_current(cache));
    for value in [1., 3.] {
        let v = blob(Precision::Float32, &[value, 0.]);
        native
            .hset_multiple(b"d:1", &[(b"v", &v), (b"group", b"red")])
            .unwrap();
        assert!(!index.is_current(cache));
        update(&mut index);
        assert!(index.is_current(cache));
        assert!(!index.is_current(ByteStore::new(4).search_cache()));
        let doc = index.data.docs.values().next().unwrap();
        assert!(doc.raw().is_none());
        let hits = index.query(b"@group:{red}", None).unwrap();
        assert_eq!(
            hits[0].project(index.schema(), b"v").unwrap().as_deref(),
            Some(v.as_slice())
        );
        // Same fields, new sequence. Do not build another point.
        let inserts = index.data.mutable_graphs[&1].insertions();
        native.hset(b"d:1", b"v", &v).unwrap();
        update(&mut index);
        assert_eq!(index.data.mutable_graphs[&1].insertions(), inserts);
    }
    index.data.stamps[0].deadline = Some(crate::time::Instant::now());
    assert!(!index.is_current(cache));
    update(&mut index);
    assert!(index.is_current(cache));
    index.invalidate_snapshot();
    assert!(!index.is_current(cache));
    native.del(b"d:1").unwrap();
    update(&mut index);
    assert_eq!(index.documents(), 0);
}

#[test]
fn bulk_build_visits_each_slot_once_and_propagates_errors() {
    use crate::native::ann::build_rows;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let visits = (0..8193).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>();
    build_rows(visits.len(), |i| {
        visits[i].fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
    .unwrap();
    assert!(visits.iter().all(|v| v.load(Ordering::Relaxed) == 1));
    let err = build_rows(visits.len(), |i| {
        if i == 4096 {
            return Err(io::Error::other("bad slot"));
        }
        Ok(())
    })
    .unwrap_err();
    assert_eq!(err.to_string(), "bad slot");
}

#[test]
fn hosted_tag_borrows_postings_and_tracks_replacements() {
    let (store, index) = fixture(DocumentKind::Hash, Metric::Cosine, Precision::Float32);
    let mut index = SearchIndex::with_content_loader(index.schema().clone()).unwrap();
    let native = Native::new(&store);
    for (key, tag) in [(b"d:a", "Keep,keep,both"), (b"d:b", "drop,both")] {
        native
            .hset(key, b"v", &blob(Precision::Float32, &[1., 2.]))
            .unwrap();
        native.hset(key, b"group", tag.as_bytes()).unwrap();
    }
    refresh(&store, &mut index);
    let plan = index
        .filter(b"@group:{KEEP}", QueryOptions::default(), &[], None)
        .unwrap();
    let Some(selection::Names::Posting(rows, ..)) = plan.hits else {
        panic!("expected borrowed TAG posting")
    };
    assert_eq!(rows.len(), 1);
    let (name, doc) = index.data.docs.get_key_value(b"d:a".as_slice()).unwrap();
    assert!(Arc::ptr_eq(name, &rows.first().unwrap().1));
    for page in [0..0, 0..1, 1..2, 2..4] {
        let all = index.query(b"@group:{both}", None).unwrap();
        let (result, total) = index
            .query_page(
                b"@group:{both}",
                None,
                QueryOptions::default(),
                &[],
                None,
                Some(page.clone()),
            )
            .unwrap();
        assert_eq!(total, Some(2));
        assert!(all.iter().all(|h| h.score.is_finite()));
        let ids = |hits: &[SearchMatch<'_>]| {
            hits.iter()
                .map(|h| (h.sequence, h.score))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&result.matches),
            ids(&all)
                .into_iter()
                .take(page.end)
                .skip(page.start)
                .collect::<Vec<_>>()
        );
    }
    assert!(doc.raw().is_none() && doc.fields().is_empty());
    for (query, count) in [
        ("@group:{keep|drop}", 2),
        ("@group:{both} @group:{drop}", 1),
        ("@group:{both} -@group:{keep}", 1),
        ("@group:{ke*}", 1),
    ] {
        assert_eq!(index.query(query.as_bytes(), None).unwrap().len(), count);
    }
    native.hset(b"d:a", b"group", b"drop").unwrap();
    native.del(b"d:b").unwrap();
    refresh(&store, &mut index);
    assert!(index.query(b"@group:{keep}", None).unwrap().is_empty());
    let hits = index.query(b"@group:{drop}", None).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, b"d:a");
}
