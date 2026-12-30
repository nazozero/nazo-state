use crate::rdb::{load_module, unsigned};

pub(in crate::rdb) fn round_trip(
    native: &[u8],
    budget: usize,
    save: impl FnOnce(&[u8], &mut Vec<u8>) -> std::io::Result<()>,
) -> Vec<u8> {
    let mut encoded = Vec::new();
    save(native, &mut encoded).unwrap();
    assert_eq!(encoded[0], 7);
    let mut input = &encoded[1..];
    let id = unsigned(&mut input).unwrap();
    // Flipping the first bit above the version must select a different module.
    let mut wrong = input;
    let mut remaining = budget;
    assert!(load_module(id ^ (1 << 10), &mut wrong, &mut remaining).is_err());
    assert_eq!(remaining, budget);
    let mut short = input;
    assert!(load_module(id, &mut short, &mut (budget - 1)).is_err());
    let restored = load_module(id, &mut input, &mut remaining).unwrap();
    assert!(input.is_empty());
    assert_eq!(remaining, 0);
    restored
}
