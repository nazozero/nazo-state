//! Observable catalog contracts shared verbatim by the eager parent and lazy candidate.
use super::*;
use crate::{
    commands::Adapter,
    engine::{Memory, Persisted},
    resp::Args,
    resp_codec::{self, Frame, Limits, RespVersion},
    search::{config, cursor, run_in},
};
use nazo_state::{
    DurableStore, WriteStore,
    native::{
        DocumentPath, JsonSetMode, Native,
        search::{DocumentKind, Field, FieldKind},
    },
};
use std::sync::Mutex;

#[derive(Default)]
struct Runtime {
    state: State,
    cursors: Mutex<cursor::Cursors>,
    settings: Mutex<config::Settings>,
}
impl Runtime {
    fn ask(&mut self, db: &impl Engine, version: RespVersion, words: &[&[u8]]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        for word in words {
            let start = bytes.len();
            bytes.extend_from_slice(word);
            spans.push((start, bytes.len()));
        }
        let mut out = Vec::new();
        assert!(
            run_in(
                db,
                DatabaseId(0),
                Args::from_spans(&bytes, &spans),
                version,
                &mut self.state,
                &self.cursors,
                &mut out,
                None,
                &self.settings,
                None,
            )
            .unwrap()
        );
        out
    }
}

fn schema(name: &[u8], source: DocumentKind, prefix: &[u8], incarnation: u64) -> Schema {
    let (text, number) = match source {
        DocumentKind::Hash => (b"a".as_slice(), b"n".as_slice()),
        DocumentKind::Json => (b"$.a".as_slice(), b"$.n".as_slice()),
    };
    Schema {
        options: Default::default(),
        identity: name.to_vec(),
        incarnation,
        language: "english".into(),
        stopwords: vec![b"THE".to_vec(), b"and".to_vec()],
        models: BTreeMap::new(),
        synonyms: vec![(b"color".to_vec(), vec![b"red".to_vec(), b"rouge".to_vec()])],
        source,
        prefixes: vec![prefix.to_vec()],
        fields: vec![
            Field {
                options: Default::default(),
                source: text.to_vec(),
                name: b"a".to_vec(),
                kind: FieldKind::Text,
            },
            Field {
                options: Default::default(),
                source: number.to_vec(),
                name: b"n".to_vec(),
                kind: FieldKind::Numeric,
            },
        ],
    }
}

fn image(schemas: &[(Vec<u8>, Schema)], epoch: u64) -> Vec<u8> {
    serde_json::to_vec(&(
        schemas,
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, BTreeSet<Vec<u8>>)>::new(),
        epoch,
    ))
    .unwrap()
}

fn install(db: &impl Engine, schemas: &[(Vec<u8>, Schema)], epoch: u64) -> Vec<u8> {
    let image = image(schemas, epoch);
    db.command_scope(|read| {
        Ok((
            order::catalog_changes(read, Some(&image), db.search_indexing_options())?,
            (),
        ))
    })
    .unwrap();
    image
}

fn frame(bytes: &[u8], version: RespVersion) -> Frame<'_> {
    let (value, used) = resp_codec::decode(bytes, version, Limits::default())
        .unwrap()
        .unwrap();
    assert_eq!(used, bytes.len());
    value
}

fn key<'a>(value: &Frame<'a>) -> Option<&'a [u8]> {
    match value {
        Frame::Simple(value) | Frame::Bulk(value) => Some(value),
        _ => None,
    }
}

fn counter(bytes: &[u8], version: RespVersion, name: &[u8]) -> i64 {
    let value = frame(bytes, version);
    let selected = match &value {
        Frame::Array(values) => values
            .as_chunks::<2>()
            .0
            .iter()
            .find_map(|pair| (key(&pair[0]) == Some(name)).then_some(&pair[1])),
        Frame::Map(values) => values
            .iter()
            .find_map(|(field, value)| (key(field) == Some(name)).then_some(value)),
        _ => panic!("expected index information, got {value:?}"),
    };
    match selected {
        Some(Frame::Integer(value)) => *value,
        _ => panic!("missing integer field {name:?} in {value:?}"),
    }
}

fn list(bytes: &[u8], version: RespVersion) -> Vec<Vec<u8>> {
    match frame(bytes, version) {
        Frame::Array(values) | Frame::Set(values) => values
            .iter()
            .map(|value| key(value).unwrap().to_vec())
            .collect(),
        value => panic!("expected catalog list, got {value:?}"),
    }
}

