//! Isolated layout experiments, not production engine implementations.
#![forbid(unsafe_code)]

mod pages;
mod rank;

pub use pages::{PageMap, WordPageMap};
pub use rank::RankMap;

/// SplitMix64 finalizer: an exact permutation, not an adversarial keyed hash.
/// Odd multiplication and triangular xor-shifts are invertible modulo 2^64.
#[inline]
pub fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Inverse used to generate exact adversarial homes and reconstruct key identity.
#[inline]
pub fn unmix(mut x: u64) -> u64 {
    x ^= (x >> 31) ^ (x >> 62);
    x = x.wrapping_mul(0x3196_42b2_d24d_8ec3);
    x ^= (x >> 27) ^ (x >> 54);
    x = x.wrapping_mul(0x96de_1b17_3f11_9089);
    x ^ (x >> 30) ^ (x >> 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permutation_is_exact_on_edges_and_generated_inputs() {
        for x in [0, 1, 2, 1 << 63, u64::MAX, u64::MAX - 1] {
            assert_eq!(unmix(mix(x)), x);
            assert_eq!(mix(unmix(x)), x);
        }
        for i in 0..100_000u64 {
            let x = i.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            assert_eq!(unmix(mix(x)), x);
        }
    }

    #[test]
    fn metadata_free_relocation_loses_origin_information() {
        let bits = 8;
        let residue = 19;
        let home_a = 6;
        let home_b = 7;
        let key_a = unmix((residue << bits) | home_a);
        let key_b = unmix((residue << bits) | home_b);
        assert_ne!(key_a, key_b);
        // If both are allowed in the same page without ownership metadata,
        // the stored/query residue is identical despite distinct exact keys.
        assert_eq!(mix(key_a) >> bits, mix(key_b) >> bits);
    }
}
