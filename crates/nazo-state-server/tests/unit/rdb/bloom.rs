use super::*;
use crate::rdb::length;

#[test]
fn layered_snapshot_retains_false_positives_and_continues_growing() {
    let mut before = Bloom::new(2, 0.04, 2, true).unwrap();
    for i in 0u64..40 {
        before.add(&i.to_le_bytes()).unwrap();
    }
    let native = Sketch::Bloom(before).encode().unwrap();
    let mut encoded = Vec::new();
    save(&native, &mut encoded).unwrap();
    let mut input = &encoded[1..];
    let id = length(&mut input).unwrap() as u64;
    let raw = load(id, &mut input, &mut (1 << 20)).unwrap();
    assert!(input.is_empty());
    assert_eq!(native, raw);
    let Sketch::Bloom(mut before) = Sketch::open(&native).unwrap() else {
        panic!()
    };
    let Sketch::Bloom(mut after) = Sketch::open(&raw).unwrap() else {
        panic!()
    };
    for i in 0u64..200 {
        assert_eq!(
            before.contains(&i.to_le_bytes()),
            after.contains(&i.to_le_bytes())
        );
        assert_eq!(
            before.add(&i.to_le_bytes()).unwrap(),
            after.add(&i.to_le_bytes()).unwrap()
        );
    }
    assert_eq!(before.dump(0), after.dump(0));
    assert_eq!(
        Sketch::Bloom(before).encode().unwrap(),
        Sketch::Bloom(after).encode().unwrap()
    );
}
