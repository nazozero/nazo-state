use super::*;
use crate::native::search::{DocumentFields, Field, SearchIndex, SearchMatch, document_field};
use std::sync::{Arc, atomic::AtomicBool};

#[test]
fn json_numeric_columns_and_loads_preserve_stored_float_bits() {
    let schema = Schema {
        options: Default::default(),
        identity: b"numbers".to_vec(),
        incarnation: 0,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: DocumentKind::Json,
        prefixes: Vec::new(),
        fields: vec![Field {
            source: b"$.n".to_vec(),
            name: b"n".to_vec(),
            kind: FieldKind::Numeric,
            options: super::super::FieldOptions {
                sortable: true,
                ..Default::default()
            },
        }],
    };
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
            .parse_document(0, b"doc", b"doc", Arc::from(captured.clone()))
            .unwrap();
        assert_eq!(
            restored.unwrap().doc.extras.unwrap().numbers[&0][0].to_bits(),
            expected,
            "{number}"
        );
        let failed = AtomicBool::new(false);
        let cached = SearchMatch {
            explanation: None,
            identity: b"doc",
            sequence: 0,
            failed: &failed,
            score: 1.,
            docscore: 1.,
            payload: None,
            name: b"doc",
            distance: None,
            fields: &[],
            json_source: None,
            projection: Some(&captured),
        };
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
