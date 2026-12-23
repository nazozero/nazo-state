use super::*;
use crate::{
    ByteStore,
    native::{
        Native, NativeBackend,
        search::{self, DocumentKind, Field, Schema},
    },
};

#[test]
fn invalid_revisions_are_counted_once_and_reclaimed_with_their_sources() {
    let store = ByteStore::new(1);
    let schema = Schema {
        options: Default::default(),
        identity: b"statistics".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: DocumentKind::Hash,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![Field {
            options: Default::default(),
            source: b"n".to_vec(),
            name: b"number".to_vec(),
            kind: FieldKind::Numeric,
        }],
    };
    let image = serde_json::to_vec(&(
        vec![(b"statistics".to_vec(), &schema)],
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
    refresh(&mut index);
    let empty = index.statistics().memory_bytes();
    assert!(index.statistics_bounded(0).is_err());
    assert_eq!(
        index.statistics_bounded(16_384).unwrap().memory_bytes(),
        empty
    );
    native.hset(b"d:bad", b"n", b"not a number").unwrap();
    refresh(&mut index);
    assert_eq!(index.documents(), 0);
    assert_eq!(index.index_errors().count, 1);
    assert_eq!(index.field_errors(0).unwrap().count, 1);
    assert_eq!(index.index_errors().last.as_ref().unwrap().key, b"d:bad");
    assert!(index.statistics().memory_bytes() > empty);
    for n in 0..32 {
        native
            .hset(b"unrelated", b"x", n.to_string().as_bytes())
            .unwrap();
        refresh(&mut index);
        assert_eq!(index.index_errors().count, 1);
    }
    native.hset(b"d:bad", b"n", b"bad again").unwrap();
    refresh(&mut index);
    assert_eq!(index.index_errors().count, 2);
    native.hset(b"d:bad", b"n", b"42").unwrap();
    refresh(&mut index);
    assert_eq!(index.documents(), 1);
    let measured = index.statistics();
    let bounded = index.statistics_bounded(16_384).unwrap();
    assert_eq!(bounded.documents, measured.documents);
    assert_eq!(bounded.memory_bytes(), measured.memory_bytes());
    assert_eq!(bounded.records, measured.records);
    assert!(index.data.rejected.is_empty());
    assert_eq!(index.index_errors().count, 2);
    native.hset(b"d:bad", b"n", b"invalid").unwrap();
    refresh(&mut index);
    assert_eq!(index.documents(), 0);
    assert_eq!(index.index_errors().count, 3);
    let failed_bytes = index.statistics().memory_bytes();
    native.del(b"d:bad").unwrap();
    refresh(&mut index);
    assert!(index.data.rejected.is_empty());
    let retained = index.statistics().memory_bytes();
    assert!(retained >= empty && retained < failed_bytes);
    assert_eq!(index.index_errors().count, 3);
}
