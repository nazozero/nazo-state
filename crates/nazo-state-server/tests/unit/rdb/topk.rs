use super::*;
use crate::rdb::length;

#[test]
fn full_binary_member_and_counter_state_survive_export() {
    let mut before = TopK::new(4, 32, 3, 1.).unwrap();
    before.add(b"a\0b", 7);
    before.add(b"", 0);
    before.add(b"zero", 0);
    let native = Sketch::TopK(before).encode().unwrap();
    let mut encoded = Vec::new();
    save(&native, &mut encoded).unwrap();
    let mut input = &encoded[1..];
    let id = length(&mut input).unwrap() as u64;
    let raw = load(id, &mut input, &mut (1 << 20)).unwrap();
    assert!(input.is_empty());
    let Sketch::TopK(before) = Sketch::open(&native).unwrap() else {
        panic!()
    };
    let Sketch::TopK(after) = Sketch::open(&raw).unwrap() else {
        panic!()
    };
    assert_eq!(before.counters(), after.counters());
    assert_eq!(before.list(), after.list());
    for item in [b"a\0b".as_slice(), b"", b"zero", b"missing"] {
        assert_eq!(before.contains(item), after.contains(item));
        assert_eq!(before.count(item), after.count(item));
    }
}
