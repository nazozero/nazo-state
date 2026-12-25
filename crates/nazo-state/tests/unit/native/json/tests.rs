use super::*;
use crate::{ByteStore, native::Native};

fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text.as_bytes()).unwrap()
}

#[test]
fn diagnostic_size_counts_the_stored_encoding_including_typed_metadata() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    for hint in [None, Some(JsonFloatHint::Fp16), Some(JsonFloatHint::Fp32)] {
        for value in [
            b"null".as_slice(),
            b"42",
            b"[]",
            b"[1,2,300]",
            br#"{"a/b":[0.3,0.1],"~":[1,2],"nested":[[1],null,[]]}"#,
        ] {
            db.json_set_with_hint(b"doc", &path("$"), value, JsonSetMode::Set, hint)?;
            let stored = store.read(b"doc", |bytes| bytes.unwrap().len());
            db.json_selections(b"doc", &[b"$"], |selected| {
                let selected = &selected.unwrap().1[0][0];
                assert_eq!(selected.storage_size()?, stored);
                assert_eq!(selected.storage_size_with_limit(stored)?, stored);
                assert!(selected.storage_size_with_limit(stored - 1).is_err());
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn computed_reads_preserve_types_and_reject_addressable_mutations() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set_with_hint(
        b"doc",
        &path("$"),
        br#"{"a":[0.3,0.1],"obj":{"x":1,"y":2},"a+1":7,"$a":11}"#,
        JsonSetMode::Set,
        Some(JsonFloatHint::Fp16),
    )?;
    #[cfg(feature = "key-watch")]
    let watch = store.watch_keys(&[b"doc"])?;
    for (query, expected) in [
        ("$.a.first()", "[0.300048828125]"),
        ("$.a.value()", "[[0.3,0.1]]"),
        ("$.a.sum()", "[0.4000244140625]"),
        ("$.a.append(0).sum()", "[0.4000244140625]"),
        ("$.a[0] + 1", "[1.300048828125]"),
        ("$.obj.keys().append('z')", r#"["x","y","z"]"#),
        ("$.a / 0", "[]"),
        ("$.a+1", "[7]"),
        ("$a", "11"),
    ] {
        assert_eq!(text(&db, query)?, expected, "{query}");
    }
    #[cfg(feature = "key-watch")]
    assert!(watch[0].unchanged_at(std::time::Instant::now()));
    let before = store.read(b"doc", |value| value.unwrap().to_vec());
    let query = path("$.a.sum()");
    assert_eq!(
        db.json_set(b"doc", &query, b"5", JsonSetMode::Set)
            .unwrap_err()
            .to_string(),
        projection::READ_ONLY
    );
    #[cfg(feature = "key-watch")]
    assert!(!watch[0].unchanged_at(std::time::Instant::now()));
    assert_eq!(store.read(b"doc", |value| value.unwrap().to_vec()), before);
    assert_eq!(db.json_get_paths_raw(b"missing", &[b"$.a +"])?, None);
    assert!(db.json_get_paths_raw(b"doc", &[b"$.a +"]).is_err());
    Ok(())
}

#[test]
fn reply_formats_share_one_snapshot_and_preserve_popped_array_precision() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    for shallow in [false, true] {
        db.json_set_with_hint(
            b"doc",
            &path("$"),
            b"[[0.3,0.1]]",
            JsonSetMode::Set,
            Some(JsonFloatHint::Fp16),
        )?;
        db.json_selections(b"doc", &[b"$[0]", b"$[0][0]"], |selected| {
            let (_, values) = selected.unwrap();
            assert_eq!(values[0][0].render(b" ", b"\n", b"")?, b"[\n 0.3,\n 0.1\n]");
            let mut rendered = Vec::new();
            values[0][0].write_formatted(&mut rendered, b" ", b"\n", b"")?;
            assert_eq!(rendered, b"[\n 0.3,\n 0.1\n]");
            let mut fixed = [0u8; 5];
            assert!(
                values[0][0]
                    .write_formatted(&mut fixed[..], b" ", b"\n", b"")
                    .is_err()
            );
            assert_eq!(values[1][0].as_f64(), Some(0.300048828125));
            Ok(())
        })?;
        let edit = if shallow {
            JsonEdit::PopShallow(0)
        } else {
            JsonEdit::PopExpanded(0)
        };
        let popped = db.json_edit(b"doc", &path("$"), &edit)?;
        if shallow {
            assert_eq!(popped, vec![Some(Value::String("[0.3,0.1]".into()))]);
        } else {
            assert_eq!(
                popped,
                vec![Some(serde_json::json!([0.300048828125, 0.0999755859375]))]
            );
        }
        assert_eq!(text(&db, "$")?, "[[]]");
    }
    #[cfg(feature = "key-watch")]
    {
        let watch = store.watch_keys(&[b"doc"])?;
        let error = db
            .json_edit_resolved(b"doc", || Err(invalid("format validation")))
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "format validation");
        assert!(!watch[0].unchanged_at(std::time::Instant::now()));
        assert_eq!(text(&db, "$")?, "[[]]");
    }
    Ok(())
}

#[test]
fn expression_filters_share_typed_reads_and_atomic_mutation_targets() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set_with_hint(
        b"doc",
        &path("$"),
        br#"{"limit":2,"rows":[{"n":1,"a":[0.3,0.1]},{"n":3,"a":[0.1,0.3]},{"n":5,"a":[]}]}"#,
        JsonSetMode::Set,
        Some(JsonFloatHint::Fp16),
    )?;
    for (query, expected) in [
        ("$.rows[?@.n + 1 >= 4].n", "[3,5]"),
        ("$.rows[ ? @.n > $.limit ].n", "[3,5]"),
        ("$.rows[?@.a.first() > 0.3].n", "[1]"),
        ("$.rows[?@.a.append(0).first() > 0.3].n", "[]"),
        ("$.rows[?@.a.append(@.a).last() == [0.3,0.1]].n", "[1]"),
        ("$.rows[?@.a[?@ > $.limit]].n", "[]"),
        ("$.rows[?!(@.n == 1 || @.n == 5)].n", "[3]"),
    ] {
        assert_eq!(text(&db, query)?, expected, "{query}");
    }
    let syntax = DocumentPath::parse(b"$.rows[?value(@.a.append(0)) == 1].n")
        .err()
        .unwrap();
    assert_eq!(
        syntax.to_string(),
        "Error occurred at position 18, Error at position 18: expected one of the following: '*', unexpected tokens found: function_name"
    );
    let filtered = path("$.rows[?@.n > $.limit].n");
    assert_eq!(
        db.json_edit(b"doc", &filtered, &JsonEdit::Add(2.into()))?,
        vec![Some(Value::from(5)), Some(Value::from(7))]
    );
    assert_eq!(text(&db, "$.rows[*].n")?, "[1,5,7]");
    db.json_set(b"doc", &path("$.limit"), b"6", JsonSetMode::Set)?;
    // A later invocation cannot reuse the previous read's cached root operand.
    assert_eq!(text(&db, "$.rows[?@.n > $.limit].n")?, "[7]");
    assert_eq!(db.json_del(b"doc", &path("$.rows[?@.n < $.limit]"))?, 2);
    assert_eq!(text(&db, "$.rows[*].n")?, "[7]");
    Ok(())
}

#[test]
fn computed_numeric_folds_and_structured_sets_keep_observable_types() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    for (values, sum, first) in [
        ("[-0.0]", "[-0.0]", "[-0.0]"),
        ("[-0.0,-0.0]", "[-0.0]", "[-0.0]"),
        ("[0.0,-0.0]", "[0.0]", "[0.0]"),
        ("[-0.0,0.0]", "[0.0]", "[-0.0]"),
    ] {
        db.json_set(b"doc", &path("$"), values.as_bytes(), JsonSetMode::Set)?;
        for query in ["$.sum()", "$.avg()"] {
            assert_eq!(text(&db, query)?, sum);
        }
        for query in ["$.min()", "$.max()"] {
            assert_eq!(text(&db, query)?, first);
        }
    }
    for (query, expected) in [
        ("subsetof([1],[1.0])", "[true]"),
        ("subsetof([[1]],[[1.0]])", "[false]"),
        ("noneof([[1]],[[1.0]])", "[true]"),
        (r#"subsetof([{"a":1}],[{"a":1.0}])"#, "[false]"),
    ] {
        assert_eq!(text(&db, query)?, expected);
    }
    Ok(())
}

fn text<B: NativeBackend>(db: &Native<B>, selected: &str) -> io::Result<String> {
    Ok(String::from_utf8(db.json_get_paths(b"doc", &[path(selected)])?.unwrap()).unwrap())
}

#[test]
fn typed_arrays_keep_distinct_display_elements_and_arithmetic() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set_with_hint(
        b"doc",
        &path("$"),
        b"[0.3,0.1,1.0]",
        JsonSetMode::Set,
        Some(JsonFloatHint::Fp16),
    )?;
    assert_eq!(
        db.json_read(b"doc", |raw| raw.unwrap().to_vec())?,
        b"[0.3,0.1,1.0]"
    );
    assert_eq!(text(&db, "$[0]")?, "[0.300048828125]");
    assert_eq!(text(&db, "$[*]")?, "[0.300048828125,0.0999755859375,1.0]");
    let delta = JsonEdit::Add(serde_json::Number::from_f64(0.0001).unwrap());
    assert_eq!(
        db.json_edit(b"doc", &path("$[0]"), &delta)?,
        vec![Some(Value::from(0.300048828125))]
    );
    assert_eq!(text(&db, "$")?, "[[0.3,0.1,1.0]]");
    assert_eq!(
        db.json_edit(b"doc", &path("$[0]"), &JsonEdit::Clear)
            .unwrap_err()
            .to_string(),
        "ERR bad object type"
    );
    db.json_set(b"doc", &path("$[1]"), b"0.123456789", JsonSetMode::Set)?;
    assert_eq!(text(&db, "$")?, "[[0.300048828125,0.123456789,1.0]]");
    // Default arrays also infer an exact narrow type; adding a decimal that
    // cannot be stored exactly is rounded by arithmetic, not by JSON.SET.
    db.json_set(b"doc", &path("$"), b"[1.5,2.5]", JsonSetMode::Set)?;
    assert_eq!(
        db.json_edit(b"doc", &path("$[0]"), &delta)?,
        vec![Some(Value::from(1.5))]
    );
    db.json_set(b"doc", &path("$[0]"), b"2", JsonSetMode::Set)?;
    assert_eq!(text(&db, "$")?, "[[2,2.5]]");
    Ok(())
}

