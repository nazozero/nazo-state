#[cfg(test)]
mod row_pool_capacity_test {
    use super::*;

    #[test]
    fn four_disjoint_peaks_leave_four_large_pools_after_explicit_shrink() {
        let hash = RandomState::new();
        let mut t = Compact::default();
        let keys_per_class = 4096;
        let mut survivors = Vec::new();
        for (class, length) in [16, 17, 25, 37].into_iter().enumerate() {
            let key = |n| ((class * keys_per_class + n) as u64).to_le_bytes();
            for i in 0..keys_per_class {
                let k = key(i);
                t.put(
                    &hash,
                    hash.hash_bytes(&k),
                    None,
                    &k,
                    &[99; 37][..length],
                    None,
                );
            }
            for i in 1..keys_per_class {
                let k = key(i);
                t.remove(t.find(hash.hash_bytes(&k), &k).unwrap());
            }
            survivors.push((key(0), length));
        }
        let capacities = t.pools.each_ref().map(|p| p.bytes.capacity());
        assert_eq!(t.len(), 4);
        assert_eq!(t.pools.each_ref().map(|p| p.live), [1; 4]);
        t.shrink_to_fit(&hash);
        assert_eq!(capacities, t.pools.each_ref().map(|p| p.bytes.capacity()));
        for (k, n) in survivors {
            assert_eq!(t.lookup(hash.hash_bytes(&k), &k).unwrap(), &[99; 37][..n]);
            t.remove(t.find(hash.hash_bytes(&k), &k).unwrap());
        }
        assert_eq!(t.pools.each_ref().map(|p| p.bytes.capacity()), [0; 4]);
        println!("retained_capacity_bytes={capacities:?}");
    }
}