fn mixed_metadata_contract(db: &impl Engine, version: RespVersion) {
    let schemas = vec![
        (
            b"hash".to_vec(),
            schema(b"hash", DocumentKind::Hash, b"h:", 1),
        ),
        (
            b"json".to_vec(),
            schema(b"json", DocumentKind::Json, b"j:", 2),
        ),
    ];
    install(db, &schemas, 11);
    let native = Native::new(Adapter(db));
    native.hset(b"h:one", b"a", b"red").unwrap();
    native.hset(b"h:one", b"n", b"1").unwrap();
    assert!(
        native
            .json_set(
                b"j:one",
                &DocumentPath::parse(b"$").unwrap(),
                br#"{"a":"rouge","n":2}"#,
                JsonSetMode::Set,
            )
            .unwrap()
    );
    let mut runtime = Runtime::default();
    assert_eq!(
        list(&runtime.ask(db, version, &[b"FT._LIST"]), version),
        vec![b"hash".to_vec(), b"json".to_vec()]
    );
    assert_eq!(
        runtime.ask(db, version, &[b"FT.ALIASADD", b"alias", b"hash"]),
        b"+OK\r\n"
    );
    assert_eq!(
        runtime.ask(db, version, &[b"FT.DICTADD", b"words", b"rouge"]),
        b":1\r\n"
    );
    assert_eq!(
        list(
            &runtime.ask(db, version, &[b"FT.ALIASLIST", b"hash"]),
            version
        ),
        vec![b"alias".to_vec()]
    );
    // Both descriptors must survive metadata-only edits before either runtime
    // index has been queried. In particular, JSON cannot disappear from save.
    let bytes = db.get(CATALOG, |raw| raw.unwrap().to_vec()).unwrap();
    let Stored(saved, aliases, dictionaries, epoch) = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().zip(&schemas).all(|(a, b)| a == b));
    assert_eq!(aliases, vec![(b"alias".to_vec(), b"hash".to_vec())]);
    assert_eq!(
        dictionaries,
        vec![(b"words".to_vec(), BTreeSet::from([b"rouge".to_vec()]))]
    );
    assert_eq!(epoch, 11);
    for (index, query) in [
        (b"hash".as_slice(), b"THE rouge".as_slice()),
        (b"json", b"THE red"),
    ] {
        let reply = runtime.ask(
            db,
            version,
            &[b"FT.SEARCH", index, query, b"LIMIT", b"0", b"0"],
        );
        let count = if version == RespVersion::Resp3 {
            counter(&reply, version, b"total_results")
        } else {
            match frame(&reply, version) {
                Frame::Array(values) => match values.first() {
                    Some(Frame::Integer(count)) => *count,
                    other => panic!("missing query count: {other:?}"),
                },
                other => panic!("expected search result: {other:?}"),
            }
        };
        assert_eq!(
            count, 1,
            "normalized stopword and synonym activation for {index:?}"
        );
    }
    let hash = runtime.ask(db, version, &[b"FT.INFO", b"hash"]);
    assert_eq!(counter(&hash, version, b"num_docs"), 1);
    // Initial admin use, metadata ALIASLIST, then INFO. Activating the index
    // must transfer the already observed count instead of resetting it.
    assert_eq!(counter(&hash, version, b"number_of_admin_ops"), 3);
    assert_eq!(counter(&hash, version, b"hash_indexing_failures"), 0);
    let json = runtime.ask(db, version, &[b"FT.INFO", b"json"]);
    assert_eq!(counter(&json, version, b"num_docs"), 1);
    assert_eq!(counter(&json, version, b"number_of_admin_ops"), 2);
    assert_eq!(counter(&json, version, b"hash_indexing_failures"), 0);
}

fn reopened_metadata(db: &impl Engine, version: RespVersion) {
    let mut runtime = Runtime::default();
    assert_eq!(
        list(&runtime.ask(db, version, &[b"FT._LIST"]), version),
        vec![b"hash".to_vec(), b"json".to_vec()]
    );
    assert_eq!(
        list(
            &runtime.ask(db, version, &[b"FT.ALIASLIST", b"hash"]),
            version
        ),
        vec![b"alias".to_vec()]
    );
    for index in [b"hash".as_slice(), b"json"] {
        let info = runtime.ask(db, version, &[b"FT.INFO", index]);
        assert_eq!(counter(&info, version, b"num_docs"), 1);
        assert_eq!(counter(&info, version, b"hash_indexing_failures"), 0);
    }
}

