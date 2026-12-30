use super::*;
use crate::native::search::{Metric, Precision};

#[test]
fn scan_budget_tracks_query_cost_and_promotes_once() {
    let field = VectorField {
        algorithm: Algorithm::Hnsw,
        metric: Metric::L2,
        precision: Precision::Float32,
        dim: 32,
        m: 8,
        ef_build: 32,
        ef_search: 10,
        training: None,
    };
    let mut g = Graph::new(field, None);
    let budget = g.scan_limit();
    let limit = |f| Graph::new(f, None).scan_limit();
    assert_eq!(
        budget,
        limit(VectorField {
            ef_build: 512,
            ..field
        })
    );
    assert!(
        budget
            < limit(VectorField {
                ef_search: 100,
                ..field
            })
    );
    assert!(budget > limit(VectorField { dim: 768, ..field }));
    // 64 is a whole number of batches. Include the triggering row as well.
    let mut wide = Graph::new(VectorField { dim: 768, ..field }, None);
    for i in 0u8..=64 {
        wide.add(&[i], vec![f64::from(i); 768].into(), u64::from(i))
            .unwrap();
    }
    assert_eq!(wide.linked, 65);
    assert!(wide.points.is_empty());
    for n in 0..budget {
        g.add(&n.to_le_bytes(), vec![n as f64; field.dim].into(), n as u64)
            .unwrap();
    }
    assert!(g.index.is_none());
    assert_eq!(g.points.len(), budget);
    let q = vec![0.; field.dim];
    let before = g.nearest(&q, 3, budget);
    g.add(b"next", vec![10000.; field.dim].into(), budget as u64)
        .unwrap();
    assert!(g.index.is_some());
    assert!((1..budget).contains(&g.linked));
    assert!(g.points[..g.linked].iter().all(Option::is_none));
    assert!(g.points[g.linked..].iter().all(Option::is_some));
    assert_eq!(g.nearest(&q, 3, 3), before);
    let keys = [0usize.to_le_bytes(), (budget - 1).to_le_bytes()];
    let selected = keys.iter().map(|k| k.as_slice()).collect();
    let filtered = g
        .nearest_with_deadline(
            &Point::from_slice(g.field, &q),
            2,
            2,
            Some(&selected),
            Default::default(),
        )
        .unwrap();
    assert_eq!(
        filtered,
        [
            (keys[0].as_slice(), 0.),
            (
                keys[1].as_slice(),
                (budget - 1).pow(2) as f64 * field.dim as f64
            )
        ]
    );
    // Reuse slots on both sides of the cursor and rank a document that spans it.
    for key in keys {
        g.remove(&key).unwrap();
    }
    let mut pair = q.clone();
    pair.resize(2 * field.dim, 2.);
    g.add(b"pair", pair.into(), 500).unwrap();
    assert_eq!(g.nearest(&q, 1, 1), [(b"pair".to_vec(), 0.)]);
    // With a short tail, the closest vector may be outside the graph.
    for seq in 501..501 + budget as u64 {
        if g.nodes.len() - g.linked <= 32 {
            break;
        }
        g.add(&u64::to_le_bytes(seq), vec![500.; field.dim].into(), seq)
            .unwrap();
    }
    assert!((1..=32).contains(&(g.nodes.len() - g.linked)));
    assert!(g.linked < budget - 1);
    assert_eq!(g.nearest(&q, 1, 32), [(b"pair".to_vec(), 0.)]);
    g.remove(b"pair").unwrap();
    assert_eq!(g.nearest(&q, 1, 32), [before[1].clone()]);
    for i in 0..budget {
        if g.linked == g.nodes.len() {
            break;
        }
        g.add(&[i as u8], vec![500.; field.dim].into(), 600 + i as u64)
            .unwrap();
    }
    assert_eq!(g.linked, g.nodes.len());
    assert_eq!(g.points.capacity(), 0);
    assert_eq!(g.nearest(&q, 1, budget), [before[1].clone()]);
    assert!(g.prefer_scan(18, 3, 10));
    assert!(!g.prefer_scan(budget, 3, 10));
    assert!(!g.prefer_scan(g.documents + 1, 3, usize::MAX));
    g.remove(b"next").unwrap();
    assert!(g.index.is_some());
}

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
        graph.add(b"older", Arc::from([3., 0.]), 1).unwrap();
        graph
            .add(b"multi", Arc::from([9., 0., 1., 0., 1., 0., 2., 0.]), 2)
            .unwrap();
        graph.add(b"tied", Arc::from([1., 0.]), 3).unwrap();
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
        graph.remove(b"multi").unwrap();
        assert_eq!(graph.len(), 2);
        assert_eq!(graph.nearest(&query, 3, 10).len(), 2);
        graph.add(b"multi", Arc::from([7., 0., 4., 0.]), 5).unwrap();
        assert_eq!(graph.nodes.len(), 6);
        assert_eq!(graph.nearest(&query, 3, 10)[2], (b"multi".to_vec(), 16.));
        for name in [b"tied".as_slice(), b"older", b"multi"] {
            graph.remove(name).unwrap();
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
    let original: Arc<[f64]> = Arc::from([1., 0.]);
    precise.add(b"earlier", original.clone(), 1).unwrap();
    assert!(matches!(&precise.points[0], Some(Point::Raw(row)) if Arc::ptr_eq(row, &original)));
    precise.add(b"nearest", Arc::from([close, 0.]), 2).unwrap();
    assert_eq!(
        precise.nearest(&[close, 0.], 1, 10),
        vec![(b"nearest".to_vec(), 0.)]
    );

    // Both neighbors project to exactly the same f32 routing coordinates.
    for i in 0..(precise.scan_limit() + 16) as u32 {
        precise
            .add(
                &i.to_le_bytes(),
                Arc::from([3. + i as f64, 1.]),
                3 + u64::from(i),
            )
            .unwrap();
    }
    assert_eq!(precise.linked, precise.nodes.len());
    assert!(matches!(precise.index.as_deref(), Some(Links::Float(_))));
    assert_eq!(
        precise.nearest(&[close, 0.], 2, 16),
        vec![
            (b"nearest".to_vec(), 0.),
            (b"earlier".to_vec(), (close - 1.).powi(2))
        ]
    );

    let mut tied = Graph::new(field, None);
    tied.add(b"z", Arc::from([1., 0.]), 1).unwrap();
    tied.add(b"a", Arc::from([1., 0.]), 2).unwrap();
    assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"z");
    tied.set_sequence(b"z", 3);
    assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"a");
    tied.remove(b"a").unwrap();
    tied.add(b"b", Arc::from([1., 0.]), 4).unwrap();
    assert_eq!(tied.nearest(&[1., 0.], 1, 10)[0].0, b"z");
}

