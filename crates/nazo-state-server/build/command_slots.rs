//! Shared by the generator and byte lookup for power-of-two command tables.
#[inline]
pub(super) fn first(raw: impl Iterator<Item = u8>, capacity: usize) -> usize {
    let hash = raw.fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x100000001b3)
    });
    hash as usize & (capacity - 1)
}

#[inline]
pub(super) fn next(at: usize, capacity: usize) -> usize {
    (at + 1) & (capacity - 1)
}
