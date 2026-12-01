// External consumer, linked to the independently built memory-only library.
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;
use nazo_state::Store;

#[derive(PartialEq, Eq)]
struct Key(u8);
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) { 0_u8.hash(state); }
}
struct Owner { payload: Box<[u8]> }
fn main() {
    let db = Store::<Key, Owner>::with_shards(0, 1);
    let keys = [Key(0), Key(1), Key(2), Key(3)];
    let payloads = [vec![7, 11], vec![13, 19]];
    let mut addresses = [None; 4];
    for (i, buf) in payloads.into_iter().enumerate() {
        let bytes = buf.into_boxed_slice();
        addresses[i] = Some(bytes.as_ptr());
        assert!(db.insert(Key(i as u8), Owner { payload: bytes }).is_none());
    }
    db.insert_until(Key(2), Owner {payload: vec![33].into_boxed_slice()}, Instant::now());
    let check = |indices: &[usize]| {
        let queries: Vec<_> = indices.iter().map(|&i| &keys[i]).collect();
        let calls = Cell::new(0);
        db.read_many_dyn(&queries, |found| {
            calls.set(calls.get() + 1);
            assert_eq!(found.len(), indices.len());
            for (&observed, &index) in found.iter().zip(indices) {
                assert_eq!(observed.map(|v| v.payload.as_ptr()), addresses[index]);
            }
        }).unwrap();
        assert_eq!(calls.get(), 1);
    };
    let mut tested = 0;
    for width in 0..=7 {
        for word in 0..4_usize.pow(width) {
            let indices: Vec<_> = (0..width).map(|i| (word >> (i * 2)) & 3).collect();
            check(&indices);
            tested += 1;
        }
    }
    let mut random: u64 = 0x704e_abcd_1122_3344;
    for width in 8..=64 {
        for _ in 0..32 {
            let mut indices = Vec::with_capacity(width);
            for _ in 0..width {
                random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
                indices.push((random >> 62) as usize);
            }
            check(&indices);
            tested += 1;
        }
    }
    assert!(db.read_many_dyn(&[&keys[0]; 65], |_| panic!("over-limit callback")).is_err());
    assert!(db.transaction::<2, ()>([Key(0), Key(0)], |_| panic!("duplicate callback")).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| {
        let _: Result<(), _> = db.transaction([Key(1), Key(0)], |_| panic!("controlled unwind"));
    })).is_err());
    assert_eq!(db.sweep(1).removed, 1);
    db.shrink_to_fit();
    check(&[0, 1, 2, 3]);
    for (id, expected) in addresses.iter().enumerate().take(2) {
        let owned = db.remove(&keys[id]).unwrap();
        assert_eq!(Some(owned.payload.as_ptr()), *expected);
    }
    assert_eq!(db.resident_len(), 0);
    println!("snapshot_vectors={tested} + 1 post-unwind/sweep/shrink; borrowed payload addresses matched; 65-input and duplicate-write callbacks skipped; owned buffers retrieved");
}
