//! Differential oracle frozen from 3207c15d's location-building evaluator.
//! This intentionally keeps the old traversal and String accounting separate
//! from the production generic evaluator.
use super::*;
use std::collections::HashMap;

fn original_located<'a>(
    path: &DocumentPath,
    doc: &'a Value,
    steps: usize,
    types: &std::collections::HashMap<usize, typed::Kind>,
) -> io::Result<Vec<(String, &'a Value)>> {
    path.addressable()?;
    let mut values = vec![(String::new(), doc)];
    let mut work: usize = 0;
    let mut path_bytes: usize = 0;
    for step in &path.steps[..steps] {
        let evaluator = matches!(step, PathStep::Filter { .. })
            .then(|| projection::FilterEvaluator::new(doc, types));
        let mut next = Vec::new();
        for (prefix, value) in values {
            match step {
                PathStep::Select { query, .. } => {
                    let matches = query.query_located(value);
                    work = work.saturating_add(1 + matches.len());
                    if work > 1_000_000 {
                        return Err(invalid("ERR JSON path result exceeds budget"));
                    }
                    for item in matches.iter() {
                        let suffix = item.location().to_json_pointer();
                        path_bytes = path_bytes
                            .saturating_add(prefix.len())
                            .saturating_add(suffix.len());
                        if path_bytes > MAX_JSON_BYTES {
                            return Err(invalid("ERR JSON path result exceeds budget"));
                        }
                        next.push((format!("{prefix}{suffix}"), item.node()));
                    }
                }
                PathStep::Filter {
                    predicate,
                    recursive,
                } => {
                    let mut containers = vec![(prefix, value)];
                    while let Some((prefix, value)) = containers.pop() {
                        let mut descendants = Vec::new();
                        let mut visit = |field: Option<&str>,
                                         index: usize,
                                         value: &'a Value|
                         -> io::Result<()> {
                            work = work.saturating_add(1);
                            if work > 1_000_000 {
                                return Err(invalid("ERR JSON path result exceeds budget"));
                            }
                            let matched = evaluator.as_ref().unwrap().matches(predicate, value)?;
                            let descend = *recursive && (value.is_array() || value.is_object());
                            if !matched && !descend {
                                return Ok(());
                            }
                            let path = match field {
                                Some(field) => format!(
                                    "{prefix}/{}",
                                    field.replace('~', "~0").replace('/', "~1")
                                ),
                                None => format!("{prefix}/{index}"),
                            };
                            path_bytes = path_bytes.saturating_add(path.len());
                            if path_bytes > MAX_JSON_BYTES {
                                return Err(invalid("ERR JSON path result exceeds budget"));
                            }
                            if matched && descend {
                                next.push((path.clone(), value));
                                descendants.push((path, value));
                            } else if matched {
                                next.push((path, value));
                            } else {
                                descendants.push((path, value));
                            }
                            Ok(())
                        };
                        match value {
                            Value::Array(values) => {
                                for (index, value) in values.iter().enumerate() {
                                    visit(None, index, value)?;
                                }
                            }
                            Value::Object(values) => {
                                for (key, value) in values {
                                    visit(Some(key), 0, value)?;
                                }
                            }
                            _ => {}
                        }
                        containers.extend(descendants.into_iter().rev());
                    }
                }
            }
        }
        values = next;
    }
    Ok(values)
}

#[test]
fn read_selection_preserves_original_nodes_order_types_and_rendering() -> io::Result<()> {
    let input = serde_json::to_vec(&serde_json::json!({
        "": [{"a/b~雪": 3}, {"a/b~雪": 7}],
        "rows": [
            {"n": 0.3, "a": [0.3, 0.1], "tag": "a"},
            {"n": 0.1, "a": [0.1, 0.3], "tag": "b"},
            {"n": -1, "a": [1.5, 2.5], "tag": "a", "nested": {"n": 9}}
        ],
        "numbers": (0..=105).collect::<Vec<_>>(),
        "threshold": 0.2,
        "null": null
    }))?;
    let queries = [
        "$",
        ".",
        "$.missing",
        "$.*",
        "$..*",
        "$['']",
        "$[''][*]['a/b~雪']",
        "$.numbers[0,9,10,99,100,-1]",
        "$.numbers[10:20:2]",
        "$.numbers[::-7]",
        "$['rows','rows'][0,0].a[*]",
        "$.rows[?@.n > 0].a",
        "$..[?@.n >= 0].n",
        "$.rows[?@.a[0] >= $.threshold].n",
        "$.numbers[?@ > 99]",
        "$.rows[?@.tag == 'a'].n",
        "$..n",
        ".rows[0].a[0]",
        "rows[0].a[0]",
        "$.null",
        "$.null.*",
    ];
    for hint in [None, Some(JsonFloatHint::Fp16), Some(JsonFloatHint::Fp32)] {
        let raw = typed::Document::parse(&input, hint)?.encode()?;
        let doc = typed::Document::stored(contents(&raw)?)?;
        let types = doc.types();
        for query in queries {
            let path = DocumentPath::parse(query.as_bytes())?;
            let old = original_located(&path, &doc.value, path.steps.len(), &types)?;
            let read = path.matches_typed(&doc.value, &types)?;
            assert_eq!(old.len(), read.len(), "{query}");
            for ((_, before), after) in old.iter().zip(&read) {
                assert!(std::ptr::eq(*before, *after), "{query}");
            }
            // The located mode is still used for mutation targets. Its pointers
            // must remain byte-for-byte equal to the independent old evaluator.
            let located = path.select_typed(&doc.value, path.steps.len(), &types)?;
            assert_eq!(located, old, "{query}");
            let expected = if path.modern() {
                to_bytes(
                    &old.iter()
                        .map(|(_, value)| typed::Rendered {
                            value,
                            types: &types,
                        })
                        .collect::<Vec<_>>(),
                )?
            } else {
                to_bytes(&typed::Rendered {
                    value: old.first().unwrap().1,
                    types: &types,
                })?
            };
            assert_eq!(
                render_paths(
                    Some(&raw),
                    &[path],
                    MissingPath::Error,
                    MAX_JSON_BYTES,
                    [b""; 3]
                )?,
                Some(expected),
                "{query}"
            );
        }
        let computed = DocumentPath::parse(b"$.numbers.sum()")?;
        let old =
            original_located(&computed, &doc.value, computed.steps.len(), &types).unwrap_err();
        let read = computed.matches_typed(&doc.value, &types).unwrap_err();
        assert_eq!(old.kind(), read.kind());
        assert_eq!(old.to_string(), read.to_string());
    }
    Ok(())
}

