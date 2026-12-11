//! Shared contract oracle for the unchanged full Search filter compiler.
#[test]
fn search_schema_metadata_preserves_filter_deserialization_contract() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("reduced_search_fixture.json")).unwrap();
    let rows: Vec<(Vec<u8>, Vec<u8>)> = serde_json::from_value(fixture["rows"].clone()).unwrap();
    let raw = &rows.iter().find(|(key, _)| key == b"\xffFT").unwrap().1;
    let catalog: serde_json::Value = serde_json::from_slice(raw).unwrap();
    let mut schema = catalog[0][0][1].clone();
    let parsed: super::search::Schema = serde_json::from_value(schema.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), schema);
    schema["options"]["filter"] = serde_json::to_value(b"@a == 'oldtoken'".as_slice()).unwrap();
    let valid: super::search::Schema = serde_json::from_value(schema.clone()).unwrap();
    assert_eq!(
        valid.options.filter.as_ref().unwrap().source(),
        b"@a == 'oldtoken'"
    );
    assert_eq!(serde_json::to_value(valid).unwrap(), schema);
    schema["options"]["filter"] = serde_json::to_value(b"@a == (".as_slice()).unwrap();
    assert!(serde_json::from_value::<super::search::Schema>(schema).is_err());
}