#[test]
fn calibrated_graphs_score_original_codes_and_reuse_deleted_slots() {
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
        let last = (g.scan_limit() + 24) as u32;
        for n in 0..=last {
            if n as usize == g.scan_limit() + 1 {
                assert!(g.linked < g.nodes.len());
                let all = g.nearest(&[23., 2., 5.], g.len(), g.len());
                assert_eq!(all.len(), g.len());
                assert_eq!(all[0].0, 23u32.to_be_bytes());
            }
            g.add(
                &n.to_be_bytes(),
                Arc::from([f64::from(n), f64::from(n % 7), f64::from(n % 9)]),
                u64::from(n),
            )
            .unwrap();
        }
        assert!(g.calibration.is_some());
        assert!(matches!(g.index.as_deref(), Some(Links::Scalar(..))));
        assert!(g.points.is_empty());
        // The global model clamps out-of-range vectors. Query within the calibration set.
        let nearest = g.nearest(&[23., 2., 5.], 3, 36);
        assert_eq!(nearest[0].0, 23u32.to_be_bytes());
        let keys = [23u32.to_be_bytes(), 54u32.to_be_bytes()];
        let selected = keys.iter().map(|key| key.as_slice()).collect();
        let filtered = g
            .nearest_with_deadline(
                &Point::from_slice(g.field, &[23., 2., 5.]),
                10,
                10,
                Some(&selected),
                Default::default(),
            )
            .unwrap();
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0], (keys[0].as_slice(), nearest[0].1));
        assert_eq!(filtered[1].0, keys[1]);
        let model = g.calibration().unwrap();
        let query = Point::from_slice(f, &[23., 2., 5.]);
        for (name, score) in &nearest {
            let i = u32::from_be_bytes(name.as_slice().try_into().unwrap());
            let point = Point::from_slice(f, &[f64::from(i), f64::from(i % 7), f64::from(i % 9)]);
            assert_eq!(
                *score,
                query.distance(&point.compressed(model), f.metric, f.precision, Some(model))
            );
        }
        for n in 0..=last {
            if n % 4 != 3 {
                g.remove(&n.to_be_bytes()).unwrap();
            }
        }
        let closest = g.nearest(&[23., 2., 5.], 7, 36);
        assert_eq!(closest[0].0, 23u32.to_be_bytes());
        assert!(
            closest
                .iter()
                .all(|(k, _)| u32::from_be_bytes(k.as_slice().try_into().unwrap()) % 4 == 3)
        );
        g.remove(&23u32.to_be_bytes()).unwrap();
        g.add(b"replacement", Arc::from([23., 2., 5.]), 160)
            .unwrap();
        assert_eq!(g.nearest(&[23., 2., 5.], 1, 36)[0].0, b"replacement");
        assert!(g.index.is_some());
    }
}