#[test]
fn read_selection_pointer_accounting_matches_original_at_budget_boundary() -> io::Result<()> {
    let doc = serde_json::json!({
        "": [{"a/b~雪": 1}],
        "numbers": (0..=100).collect::<Vec<_>>()
    });
    let query = JsonPath::parse("$..*").map_err(json_error)?;
    let found = query.query_located(&doc);
    for item in found.iter() {
        let suffix = item.location();
        for prefix in ["", "/parent", "/雪~0~1/"] {
            let expected = format!("{prefix}{}", suffix.to_json_pointer());
            let length = expected.len();
            for initial in [
                0,
                MAX_JSON_BYTES - length,
                MAX_JSON_BYTES - length + 1,
                usize::MAX,
            ] {
                let mut located_bytes = initial;
                let mut read_bytes = initial;
                let located = prefix.to_owned().step(suffix, &mut located_bytes);
                let read = prefix.len().step(suffix, &mut read_bytes);
                let expected_total = initial.saturating_add(length);
                assert_eq!(located_bytes, expected_total);
                assert_eq!(read_bytes, expected_total);
                if expected_total <= MAX_JSON_BYTES {
                    assert_eq!(located?, expected);
                    assert_eq!(read?, length);
                } else {
                    assert_eq!(
                        located.unwrap_err().to_string(),
                        "ERR JSON path result exceeds budget"
                    );
                    assert_eq!(
                        read.unwrap_err().to_string(),
                        "ERR JSON path result exceeds budget"
                    );
                }
            }
        }
    }
    for field in [None, Some(""), Some("a/b~雪"), Some("~0/~1/\\\"\n")] {
        for index in [0, 9, 10, 99, 100, 999, 1000, usize::MAX] {
            let prefix = "/parent~0~1/雪";
            let expected = match field {
                Some(field) => format!("{prefix}/{}", field.replace('~', "~0").replace('/', "~1")),
                None => format!("{prefix}/{index}"),
            };
            let length = expected.len();
            for initial in [
                0,
                MAX_JSON_BYTES - length,
                MAX_JSON_BYTES - length + 1,
                usize::MAX,
            ] {
                let mut located_bytes = initial;
                let mut read_bytes = initial;
                let located = prefix.to_owned().child(field, index, &mut located_bytes);
                let read = prefix.len().child(field, index, &mut read_bytes);
                let expected_total = initial.saturating_add(length);
                assert_eq!(located_bytes, expected_total);
                assert_eq!(read_bytes, expected_total);
                if expected_total <= MAX_JSON_BYTES {
                    assert_eq!(located?, expected);
                    assert_eq!(read?, length);
                } else {
                    assert_eq!(
                        located.unwrap_err().to_string(),
                        "ERR JSON path result exceeds budget"
                    );
                    assert_eq!(
                        read.unwrap_err().to_string(),
                        "ERR JSON path result exceeds budget"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn read_selection_keeps_actual_cumulative_path_limit() -> io::Result<()> {
    // A 64 KiB document and repeated wildcard selections exercise the actual
    // 64 MiB cumulative path limit without a million-node fixture. At the
    // boundary the original evaluator owns 64 MiB of pointers; the read mode
    // retains only their lengths. Both must accept/reject the same request.
    let count = 1024;
    let path = DocumentPath::parse(format!("$[{}]", vec!["*"; count].join(",")).as_bytes())?;
    for extra in [0, 1] {
        let field = "x".repeat(MAX_JSON_BYTES / count - 1 + extra);
        let mut object = serde_json::Map::new();
        object.insert(field, Value::Null);
        let doc = Value::Object(object);
        let old = original_located(&path, &doc, path.steps.len(), &HashMap::new());
        let read = path.matches(&doc);
        if extra == 0 {
            let old = old?;
            let read = read?;
            assert_eq!(old.len(), count);
            assert_eq!(read.len(), count);
            for ((_, before), after) in old.iter().zip(read) {
                assert!(std::ptr::eq(*before, after));
            }
        } else {
            assert_eq!(
                old.unwrap_err().to_string(),
                "ERR JSON path result exceeds budget"
            );
            assert_eq!(
                read.unwrap_err().to_string(),
                "ERR JSON path result exceeds budget"
            );
        }
    }
    Ok(())
}
