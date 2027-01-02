use super::*;
use crate::native::search::{DocumentFields, Field, SearchIndex, document_field};

fn schema(source: DocumentKind, fields: Vec<Field>) -> Schema {
    Schema {
        options: Default::default(),
        identity: b"numbers".to_vec(),
        incarnation: 0,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source,
        prefixes: Vec::new(),
        fields,
    }
}

fn numeric(name: &[u8], path: &[u8]) -> Field {
    Field {
        source: path.to_vec(),
        name: name.to_vec(),
        kind: FieldKind::Numeric,
        options: super::super::FieldOptions {
            sortable: true,
            ..Default::default()
        },
    }
}

#[test]
fn json_numeric_columns_and_loads_preserve_stored_float_bits() {
    let schema = schema(DocumentKind::Json, vec![numeric(b"n", b"$.n")]);
    let index = SearchIndex::new(schema.clone()).unwrap();
    for number in [
        "0.0000000012345678901234567",
        "-0.0",
        "0.30000001192092896",
        "1.2345678901234567e-200",
        "1.2345678901234567e200",
        "9007199254740993",
    ] {
        let raw = json::json_from_document(format!("{{\"n\":{number}}}").as_bytes()).unwrap();
        let expected = json::document(&raw).unwrap()["n"]
            .as_f64()
            .unwrap()
            .to_bits();
        let captured = posting(
            &schema,
            b"doc",
            Source::Encoded(&raw),
            0,
            IndexingOptions::default(),
        )
        .unwrap();
        let (restored, _) = index
            .parse_document(0, b"doc", b"doc", captured.into(), 0)
            .unwrap();
        let doc = restored.unwrap().doc;
        assert_eq!(
            doc.extras.as_ref().unwrap().numbers[&0][0].to_bits(),
            expected,
            "{number}"
        );
        let cached = doc.hit(b"doc", 0, 1., None, None);
        let fields = DocumentFields::Json(raw.clone());
        let live = cached.with_fields(&fields);
        for dialect in 1..=4 {
            let field = document_field(&schema, &raw, 0, b"$.n", dialect)
                .unwrap()
                .unwrap();
            assert_eq!(
                field.number().unwrap().to_bits(),
                expected,
                "{number}/{dialect}"
            );
            for hit in [&cached, &live] {
                let value = hit
                    .project_expression(&schema, b"n", dialect, true)
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    value.number().unwrap().to_bits(),
                    expected,
                    "{number}/{dialect}"
                );
            }
        }
    }
}