#[test]
fn indexed_fields_promote_score_delete_and_reuse_external_ids() {
    for algorithm in [Algorithm::Hnsw, Algorithm::Vamana] {
        for metric in [Metric::L2, Metric::Cosine, Metric::Ip] {
            let field = VectorField {
                algorithm,
                metric,
                precision: Precision::Float32,
                dim: 3,
                m: 8,
                ef_build: 32,
                ef_search: 4,
                training: None,
            };
            let mut graph = Graph::new(field, None);
            for i in 0..96u32 {
                graph
                    .add(
                        &i.to_le_bytes(),
                        Arc::from([i as f64 + 1., 1., 0.]),
                        u64::from(i),
                    )
                    .unwrap();
            }
            assert!(graph.index.is_some());
            assert!(graph.points.is_empty());
            // A narrow window exercises ANN candidate selection and protocol scores.
            let (name, distance) = graph.nearest(&[1., 1., 0.], 1, 16).pop().unwrap();
            let i = u32::from_le_bytes(name.try_into().unwrap());
            let expected =
                metric.distance(field.precision, &[1., 1., 0.], &[i as f64 + 1., 1., 0.]);
            assert_eq!(distance, expected);
            let q = [0., 0., 1.];
            graph
                .add(b"pair", Arc::from([0., 0., 2., 0., 0., 1.]), 97)
                .unwrap();
            let hits = graph.nearest(&q, 5, 64);
            assert_eq!(
                hits[0],
                (
                    b"pair".to_vec(),
                    if metric == Metric::Ip { -1. } else { 0. }
                )
            );
            assert_eq!(hits.iter().filter(|r| r.0 == b"pair").count(), 1);
            graph.remove(b"pair").unwrap();
            graph.add(b"new", Arc::from(q), 98).unwrap();
            let hits = graph.nearest(&q, 96, 97);
            assert_eq!(hits[0], (b"new".to_vec(), 0.));
            assert!(!hits.iter().any(|r| r.0 == b"pair"));
            assert_eq!(graph.nodes.len(), 98);
            graph.remove(b"new").unwrap();
            for i in 0..96u32 {
                graph.remove(&i.to_le_bytes()).unwrap();
            }
            assert!(graph.index.is_none());
            assert_eq!(graph.len(), 0);
        }
    }
}

