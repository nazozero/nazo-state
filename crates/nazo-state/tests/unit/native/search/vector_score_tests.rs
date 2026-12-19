use super::*;
use crate::{
    ByteStore,
    native::{Native, NativeBackend},
};

fn index() -> SearchIndex {
    let store = ByteStore::new(1);
    let schema = Schema {
        options: Default::default(),
        identity: b"vector-score".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: DocumentKind::Hash,
        prefixes: vec![b"d:".to_vec()],
        fields: [
            (b"t".as_slice(), FieldKind::Text),
            (
                b"v",
                FieldKind::Vector(VectorField {
                    algorithm: Algorithm::Flat,
                    metric: Metric::L2,
                    precision: Precision::Float32,
                    dim: 2,
                    m: 16,
                    ef_build: 200,
                    ef_search: 10,
                    training: None,
                }),
            ),
            (b"g", FieldKind::GeoShape(Coordinates::Flat)),
        ]
        .into_iter()
        .map(|(name, kind)| Field {
            name: name.to_vec(),
            source: name.to_vec(),
            kind,
            options: Default::default(),
        })
        .collect(),
    };
    let image = serde_json::to_vec(&(
        vec![(b"vector-score".to_vec(), &schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
        1u64,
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
    let native = Native::new(&store);
    for (i, text) in [b"apple".as_slice(), b"apple banana", b"apple banana banana"]
        .into_iter()
        .enumerate()
    {
        let key = format!("d:{i}");
        native.hset(key.as_bytes(), b"t", text).unwrap();
        let vector = [(i as f32).to_le_bytes(), 0f32.to_le_bytes()].concat();
        native.hset(key.as_bytes(), b"v", &vector).unwrap();
        native.hset(key.as_bytes(), b"g", b"POINT(0 0)").unwrap();
    }
    let mut index = SearchIndex::new(schema).unwrap();
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    index
}

fn vector(range: bool) -> Knn<'static> {
    Knn {
        field: b"v",
        blob: &[0; 8],
        count: if range { usize::MAX } else { 3 },
        ef: None,
        range: range.then_some((4., 0.01)),
    }
}

#[test]
fn vector_candidates_do_not_score_the_wildcard_as_a_term() {
    let index = index();
    for scorer in [
        Scorer::Bm25Std,
        Scorer::Bm25,
        Scorer::TfIdf,
        Scorer::TfIdfDocNorm,
        Scorer::DisMax,
        Scorer::DocScore,
    ] {
        let options = QueryOptions {
            scorer,
            explain_scores: true,
            scores_requested: true,
            dialect: 2,
            ..Default::default()
        };
        let wildcard = index.query_with_options(b"*", None, options).unwrap();
        assert!(wildcard.iter().all(|hit| hit.score > 0.));
        for range in [false, true] {
            let hits = index
                .query_with_options(b"*", Some(vector(range)), options)
                .unwrap();
            assert_eq!(hits.len(), 3);
            assert_eq!(
                hits.iter()
                    .map(|hit| hit.distance.unwrap())
                    .collect::<Vec<_>>(),
                [0., 1., 4.]
            );
            assert!(
                hits.iter()
                    .all(|hit| hit.score == if scorer == Scorer::DocScore { 1. } else { 0. })
            );
            let explanation = hits[0].explanation.as_ref().unwrap();
            if scorer == Scorer::DisMax {
                assert_eq!(
                    explanation.description,
                    "DISMAX 0.00 = Weight 1.00 * Frequency 0"
                );
            } else if scorer == Scorer::TfIdf {
                assert_eq!(
                    explanation.children[0].description,
                    "(TFIDF 0.00 = Weight 1.00 * Frequency 0)"
                );
            }
            let text = index
                .query_with_options(b"@t:apple", None, options)
                .unwrap();
            let filtered = index
                .query_with_options(b"@t:apple", Some(vector(range)), options)
                .unwrap();
            assert_eq!(filtered.len(), 3);
            for hit in filtered {
                assert_eq!(
                    hit.score,
                    text.iter()
                        .find(|plain| plain.name == hit.name)
                        .unwrap()
                        .score
                );
            }
        }
    }
}

#[test]
fn zero_frequency_geometry_retains_its_zero_explanation_weight() {
    let index = index();
    let parameters = BTreeMap::from([(
        b"shape".as_slice(),
        b"POLYGON((-2 -2,2 -2,2 2,-2 2,-2 -2))".as_slice(),
    )]);
    let report = index
        .query_with_parameters(
            b"@g:[WITHIN $shape]",
            None,
            QueryOptions {
                scorer: Scorer::DisMax,
                explain_scores: true,
                dialect: 3,
                ..Default::default()
            },
            &[],
            Some(&parameters),
        )
        .unwrap();
    assert_eq!(report.matches.len(), 3);
    assert!(report.matches.iter().all(|hit| hit.score == 0.));
    assert_eq!(
        report.matches[0].explanation.as_ref().unwrap().description,
        "DISMAX 0.00 = Weight 0.00 * Frequency 0"
    );
}
