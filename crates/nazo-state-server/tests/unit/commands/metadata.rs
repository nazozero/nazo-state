use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

#[path = "../../../build/command_source.rs"]
mod command_source;

fn validate_edited_family(edit: impl FnOnce(&mut [Value], &mut Vec<Value>)) {
    let mut catalog: BTreeMap<String, Vec<Value>> =
        serde_json::from_str(include_str!("../../../src/commands/catalog.json")).unwrap();
    let mut docs: BTreeMap<String, Value> =
        serde_json::from_str(include_str!("../../../src/commands/documentation.json")).unwrap();
    let children = docs.get_mut("bless").unwrap()["subcommands"]
        .as_array_mut()
        .unwrap();
    edit(catalog.get_mut("bless").unwrap(), children);
    command_source::validate(&catalog, &docs);
}

#[test]
#[should_panic(expected = "missing documented subcommands")]
fn missing_documented_child_is_rejected_before_filtering() {
    validate_edited_family(|_, children| {
        children.pop().unwrap();
    });
}

#[test]
#[should_panic(expected = "duplicate documented subcommand")]
fn repeated_documented_child_is_rejected_case_insensitively() {
    validate_edited_family(|_, children| {
        children.push(Value::String(
            children[0].as_str().unwrap().to_ascii_uppercase(),
        ));
    });
}

#[test]
#[should_panic(expected = "embedded INFO")]
fn embedded_child_cannot_disagree_with_the_standalone_row() {
    validate_edited_family(|row, _| row[9][0][1] = Value::from(999));
}

#[test]
fn compact_metadata_preserves_compiled_catalogs() {
    for (all, slots, maximum, source) in [
        (
            COMMANDS,
            COMMANDS_SLOTS,
            COMMANDS_MAX,
            include_str!(concat!(env!("OUT_DIR"), "/command_catalog.json")),
        ),
        #[cfg(feature = "sentinel")]
        (
            SENTINEL_COMMANDS,
            SENTINEL_COMMANDS_SLOTS,
            SENTINEL_COMMANDS_MAX,
            include_str!("../../../src/sentinel/catalog.json"),
        ),
    ] {
        let catalog: BTreeMap<String, Vec<Value>> = serde_json::from_str(source).unwrap();
        assert_eq!(all.len(), catalog.len());
        for (index, (metadata, (name, row))) in all.iter().zip(&catalog).enumerate() {
            assert_eq!(metadata.lookup, name);
            assert_eq!(metadata.display, row[0].as_str().unwrap());
            assert_eq!(metadata.arity, row[1].as_i64().unwrap());
            let flags = row[2].as_array().unwrap();
            let has = |flag: &str| flags.iter().any(|value| value == flag);
            let detail = metadata.details();
            assert_eq!(row[2], serde_json::json!(detail.flags()));
            assert_eq!(row[6], serde_json::json!(detail.categories()));
            assert_eq!(row[7], serde_json::json!(detail.tips()));
            assert_eq!(&row[8], detail.specs());
            for (n, pos) in detail.positions.iter().enumerate() {
                assert_eq!(row[n + 3], *pos);
            }
            let prefix = format!("{name}|");
            assert!(
                all[detail.children()].iter().map(|v| v.lookup).eq(catalog
                    .keys()
                    .filter(|key| key.starts_with(&prefix))
                    .map(String::as_str))
            );
            assert_eq!(metadata.skip_slowlog, has("skip_slowlog"));
            assert_eq!(metadata.writes, has("write") || has("may_replicate"));
            assert_eq!(metadata.deny_oom, has("denyoom"));
            assert_eq!(metadata.allow_busy, has("allow_busy"));
            assert_eq!(metadata.no_auth, has("no_auth"));
            assert_eq!(metadata.no_script, has("noscript"));
            assert_eq!(
                metadata.family,
                catalog
                    .keys()
                    .any(|other| other.starts_with(&format!("{name}|"))),
            );
            let mixed: Vec<_> = name
                .bytes()
                .enumerate()
                .map(|(i, b)| {
                    if i % 2 == 0 {
                        b.to_ascii_uppercase()
                    } else {
                        b
                    }
                })
                .collect();
            for word in [
                name.as_bytes(),
                name.to_ascii_uppercase().as_bytes(),
                mixed.as_slice(),
            ] {
                let (id, found) =
                    find_in(all, slots, maximum, word.iter().copied(), word.len()).unwrap();
                assert_eq!((usize::from(id), found.lookup), (index, name.as_str()));
            }
            // Appending any byte must not alias an existing identity,
            // including collisions inside the same probe chain.
            let unknown = format!("{name}\0");
            assert!(find_in(all, slots, maximum, unknown.bytes(), unknown.len()).is_none());
        }
    }
}

