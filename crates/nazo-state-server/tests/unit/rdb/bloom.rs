use super::*;
use crate::rdb::module::sketch::round_trip;

#[test]
fn bloom_layer_budget_is_checked_before_reserving_storage() {
    let size = std::mem::size_of::<BloomFilter<'_>>();
    let mut budget = size - 1;
    let reserve =
        |n, budget: &mut usize| reserve_items::<BloomFilter<'_>>(n, budget, "Bloom filter");
    assert_eq!(
        reserve(1, &mut budget).err().unwrap(),
        "Bloom filter exceeds decode budget"
    );
    assert_eq!(
        reserve(usize::MAX, &mut budget).err().unwrap(),
        "Bloom filter size overflow"
    );
    assert_eq!(budget, size - 1);
    // A Vec cannot represent this many bytes, even though usize can.
    let count = isize::MAX as usize / size + 1;
    let mut budget = count * size;
    assert!(reserve(count, &mut budget).is_err());
    assert_eq!(budget, 0);
}

#[test]
fn layered_snapshot_retains_false_positives_and_continues_growing() {
    let mut before = Bloom::new(2, 0.04, 2, true).unwrap();
    for i in 0u64..40 {
        before.add(&i.to_le_bytes()).unwrap();
    }
    let budget = before
        .filters()
        .iter()
        .map(|f| std::mem::size_of::<BloomFilter<'_>>() + f.data.len())
        .sum();
    let native = Sketch::Bloom(before).encode().unwrap();
    let raw = round_trip(&native, budget, save);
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
