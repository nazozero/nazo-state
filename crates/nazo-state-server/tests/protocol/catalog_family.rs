use super::{Directory, RespVersion, Server, hello, message};
use std::io::Write;

#[path = "../support/family_contract.rs"]
mod family_contract;

#[test]
fn family_arity_errors_transactions_and_catalog_keep_their_tcp_contract() {
    for mode in [None, Some("write"), Some("sync")] {
        let directory = Directory::new();
        let server = Server::start_mode(mode.map(|_| directory.0.as_path()), mode);
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut socket = server.connect();
            hello(&mut socket, version);
            family_contract::check(version, |arguments| {
                socket
                    .write_all(&family_contract::frame(arguments))
                    .unwrap();
                message(&mut socket, version)
            });
        }
    }
}

#[cfg(feature = "sentinel")]
#[test]
fn sentinel_keeps_its_catalog_and_rejects_data_families_before_execution() {
    use super::{Frame, Limits, decode};
    use serde_json::Value;
    use std::collections::BTreeMap;
    use std::ffi::OsStr;
    let catalog: BTreeMap<String, Vec<Value>> =
        serde_json::from_str(include_str!("../../src/sentinel/catalog.json")).unwrap();
    let expected_count = catalog.keys().filter(|name| !name.contains('|')).count();
    let expected_children = catalog
        .keys()
        .filter(|name| name.starts_with("sentinel|"))
        .map(String::as_bytes)
        .collect::<Vec<_>>();
    let directory = Directory::new();
    let path = directory.0.join("sentinel.json");
    let server = super::sentinel::configured_server(&[
        OsStr::new("--sentinel"),
        OsStr::new("--sentinel-config-file"),
        path.as_os_str(),
    ]);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let mut call = |arguments: &[&[u8]]| {
            socket
                .write_all(&family_contract::frame(arguments))
                .unwrap();
            message(&mut socket, version)
        };
        let count = call(&[b"COMMAND", b"COUNT"]);
        assert_eq!(count, format!(":{expected_count}\r\n").as_bytes());
        let info = call(&[b"COMMAND", b"INFO", b"SENTINEL"]);
        let (response, consumed) = decode(&info, version, Limits::default()).unwrap().unwrap();
        assert_eq!(consumed, info.len());
        let Frame::Array(rows) = response else {
            panic!("missing Sentinel INFO array")
        };
        assert_eq!(rows.len(), 1);
        let Frame::Array(fields) = &rows[0] else {
            panic!("missing Sentinel metadata")
        };
        assert_eq!(fields.len(), 10);
        assert_eq!(fields[0], Frame::Bulk(b"sentinel"));
        assert_eq!(
            fields[1],
            Frame::Integer(catalog["sentinel"][1].as_i64().unwrap())
        );
        let children = match &fields[9] {
            Frame::Array(children) | Frame::Set(children) => children,
            other => panic!("missing Sentinel child collection: {other:?}"),
        };
        let mut names = Vec::new();
        for child in children {
            let Frame::Array(row) = child else {
                panic!("child metadata must be an array")
            };
            assert_eq!(row.len(), 10);
            let Frame::Bulk(name) = row[0] else {
                panic!("child metadata name must be bulk")
            };
            let key = std::str::from_utf8(name).unwrap();
            assert_eq!(row[1], Frame::Integer(catalog[key][1].as_i64().unwrap()));
            names.push(name);
        }
        names.sort_unstable();
        assert_eq!(names, expected_children);
        let docs = call(&[b"COMMAND", b"DOCS", b"SENTINEL"]);
        // Build-time rendering must keep the runtime JSON field order, also
        // in Sentinel-only builds where preserve_order may be disabled.
        let reference: Value =
            serde_json::from_str(include_str!("../../src/sentinel/documentation.json")).unwrap();
        let expected = reference["sentinel"]
            .as_object()
            .unwrap()
            .keys()
            .map(|key| Frame::Bulk(key.as_bytes()))
            .collect::<Vec<_>>();
        let (reply, consumed) = decode(&docs, version, Limits::default()).unwrap().unwrap();
        assert_eq!(consumed, docs.len());
        let fields = match &reply {
            Frame::Array(rows) => &rows[1],
            Frame::Map(rows) => &rows[0].1,
            _ => panic!("missing Sentinel documentation"),
        };
        match fields {
            Frame::Array(values) => assert!(values.iter().step_by(2).eq(&expected)),
            Frame::Map(pairs) => assert!(pairs.iter().map(|(key, _)| key).eq(&expected)),
            _ => panic!("missing Sentinel documentation fields"),
        }

        assert_eq!(call(&[b"PING"]), b"+PONG\r\n");
        assert_eq!(call(&[b"COMMAND", b"COUNT"]), count);
        assert_eq!(call(&[b"COMMAND", b"INFO", b"SENTINEL"]), info);
        assert_eq!(call(&[b"COMMAND", b"DOCS", b"SENTINEL"]), docs);
    }
}
