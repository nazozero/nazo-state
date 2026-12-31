use super::*;
use crate::rdb::module::sketch::round_trip;

#[test]
fn full_binary_member_and_counter_state_survive_export() {
    let mut before = TopK::new(4, 32, 3, 1.).unwrap();
    before.add(b"a\0b", 7);
    before.add(b"", 0);
    before.add(b"zero", 0);
    let budget = before.counters().len()
        + before
            .members()
            .iter()
            .map(|m| {
                24 + std::mem::size_of::<TopKMember<'_>>()
                    + m.item.as_ref().map_or(0, |item| item.len())
                    + 1
            })
            .sum::<usize>();
    let native = Sketch::TopK(before).encode().unwrap();
    let raw = round_trip(&native, budget, save);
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
