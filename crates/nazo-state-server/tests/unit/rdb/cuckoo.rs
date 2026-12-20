use super::*;
use crate::rdb::length;

#[test]
fn layered_fingerprints_survive_import_and_compaction() {
    let mut before = Cuckoo::new(4, 2, 20, 2).unwrap();
    for i in 0u64..60 {
        before.add(&i.to_le_bytes(), false).unwrap();
    }
    let native = Sketch::Cuckoo(before).encode().unwrap();
    let mut encoded = Vec::new();
    save(&native, &mut encoded).unwrap();
    let mut input = &encoded[1..];
    let id = length(&mut input).unwrap() as u64;
    let raw = load(id, &mut input, &mut (1 << 20)).unwrap();
    assert!(input.is_empty());
    assert_eq!(native, raw);
    let Sketch::Cuckoo(mut before) = Sketch::open(&native).unwrap() else {
        panic!()
    };
    let Sketch::Cuckoo(mut after) = Sketch::open(&raw).unwrap() else {
        panic!()
    };
    for i in 0u64..40 {
        assert_eq!(
            before.count(&i.to_le_bytes()),
            after.count(&i.to_le_bytes())
        );
        assert_eq!(
            before.delete(&i.to_le_bytes()),
            after.delete(&i.to_le_bytes())
        );
    }
    before.compact(true);
    after.compact(true);
    assert_eq!(
        Sketch::Cuckoo(before).encode().unwrap(),
        Sketch::Cuckoo(after).encode().unwrap()
    );
}