#[test]
fn typed_metadata_follows_array_edits_and_atomic_mset() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set_with_hint(
        b"doc",
        &path("$"),
        br#"{"a/b":[[0.3,0.1],[0.7,0.2]],"keep":[0.1],"tail":0}"#,
        JsonSetMode::Set,
        Some(JsonFloatHint::Fp16),
    )?;
    assert_eq!(db.json_del(b"doc", &path("$['a/b'][0]"))?, 1);
    assert_eq!(text(&db, "$['a/b'][0][0]")?, "[0.7001953125]");
    db.json_edit(
        b"doc",
        &path("$['a/b']"),
        &JsonEdit::Insert(0, vec![serde_json::json!([1.5, 2.5])]),
    )?;
    assert_eq!(text(&db, "$['a/b'][1][0]")?, "[0.7001953125]");
    let delta = JsonEdit::Add(serde_json::Number::from_f64(0.0001).unwrap());
    assert_eq!(
        db.json_edit(b"doc", &path("$['a/b'][0][0]"), &delta)?,
        vec![Some(Value::from(1.5))]
    );
    let ops = [(0, path("$.tail"), b"4".as_slice())];
    assert!(store.transaction_edits(&[b"doc"], |entries| json_mset_changes(entries, &ops))?);
    assert_eq!(text(&db, "$.keep[0]")?, "[0.0999755859375]");
    let before = store.get_owned(b"doc").unwrap();
    let invalid = [
        (0, path("$.tail"), b"5".as_slice()),
        (0, path("$.keep[99]"), b"6"),
    ];
    assert!(
        store
            .transaction_edits(&[b"doc"], |entries| json_mset_changes(entries, &invalid))
            .is_err()
    );
    assert_eq!(store.get_owned(b"doc").unwrap(), before);
    // Removing the last value empties the root document and removes the key.
    db.json_set(b"doc", &path("$"), b"[1.5]", JsonSetMode::Set)?;
    assert_eq!(db.json_del(b"doc", &path("$[0]"))?, 1);
    assert!(db.json_read(b"doc", |raw| raw.is_none())?);
    Ok(())
}

