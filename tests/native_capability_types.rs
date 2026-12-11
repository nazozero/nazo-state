//! A capability controls algorithms, while the native format keeps its identity.
#[test]
fn module_type_identity_survives_reduced_builds() {
    for (tag, kind) in [
        (b'q', "trietype0"),
        (b'j', "ReJSON-RL"),
        (b't', "TSDB-TYPE"),
        (b'v', "vectorset"),
        (b'B', "MBbloom--"),
        (b'C', "MBbloomCF"),
        (b'M', "CMSk-TYPE"),
        (b'K', "TopK-TYPE"),
        (b'T', "TDIS-TYPE"),
    ] {
        let value = [0xff, tag, 0, 42, 255];
        assert_eq!(nazo_state::native::value_type(&value).unwrap(), kind);
        assert!(nazo_state::native::decode_string(&value).is_err());
    }
}

#[cfg(not(feature = "probabilistic"))]
#[test]
fn reduced_snapshot_reads_opaque_values_without_parsing_or_normalizing_them() {
    let store = nazo_state::ByteStore::new(4);
    let native = nazo_state::native::Native::new(&store);
    for value in [b"\xffT\x00\xff".as_slice(), b"\xffB\x00\xff", b"ordinary"] {
        store.put(b"value", value, None).unwrap();
        let snapshot = native
            .snapshot_read(b"value", |row| Ok(row.unwrap().to_vec()))
            .unwrap();
        assert_eq!(snapshot, value);
        assert_eq!(store.get_owned(b"value").unwrap(), value);
    }
    assert!(
        native
            .snapshot_read(b"missing", |row| Ok(row.is_none()))
            .unwrap()
    );
}