#[test]
fn centered_cosine_probe_cancels_row_offsets_without_changing_scores() {
    let model = Calibration::Centered(vec![0.4, -0.2, 0.3]);
    let q = Point::Float(Box::new([1., 2., 3.]));
    let probe = model.probe(Metric::Cosine, &q);
    assert_eq!(&*probe, &[-127, 0, 127]);
    let dot = |codes: [i16; 3]| {
        probe
            .iter()
            .zip(codes)
            .map(|(&x, y)| i32::from(x) * i32::from(y))
            .sum::<i32>()
    };
    assert_eq!(dot([-30, 7, 40]), dot([-10, 27, 60]));
    let constant = Point::Float(Box::new([1.; 3]));
    assert!(
        model
            .probe(Metric::Cosine, &constant)
            .iter()
            .any(|&v| v != 0)
    );
}

impl Graph {
    fn add(&mut self, name: &[u8], coordinates: Arc<[f64]>, sequence: u64) -> io::Result<()> {
        self.add_document(&Arc::from(name), coordinates, sequence, None)
    }
}

#[test]
fn bulk_links_use_published_slots_across_deletion_and_reuse() {
    for training in [None, Some(32)] {
        let field = VectorField {
            algorithm: Algorithm::Hnsw,
            metric: Metric::L2,
            precision: Precision::Float32,
            dim: 2,
            m: 4,
            ef_build: 12,
            ef_search: 4,
            training,
        };
        let mut graph = Graph::new(field, None);
        let mut slots = Vec::new();
        for i in 0..150u32 {
            graph
                .add_document(
                    &Arc::from(i.to_le_bytes()),
                    Arc::from([i as f64, 1.]),
                    i.into(),
                    Some(&mut slots),
                )
                .unwrap();
        }
        assert!(!slots.is_empty());
        assert!(graph.points.is_empty());
        graph.link_stored(&slots).unwrap();
        graph.remove(&149u32.to_le_bytes()).unwrap();
        slots.clear();
        graph
            .add_document(
                &Arc::from(&b"replacement"[..]),
                Arc::from([12., 1.]),
                151,
                Some(&mut slots),
            )
            .unwrap();
        assert_eq!(slots.len(), 1);
        graph.link_stored(&slots).unwrap();
        let all = graph.nearest(&[12., 1.], 150, 150);
        assert_eq!(all.len(), 150);
        assert!(all.iter().any(|(id, _)| id == b"replacement"));
        assert!(!all.iter().any(|(id, _)| *id == 149u32.to_le_bytes()));
        assert!(!graph.nearest(&[12., 1.], 5, 24).is_empty());
    }
}

#[test]
fn graph_prefix_retains_sequence_ties_at_the_cut() {
    let mut graph = Graph::new(
        VectorField {
            algorithm: Algorithm::Hnsw,
            metric: Metric::Ip,
            precision: Precision::Float32,
            dim: 2,
            m: 8,
            ef_build: 32,
            ef_search: 16,
            training: None,
        },
        None,
    );
    for i in 0..300u32 {
        graph
            .add(
                &i.to_le_bytes(),
                Arc::from([i as f64, 1.]),
                u64::from(300 - i),
            )
            .unwrap();
    }
    assert!(graph.index.is_some() && graph.points.is_empty());
    // All graph scores tie. The KNN prefix is ordered by document sequence.
    let full = graph.nearest(&[0., 1.], 16, 16);
    assert_eq!(full.len(), 16);
    for count in [1, 3, 15] {
        assert_eq!(graph.nearest(&[0., 1.], count, 16), full[..count]);
    }
}