#[test]
fn serialized_numbers_do_not_round_again_on_path_reads_or_edits() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set(b"doc", &path("$"),
        br#"{"n":9.576147187782598e-197,"1e+3":"quote\"23","array":[9.576147187782598e-197,1e30],"zero":-0.0,"uint":18446744073709551615}"#,
        JsonSetMode::Set)?;
    for index in 0..4 {
        assert_eq!(text(&db, "$.n")?, "[9.576147187782599e-197]");
        assert_eq!(text(&db, "$.array[*]")?, "[9.576147187782599e-197,1e30]");
        assert_eq!(text(&db, "$.zero")?, "[-0.0]");
        assert_eq!(text(&db, "$.uint")?, "[18446744073709551615]");
        db.json_set(
            b"doc",
            &path("$.other"),
            index.to_string().as_bytes(),
            JsonSetMode::Set,
        )?;
    }
    let value = document(&store.get_owned(b"doc").unwrap())?;
    assert_eq!(value["1e+3"], "quote\"23");
    assert!(value["zero"].as_f64().unwrap().is_sign_negative());
    Ok(())
}

#[test]
fn bson_uses_the_first_field_and_keeps_failed_updates_atomic() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let encoded = ::bson::to_vec(&::bson::doc! {"first": [7,12], "ignored": "other"}).unwrap();
    db.json_set_with_options(
        b"doc",
        &path("$"),
        &encoded,
        JsonSetMode::Set,
        JsonFormat::Bson,
        Some(JsonFloatHint::Fp16),
    )?;
    assert_eq!(text(&db, "$[0]")?, "[7.0]");
    assert_eq!(
        db.json_edit(
            b"doc",
            &path("$[0]"),
            &JsonEdit::Add(serde_json::Number::from_f64(0.0001).unwrap())
        )?,
        vec![Some(Value::from(7.0))]
    );
    let before = store.get_owned(b"doc").unwrap();
    let error = db
        .json_set_with_options(
            b"doc",
            &path("$"),
            &encoded[..7],
            JsonSetMode::Nx,
            JsonFormat::Bson,
            None,
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "malformed value: \"document length incorrect\""
    );
    assert_eq!(store.get_owned(b"doc").unwrap(), before);
    let patch = ::bson::to_vec(&::bson::doc! {"first": {"merged": 7}}).unwrap();
    db.json_merge_with_format(b"doc", &path("$"), &patch, JsonFormat::Bson)?;
    assert_eq!(text(&db, "$")?, "[{\"merged\":7}]");
    Ok(())
}

