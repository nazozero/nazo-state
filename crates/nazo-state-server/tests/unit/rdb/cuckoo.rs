use super::*;
use crate::rdb::module::sketch::round_trip;

#[test]
fn layered_fingerprints_survive_import_and_compaction() {
    let mut before = Cuckoo::new(4, 2, 20, 2).unwrap();
    for i in 0u64..60 {
        before.add(&i.to_le_bytes(), false).unwrap();
    }
    let budget = before
        .filters()
        .iter()
        .map(|f| std::mem::size_of::<Cow<'_, [u8]>>() + f.len())
        .sum();
    let native = Sketch::Cuckoo(before).encode().unwrap();
    let raw = round_trip(&native, budget, save);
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
