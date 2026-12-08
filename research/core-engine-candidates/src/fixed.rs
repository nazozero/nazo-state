//! A statically declared transaction keeps routes, observations and staged edits
//! in caller order. Only distinct shard guards are acquired, in ascending order.
use super::*;

impl Engine {
    /// Runs a callback once on one consistent cut and publishes all staged edits
    /// together. A repeated logical key is rejected before invoking the callback.
    pub fn transaction_fixed<const N: usize, R>(
        &self,
        keys: [&[u8]; N],
        f: impl FnOnce([Option<Entry<'_>>; N]) -> io::Result<([Edit; N], R)>,
    ) -> io::Result<R> {
        let routes = keys.map(|key| self.route(key));
        let mut order: [usize; N] = std::array::from_fn(|i| i);
        if N == 2 {
            // Only the shard order matters for two positions. Independent keys
            // may have the same hash, so only exact byte equality rejects them.
            if routes[0].1 == routes[1].1 && keys[0] == keys[1] {
                return Err(invalid("duplicate transaction key"));
            }
            if routes[0].0 > routes[1].0 {
                order.swap(0, 1);
            }
        } else if N > 2 {
            order.sort_unstable_by_key(|&i| (routes[i].0, routes[i].1, keys[i]));
            if order.windows(2).any(|p| keys[p[0]] == keys[p[1]]) {
                return Err(invalid("duplicate transaction key"));
            }
        }

        // A callback result may have a destructor which re-enters this store.
        // It must outlive all guards on every validation and I/O error path.
        let pending;
        let mut slots = [0usize; N];
        let mut previous = None;
        let mut guards: [_; N] = std::array::from_fn(|slot| {
            let i = order[slot];
            let shard = routes[i].0;
            if let Some((last, guard_slot)) = previous
                && last == shard
            {
                slots[i] = guard_slot;
                None
            } else {
                previous = Some((shard, slot));
                slots[i] = slot;
                Some(self.shards[shard].write())
            }
        });
        self.healthy()?;
        let raw: [_; N] = std::array::from_fn(|i| {
            guards[slots[i]]
                .as_ref()
                .unwrap()
                .peek(keys[i], routes[i].1)
        });
        let mut time = None;
        let seen = raw.map(|row| live(row, || *time.get_or_insert_with(|| self.now())));
        pending = f(seen)?;
        let mut active = [false; N];
        {
            // Validate the entire batch in memory mode too. A malformed later
            // patch must never publish an earlier Put.
            let mut records = SmallVec::<[disk::Change<'_>; 4]>::new();
            for (i, edit) in pending.0.iter().enumerate() {
                if let Some(record) = log_change(keys[i], edit, raw[i].is_some(), seen[i])? {
                    active[i] = true;
                    if self.journal.is_some() {
                        records.push(record);
                    }
                }
            }
            if !records.is_empty() {
                self.append(&records)?;
            }
        }
        let (edits, result) = pending;
        let mut retired: [Option<Row>; N] = std::array::from_fn(|_| None);
        for (i, edit) in edits.into_iter().enumerate() {
            if active[i] {
                let index = guards[slots[i]].as_mut().unwrap();
                retired[i] = apply(index, keys[i], routes[i].1, edit);
            }
        }
        drop(guards);
        drop(retired);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_one_pairs_and_many_in_adversarial_lock_order() {
        let db = Engine::with_shards(4);
        assert_eq!(db.transaction_fixed([], |[]| Ok(([], 7))).unwrap(), 7);
        let keys: Vec<_> = (0..256u64).map(u64::to_le_bytes).collect();
        let mut by_shard: [Vec<&[u8]>; 4] = Default::default();
        for key in &keys {
            by_shard[db.route(key).0].push(key);
        }
        let mut populated: Vec<_> = by_shard.iter().filter(|keys| keys.len() >= 2).collect();
        // The test uses a per-engine randomized hash. Always exercise aliasing
        // in one guard even in the very unlikely case that only one shard fills.
        let first = populated.remove(0);
        let (a, b) = (first[0], first[1]);
        db.transaction_fixed([b, a], |_| {
            Ok(([Edit::Put(vec![1], 0), Edit::Put(vec![2], 0)], ()))
        })
        .unwrap();
        db.transaction_fixed([a], |[seen]| {
            assert_eq!(seen.unwrap().value, [2]);
            Ok(([Edit::Keep], ()))
        })
        .unwrap();
        if let Some(other) = populated.last() {
            let (c, d) = (other[0], other[1]);
            db.transaction_fixed([d, b, c, a], |seen| {
                assert!(seen[0].is_none() && seen[2].is_none());
                assert_eq!(seen[1].unwrap().value, [1]);
                assert_eq!(seen[3].unwrap().value, [2]);
                Ok((
                    [
                        Edit::Put(vec![3], 0),
                        Edit::Keep,
                        Edit::Put(vec![4], 0),
                        Edit::Delete,
                    ],
                    (),
                ))
            })
            .unwrap();
            assert!(db.read(a, |value| value.is_none()).unwrap());
            assert!(db.read(c, |value| value == Some([4].as_slice())).unwrap());
        }
        let rejected: io::Result<()> =
            db.transaction_fixed([a, b, a], |_| panic!("duplicate reached callback"));
        assert_eq!(rejected.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let rejected: io::Result<()> = db.transaction_fixed([b, b], |_| panic!("duplicate pair"));
        assert_eq!(rejected.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn rejects_all_edits_then_drops_user_result_after_unlocking() {
        let db = Engine::with_shards(1);
        db.put_bytes(b"a", b"original", 0).unwrap();
        struct OnDrop<'a>(&'a Engine);
        impl Drop for OnDrop<'_> {
            fn drop(&mut self) {
                self.0.put_bytes(b"result", b"dropped", 0).unwrap();
            }
        }
        let rejected = db.transaction_fixed([b"a", b"missing"], |seen| {
            assert!(seen[1].is_none());
            Ok((
                [
                    Edit::Put(b"wrong".to_vec(), 0),
                    Edit::Patch {
                        offset: 0,
                        bytes: vec![1],
                    },
                ],
                OnDrop(&db),
            ))
        });
        assert!(matches!(rejected, Err(e) if e.kind() == io::ErrorKind::InvalidInput));
        assert!(db.read(b"a", |v| v == Some(b"original")).unwrap());
        assert!(db.read(b"result", |v| v == Some(b"dropped")).unwrap());
    }
}