#[cfg(feature = "key-watch")]
#[test]
fn write_open_observations_preserve_values_and_expirations() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set_with_hint(
        b"doc",
        &path("$"),
        b"[0.3,0.1]",
        JsonSetMode::Set,
        Some(JsonFloatHint::Fp16),
    )?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    store.native_expire(b"doc", Some(deadline))?;
    let before = store.get_owned(b"doc").unwrap();
    let mut watches = store.watch_keys(&[b"doc"])?;
    assert!(
        db.json_edit(b"doc", &path("$[0]"), &JsonEdit::Clear)
            .is_err()
    );
    assert_eq!(store.get_owned(b"doc").unwrap(), before);
    store.transaction_scope(|read| {
        assert!(!watches[0].unchanged_at(read.command_time()));
        assert_eq!(read.entry(b"doc").unwrap().expires_at, Some(deadline));
        Ok((Vec::new(), ()))
    })?;
    watches = store.watch_keys(&[b"doc"])?;
    assert!(!db.json_set(b"doc", &path("$"), b"0", JsonSetMode::Nx)?);
    store.transaction_scope(|read| {
        assert!(!watches[0].unchanged_at(read.command_time()));
        assert_eq!(read.entry(b"doc").unwrap().value, before);
        Ok((Vec::new(), ()))
    })?;
    // An absent key is still observable by WATCH on a failed module write-open.
    watches = store.watch_keys(&[b"missing"])?;
    assert!(
        db.json_set(b"missing", &path("$"), b"bad", JsonSetMode::Set)
            .is_err()
    );
    store.transaction_scope(|read| {
        assert!(!watches[0].unchanged_at(read.command_time()));
        assert!(read.entry(b"missing").is_none());
        Ok((Vec::new(), ()))
    })
}