#[test]
fn slot_directory_verifies_keys_and_recycles_all_points_of_a_document() {
    let mut graph = Graph::new(
        VectorField {
            algorithm: Algorithm::Hnsw,
            metric: Metric::L2,
            precision: Precision::Float32,
            dim: 2,
            m: 4,
            ef_build: 12,
            ef_search: 4,
            training: None,
        },
        None,
    );
    let name: Arc<[u8]> = Arc::from(&b"multi"[..]);
    graph
        .add_document(&name, Arc::from([5., 0., 1., 0.]), 5, None)
        .unwrap();
    assert!((0..2).all(|id| Arc::ptr_eq(&graph.node(id).name, &name)));
    // HashTable returns candidates by fingerprint. Deliberately use the same
    // hash for an unrelated row to exercise all three identity checks.
    let other = graph
        .add_point(Arc::from(&b"other"[..]), [0., 0.].as_slice(), 7, None)
        .unwrap();
    let hash = graph.hash.hash_one(name.as_ref());
    graph.slots.insert_unique(hash, other as u32, |_| hash);
    graph.documents += 1;
    let selected = [name.as_ref()].into_iter().collect();
    let hits = graph
        .nearest_with_deadline(
            &Point::from_slice(graph.field, &[0., 0.]),
            1,
            3,
            Some(&selected),
            Default::default(),
        )
        .unwrap();
    assert_eq!(hits, [(name.as_ref(), 1.)]);
    graph.set_sequence(&name, 9);
    assert_eq!(graph.node(other).sequence, 7);
    assert!((0..2).all(|id| graph.node(id).sequence == 9));
    graph.remove(&name).unwrap();
    assert_eq!((graph.len(), graph.documents, graph.slots.len()), (1, 1, 1));
    assert_eq!(Arc::strong_count(&name), 1);
    graph.add(b"new", Arc::from([2., 0., 3., 0.]), 11).unwrap();
    assert_eq!(graph.nodes.len(), 3);
    assert!(
        graph
            .nearest_with_deadline(
                &Point::from_slice(graph.field, &[0., 0.]),
                1,
                3,
                Some(&selected),
                Default::default()
            )
            .unwrap()
            .is_empty()
    );
}

#[test]
fn flat_tiles_keep_score_bits_across_holes_reuse_and_filtered_reads() {
    for precision in [
        Precision::Float32,
        Precision::Float16,
        Precision::BFloat16,
        Precision::Int8,
        Precision::Uint8,
        Precision::Float64,
    ] {
        for metric in [Metric::Cosine, Metric::Ip, Metric::L2] {
            let field = VectorField {
                algorithm: Algorithm::Flat,
                metric,
                precision,
                dim: 101,
                m: 8,
                ef_build: 32,
                ef_search: 4,
                training: None,
            };
            let mut g = Graph::new(field, None);
            let empty = g.storage_bytes();
            let row = |id: usize| -> Vec<f64> {
                (0..field.dim)
                    .map(|j| ((id * 71 + j * 13) % 127) as f64)
                    .collect()
            };
            for id in 0..35u8 {
                g.add(&[id], row(id as usize).into(), u64::from(id))
                    .unwrap();
            }
            assert!(g.index.is_none());
            let tiled = precision != Precision::Float64;
            assert_eq!(g.points.is_empty(), tiled);
            assert_eq!(g.tiles.len(), if tiled { 3 } else { 0 });
            let allocated = g.storage_bytes();
            assert!(allocated >= empty + 48 * field.dim * size_of::<f32>());
            for id in [0, 15, 16, 34] {
                g.remove(&[id]).unwrap();
            }
            g.add(&[40], row(40).into(), 40).unwrap();
            assert_eq!(g.tiles.len(), if tiled { 3 } else { 0 });
            let query = row(121);
            let ids = (0..35u8)
                .filter(|i| ![0, 15, 16, 34].contains(i))
                .chain([40])
                .map(|i| [i])
                .collect::<Vec<_>>();
            let selected = ids.iter().map(|id| id.as_slice()).collect();
            for filter in [None, Some(&selected)] {
                let found = g
                    .flat_nearest(
                        &Point::from_slice(g.field, &query),
                        usize::MAX,
                        filter,
                        None,
                        Default::default(),
                    )
                    .unwrap();
                assert_eq!(found.len(), ids.len());
                for (name, score) in found {
                    assert!(ids.iter().any(|id| id == name));
                    assert_eq!(
                        score.to_bits(),
                        metric
                            .distance(precision, &query, &row(name[0] as usize))
                            .to_bits()
                    );
                }
            }
            for id in ids {
                g.remove(&id).unwrap();
            }
            assert_eq!(g.storage_bytes(), empty);
        }
    }
}
