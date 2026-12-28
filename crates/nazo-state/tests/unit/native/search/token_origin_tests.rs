use super::*;
use crate::{
    ByteStore,
    native::{Native, NativeBackend},
};

#[test]
fn original_marker_words_keep_weight_and_length_when_postings_share_their_bytes() {
    for nostem in [false, true] {
        let store = ByteStore::new(1);
        let schema = Schema {
            options: Default::default(),
            identity: b"origins".to_vec(),
            incarnation: 1,
            language: "english".into(),
            stopwords: Vec::new(),
            models: BTreeMap::new(),
            synonyms: vec![(
                b"grp".to_vec(),
                vec![b"running".to_vec(), b"jogging".to_vec()],
            )],
            source: DocumentKind::Hash,
            prefixes: vec![b"d:".to_vec()],
            fields: vec![Field {
                source: b"t".to_vec(),
                name: b"t".to_vec(),
                kind: FieldKind::Text,
                options: FieldOptions {
                    nostem,
                    weight: 5.,
                    ..Default::default()
                },
            }],
        };
        let image = serde_json::to_vec(&(
            vec![(b"origins".to_vec(), &schema)],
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
        for (i, value) in [
            b"hello".as_slice(),
            br"\+hello",
            br"\<hello",
            br"\~grp",
            br"\+\@grp",
            b"running",
            b"jogging",
            b"hello hello",
        ]
        .iter()
        .enumerate()
        {
            native
                .hset(format!("d:{i}").as_bytes(), b"t", value)
                .unwrap();
        }
        let mut index = SearchIndex::new(schema).unwrap();
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert_eq!(index.data.length, 45);
        for (i, word) in [
            b"hello".as_slice(),
            b"+hello",
            b"<hello",
            b"~grp",
            b"+@grp",
            b"running",
            b"jogging",
        ]
        .iter()
        .enumerate()
        {
            let doc = &index.data.docs[format!("d:{i}").as_bytes()];
            assert_eq!(doc.length(), 5);
            assert_eq!(doc.extras.as_ref().unwrap().frequencies[*word], 5);
        }
        assert_eq!(
            index.data.docs[b"d:5".as_slice()]
                .extras
                .as_ref()
                .unwrap()
                .frequencies[b"~grp".as_slice()],
            5
        );
        if !nostem {
            assert_eq!(
                index.data.docs[b"d:5".as_slice()]
                    .extras
                    .as_ref()
                    .unwrap()
                    .frequencies[b"+run".as_slice()],
                1
            );
        }
        let hits = index
            .query_with_options(
                br#"@t:"\~grp""#,
                None,
                QueryOptions {
                    dialect: 2,
                    scores_requested: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(hits.len(), 3);
        assert!(
            hits.iter()
                .all(|hit| (hit.score - 1.7031275160627428).abs() < 1e-12)
        );
        native.hset(b"d:8", b"t", br"running \~grp").unwrap();
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        let doc = &index.data.docs[b"d:8".as_slice()];
        assert_eq!(doc.length(), 10);
        assert_eq!(
            doc.extras.as_ref().unwrap().frequencies[b"~grp".as_slice()],
            10
        );
    }
}
