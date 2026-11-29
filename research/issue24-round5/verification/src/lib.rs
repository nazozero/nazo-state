//! Minimal sequential native-value witness for the monotone TTL transfer.
//! Numeric deadline metadata is virtual; payloads are ordinary owned objects.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::hash::Hash;

struct Record<V> {
    cohort: usize,
    residual_deadline: i128,
    payload: Box<V>,
}

/// Fixed-cohort common shortening, arbitrary keys, native values, exact TTL.
/// Time advances monotonically. Offset increases are deliberately absent:
/// they require a different no-resurrection proof and are not implemented.
pub struct CohortTtl<K, V> {
    now: u64,
    offsets: Vec<i128>,
    records: HashMap<K, Record<V>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    TimeReversal,
    InvalidCohort,
    DeadlineOverflow,
}

impl<K: Eq + Hash, V> CohortTtl<K, V> {
    pub fn new(cohorts: usize) -> Self {
        Self {
            now: 0,
            offsets: vec![0; cohorts],
            records: HashMap::new(),
        }
    }

    pub fn advance_to(&mut self, now: u64) -> Result<(), Error> {
        if now < self.now {
            return Err(Error::TimeReversal);
        }
        self.now = now;
        Ok(())
    }

    pub fn insert(&mut self, key: K, value: V, cohort: usize, deadline: u64) -> Result<(), Error> {
        let offset = *self.offsets.get(cohort).ok_or(Error::InvalidCohort)?;
        let residual_deadline = i128::from(deadline)
            .checked_sub(offset)
            .ok_or(Error::DeadlineOverflow)?;
        self.records.insert(
            key,
            Record {
                cohort,
                residual_deadline,
                payload: Box::new(value),
            },
        );
        Ok(())
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        let record = self.records.get(key)?;
        // Offsets are nonpositive. Overflow here means a threshold exceeding
        // i128::MAX; every representable residual is then expired.
        let threshold = i128::from(self.now).checked_sub(self.offsets[record.cohort])?;
        (record.residual_deadline > threshold).then_some(record.payload.as_ref())
    }

    pub fn renew(&mut self, key: &K, deadline: u64) -> Result<bool, Error> {
        if self.get(key).is_none() {
            return Ok(false);
        }
        let record = self.records.get_mut(key).expect("live record exists");
        record.residual_deadline = i128::from(deadline)
            .checked_sub(self.offsets[record.cohort])
            .ok_or(Error::DeadlineOverflow)?;
        Ok(true)
    }

    /// One compact action on a cohort; no record is traversed or moved.
    pub fn shorten(&mut self, cohort: usize, delta: u64) -> Result<(), Error> {
        let offset = self.offsets.get_mut(cohort).ok_or(Error::InvalidCohort)?;
        *offset = offset
            .checked_sub(i128::from(delta))
            .ok_or(Error::DeadlineOverflow)?;
        Ok(())
    }