#[cfg(feature = "key-watch")]
#[test]
fn failed_mset_only_invalidates_the_opened_prefix() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let keys: [&[u8]; 3] = [b"first", b"second", b"last"];
    for key in keys {
        db.json_set(key, &path("$"), b"[1,2]", JsonSetMode::Set)?;
    }
    let before = keys.map(|key| store.get_owned(key).unwrap());
    let watches = store.watch_keys(&keys)?;
    let ops: [(usize, &[u8], &[u8]); 3] = [(0, b"$", b"7"), (1, b"$", b"bad"), (2, b"$", b"8")];
    let result = store.transaction_edits(&keys, |entries| {
        Ok(json_mset_observed_changes(entries, &ops))
    })?;
    assert!(result.is_err());
    store.transaction_scope(|read| {
        for (index, key) in keys.iter().enumerate() {
            assert_eq!(read.entry(key).unwrap().value, before[index]);
            assert_eq!(watches[index].unchanged_at(read.command_time()), index == 2);
        }
        Ok((Vec::new(), ()))
    })
}

#[test]
fn unused_operands_are_not_parsed_before_selecting_a_typed_target() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.json_set(b"doc", &path("$"), br#"[1,"text",null]"#, JsonSetMode::Set)?;
    let unused = || -> io::Result<JsonEdit> { panic!("operand has no matching target") };
    assert_eq!(
        db.json_edit_deferred(b"doc", &path("$[1]"), Value::is_number, unused)?,
        vec![None]
    );
    assert_eq!(
        db.json_edit_deferred(b"doc", &path("$.absent"), Value::is_number, unused)?,
        Vec::new()
    );
    assert_eq!(
        db.json_edit_deferred(b"missing", &path("$"), Value::is_number, unused)
            .unwrap_err()
            .to_string(),
        "ERR could not perform this operation on a key that doesn't exist"
    );
    let parsed = std::cell::Cell::new(0);
    assert_eq!(
        db.json_edit_deferred(b"doc", &path("$[*]"), Value::is_number, || {
            parsed.set(parsed.get() + 1);
            Ok(JsonEdit::Add(1.into()))
        })?,
        vec![Some(Value::from(2)), None, None]
    );
    assert_eq!(parsed.get(), 1);
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn typed_json_keeps_precision_after_durable_reopen() -> io::Result<()> {
    let directory = std::env::temp_dir().join(format!(
        "nazo-json-typed-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let store = crate::PersistentStore::<true>::open_with_shards(&directory, 2)?;
        let db = Native::new(&store);
        db.json_set_with_hint(
            b"doc",
            &path("$"),
            b"[0.3,0.1]",
            JsonSetMode::Set,
            Some(JsonFloatHint::Fp32),
        )?;
    }
    {
        let store = crate::PersistentStore::<true>::open_with_shards(&directory, 2)?;
        let db = Native::new(&store);
        assert_eq!(text(&db, "$")?, "[[0.3,0.1]]");
        assert_eq!(text(&db, "$[0]")?, "[0.30000001192092896]");
        let output = db.json_edit(
            b"doc",
            &path("$[0]"),
            &JsonEdit::Add(serde_json::Number::from_f64(0.0001).unwrap()),
        )?;
        assert_eq!(output, vec![Some(Value::from(0.3000999987125397))]);
        assert_eq!(text(&db, "$")?, "[[0.3001,0.1]]");
    }
    std::fs::remove_dir_all(directory)
}

#[test]
fn cbor_export_preserves_exact_wire_and_applies_output_limit() -> io::Result<()> {
    let raw = json_from_document(b"[-1,1]")?;
    assert_eq!(json_to_cbor(&raw)?, [0xd8, 72, 0x42, 0xff, 1]);
    for raw in [
        json_from_document(b"null")?,
        json_from_document(b"-9223372036854775808")?,
        json_from_document(b"18446744073709551615")?,
        json_from_document(br#"{"a/b":[-1,2],"~":[1.5,0.3],"mixed":[true,null,{},"hello",[]]}"#)?,
        json_from_document(format!("[\"{}\",[-1,1,2,3]]", "x".repeat(1024)).as_bytes())?,
    ] {
        let expected = json_to_cbor(&raw)?;
        assert_eq!(json_to_cbor_bounded(&raw, Some(expected.len()))?, expected);
        assert!(json_to_cbor_bounded(&raw, Some(expected.len() - 1)).is_err());
        assert_eq!(json_to_cbor(&json_from_cbor(&expected)?)?, expected);
    }
    Ok(())
}
