use super::*;

// Independent scalar reference for the public score and tie order.
#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
impl Metric {
    pub(super) fn distance(self, precision: Precision, a: &[f64], b: &[f64]) -> f64 {
        if precision != Precision::Float64 {
            let pairs = || a.iter().zip(b).map(|(&x, &y)| (x as f32, y as f32));
            return f64::from(match self {
                Self::L2 => pairs().map(|(a, b)| (a - b) * (a - b)).sum(),
                Self::Ip => 1.0 - pairs().map(|(a, b)| a * b).sum::<f32>(),
                Self::Cosine => {
                    let x = precision.norm_f32(a.iter().map(|&value| value as f32));
                    let y = precision.norm_f32(b.iter().map(|&value| value as f32));
                    1. - pairs()
                        .map(|(a, b)| precision.normalized(a / x) * precision.normalized(b / y))
                        .sum::<f32>()
                }
            });
        }
        match self {
            Self::L2 => a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum(),
            Self::Ip => 1.0 - a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>(),
            Self::Cosine => {
                let x = a.iter().map(|a| a * a).sum::<f64>().sqrt();
                let y = b.iter().map(|b| b * b).sum::<f64>().sqrt();
                1. - a.iter().zip(b).map(|(a, b)| (a / x) * (b / y)).sum::<f64>()
            }
        }
    }
}

#[test]
fn json_vector_path_validates_every_non_null_row() {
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
    let rows = [Value::Null, one.clone(), serde_json::json!([2, 0])];
    assert_eq!(v.json_vectors(0, &rows).unwrap(), [1., 0., 2., 0.]);
    assert_eq!(
        v.json_vectors(0, &[one, serde_json::json!([2, "x"])])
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

#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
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
            let left = Point::from_slice(field, &a);
            let right = Point::from_slice(field, &b);
            if precision != Precision::Float64 {
                assert_eq!(left.memory_bytes(), 3 * size_of::<f32>());
            }
            let expected = metric.distance(precision, &a, &b);
            assert_eq!(left.distance(&right, metric, precision, None), expected);
        }
    }
}

#[test]
fn embedded_tag_pages_keep_the_full_count_and_apply_offset_once() -> io::Result<()> {
    let store = crate::ByteStore::new(2);
    let mut indexes = Indexes::default();
    indexes.create(&store, b"books", b"hash", b"b:", &[b"tag", b"tag", b"tag"])?;
    let db = crate::native::Native::new(&store);
    for key in [b"b:z", b"b:a", b"b:m"] {
        db.hset(key, b"tag", b"green")?;
    }
    for (offset, limit, expected) in [
        (1, 1, vec![b"b:a"]),
        (2, usize::MAX, vec![b"b:m"]),
        (0, 0, vec![]),
        (4, 1, vec![]),
    ] {
        let (total, hits) = indexes.search(
            &store,
            b"books",
            b"@tag:{green}",
            offset,
            limit,
            |previous, visit| store.index_snapshot(previous, visit),
        )?;
        assert_eq!(total, 3);
        assert_eq!(
            hits.iter().map(|hit| hit.name).collect::<Vec<_>>(),
            expected
        );
    }
    Ok(())
}