    /// Physical reclamation is explicit and charges the complete scan.
    pub fn sweep(&mut self) -> usize {
        let old = self.records.len();
        let now = self.now;
        let offsets = &self.offsets;
        self.records.retain(|_, r| {
            i128::from(now)
                .checked_sub(offsets[r.cohort])
                .is_some_and(|threshold| r.residual_deadline > threshold)
        });
        old - self.records.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    struct Native {
        id: u64,
        drops: Rc<Cell<usize>>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    #[test]
    fn native_identity_expiry_boundary_and_no_resurrection() {
        let drops = Rc::new(Cell::new(0));
        let mut store = CohortTtl::new(2);
        let key = "native-key".to_owned();
        store
            .insert(
                key.clone(),
                Native {
                    id: 7,
                    drops: drops.clone(),
                },
                0,
                10,
            )
            .unwrap();
        let address = store.get(&key).unwrap() as *const Native;
        for i in 0..96 {
            store
                .insert(
                    format!("extra-{i}"),
                    Native {
                        id: i,
                        drops: drops.clone(),
                    },
                    1,
                    1000,
                )
                .unwrap();
        }
        store.shorten(0, 3).unwrap();
        store.advance_to(6).unwrap();
        assert_eq!(store.get(&key).unwrap().id, 7);
        assert_eq!(address, store.get(&key).unwrap() as *const Native);
        store.advance_to(7).unwrap();
        assert!(store.get(&key).is_none());
        assert!(!store.renew(&key, 100).unwrap());
        store.shorten(0, 100).unwrap();
        store.advance_to(20).unwrap();
        assert!(store.get(&key).is_none());
        assert_eq!(store.sweep(), 1);
        assert_eq!(drops.get(), 1);
        store
            .insert(
                key.clone(),
                Native {
                    id: 8,
                    drops: drops.clone(),
                },
                0,
                50,
            )
            .unwrap();
        assert_eq!(store.get(&key).unwrap().id, 8);
        drop(store);
        assert_eq!(drops.get(), 98);
    }

    #[test]
    fn arbitrary_point_renewals_match_direct_deadlines() {
        let mut store = CohortTtl::new(3);
        let mut deadlines: HashMap<usize, (usize, i128)> = HashMap::new();
        let mut seed = 0x6a09_e667_f3bc_c909u64;
        let mut now = 0u64;
        for step in 0..4096 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let key = (seed as usize >> 8) % 64;
            match step % 5 {
                0 => {
                    let cohort = key % 3;
                    let deadline = now + 1 + seed % 90;
                    store.insert(key, step, cohort, deadline).unwrap();
                    deadlines.insert(key, (cohort, i128::from(deadline)));
                }
                1 => {
                    let cohort = key % 3;
                    let amount = seed % 8;
                    store.shorten(cohort, amount).unwrap();
                    for (g, d) in deadlines.values_mut() {
                        if *g == cohort {
                            *d -= i128::from(amount);
                        }
                    }
                }
                2 => {
                    let deadline = now + seed % 60;
                    let live = deadlines
                        .get(&key)
                        .is_some_and(|(_, d)| *d > i128::from(now));
                    assert_eq!(store.renew(&key, deadline).unwrap(), live);
                    if live {
                        deadlines.get_mut(&key).unwrap().1 = i128::from(deadline);
                    }
                }
                3 => {
                    now += seed % 3;
                    store.advance_to(now).unwrap();
                }
                _ => {
                    store.sweep();
                    deadlines.retain(|_, (_, d)| *d > i128::from(now));
                }
            }
            for key in 0..64 {
                assert_eq!(
                    store.get(&key).is_some(),
                    deadlines
                        .get(&key)
                        .is_some_and(|(_, d)| *d > i128::from(now))
                );
            }
        }
        assert_eq!(store.advance_to(0), Err(Error::TimeReversal));
    }

    #[test]
    fn blind_offset_extension_would_revive_expired_records() {
        // A counterexample to extending the above interface without a new
        // lifetime representation. Exact equality is already expiration.
        let deadline = 10i128;
        let time = 11i128;
        assert!(deadline <= time);
        assert!(deadline + 10 > time);
    }

    #[test]
    fn all_two_dimensional_basis_charts_preserve_dense_raw_state() {
        fn mul(rows: [u8; 2], v: [u64; 2]) -> [u64; 2] {
            rows.map(|row| {
                (if row & 1 != 0 { v[0] } else { 0 }) ^ (if row & 2 != 0 { v[1] } else { 0 })
            })
        }
        let charts: Vec<[u8; 2]> = (1..4)
            .flat_map(|a| (1..4).filter(move |&b| b != a).map(move |b| [a, b]))
            .collect();
        let inverse = |s| {
            *charts
                .iter()
                .find(|&&candidate| {
                    mul(candidate, mul(s, [1, 0])) == [1, 0]
                        && mul(candidate, mul(s, [0, 1])) == [0, 1]
                })
                .unwrap()
        };
        let mut seed = 0xd1b5_4a32_d192_ed03u64;
        let mut residual: Vec<u64> = (0..11)
            .map(|i| 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(i + 1))
            .collect();
        let mut direct = residual.clone();
        let mut chart = [1, 2];
        let mut coefficients = [0u64; 2];
        for step in 0..4608 {
            let next_chart = charts[(step / 6 + step) % charts.len()];
            let before_residual = residual.clone();
            let original_coefficients = mul(chart, coefficients);
            coefficients = mul(inverse(next_chart), original_coefficients);
            chart = next_chart;
            assert_eq!(residual, before_residual);
            assert_eq!(mul(chart, coefficients), original_coefficients);
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            if step % 3 == 0 {
                let i = step % residual.len();
                residual[i] = seed ^ mul(chart, coefficients)[i % 2];
                direct[i] = seed;
            } else {
                let direction = step % 2;
                let mut change = [0; 2];
                change[direction] = seed;
                let change = mul(inverse(chart), change);
                coefficients[0] ^= change[0];
                coefficients[1] ^= change[1];
                for (i, v) in direct.iter_mut().enumerate() {
                    if i % 2 == direction {
                        *v ^= seed;
                    }
                }
            }
            let decoded = mul(chart, coefficients);
            for (i, &r) in residual.iter().enumerate() {
                assert_eq!(r ^ decoded[i % 2], direct[i]);
            }
        }
    }
}
