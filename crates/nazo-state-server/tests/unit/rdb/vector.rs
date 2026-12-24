use super::*;
use crate::rdb::length;
use nazo_state::{
    ByteStore,
    native::{Native, VectorAdd},
};

#[test]
fn node_v0_import_preserves_payload_and_rejects_incomplete_objects() {
    for encoding in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        let store = ByteStore::new(1);
        let native = Native::new(&store);
        native
            .vadd_with(
                b"k",
                b"a",
                &[3.0, -4.0, 1.0],
                VectorAdd {
                    quantization: encoding,
                    attr: Some(b"{\"n\":1}"),
                    ..Default::default()
                },
            )
            .unwrap();
        let original = store.read(b"k", |raw| raw.unwrap().to_vec());
        let mut serialized = Vec::new();
        save(&original, &mut serialized, usize::MAX).unwrap();
        let mut input = &serialized[1..];
        assert_eq!(length(&mut input).unwrap() as u64, ID);
        let body = input;
        for end in 0..body.len() {
            assert!(load(ID, &mut &body[..end], &mut 10000).is_err());
        }
        let decoded = load(ID, &mut input, &mut 10000).unwrap();
        assert!(input.is_empty());
        let before = VectorSnapshot::open(&original).unwrap().node(0).unwrap();
        let after = VectorSnapshot::open(&decoded).unwrap().node(0).unwrap();
        assert_eq!(before.vector, after.vector);
        assert_eq!(before.norm.to_bits(), after.norm.to_bits());
        assert_eq!(before.range.to_bits(), after.range.to_bits());
        assert_eq!(before.attributes, after.attributes);
        assert_eq!(before.links, after.links);
    }
}

#[test]
fn implicit_projection_output_limit_precedes_matrix_allocation() {
    let store = ByteStore::new(1);
    let native = Native::new(&store);
    native
        .vadd_with(
            b"k",
            b"member",
            &vec![1.0; 1024],
            VectorAdd {
                reduce: Some(512),
                ..Default::default()
            },
        )
        .unwrap();
    let raw = store.read(b"k", |value| value.unwrap().to_vec());
    assert!(raw.len() < 1024 * 1024);
    assert!(
        VectorSnapshot::open(&raw)
            .unwrap()
            .config()
            .projection
            .is_none()
    );
    let mut limited = Vec::new();
    let error = save(&raw, &mut limited, 1024 * 1024).unwrap_err();
    assert!(error.to_string().contains("reply budget"));
    assert!(limited.capacity() < 1024);
    let mut ordinary = Vec::new();
    save(&raw, &mut ordinary, usize::MAX).unwrap();
    assert!(ordinary.len() > 2 * 1024 * 1024);
}