#[test]
fn catalog_descriptors_survive_mixed_cold_edits_activation_and_reopen() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = Memory::new(4);
        mixed_metadata_contract(&memory, version);
        reopened_metadata(&memory, version);
        let directory = std::env::temp_dir().join(format!(
            "nazo-catalog-descriptors-{}-{version:?}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        {
            let write = WriteStore::open_with_shards(directory.join("write"), 4).unwrap();
            mixed_metadata_contract(&Persisted::borrowed(&write), version);
            let sync = DurableStore::open_with_shards(directory.join("sync"), 4).unwrap();
            mixed_metadata_contract(&Persisted::borrowed(&sync), version);
        }
        {
            let write = WriteStore::open_with_shards(directory.join("write"), 4).unwrap();
            reopened_metadata(&Persisted::borrowed(&write), version);
            let sync = DurableStore::open_with_shards(directory.join("sync"), 4).unwrap();
            reopened_metadata(&Persisted::borrowed(&sync), version);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn catalog_invalid_replacements_preserve_live_state_and_failed_revisions() {
    let db = Memory::new(4);
    let mut json = schema(b"json", DocumentKind::Json, b"j:", 2);
    json.options.temporary_seconds = Some(600);
    let schemas = vec![
        (
            b"hash".to_vec(),
            schema(b"hash", DocumentKind::Hash, b"h:", 1),
        ),
        (b"json".to_vec(), json),
    ];
    let original = install(&db, &schemas, 17);
    let native = Native::new(Adapter(&db));
    native.hset(b"h:bad", b"a", b"red").unwrap();
    native.hset(b"h:bad", b"n", b"invalid number").unwrap();
    let mut runtime = Runtime::default();
    let version = RespVersion::Resp2;
    let initial = runtime.ask(&db, version, &[b"FT.INFO", b"hash"]);
    assert_eq!(counter(&initial, version, b"hash_indexing_failures"), 1);
    runtime.state.pending_scans.insert(b"pending".to_vec());
    let deadline = runtime.state.idle[b"json".as_slice()].deadline;
    let instance = runtime.state.instance(b"hash");
    for bad in [
        "duplicate-field",
        "language",
        "json-path",
        "duplicate-index",
    ] {
        let mut edited = schemas.clone();
        edited[0].1.fields.push(Field {
            options: Default::default(),
            source: b"tag".to_vec(),
            name: b"tag".to_vec(),
            kind: FieldKind::Tag(b','),
        });
        match bad {
            "duplicate-field" => edited[1].1.fields[1].name = b"a".to_vec(),
            "language" => edited[1].1.language = "not-a-language".into(),
            "json-path" => edited[1].1.fields[0].source = b"$[".to_vec(),
            "duplicate-index" => edited.push(edited[0].clone()),
            _ => unreachable!(),
        }
        let corrupt = image(&edited, 17);
        // Raw catalog replacement deliberately bypasses schema publication.
        // Reload must reject it before taking any of the previous live entries.
        db.put(CATALOG, &corrupt, None).unwrap();
        assert!(runtime.state.reload(&db).is_err(), "{bad}");
        assert_eq!(runtime.state.image.as_deref(), Some(original.as_slice()));
        assert_eq!(runtime.state.instance(b"hash"), instance);
        assert_eq!(runtime.state.idle[b"json".as_slice()].deadline, deadline);
        assert_eq!(
            runtime.state.pending_scans,
            BTreeSet::from([b"pending".to_vec()])
        );
        assert_eq!(runtime.state.indices.len(), 2);
        for (name, schema) in &schemas {
            assert!(runtime.state.indices[name].schema() == schema, "{bad}");
        }
        db.put(CATALOG, &original, None).unwrap();
        runtime.state.reload(&db).unwrap();
        let info = runtime.ask(&db, version, &[b"FT.INFO", b"hash"]);
        assert_eq!(
            counter(&info, version, b"hash_indexing_failures"),
            1,
            "{bad}"
        );
    }
}

#[test]
fn catalog_temporary_deadline_begins_at_reload_and_expires_unused_sources() {
    let db = Memory::new(4);
    let mut temporary = schema(b"temporary", DocumentKind::Hash, b"t:", 3);
    temporary.options.temporary_seconds = Some(600);
    let stable = schema(b"stable", DocumentKind::Hash, b"s:", 4);
    install(
        &db,
        &[
            (b"temporary".to_vec(), temporary),
            (b"stable".to_vec(), stable),
        ],
        23,
    );
    let native = Native::new(Adapter(&db));
    native.hset(b"t:one", b"a", b"red").unwrap();
    native.hset(b"s:one", b"a", b"red").unwrap();
    let mut runtime = Runtime::default();
    runtime.state.reload(&db).unwrap();
    let deadline = runtime.state.idle[b"temporary".as_slice()].deadline;
    assert!(deadline.is_some());
    assert_eq!(runtime.state.idle.len(), 1);
    runtime.ask(&db, RespVersion::Resp2, &[b"FT._LIST"]);
    assert_eq!(
        runtime.ask(
            &db,
            RespVersion::Resp2,
            &[b"FT.ALIASADD", b"alias", b"temporary"]
        ),
        b"+OK\r\n"
    );
    assert_eq!(
        runtime.state.idle[b"temporary".as_slice()].deadline,
        deadline
    );
    // Move only this test-owned deadline; no sleep or wall-clock race is needed.
    runtime
        .state
        .idle
        .get_mut(b"temporary".as_slice())
        .unwrap()
        .deadline = Some(Instant::now());
    runtime.state.expire(&db, None).unwrap();
    assert!(!runtime.state.indices.contains_key(b"temporary".as_slice()));
    assert!(!runtime.state.aliases.contains_key(b"alias".as_slice()));
    assert!(runtime.state.indices.contains_key(b"stable".as_slice()));
    assert!(db.get(b"t:one", |raw| raw.is_none()).unwrap());
    assert!(db.get(b"s:one", |raw| raw.is_some()).unwrap());
    let mut reopened = State::default();
    reopened.reload(&db).unwrap();
    assert_eq!(reopened.indices.len(), 1);
    assert!(reopened.indices.contains_key(b"stable".as_slice()));
    assert!(reopened.idle.is_empty());
}
