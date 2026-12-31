use super::*;
use crate::{
    ByteStore,
    native::{
        Native,
        search::{DocumentKind, Field, FieldOptions, Schema},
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
    index_with_settings(texts, options, synonyms, Vec::new())
}

fn index_with_settings(
    texts: &[&[u8]],
    options: FieldOptions,
    synonyms: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
    stopwords: Vec<Vec<u8>>,
) -> SearchIndex {
    let schema = Schema {
        options: Default::default(),
        identity: b"lexer".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords,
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
    let rows = texts
        .iter()
        .map(|text| vec![(b"t".as_slice(), *text)])
        .collect::<Vec<_>>();
    populated_index(schema, &rows)
}

fn populated_index(schema: Schema, rows: &[Vec<(&[u8], &[u8])>]) -> SearchIndex {
    let store = ByteStore::new(1);
    crate::native::search::test_support::install(&store, &schema);
    let native = Native::new(&store);
    for (i, fields) in rows.iter().enumerate() {
        for (name, value) in fields {
            native
                .hset(format!("d:{i}").as_bytes(), name, value)
                .unwrap();
        }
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
fn parser_preserves_raw_limits_and_scoped_attribute_errors() {
    let index = index(&[b"hello"]);
    let mut oversized = b"hello\0".to_vec();
    oversized.resize(64 * 1024 + 1, b'x');
    for dialect in 1..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        for (query, expected) in [
            (oversized.as_slice(), "ERR search expression exceeds limit"),
            (
                b"hello|  ",
                "SEARCH_SYNTAX Syntax error at offset 5 near hello",
            ),
            (
                b"(@t:hello)=>{$phonetic:false}",
                "SEARCH_QUERY_BAD field does not support phonetics",
            ),
            (
                b"@t:(hello=>{$phonetic:true})",
                "SEARCH_QUERY_BAD field does not support phonetics",
            ),
        ] {
            assert_eq!(
                index.explain(query, options).unwrap_err().to_string(),
                expected
            );
            assert_eq!(
                index
                    .query_with_options(query, None, options)
                    .err()
                    .unwrap()
                    .to_string(),
                expected
            );
        }
    }
}

#[test]
fn wide_slop_keeps_the_query_distance_in_matches_and_explain() {
    let index = index(&[b"apple blue orange"]);
    let query = b"(apple orange)=>{$slop:4294967296}";
    assert!(hits(&index, b"(apple orange)=>{$slop:0}", 2).is_empty());
    assert_eq!(hits(&index, query, 2), [0]);
    let options = QueryOptions {
        dialect: 2,
        ..Default::default()
    };
    let nested = b"((apple orange)=>{$inorder:true} blue)=>{$slop:4294967296}";
    let plan = index.explain(nested, options).unwrap();
    assert_eq!(plan.matches("$slop: 4294967296;").count(), 2);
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
fn query_expansion_order_is_shared_by_plan_and_score_explanations() {
    let index = index_with_options(
        &[b"apple appl"],
        FieldOptions {
            phonetic: true,
            ..Default::default()
        },
        [b"z", b"a"]
            .into_iter()
            .map(|group| (group.to_vec(), vec![b"apple".to_vec(), b"fruit".to_vec()]))
            .collect(),
    );
    let options = QueryOptions {
        dialect: 2,
        scores_requested: true,
        explain_scores: true,
        scorer: crate::native::search::Scorer::Bm25Std,
        ..Default::default()
    };
    assert_eq!(
        index.explain(b"apple", options).unwrap(),
        "UNION {\n  apple\n  ~z(expanded)\n  ~a(expanded)\n  <APL(expanded)\n  +appl(expanded)\n  appl(expanded)\n}\n"
    );
    for query in [b"apple".as_slice(), b"@t:Apple"] {
        let hits = index.query_with_options(query, None, options).unwrap();
        let tree = hits[0].explanation.as_ref().unwrap();
        let terms: Vec<_> = tree.children[0]
            .children
            .iter()
            .map(|item| item.description.split_once(':').unwrap().0)
            .collect();
        assert_eq!(terms, ["apple", "~z", "~a", "<APL", "+appl", "appl"]);
        let no_explanation = index
            .query_with_options(
                query,
                None,
                QueryOptions {
                    explain_scores: false,
                    ..options
                },
            )
            .unwrap();
        assert_eq!(no_explanation[0].score, hits[0].score);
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

#[test]
fn parameters_preserve_term_boundaries_literals_and_stopword_admission() {
    let index = index_with_settings(
        &[
            b"hello world",
            b"helloworld",
            br"hello\ world",
            br"hello\|world",
            br"hello\\world",
            b"world",
            b"hello",
            b"",
            br"\$p",
            br"he\*o",
            b"hello the world",
        ],
        FieldOptions {
            nostem: true,
            index_empty: true,
            ..Default::default()
        },
        Vec::new(),
        vec![b"the".to_vec()],
    );
    for dialect in 2..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        let run = |query: &[u8], pairs: &[(&[u8], &[u8])]| {
            let params = pairs.iter().copied().collect();
            index
                .query_with_parameters(query, None, options, &[], Some(&params))
                .unwrap()
                .matches
                .into_iter()
                .map(|hit| {
                    hit.name[2..]
                        .iter()
                        .fold(0usize, |n, d| n * 10 + usize::from(d - b'0'))
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        };
        assert_eq!(run(b"hello$p", &[(b"p", b"world")]), [0, 10]);
        assert_eq!(run(b"$a$b", &[(b"a", b"hello"), (b"b", b"world")]), [0, 10]);
        for (value, expected) in [
            (b"hello world".as_slice(), 2),
            (b"hello|world", 3),
            (br"hello\world", 4),
            (b"", 7),
            (b"he*o", 9),
        ] {
            assert_eq!(run(b"@t:$p", &[(b"p", value)]), [expected]);
        }
        assert_eq!(run(b"\"$p\"", &[(b"p", b"world")]), [8]);
        assert_eq!(run(br#"@t:*"$p"*"#, &[(b"p", b"world")]), [8]);
        assert_eq!(run(b"@t:$p*", &[(b"p", b"he*o")]), [9]);
        assert_eq!(run(b"w\"$p\"", &[(b"p", b"he*o")]), [0, 6, 9, 10]);
        assert!(run(b"hello $p", &[(b"p", b"the")]).is_empty());
        assert_eq!(run(b"hello the", &[]), [0, 6, 10]);
    }
}

#[test]
fn parameter_binding_keeps_typed_filters_and_syntax_error_precedence() {
    let mut schema = index(&[]).schema.clone();
    for (name, kind) in [
        (b"n".as_slice(), FieldKind::Numeric),
        (b"g", FieldKind::Geo),
        (b"tag", FieldKind::Tag(b',')),
        (
            b"shape",
            FieldKind::GeoShape(crate::native::search::Coordinates::Flat),
        ),
    ] {
        let index_empty = matches!(kind, FieldKind::Tag(_));
        schema.fields.push(Field {
            source: name.to_vec(),
            name: name.to_vec(),
            kind,
            options: FieldOptions {
                index_empty,
                ..Default::default()
            },
        });
    }
    let index = SearchIndex::new(schema).unwrap();
    for dialect in 2..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        let params = BTreeMap::from([
            (b"a".as_slice(), b"hello".as_slice()),
            (b"b", b"world"),
            (b"p", b"hello|world"),
            (b"lo", b"2"),
            (b"hi", b"5"),
            (b"nul", b"5\0ignored"),
            (b"lon", b"0"),
            (b"lat", b"0"),
            (b"radius", b"10"),
            (b"unit", b"km"),
            (b"shape", b"POINT(0 0)"),
        ]);
        let explain =
            |query: &[u8]| index.explain_with_parameters(query, options, &[], Some(&params));
        assert_eq!(
            explain(b"@tag:{$a$b|$p}").unwrap(),
            "TAG:@tag {\n  hello world\n  hello|world\n}\n"
        );
        assert_eq!(explain(b"@tag:{\"$p\"}").unwrap(), "TAG:@tag {\n  $p\n}\n");
        assert_eq!(
            explain(b"@n:[($lo $hi]").unwrap(),
            "NUMERIC {2.000000 < @n <= 5.000000}\n"
        );
        assert_eq!(
            explain(b"@n:[$lo$hi]").unwrap(),
            "NUMERIC {2.000000 <= @n <= 5.000000}\n"
        );
        assert_eq!(
            explain(b"@n:[$lo $nul]").unwrap(),
            explain(b"@n:[$lo $hi]").unwrap()
        );
        assert_eq!(
            explain(b"@n:[- $lo($hi]").unwrap(),
            "NUMERIC {-2.000000 <= @n < 5.000000}\n"
        );
        assert_eq!(
            explain(b"@n>=-$lo").unwrap(),
            "NUMERIC {-2.000000 <= @n <= inf}\n"
        );
        assert_eq!(
            explain(b"@g:[$lon$lat $radius$unit]").unwrap(),
            "GEO g:{0.000000,0.000000 --> 10.000000 km}\n"
        );
        assert_eq!(
            explain(b"@shape:[WITHIN $shape]").unwrap(),
            "GEOSHAPE{2 POINT(0 0)}\n"
        );
        for (query, expected) in [
            (
                b"$missing @absent:word".as_slice(),
                "SEARCH_SYNTAX Unknown field at offset 9 near absent",
            ),
            (
                b"$missing )",
                "SEARCH_SYNTAX Syntax error at offset 9 near missing",
            ),
            (
                b"$missing @n:[bad 5]",
                "SEARCH_SYNTAX Syntax error at offset 18 near 5",
            ),
            (
                b"$missing @n:[bad 125]",
                "SEARCH_SYNTAX Syntax error at offset 20 near 125",
            ),
            (
                b"@shape:[WITHIN -1.5 ]",
                "SEARCH_SYNTAX Syntax error at offset 20 near -1.5",
            ),
            (
                b"@shape:[WITHIN NaN]",
                "SEARCH_SYNTAX Syntax error at offset 15 near NaN",
            ),
            (
                b"@shape:[WITHIN \"5\"]",
                "SEARCH_SYNTAX Syntax error at offset 15 near 5",
            ),
            (
                b"$missing @n:[$a bad]",
                "SEARCH_SYNTAX Syntax error at offset 16 near bad",
            ),
            (
                b"$missing @g:[$a bad 10 km]",
                "SEARCH_SYNTAX Syntax error at offset 16 near bad",
            ),
            (
                b"$missing=>{$weight:$other}",
                "SEARCH_PARAM_NOT_FOUND Parameter not found `other`",
            ),
            (
                b"hello=>{$weight:$lo$hi}",
                "SEARCH_SYNTAX Syntax error at offset 19 near hi",
            ),
            (
                b"@n:[$missing 5] @absent:word",
                "SEARCH_SYNTAX Unknown field at offset 16 near absent",
            ),
            (
                b"@shape:[WITHIN $missing] @absent:word",
                "SEARCH_SYNTAX Unknown field at offset 25 near absent",
            ),
        ] {
            assert_eq!(explain(query).err().unwrap().to_string(), expected);
        }
        let nan = BTreeMap::from([(b"lo".as_slice(), b"NaN".as_slice())]);
        assert_eq!(
            index
                .explain_with_parameters(b"@n:[-$lo 5]", options, &[], Some(&nan))
                .unwrap(),
            "NUMERIC {-nan <= @n <= 5.000000}\n"
        );
    }
}

// The same four documents are used by search_field_scope.py against two
// independently populated Redis 8.12 processes. Extra fields distinguish a
// text mask from a document-wide restriction and keep result sets unambiguous.
fn scope_index() -> SearchIndex {
    let mut schema = index(&[]).schema;
    for (name, kind) in [
        (b"u".as_slice(), FieldKind::Text),
        (b"long-name", FieldKind::Text),
        (b"n", FieldKind::Numeric),
        (b"tag", FieldKind::Tag(b',')),
    ] {
        schema.fields.push(Field {
            source: name.to_vec(),
            name: name.to_vec(),
            kind,
            options: FieldOptions {
                nostem: true,
                ..Default::default()
            },
        });
    }
    let rows = [
        (b"hello".as_slice(), b"world".as_slice(), b"1".as_slice()),
        (b"world".as_slice(), b"hello".as_slice(), b"2".as_slice()),
        (
            b"hello world".as_slice(),
            b"other".as_slice(),
            b"3".as_slice(),
        ),
        (b"other".as_slice(), b"world".as_slice(), b"4".as_slice()),
    ]
    .iter()
    .map(|&(t, u, n)| {
        vec![
            (b"t".as_slice(), t),
            (b"u", u),
            (b"long-name", t),
            (b"n", n),
            (b"tag", t),
        ]
    })
    .collect::<Vec<_>>();
    populated_index(schema, &rows)
}

#[test]
fn query_comparison_reports_the_offending_token_before_numeric_binding() {
    let index = scope_index();
    for dialect in 1..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        for (query, expected) in [
            (b"@n > nan".as_slice(), "5 near nan"),
            (b"@n>=NaN(1)", "4 near NaN"),
            (b"@n <= non_numeric next", "6 near non_numeric"),
            (br"@n != price\-tag", r"6 near price\-tag"),
            (b"@n > +nan", "6 near nan"),
            (b"@n > -nan", "5 near n"),
            (b"@n > (1", "5 near n"),
            (b"@n > ", "0 near n"),
            (
                b"@n > \"nan\"",
                if dialect == 1 {
                    "5 near n"
                } else {
                    "5 near nan"
                },
            ),
        ] {
            let message = format!("SEARCH_SYNTAX Syntax error at offset {expected}");
            assert_eq!(
                index.explain(query, options).unwrap_err().to_string(),
                message
            );
            assert_eq!(
                index
                    .query_with_options(query, None, options)
                    .err()
                    .unwrap()
                    .to_string(),
                message
            );
        }
        if dialect == 1 {
            assert_eq!(
                index.explain(b"@n > 42x", options).unwrap_err().to_string(),
                "SEARCH_SYNTAX Syntax error at offset 5 near 42x"
            );
        } else {
            assert_eq!(
                index
                    .explain(b"@none > nan", options)
                    .unwrap_err()
                    .to_string(),
                "SEARCH_SYNTAX Unknown field at offset 0 near none"
            );
            assert_eq!(hits(&index, b"@n > 1", dialect), [1, 2, 3]);
        }
    }
}

#[test]
fn query_legacy_parameters_obey_source_order_and_grammar() {
    let index = scope_index();
    let options = QueryOptions {
        dialect: 1,
        ..Default::default()
    };
    let params = BTreeMap::from([(b"x".as_slice(), b"2".as_slice())]);
    for (query, expected) in [
        (b"@n > -$x".as_slice(), "5 near n"),
        (b"@n > +$x", "6 near x"),
        (b"@n > apple $x", "5 near apple"),
        (b"@n > 0 $x", "5 near 0"),
        (b"@n > $x:$y", "5 near x"),
        (b"@n:[-$x 5]", "5 near x"),
        (b"@n:[1.0e2 $x]", "10 near x"),
        (b"@n:[INF $x]", "4 near INF"),
        (b"@n:[42x $x]", "4 near 42x"),
        (b"@tag:{foo|$x}", "10 near x"),
        (b"@t:*$x", "3 near t"),
        (b"foo %$x%", "5 near x"),
        (b"foo=>{$weight:$x}", "14 near x"),
        (b"*=>[KNN 1 @v $x]", "1 near >["),
        (b"(*)=>[KNN 1 @v $x]", "1 near "),
        (b"@v:[VECTOR_RANGE 1 $x]", "4 near VECTOR_RANGE"),
        (b"@g:[$x 0 10 km]", "4 near x"),
        (b"@s:[WITHIN $x]", "4 near WITHIN"),
        ("$€".as_bytes(), "0 near €"),
    ] {
        let message = format!("SEARCH_SYNTAX Syntax error at offset {expected}");
        assert_eq!(
            index
                .explain_with_parameters(query, options, &[], Some(&params))
                .unwrap_err()
                .to_string(),
            message,
            "{query:?}"
        );
        assert_eq!(
            index
                .query_with_parameters(query, None, options, &[], Some(&params))
                .err()
                .unwrap()
                .to_string(),
            message,
            "{query:?}"
        );
    }
    assert_eq!(hits(&index, b"@n:[1(3]", 1), [0, 1]);
    assert_eq!(hits(&index, b"@n:[-inf 2]", 1), [0, 1]);
    assert!(hits(&index, b"$!", 1).is_empty());
    assert_eq!(hits(&index, b"*", 1), [0, 1, 2, 3]);
}

#[test]
fn query_numeric_range_validation_follows_schema_and_binding() {
    let index = scope_index();
    let filters = [QueryFilter::Numeric {
        field: b"n",
        lower: (5., true),
        upper: (1., true),
    }];
    let error = "SEARCH_SYNTAX Invalid numeric range (min > max): @n:[5.000000 1.000000]";
    for dialect in 1..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        for query in [
            b"@n:[5 1]".as_slice(),
            b"@n:[(5 (1]",
            b"-@n:[5 1]",
            b"@n:[5 1] | @n:[3 4]",
        ] {
            assert_eq!(
                index.explain(query, options).unwrap_err().to_string(),
                error
            );
            assert_eq!(
                index
                    .query_with_options(query, None, options)
                    .err()
                    .unwrap()
                    .to_string(),
                error
            );
        }
        assert_eq!(
            index
                .explain_with_filters(b"@n:[3 1]", options, &filters)
                .unwrap_err()
                .to_string(),
            error
        );
        assert_eq!(
            index
                .explain(b"@n:[3 1] )", options)
                .unwrap_err()
                .to_string(),
            "SEARCH_SYNTAX Syntax error at offset 9 near 1"
        );
        assert!(hits(&index, b"@n:[(1 (1]", dialect).is_empty());
        if dialect >= 2 {
            assert_eq!(
                index
                    .explain(b"@n:[3 1] $x", options)
                    .unwrap_err()
                    .to_string(),
                "SEARCH_PARAM_NOT_FOUND Parameter not found `x`"
            );
        }
    }
    let mut schema = index.schema;
    schema
        .fields
        .retain(|field| field.name == b"n" || field.name == b"t");
    let index = SearchIndex::new(schema).unwrap();
    assert!(hits(&index, b"@n:[5 1]", 2).is_empty());
    assert_eq!(
        index
            .explain_with_filters(b"*", QueryOptions::default(), &filters)
            .unwrap(),
        "NUMERIC {5.000000 <= @n <= 1.000000}\n"
    );
}

#[test]
fn query_field_scope_empty_text_mask_preserves_boolean_operators() {
    let index = scope_index();
    for query in [
        b"@none:hello".as_slice(),
        b"@n:hello",
        b"@none:hello|world",
        b"@none:hello -world",
        b"@t:(@u:hello)",
    ] {
        assert!(hits(&index, query, 1).is_empty(), "{query:?}");
    }
    for query in [
        b"@none:-hello".as_slice(),
        b"@none:~hello",
        b"@none:(-hello)",
        b"@none:(~hello)",
        b"@none:-hello world",
        b"@none:~hello world",
    ] {
        assert_eq!(hits(&index, query, 1), [0, 1, 2, 3], "{query:?}");
    }
    assert_eq!(hits(&index, b"@none:(@n:[1 3])", 1), [0, 1, 2]);
    let options = QueryOptions {
        dialect: 1,
        ..Default::default()
    };
    assert_eq!(
        index.explain(b"@none:hello", options).unwrap(),
        "@NULL:hello\n"
    );
    assert_eq!(
        index.explain(b"@none:-hello", options).unwrap(),
        "@NULL:NOT{\n  @NULL:hello\n}\n"
    );
    assert_eq!(index.explain(b"@n|t:hello", options).unwrap(), "@t:hello\n");
}

#[test]
fn query_field_scope_legacy_binding_stops_at_independent_modifiers() {
    let index = scope_index();
    for (query, legacy, modern) in [
        (b"@t:hello world".as_slice(), vec![2], vec![0, 2]),
        (b"@t:hello|world", vec![0, 1, 2], vec![0, 1, 2, 3]),
        (b"@t:hello world|other", vec![2, 3], vec![0, 2, 3]),
        (b"@t:hello|world other", vec![0, 2], vec![0, 2, 3]),
        (b"@t:hello @u:world", vec![0], vec![0]),
        (b"@t:hello|@u:world", vec![0, 2], vec![0, 2, 3]),
        (b"(@t:hello)|world", vec![0, 1, 2, 3], vec![0, 1, 2, 3]),
        (b"@t:(hello)|world", vec![0, 1, 2], vec![0, 1, 2, 3]),
        (b"@t:(hello) world", vec![0, 2], vec![0, 2]),
        (b"@t:hello -world", vec![], vec![]),
        (b"@t:(-hello world)", vec![0, 1, 3], vec![1]),
        (b"@t:(~hello world)", vec![0, 1, 2, 3], vec![1, 2]),
        (b"@t:-(hello world)", vec![0, 1, 3], vec![0, 1, 3]),
        (b"-@t:hello world", vec![0, 1, 3], vec![1, 3]),
        (b"hello -world other", vec![0, 1], vec![]),
    ] {
        assert_eq!(hits(&index, query, 1), legacy, "D1 {query:?}");
        for dialect in 2..=4 {
            assert_eq!(hits(&index, query, dialect), modern, "D{dialect} {query:?}");
        }
    }
}

#[test]
fn query_field_scope_validation_uses_each_name_and_text_expression_boundary() {
    let index = scope_index();
    for dialect in 1..=4 {
        let options = QueryOptions {
            dialect,
            ..Default::default()
        };
        assert_eq!(
            index.explain(b"@u|t|t:hello", options).unwrap(),
            "@t|u:hello\n"
        );
        for (query, expected) in [
            (b"@t:*".as_slice(), "Syntax error at offset 3 near t"),
            (b"@t:(*)", "Syntax error at offset 4 near t"),
            (b"@t:(hello *)", "Syntax error at offset 10 near hello"),
        ] {
            assert_eq!(
                index.explain(query, options).unwrap_err().to_string(),
                format!("SEARCH_SYNTAX {expected}"),
                "D{dialect} {query:?}"
            );
        }
        if dialect == 1 {
            continue;
        }
        for (query, expected) in [
            (
                b"@none:hello".as_slice(),
                "Unknown field at offset 0 near none",
            ),
            (b"@t|none:hello", "Unknown field at offset 3 near none"),
            (b"@t|n:hello", "Expected a TEXT field at offset 3 near n"),
            (b"@n|none:hello", "Expected a TEXT field at offset 0 near n"),
            (
                br"@long\-name|missing\:name:hello",
                "Unknown field at offset 12 near missing:name",
            ),
            (
                b"@t:(@none:hello|world)",
                "Syntax error at offset 4 near none",
            ),
            (b"@t:@u:hello", "Syntax error at offset 3 near u"),
            (b"@t:(hello @u:world)", "Syntax error at offset 10 near u"),
            (b"@t:(@n:[1 3])", "Syntax error at offset 4 near n"),
            (b"@n:(@t:hello)", "Syntax error at offset 4 near t"),
            (
                b"@n|t:(@u:hello)",
                "Expected a TEXT field at offset 0 near n",
            ),
        ] {
            assert_eq!(
                index.explain(query, options).unwrap_err().to_string(),
                format!("SEARCH_SYNTAX {expected}"),
                "D{dialect} {query:?}"
            );
        }
    }
}

#[test]
fn bounded_edits_match_full_matrix_with_and_without_swaps() {
    fn reference(a: &[char], b: &[char], swaps: bool) -> usize {
        let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i;
        }
        for (j, col) in d[0].iter_mut().enumerate() {
            *col = j;
        }
        for i in 1..=a.len() {
            for j in 1..=b.len() {
                d[i][j] = (d[i - 1][j] + 1)
                    .min(d[i][j - 1] + 1)
                    .min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                if swaps && i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
                }
            }
        }
        d[a.len()][b.len()]
    }
    let words: Vec<String> = (1u32..32)
        .map(|bits| {
            (0..bits.ilog2())
                .map(|i| if bits & (1 << i) == 0 { 'a' } else { '界' })
                .collect()
        })
        .collect();
    for a in &words {
        let q: Vec<_> = a.chars().collect();
        for b in &words {
            let w: Vec<_> = b.chars().collect();
            let plain = reference(&q, &w, false);
            let swapped = reference(&q, &w, true);
            for limit in 0..=4 {
                assert_eq!(pattern::spelling_matches(&q, b, limit), swapped <= limit);
                assert_eq!(
                    pattern::Pattern::new(TermKind::Fuzzy(limit as u8), a.as_bytes().into())
                        .matches(b.as_bytes()),
                    plain <= limit
                );
            }
        }
    }
    assert!(
        pattern::Pattern::new(TermKind::Fuzzy(0), b"a\xff".as_slice().into()).matches(b"A\xff")
    );
    assert!(!pattern::spelling_matches(&['a'], "A", 0));
}

#[test]
fn prepared_patterns_keep_unicode_folding_and_binary_fallback() {
    use pattern::Pattern;
    let glob = Pattern::new(TermKind::Glob, br"*a?b\*".as_slice().into());
    assert!(glob.matches("aa界b*".as_bytes()));
    assert!(glob.matches(b"a\xffb*"));
    assert!(!glob.matches(b"a12b*"));
    let folded = Pattern::new(TermKind::Fuzzy(0), "i\u{307}".as_bytes().into());
    assert!(folded.matches("İ".as_bytes()));
}

#[test]
fn spelling_band_handles_long_words_and_both_edges() {
    let middle = "界".repeat(500);
    let query: Vec<_> = middle.chars().collect();
    for extra in ["abcd", "abcde"] {
        let longer = format!("{extra}{middle}");
        let expected = extra.len() == 4;
        assert_eq!(pattern::spelling_matches(&query, &longer, 4), expected);
        let reverse: Vec<_> = longer.chars().collect();
        assert_eq!(pattern::spelling_matches(&reverse, &middle, 4), expected);
    }
}

#[test]
fn positional_patterns_reuse_targets_across_documents() {
    let index = index(&[
        b"hello world",
        b"hella world",
        b"world hello",
        b"hello gap world",
    ]);
    for query in [b"w'hell?' world".as_slice(), b"%hello% world"] {
        let options = QueryOptions {
            dialect: 2,
            slop: Some(0),
            in_order: true,
            ..Default::default()
        };
        let names: BTreeSet<_> = index
            .query_with_options(query, None, options)
            .unwrap()
            .into_iter()
            .map(|hit| hit.name.to_vec())
            .collect();
        assert_eq!(names, BTreeSet::from([b"d:0".to_vec(), b"d:1".to_vec()]));
    }
}

#[test]
fn field_masks_constrain_candidates_but_offsets_span_the_document() {
    let mut schema = index(&[]).schema().clone();
    schema.fields.push(Field {
        name: b"body".to_vec(),
        source: b"body".to_vec(),
        kind: FieldKind::Text,
        options: Default::default(),
    });
    let idx = populated_index(
        schema,
        &[
            vec![(b"t", b"red gap blue"), (b"body", b"red blue")],
            vec![(b"t", b"blue red"), (b"body", b"blue")],
            vec![(b"t", b"red blue"), (b"body", b"other")],
            vec![(b"t", b"red"), (b"body", b"red blue")],
            vec![(b"t", b"red gap blue"), (b"body", b"other")],
        ],
    );
    // d:3 lacks a posting in t, and d:4 has no adjacent pair anywhere.
    assert_eq!(hits(&idx, b"@t:(red blue)", 2), [0, 1, 2, 4]);
    assert_eq!(hits(&idx, br#"@t:"red blue""#, 2), [0, 1, 2]);
    assert_eq!(hits(&idx, br#"@body:"red blue""#, 2), [0, 3]);
    assert_eq!(
        hits(&idx, br#"@t:(red blue)=>{$slop:0;$inorder:true}"#, 2),
        [0, 1, 2]
    );
}

#[test]
fn exact_separators_match_redis_across_text_columns() {
    let mut schema = index(&[]).schema().clone();
    for name in [b"u".as_slice(), b"text,field"] {
        schema.fields.push(Field {
            name: name.to_vec(),
            source: name.to_vec(),
            kind: FieldKind::Text,
            options: FieldOptions {
                nostem: true,
                ..Default::default()
            },
        });
    }
    // Redis 8.12's lexer fixture. In d:2 the exact pair starts in u and
    // ends in text,field. The same terms also occur in t in reverse order.
    let idx = populated_index(
        schema,
        &[
            vec![
                (b"t", b"hello world"),
                (b"u", b"hello"),
                (b"text,field", b"hello world"),
            ],
            vec![
                (b"t", b"hello gap world"),
                (b"u", b"world"),
                (b"text,field", b"hello gap world"),
            ],
            vec![
                (b"t", b"world hello"),
                (b"u", b"hello"),
                (b"text,field", b"world hello"),
            ],
        ],
    );
    for dialect in 1..=4 {
        assert_eq!(hits(&idx, br#"@t:"hello,world""#, dialect), [0, 2]);
        if dialect == 1 {
            assert_eq!(hits(&idx, b"@t:'hello,world'", dialect), [0, 1, 2]);
        } else {
            assert_eq!(hits(&idx, b"@t:'hello,world'", dialect), [0, 2]);
        }
    }
}

#[test]
fn positional_failure_stops_before_the_next_candidate() {
    let idx = index(&[b"red blue", b"red blue", b"red blue"]);
    let mut evaluation = Evaluation {
        index: &idx,
        options: QueryOptions {
            dialect: 2,
            ..Default::default()
        },
        scoring: Vec::new(),
        prefix_expansions_limited: false,
        positional_work: 16 * 1024 * 1024,
        postings_read: 0,
    };
    let terms = [b"red".as_slice(), b"blue"].map(|raw| Term {
        raw,
        kind: TermKind::Word,
        source: TermSource::Query,
    });
    let error = evaluation.phrase(&terms, None, true, 0).err().unwrap();
    assert!(error.to_string().contains("Positional query work limit"));
    assert_eq!(
        evaluation.positional_work,
        16 * 1024 * 1024 + b"red".len() + 1
    );
}
