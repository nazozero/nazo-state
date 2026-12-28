use super::*;

#[test]
fn json_vector_path_validates_and_charges_every_non_null_row() {
    let v = VectorField {
        algorithm: Algorithm::Flat,
        metric: Metric::L2,
        precision: Precision::Float32,
        dim: 2,
        m: 16,
        ef_build: 200,
        ef_search: 10,
        training: None,
    };
    let one = serde_json::json!([1, 0]);
    let mut cost = 0;
    v.json_vectors(0, std::slice::from_ref(&one), &mut cost)
        .unwrap();
    let rows = [Value::Null, one.clone(), serde_json::json!([2, 0])];
    let mut used = 0;
    assert_eq!(
        v.json_vectors(0, &rows, &mut used).unwrap(),
        [1., 0., 2., 0.]
    );
    assert_eq!(used, cost * 2);
    let mut almost_full = usize::MAX - cost;
    assert!(v.json_vectors(0, &rows, &mut almost_full).is_err());
    assert_eq!(
        v.json_vectors(0, &[one, serde_json::json!([2, "x"])], &mut 0)
            .unwrap_err()
            .to_string(),
        "SEARCH_GENERIC Invalid vector element at index 1"
    );
}

#[test]
fn derived_indexes_share_resident_memory_and_release_on_drop() {
    use crate::MemoryIntrospection;
    let store = crate::ByteStore::new(4);
    let cache = store.search_cache();
    let account = || IndexMemory {
        owner: Some(cache.totals.clone()),
        ..Default::default()
    };
    let mut first = account();
    let mut second = account();
    let initial = store.memory_usage().allocated_bytes;
    let large = 257 * 1024 * 1024;
    first.charge(large).unwrap();
    assert_eq!(store.memory_usage().allocated_bytes, initial + large);
    store.track_memory_limit(true);
    cache.set_memory_limit(initial + large + 10);
    second.charge(10).unwrap();
    assert!(second.charge(1).is_err());
    first.release(1);
    second.charge(1).unwrap();
    assert_eq!(store.memory_allocated().unwrap(), initial + large + 10);
    drop(first);
    assert_eq!(store.memory_allocated().unwrap(), initial + 11);
    drop(second);
    assert_eq!(store.memory_allocated().unwrap(), initial);
}

#[test]
fn graph_coordinates_keep_scoring_precision_and_avoid_widening() {
    use quantized::Point;
    for metric in [Metric::Ip, Metric::L2, Metric::Cosine] {
        for precision in [
            Precision::Float32,
            Precision::Float16,
            Precision::BFloat16,
            Precision::Float64,
        ] {
            let field = VectorField {
                algorithm: Algorithm::Hnsw,
                metric,
                precision,
                dim: 3,
                m: 16,
                ef_build: 64,
                ef_search: 10,
                training: None,
            };
            let a = [0.75, 0.125, -0.25];
            let b = [0.25, -0.5, 0.125];
            let left = Point::new(field, Arc::from(a));
            let right = Point::new(field, Arc::from(b));
            if precision != Precision::Float64 {
                assert_eq!(left.memory_bytes(), 3 * size_of::<f32>());
            }
            let expected = metric.distance(precision, &a, &b);
            assert_eq!(left.distance(&right, metric, precision, None), expected);
        }
    }
}