#[test]
fn documented_children_keep_mode_specific_order_after_filtering() {
    use crate::resp_codec::{Frame, Limits, RespVersion, decode};

    fn pairs<'a>(value: &'a Frame<'a>) -> Vec<(&'a Frame<'a>, &'a Frame<'a>)> {
        match value {
            Frame::Map(rows) => rows.iter().map(|(key, value)| (key, value)).collect(),
            Frame::Array(rows) => {
                let (pairs, tail) = rows.as_chunks::<2>();
                assert!(tail.is_empty());
                pairs.iter().map(|[key, value]| (key, value)).collect()
            }
            other => panic!("expected a documentation map, got {other:?}"),
        }
    }

    assert!(COMMANDS.iter().any(|row| row.lookup == "client|no-touch"));
    #[cfg(feature = "sentinel")]
    assert!(
        !SENTINEL_COMMANDS
            .iter()
            .any(|row| row.lookup == "client|no-touch")
    );

    for (all, source) in [
        (
            COMMANDS,
            include_str!("../../../src/commands/documentation.json"),
        ),
        #[cfg(feature = "sentinel")]
        (
            SENTINEL_COMMANDS,
            include_str!("../../../src/sentinel/documentation.json"),
        ),
    ] {
        let docs: BTreeMap<String, Value> = serde_json::from_str(source).unwrap();
        for command in all {
            let Some(order) = docs[command.lookup].get("subcommands") else {
                continue;
            };
            let registered = &all[command.details().children()];
            let expected: Vec<_> = order
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|name| {
                    let name = name.as_str().unwrap();
                    registered
                        .iter()
                        .find(|row| row.lookup.eq_ignore_ascii_case(name))
                        .map(|row| Frame::Bulk(row.display.as_bytes()))
                })
                .collect();
            assert_eq!(expected.len(), registered.len(), "{}", command.lookup);
            for version in [RespVersion::Resp2, RespVersion::Resp3] {
                let mut bytes = Vec::new();
                command.document(&mut bytes, version == RespVersion::Resp3);
                let (doc, used) = decode(&bytes, version, Limits::default()).unwrap().unwrap();
                assert_eq!(used, bytes.len());
                let (_, children) = pairs(&doc)
                    .into_iter()
                    .find(|(name, _)| **name == Frame::Bulk(b"subcommands"))
                    .unwrap();
                let names = pairs(children).into_iter().map(|(key, _)| key);
                assert!(names.eq(&expected), "{} {version:?}", command.lookup);
            }
        }
    }
}

#[test]
fn ordinary_arguments_are_never_subcommands() {
    let (_, get) = named(b"gEt").unwrap();
    assert!(!get.family);
    assert!(child(get, &vec![b'x'; 1024 * 1024]).is_none());
    assert!(named(&[0xff, b'a']).is_none());
    assert!(named(&[b'X'; 1024]).is_none());
    let (_, config) = named(b"CoNfIg").unwrap();
    assert!(child(config, b"unknown").is_none());
    assert!(child(config, b"\xff").is_none());
    assert_eq!(child(config, b"GeT").unwrap().1.lookup, "config|get");
    assert_eq!(child(config, b"SeT").unwrap().1.lookup, "config|set");
}

#[test]
fn subcommands_round_trip_to_the_registered_slot() {
    for (id, entry) in names().iter().enumerate() {
        if let Some((verb, sub)) = entry.lookup.split_once('|') {
            let (_, family) = named(verb.as_bytes()).unwrap();
            assert_eq!(
                child(family, sub.to_ascii_uppercase().as_bytes())
                    .unwrap()
                    .0,
                u16::try_from(id).unwrap()
            );
        }
    }
}

#[test]
fn fast_commands_use_catalog_identities_and_admission() {
    for (slot, &id) in crate::engine::FAST_CMD_IDS.iter().enumerate() {
        let row = &COMMANDS[usize::from(id)];
        let command = crate::engine::fast_cmd(row.lookup.as_bytes()).unwrap();
        assert_eq!(command.slot(), slot);
        assert_eq!(command.id(), id);
        assert_eq!(command.is_write(), row.writes);
        assert_eq!(command.deny_oom(), row.deny_oom);
    }
}
