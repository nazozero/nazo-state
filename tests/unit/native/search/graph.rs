use super::*;
use crate::native::search::{Metric, Precision};

#[test]
fn multivector_document_is_ranked_once_and_all_points_are_recycled() {
    for algorithm in [Algorithm::Hnsw, Algorithm::Vamana] {
        let field = VectorField {
            algorithm,
            metric: Metric::L2,
            precision: Precision::Float32,
            dim: 2,
            m: 8,
            ef_build: 32,
            ef_search: 10,
            training: None,
        };
        let mut graph = Graph::new(field, None);
        let query = [0., 0.];
        graph.add(b"older", Arc::from([3., 0.]), 1);
        graph.add(b"multi", Arc::from([9., 0., 1., 0., 1., 0., 2., 0.]), 2);
        graph.add(b"tied", Arc::from([1., 0.]), 3);
        assert_eq!(
            graph.nearest(&query, 3, 10),
            vec![
                (b"multi".to_vec(), 1.),
                (b"tied".to_vec(), 1.),
                (b"older".to_vec(), 9.)
            ]
        );
        graph.set_sequence(b"multi", 4);
        assert_eq!(graph.nearest(&query, 1, 10)[0].0, b"tied");
        graph.remove(b"multi");
        assert_eq!(graph.len(), 2);
        assert_eq!(graph.nearest(&query, 3, 10).len(), 2);
        graph.add(b"multi", Arc::from([7., 0., 4., 0.]), 5);
        assert_eq!(graph.nodes.len(), 6);
        assert_eq!(graph.nearest(&query, 3, 10)[2], (b"multi".to_vec(), 16.));
        for name in [b"tied".as_slice(), b"older", b"multi"] {
            graph.remove(name);
        }
        assert_eq!(graph.len(), 0);
        assert!(graph.nearest(&query, 3, 10).is_empty());
    }
}

#[test]
fn hnsw_preserves_float64_distances_and_logical_tie_order() {
    let field = VectorField {
        algorithm: Algorithm::Hnsw,
        metric: Metric::L2,
        precision: Precision::Float64,
        dim: 2,
        m: 8,
        ef_build: 32,
        ef_search: 10,
        training: None,
    };
    let mut precise = Graph::new(field, None);
    let close = 1. + 2f64.powi(-40);
    precise.add(b"earlier", Arc::from([1., 0.]), 1);
    precise.add(b"nearest", Arc::from([close, 0.]), 2);
    assert_eq!(
        precise.nearest(&[close, 0.], 1, 10),
        vec![(b"nearest".to_vec(), 0.)]
    );

    let mut tied = Graph::new(field, None);
    tied.add(b"z", Arc::from([1., 0.]), 1);
    tied.add(b"a", Arc::from([1., 0.]), 2);
    assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"z");
    tied.set_sequence(b"z", 3);
    assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"a");
    tied.remove(b"a");
    tied.add(b"b", Arc::from([1., 0.]), 4);
    assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"z");
}

#[test]
fn both_graphs_train_replace_vectors_and_repair_deleted_nodes() {
    for algorithm in [Algorithm::Vamana, Algorithm::Hnsw] {
        let f = VectorField {
            algorithm,
            metric: Metric::L2,
            precision: Precision::Float32,
            dim: 3,
            m: 12,
            ef_build: 36,
            ef_search: 20,
            training: Some(64),
        };
        let mut g = Graph::new(f, None);
        for n in 0..160u32 {
            g.add(
                &n.to_be_bytes(),
                Arc::from([f64::from(n), f64::from(n % 7), f64::from(n % 9)]),
                u64::from(n),
            );
        }
        assert!(g.calibration.is_some());
        assert!(
            g.nodes
                .iter()
                .flatten()
                .all(|n| matches!(n.coordinates, Point::Codes { .. }))
        );
        // The global model clamps out-of-range vectors. Query within the calibration set.
        let nearest = g.nearest(&[23., 2., 5.], 3, 36);
        assert_eq!(nearest[0].0, 23u32.to_be_bytes());
        for n in 0..160u32 {
            if n % 4 != 3 {
                g.remove(&n.to_be_bytes());
            }
        }
        let closest = g.nearest(&[23., 2., 5.], 7, 36);
        assert_eq!(closest[0].0, 23u32.to_be_bytes());
        assert!(
            closest
                .iter()
                .all(|(k, _)| u32::from_be_bytes(k.as_slice().try_into().unwrap()) % 4 == 3)
        );
        g.remove(&23u32.to_be_bytes());
        g.add(b"replacement", Arc::from([23., 2., 5.]), 160);
        assert_eq!(g.nearest(&[23., 2., 5.], 1, 36)[0].0, b"replacement");
        if algorithm == Algorithm::Hnsw {
            assert!(g.nodes.iter().flatten().any(|n| n.links.len() > 1));
        }
    }
}
