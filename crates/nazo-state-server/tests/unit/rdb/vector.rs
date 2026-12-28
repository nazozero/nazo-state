use super::*;
use crate::rdb::unsigned;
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
        save(&original, &mut serialized).unwrap();
        let mut input = &serialized[1..];
        assert_eq!(unsigned(&mut input).unwrap(), ID);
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
        assert_eq!(before.id, after.id);
    }
}

#[test]
fn imported_links_are_validated_then_discarded() {
    fn body(reverse: &[u64]) -> Vec<u8> {
        let mut out = Vec::new();
        for x in [2, 2, 4 << 8, 0] {
            put_unsigned(&mut out, x);
        }
        for (name, id, links) in [(b"z", 31, &[9_u64][..]), (b"a", 9, reverse)] {
            put_bytes(&mut out, name);
            put_bytes(&mut out, &[1.0f32, 0.].map(f32::to_le_bytes).concat());
            for x in [5 + links.len() as u64, id, 0, links.len() as u64, 8] {
                put_unsigned(&mut out, x);
            }
            for &link in links {
                put_unsigned(&mut out, link);
            }
            put_unsigned(&mut out, 1f32.to_bits() as u64);
        }
        len(&mut out, 0);
        out
    }
    for bad in [&[][..], &[9], &[31, 31], &[42]] {
        assert!(load(ID, &mut body(bad).as_slice(), &mut 10000).is_err());
    }
    let decoded = load(ID, &mut body(&[31]).as_slice(), &mut 10000).unwrap();
    let snapshot = VectorSnapshot::open(&decoded).unwrap();
    assert_eq!(snapshot.node(0).unwrap().id, 9);
    assert_eq!(snapshot.node(1).unwrap().id, 31);
    let store = ByteStore::new(1);
    store.insert(b"k", &decoded);
    let db = Native::new(&store);
    assert!(db.vrem(b"k", b"a").unwrap());
    assert_eq!(db.vsim(b"k", &[1., 0.], 1).unwrap()[0].0, b"z");
}
