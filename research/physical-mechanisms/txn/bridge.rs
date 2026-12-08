//! Bridge using the public memory-store API of the checkout under test.
use super::{ADAPT, Counts, EAGER, PROBE, Reply, Request, WIDTH, initial};
use nazo_state::{ByteStore, Change};

pub(super) struct MainStore(ByteStore);
fn decode(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().unwrap())
}
impl MainStore {
    pub(super) fn new(keys: usize, shards: usize) -> Self {
        let store = ByteStore::new(shards);
        let wrapped = Self(store);
        wrapped.reset(keys);
        wrapped
    }
    pub(super) fn reset(&self, keys: usize) {
        for k in 0..keys {
            self.0
                .set(&(k as u64).to_le_bytes(), &initial(k).to_le_bytes());
        }
    }
    pub(super) fn all(&self, n: usize) -> Vec<u64> {
        (0..n)
            .map(|k| {
                self.0
                    .read(&(k as u64).to_le_bytes(), |v| decode(v.unwrap()))
            })
            .collect()
    }
    pub(super) fn apply<const MODE: u8>(&self, req: &Request, cnt: &mut Counts) -> Reply {
        assert!(MODE == EAGER || MODE == PROBE || MODE == ADAPT);
        let do_probe = !req.read && (MODE == PROBE || (MODE == ADAPT && cnt.guard_score >= 2));
        if do_probe {
            cnt.probes += 1;
            let reject = self.0.read(&(req.keys[0] as u64).to_le_bytes(), |v| {
                decode(v.unwrap()) < req.floor
            });
            if reject {
                if MODE == ADAPT {
                    cnt.guard_score = (cnt.guard_score + 1).min(3);
                }
                return Reply::Applied(false);
            }
        }
        let reply = match req.n {
            2 => self.execute::<2>(req),
            3 => self.execute::<3>(req),
            4 => self.execute::<4>(req),
            _ => unreachable!(),
        };
        if MODE == ADAPT {
            match reply {
                Reply::Applied(true) => cnt.guard_score = cnt.guard_score.saturating_sub(1),
                Reply::Applied(false) => cnt.guard_score = (cnt.guard_score + 1).min(3),
                Reply::Read(_) => (),
            }
        }
        reply
    }
    fn execute<const N: usize>(&self, req: &Request) -> Reply {
        let wire: [[u8; 8]; N] = std::array::from_fn(|i| (req.keys[i] as u64).to_le_bytes());
        let keys = wire.each_ref().map(|k| &k[..]);
        if req.read {
            return self
                .0
                .read_many_dyn(&keys, |rows| {
                    let mut values = [0; WIDTH];
                    for (dest, row) in values.iter_mut().zip(rows) {
                        *dest = decode(row.unwrap());
                    }
                    Reply::Read(values)
                })
                .unwrap();
        }
        self.0
            .transaction(keys, |rows| {
                let balance = decode(rows[0].unwrap().value);
                if balance < req.floor {
                    return (std::array::from_fn(|_| Change::Keep), Reply::Applied(false));
                }
                let changes = std::array::from_fn(|i| {
                    let new = if i == 0 {
                        balance - (N - 1) as u64
                    } else {
                        decode(rows[i].unwrap().value) + 1
                    };
                    Change::set(new.to_le_bytes().to_vec())
                });
                (changes, Reply::Applied(true))
            })
            .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passed_preflight_can_become_stale() {
        let store = MainStore::new(4, 2);
        let request = Request {
            keys: [0, 1, 0, 0],
            n: 2,
            read: false,
            floor: initial(0),
        };
        let preflight = store.0.read(&0_u64.to_le_bytes(), |v| {
            decode(v.unwrap()) >= request.floor
        });
        assert!(preflight);
        assert_eq!(store.execute::<2>(&request), Reply::Applied(true));
        assert_eq!(store.execute::<2>(&request), Reply::Applied(false));
        assert_eq!(
            store.all(4),
            vec![initial(0) - 1, initial(1) + 1, initial(2), initial(3)]
        );
    }
}
