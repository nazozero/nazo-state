//! A capability controls algorithms, while the native format keeps its identity.
#[test]
fn module_type_identity_survives_reduced_builds() {
    for (tag, kind) in [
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
