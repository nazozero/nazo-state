use super::*;
use crate::{
    ByteStore,
    native::{
        Native, NativeBackend,
        search::{self, DocumentKind, Field, FieldKind, QueryOptions, Schema, SearchIndex},
    },
};
use std::collections::BTreeMap;

#[test]
fn malformed_geometry_keeps_document_and_replaces_old_spatial_revision() {
    let store = ByteStore::new(1);
    let schema = Schema {
        options: Default::default(),
        identity: b"geometry".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: DocumentKind::Hash,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![Field {
            options: Default::default(),
            source: b"g".to_vec(),
            name: b"g".to_vec(),
            kind: FieldKind::GeoShape(Coordinates::Flat),
        }],
    };
    let image = serde_json::to_vec(&(
        vec![(b"geometry".to_vec(), &schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
        1u64,
    ))
    .unwrap();
    store
        .native_search_scope(|read| {
            Ok((
                search::order::catalog_changes(read, Some(&image), Default::default())?,
                (),
            ))
        })
        .unwrap();
    let native = Native::new(&store);
    let mut index = SearchIndex::new(schema).unwrap();
    let refresh = |index: &mut SearchIndex| {
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap()
    };
    let parameters = BTreeMap::from([(
        b"shape".as_slice(),
        b"POLYGON((-2 -2,2 -2,2 2,-2 2,-2 -2))".as_slice(),
    )]);
    let hits = |index: &SearchIndex| {
        index
            .query_with_parameters(
                b"@g:[WITHIN $shape]",
                None,
                QueryOptions::default(),
                &[],
                Some(&parameters),
            )
            .unwrap()
            .matches
            .len()
    };
    native.hset(b"d:one", b"title", b"retained").unwrap();
    native.hset(b"d:one", b"g", b"POINT(0 0)").unwrap();
    refresh(&mut index);
    assert_eq!(hits(&index), 1);
    assert!(index.statistics().geometry_bytes > 0);
    native.hset(b"d:one", b"g", b"POINT invalid").unwrap();
    refresh(&mut index);
    assert_eq!(index.documents(), 1);
    assert_eq!(hits(&index), 0);
    assert_eq!(index.index_errors().count, 1);
    refresh(&mut index);
    assert_eq!(index.index_errors().count, 1);
    native.hset(b"d:one", b"g", b"POINT(1 1)").unwrap();
    refresh(&mut index);
    assert_eq!(hits(&index), 1);
    native.hdel(b"d:one", &[b"g"]).unwrap();
    refresh(&mut index);
    assert_eq!(index.documents(), 1);
    assert_eq!(hits(&index), 0);
    assert_eq!(index.statistics().geometry_bytes, 0);
}

#[test]
fn circular_bounds_do_not_change_results_with_tree_layout() {
    let query = Shape::parse(b"POINT(0 0)", Coordinates::Spherical).unwrap();
    let source = [b"POINT(0 0)".as_slice(), b"POINT(-0 -0)", b"POINT(360 0)"];
    for reverse in [false, true] {
        let mut index = Index::default();
        for i in 0..80 {
            let i = if reverse { 79 - i } else { i };
            let raw = if i < source.len() {
                source[i].to_vec()
            } else {
                format!("POINT({} {})", i, i % 50).into_bytes()
            };
            index.insert(
                i.to_string().as_bytes(),
                &Arc::new(Shape::parse(&raw, Coordinates::Spherical).unwrap()),
            );
        }
        let actual: BTreeSet<_> = index
            .query(Predicate::Intersects, &query)
            .map(<[u8]>::to_vec)
            .collect();
        assert_eq!(
            actual,
            [b"0".to_vec(), b"1".to_vec(), b"2".to_vec()]
                .into_iter()
                .collect()
        );
        let cap = Shape::parse(
            b"POLYGON((170 -10,-170 -10,-170 10,170 10,170 -10))",
            Coordinates::Spherical,
        )
        .unwrap();
        assert!(
            Shape::parse(b"POINT(180 0)", Coordinates::Spherical)
                .unwrap()
                .matches(Predicate::Within, &cap)
        );
        assert!(!query.matches(Predicate::Within, &cap));
    }
}

#[test]
fn strict_boundary_holes_and_empty_geometry_are_deterministic() {
    for coordinates in [Coordinates::Flat, Coordinates::Spherical] {
        let polygon = Shape::parse(
            b"POLYGON((0 0,4 0,4 4,0 4,0 0),(1 1,1 3,3 3,3 1,1 1))",
            coordinates,
        )
        .unwrap();
        for (point, within, intersects) in [
            (b"POINT(0 0)".as_slice(), false, true),
            (b"POINT(0.5 0.5)", true, true),
            (b"POINT(2 2)", false, false),
            (b"POINT EMPTY", false, false),
        ] {
            let shape = Shape::parse(point, coordinates).unwrap();
            assert_eq!(shape.matches(Predicate::Within, &polygon), within);
            assert_eq!(shape.matches(Predicate::Intersects, &polygon), intersects);
            assert_eq!(shape.matches(Predicate::Disjoint, &polygon), !intersects);
        }
        assert!(Shape::parse(b"POLYGON((0 0,1 0,1 1),())", coordinates).is_err());
        assert!(Shape::parse(b"POLYGON((0 0,1 0,1 1),(3 3,4 3,4 4))", coordinates).is_err());
    }
}