#[test]
fn retained_path_and_current_alias_have_distinct_lookup_rules() {
    let schema = schema(
        DocumentKind::Json,
        vec![numeric(b"n", b"$.n"), numeric(b"$.n", b"$.alias")],
    );
    let raw = json::json_from_document(br#"{"n":1,"alias":2}"#).unwrap();
    let captured = posting(
        &schema,
        b"doc",
        Source::Encoded(&raw),
        0,
        Default::default(),
    )
    .unwrap();
    let idx = SearchIndex::new(schema.clone()).unwrap();
    let (parsed, _) = idx
        .parse_document(0, b"doc", b"doc", captured.clone().into(), 0)
        .unwrap();
    let doc = parsed.unwrap().doc;
    let cached = doc.hit(b"doc", 1, 1., None, None);
    let fields = DocumentFields::Json(raw);
    let live = cached.with_fields(&fields);
    for (hit, expected, number) in [(&cached, b"1", 1.), (&live, b"2", 2.)] {
        assert_eq!(
            hit.project(&schema, b"$.n").unwrap().unwrap().as_ref(),
            expected
        );
        assert_eq!(
            hit.project_expression(&schema, b"$.n", 3, true)
                .unwrap()
                .unwrap()
                .number(),
            Some(number)
        );
        assert!(
            hit.project_sort_value(&schema, b"absent")
                .unwrap()
                .is_none()
        );
    }

    // Reading one committed column must never weaken admission of the full image.
    let truncated = &captured[..captured.len() - 1];
    assert!(column_value(truncated, 1).is_err());
    assert!(admitted(truncated).is_err());
    assert!(
        idx.parse_document(0, b"doc", b"doc", truncated.into(), 0)
            .is_err()
    );
}

#[test]
fn hash_vector_reference_respects_capture_size_deadline_filter_and_metadata() {
    use crate::native::search::{Algorithm, Filter, Metric, Precision, VectorField};

    let mut schema = schema(
        DocumentKind::Hash,
        vec![Field {
            name: b"alias".to_vec(),
            source: b"payload".to_vec(),
            kind: FieldKind::Vector(VectorField {
                algorithm: Algorithm::Flat,
                precision: Precision::Float32,
                metric: Metric::L2,
                dim: 4,
                m: 4,
                ef_build: 8,
                ef_search: 4,
                training: None,
            }),
            options: Default::default(),
        }],
    );
    let hash = |len, deadline| {
        let bytes = vec![1; len];
        let crate::Change::Put { value, .. } = crate::native::encode_hash_expirations([
            (b"payload".as_slice(), bytes.as_slice(), deadline),
            (b"__key", b"ignored", None),
        ])
        .unwrap() else {
            unreachable!()
        };
        value
    };
    let capture = |schema: &Schema, hash: &[u8]| {
        posting(schema, b"doc", Source::Encoded(hash), 1, Default::default())
    };
    let raw = hash(16, None);
    let mut compact = capture(&schema, &raw).unwrap();
    assert!(is_reference(&compact));
    resolve(&mut compact, || Some(&raw)).unwrap();
    assert_eq!(column_value(&compact, 0).unwrap(), Some([1; 16].as_slice()));
    // The reference must be strictly smaller by the original margin.
    assert!(!is_reference(&capture(&schema, &hash(12, None)).unwrap()));
    assert!(capture(&schema, &hash(MAX_BYTES, None)).is_err());
    let timed = capture(&schema, &hash(16, Some(5))).unwrap();
    assert_eq!(decode(&timed).unwrap().1[0].expires, Some(5));
    schema.options.default_score = 0.75_f64.to_bits();
    let scored = capture(&schema, &raw).unwrap();
    assert_eq!(metadata_slot(&scored).unwrap().0.score, 0.75);
    schema.options.default_score = 1_f64.to_bits();
    schema.options.filter = Some(Filter::new(br#"@__key == "other""#.to_vec()).unwrap());
    let rejected = capture(&schema, &raw).unwrap();
    assert!(!admitted(&rejected).unwrap());
    let (recaptured, _) = observe_hash(&rejected, &schema, b"other", &raw, 1).unwrap();
    assert_eq!(recaptured.unwrap(), compact);
}

#[test]
fn hash_projections_use_the_supplied_clock_and_preserve_empty_live_selections() -> io::Result<()> {
    use crate::{
        Change,
        native::{encode_hash_expirations, search::document_fields_where},
    };
    let Change::Put { value: raw, .. } = encode_hash_expirations([
        (b"n".as_slice(), b"42".as_slice(), Some(100)),
        (b"m", b"5", Some(200)),
    ])?
    else {
        panic!()
    };
    let schema = schema(
        DocumentKind::Hash,
        vec![numeric(b"n", b"n"), numeric(b"m", b"m")],
    );
    let index = SearchIndex::new(schema.clone())?;
    let captured = posting(
        &schema,
        b"doc",
        Source::Encoded(&raw),
        0,
        IndexingOptions::default(),
    )?;
    for (now, visible) in [(100, true), (101, false)] {
        let (restored, _) =
            index.parse_document(0, b"doc", b"doc", captured.clone().into(), now)?;
        let doc = restored.unwrap().doc;
        assert_eq!(
            doc.extras.as_ref().unwrap().numbers.contains_key(&0),
            visible
        );
        let Some(DocumentFields::Hash(fields)) =
            document_fields_where(DocumentKind::Hash, &raw, now, |name| name == b"n")?
        else {
            panic!()
        };
        assert_eq!(fields.len(), usize::from(visible));
    }
    assert!(document_fields_where(DocumentKind::Hash, &raw, 201, |_| false)?.is_none());
    Ok(())
}
