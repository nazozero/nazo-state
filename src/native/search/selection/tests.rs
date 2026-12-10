use super::*;
use crate::{
    ByteStore,
    native::{
        Native, NativeBackend,
        search::{DocumentKind, Field, FieldOptions, Schema, order},
    },
};

fn index(texts: &[&[u8]]) -> SearchIndex {
    index_with_options(
        texts,
        FieldOptions {
            nostem: true,
            index_empty: true,
            ..Default::default()
        },
        Vec::new(),
    )
}

fn index_with_options(
    texts: &[&[u8]],
    options: FieldOptions,
    synonyms: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
) -> SearchIndex {
    let store = ByteStore::new(1);
    let schema = Schema {
        options: Default::default(),
        identity: b"lexer".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms,
        source: DocumentKind::Hash,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![Field {
            source: b"t".to_vec(),
            name: b"t".to_vec(),
            kind: FieldKind::Text,
            options,
        }],
    };
    let image = serde_json::to_vec(&(
        vec![(b"lexer".to_vec(), &schema)],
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
    let native = Native::new(&store);
    for (i, text) in texts.iter().enumerate() {
        native
            .hset(format!("d:{i}").as_bytes(), b"t", text)
            .unwrap();
    }
    let mut index = SearchIndex::new(schema).unwrap();
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    index
}

fn hits(index: &SearchIndex, query: &[u8], dialect: u8) -> Vec<usize> {
    index
        .query_with_dialect(query, None, dialect)
        .unwrap()
        .iter()
        .map(|hit| {
            std::str::from_utf8(&hit.name[2..])
                .unwrap()
                .parse::<usize>()
                .unwrap()
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[test]
fn query_lexer_keeps_document_and_query_normalization_distinct() {
    let index = index(&[
        b"hello world",
        b"hello gap world",
        b"world hello",
        b"helloworld",
        b"hello qworld",
        b"helloqworld",
        br"hello\world",
        br"hello\\world",
        br"hello\,world",
        b"hello\nworld",
        b"",
    ]);
    for dialect in 1..=4 {
        for query in [b"hello,world".as_slice(), br"hello\world"] {
            assert_eq!(hits(&index, query, dialect), [0, 1, 2]);
        }
        assert_eq!(hits(&index, br"hello\qworld", dialect), [4]);
        assert_eq!(hits(&index, br"hello\,world", dialect), [8]);
        assert_eq!(hits(&index, br#""hello,world""#, dialect), [0]);
        assert_eq!(hits(&index, br#""hello\,world""#, dialect), [8]);
        assert_eq!(hits(&index, b"hello\0world", dialect), [0, 1, 2, 4]);
        assert_eq!(
            hits(&index, br#""hello\world""#, dialect),
            if dialect == 1 { vec![0] } else { vec![7] }
        );
        assert_eq!(
            hits(&index, b"'hello world'", dialect),
            if dialect == 1 { vec![0, 1, 2] } else { vec![0] }
        );
    }
    for dialect in 2..=4 {
        assert!(hits(&index, b"\"hello\nworld\"", dialect).is_empty());
        assert_eq!(hits(&index, b"\"\"", dialect), [10]);
        assert!(hits(&index, b"\" \"", dialect).is_empty());
        assert!(hits(&index, b"hello \" \"", dialect).is_empty());
        assert_eq!(hits(&index, b"-\" \"", dialect).len(), 11);
    }
}

#[test]
fn query_lexer_numeric_tokens_do_not_become_negation_or_punctuation() {
    let index = index(&[
        br"\-1\.2",
        br"1\.2",
        br"\+1\.2",
        br"\.12",
        br"foo \.12",
        b"foo 12",
        br"1e\-2",
        br"1e\+2",
        b"123abc",
    ]);
    for dialect in 1..=4 {
        assert_eq!(hits(&index, b"-1.2", dialect), [0]);
        assert_eq!(
            hits(&index, b"+1.2", dialect),
            if dialect == 1 { vec![1, 2] } else { vec![2] }
        );
        assert_eq!(
            hits(&index, b".12", dialect),
            if dialect == 1 { vec![5] } else { vec![3, 4] }
        );
        assert_eq!(hits(&index, b"1e-2", dialect), [6]);
        assert_eq!(
            hits(&index, b"1e+2", dialect),
            if dialect == 1 { vec![] } else { vec![7] }
        );
        assert_eq!(hits(&index, b"123abc", dialect), [8]);
        assert_eq!(hits(&index, b"-foo", dialect), [0, 1, 2, 3, 6, 7, 8]);
    }
}

#[test]
fn query_lexer_diagnostics_use_the_same_exact_tokens_and_error_offsets() {
    let index = index(&[]);
    for dialect in 1..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        let explain = |query: &[u8]| index.explain(query, options).unwrap();
        assert_eq!(
            explain(b"@t:\"hello\""),
            if dialect == 1 {
                "@t:hello\n"
            } else {
                "@t:EXACT {\n  @t:hello\n}\n"
            }
        );
        assert_eq!(
            explain(b"@t:\"hello\nworld\""),
            if dialect == 1 {
                "@t:EXACT {\n  @t:hello\n  @t:world\n}\n"
            } else {
                "@t:EXACT {\n  @t:hello\nworld\n}\n"
            }
        );
        for (query, expected) in [
            (
                b"hello:world".as_slice(),
                "SEARCH_SYNTAX Syntax error at offset 5 near hello",
            ),
            (
                b"hello;world",
                "SEARCH_SYNTAX Syntax error at offset 5 near hello",
            ),
            (
                b"@t,world",
                "SEARCH_SYNTAX Syntax error at offset 3 near world",
            ),
        ] {
            assert_eq!(
                index.explain(query, options).err().unwrap().to_string(),
                expected
            );
        }
        if dialect == 1 {
            assert_eq!(
                index
                    .explain(b"@t:\" \"", options)
                    .err()
                    .unwrap()
                    .to_string(),
                "SEARCH_SYNTAX Syntax error at offset 5 near t"
            );
        } else {
            assert_eq!(
                explain(b"@t:\"hello\rworld\""),
                "@t:EXACT {\n  @t:hello\rworld\n}\n"
            );
        }
    }
}

#[test]
fn query_lexer_global_expansion_and_numeric_verbatim_have_distinct_masks() {
    let index = index(&[
        b"hello",
        br"\+hello",
        b"running",
        b"run",
        br"\+run",
        b"inf",
        b"1e2",
        b"run world",
        br"\+run world",
    ]);
    for dialect in 1..=4 {
        assert_eq!(hits(&index, b"hello", dialect), [0, 1]);
        assert_eq!(hits(&index, b"@t:hello", dialect), [0]);
        assert_eq!(hits(&index, b"running", dialect), [2, 3, 4, 7, 8]);
        assert_eq!(hits(&index, b"@t:running", dialect), [2]);
        assert_eq!(
            hits(&index, b"INF", dialect),
            if dialect == 1 { vec![5] } else { vec![] }
        );
        assert_eq!(
            hits(&index, b"1E2", dialect),
            if dialect == 1 { vec![6] } else { vec![] }
        );
        let options = QueryOptions {
            dialect,
            slop: Some(0),
            ..Default::default()
        };
        let hits: BTreeSet<_> = index
            .query_with_options(b"running world", None, options)
            .unwrap()
            .into_iter()
            .map(|hit| hit.name.to_vec())
            .collect();
        assert_eq!(hits, BTreeSet::from([b"d:7".to_vec(), b"d:8".to_vec()]));
    }
}

#[test]
fn query_patterns_enumerate_literal_and_expanded_dictionary_words() {
    let literal = index(&[br"\+hello", br"\<hello", b"hello", b"world"]);
    for dialect in 1..=4 {
        for query in [b"@t:*llo".as_slice(), b"@t:*ell*", b"@t:%hello%"] {
            assert_eq!(hits(&literal, query, dialect), [0, 1, 2]);
        }
        assert_eq!(hits(&literal, b"@t:hel*", dialect), [2]);
    }
    let stemmed = index_with_options(
        &[b"running", b"run", br"\+run"],
        FieldOptions::default(),
        Vec::new(),
    );
    let plain = index(&[b"running", b"run", br"\+run"]);
    for dialect in 1..=4 {
        for query in [b"@t:*run".as_slice(), b"@t:%run%"] {
            assert_eq!(hits(&stemmed, query, dialect), [0, 1, 2]);
            assert_eq!(hits(&plain, query, dialect), [1, 2]);
        }
        assert_eq!(hits(&stemmed, br"@t:\+r*", dialect), [0, 2]);
        assert_eq!(hits(&plain, br"@t:\+r*", dialect), [2]);
        assert_eq!(hits(&stemmed, b"@t:runn*", dialect), [0]);
    }
    let phonetic = index_with_options(
        &[b"John", b"Jon"],
        FieldOptions {
            phonetic: true,
            ..Default::default()
        },
        Vec::new(),
    );
    for dialect in 2..=4 {
        assert_eq!(hits(&phonetic, b"@t:%jn%", dialect), [0, 1]);
        assert_eq!(hits(&phonetic, b"@t:w'<*'", dialect), [0, 1]);
        assert!(hits(&phonetic, b"@t:*jn", dialect).is_empty());
    }
    let synonyms = index_with_options(
        &[b"running", b"jogging", br"\+\@grp", br"\~grp"],
        FieldOptions::default(),
        vec![(
            b"grp".to_vec(),
            vec![b"running".to_vec(), b"jogging".to_vec()],
        )],
    );
    for dialect in 1..=4 {
        assert_eq!(hits(&synonyms, b"@t:*grp", dialect), [0, 1, 2, 3]);
        assert_eq!(hits(&synonyms, br"@t:\~g*", dialect), [0, 1, 3]);
        assert_eq!(hits(&synonyms, br"@t:\+\@g*", dialect), [2]);
    }
}
