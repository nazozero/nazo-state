use nazo_state::{MAX_WRITE_KEYS, Store};
use std::{
    hash::{BuildHasherDefault, Hash, Hasher},
    sync::{Arc, Barrier, Mutex, mpsc},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Route(u64);

impl Hasher for Route {
    fn finish(&self) -> u64 {
        self.0 << 32 | self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("u64 keys call write_u64")
    }
    fn write_u64(&mut self, key: u64) {
        self.0 = key;
    }
}

type Routed<V> = Store<u64, V, BuildHasherDefault<Route>>;

#[test]
fn limits_apply_to_positions_and_collision_equality_preserves_last_value() {
    #[derive(PartialEq, Eq)]
    struct Collision(u64);
    impl Hash for Collision {
        fn hash<H: Hasher>(&self, state: &mut H) {
            0u64.hash(state)
        }
    }

    let store = Store::with_shards(0, 16);
    assert_eq!(MAX_WRITE_KEYS, 64);
    assert!(
        store
            .replace_many_owned(Vec::<(Collision, u64)>::new())
            .is_ok()
    );
    assert_eq!(store.remove_many_owned(vec![]).unwrap(), 0);
    for n in 1..=64 {
        store
            .replace_many_owned((0..n).map(|i| (Collision(i), i + 100)).collect())
            .unwrap();
        let keys: Vec<_> = (0..n).rev().map(Collision).collect();
        store
            .read_many_dyn(&keys.iter().collect::<Vec<_>>(), |entries| {
                for (v, k) in entries.iter().zip(&keys) {
                    assert_eq!(v.copied(), Some(k.0 + 100));
                }
            })
            .unwrap();
        assert_eq!(store.remove_many_owned(keys).unwrap(), n as usize);
    }
    store
        .replace_many_owned(vec![
            (Collision(1), 0),
            (Collision(2), 9),
            (Collision(1), 7),
        ])
        .unwrap();
    assert!(
        store
            .replace_many_owned((0..65).map(|i| (Collision(1), i)).collect())
            .is_err()
    );
    assert!(
        store
            .remove_many_owned((0..65).map(|_| Collision(2)).collect())
            .is_err()
    );
    assert_eq!(store.read(&Collision(1), |v| v.copied()), Some(7));
    assert_eq!(store.read(&Collision(2), |v| v.copied()), Some(9));
    assert_eq!(
        store
            .remove_many_owned(vec![Collision(2), Collision(20), Collision(2)])
            .unwrap(),
        1
    );
}

#[test]
fn same_and_cross_shard_snapshots_observe_one_epoch_or_all_deleted() {
    for keys in [[0u64, 4, 8, 12], [0, 1, 2, 3]] {
        let store = Routed::with_hasher_and_shards(1, 4, Default::default());
        let start = Barrier::new(2);
        let midpoint = Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                start.wait();
                for epoch in 1..=6000 {
                    store
                        .replace_many_owned(keys.iter().rev().map(|&k| (k, epoch)).collect())
                        .unwrap();
                    assert_eq!(store.remove_many_owned(keys.to_vec()).unwrap(), 4);
                    if epoch == 3000 {
                        midpoint.wait();
                    }
                }
            });
            start.wait();
            let queries: Vec<_> = keys.iter().rev().chain(keys.iter()).collect();
            for n in 0..12000 {
                store
                    .read_many_dyn(&queries, |entries| {
                        assert!(entries.windows(2).all(|two| two[0] == two[1]))
                    })
                    .unwrap();
                if n == 6000 {
                    midpoint.wait();
                }
            }
        });
    }
}

#[test]
fn replace_clears_deadline_delete_retires_expired_and_counts_only_live() {
    struct Native(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for Native {
        fn drop(&mut self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    let store = Routed::with_hasher_and_shards(0, 4, Default::default());
    let count = Arc::new(AtomicUsize::new(0));
    let value = || Native(Arc::clone(&count));
    let deadline = Instant::now() + Duration::from_millis(40);
    store.insert_until(0, value(), deadline);
    store.insert_until(1, value(), deadline);
    store
        .replace_many_owned(vec![(0, value()), (2, value())])
        .unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 1);
    std::thread::sleep(
        deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(5),
    );
    assert!(store.read(&0, |v| v.is_some()));
    assert!(store.read(&1, |v| v.is_none()));
    assert_eq!(
        count.load(Ordering::Relaxed),
        1,
        "expired key remains resident before deletion"
    );
    assert_eq!(store.remove_many_owned(vec![1, 2, 2, 3]).unwrap(), 1);
    assert_eq!(
        count.load(Ordering::Relaxed),
        3,
        "expired and live values both retired"
    );
    assert_eq!(store.remove_many_owned(vec![1, 2, 3]).unwrap(), 0);
}

struct BlockDrop(Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>);
impl Drop for BlockDrop {
    fn drop(&mut self) {
        if let Some((entered, release)) = self.0.take() {
            entered.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(10)).unwrap();
        }
    }
}
// Receiver is not Sync; allow readers via Mutex without requiring values be Clone.
type NativeDrop = Mutex<BlockDrop>;

#[test]
fn replacement_and_deletion_release_all_locks_before_retired_or_unused_values_drop() {
    for case in ["replace old", "delete old", "unused duplicate"] {
        let store = Routed::with_hasher_and_shards(0, 2, Default::default());
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let mut armed = Some((entered_tx, release_rx));
        let inert = || Mutex::new(BlockDrop(None));
        let initial: NativeDrop = if case == "unused duplicate" {
            inert()
        } else {
            Mutex::new(BlockDrop(armed.take()))
        };
        store.insert(0, initial);
        store.insert(1, inert());
        std::thread::scope(|s| {
            let worker = s.spawn(|| match case {
                "replace old" => store
                    .replace_many_owned(vec![(0, inert()), (1, inert())])
                    .unwrap(),
                "delete old" => assert_eq!(store.remove_many_owned(vec![0, 1]).unwrap(), 2),
                _ => store
                    .replace_many_owned(vec![
                        (0, Mutex::new(BlockDrop(armed.take()))),
                        (1, inert()),
                        (0, inert()),
                    ])
                    .unwrap(),
            });
            entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let (progress_tx, progress_rx) = mpsc::channel();
            let store_ref = &store;
            s.spawn(move || {
                store_ref
                    .read_many_dyn(&[&0, &1], |v| {
                        assert_eq!(v[0].is_some(), v[1].is_some());
                    })
                    .unwrap();
                progress_tx.send(()).unwrap();
            });
            let read = progress_rx.recv_timeout(Duration::from_secs(4));
            release_tx.send(()).unwrap();
            worker.join().unwrap();
            assert!(read.is_ok(), "Drop held a participating shard: {case}");
        });
    }
}

#[test]
fn collision_growth_mixed_overwrite_keeps_the_owned_allocation() {
    #[derive(Eq, PartialEq)]
    struct Key(u64);
    impl Hash for Key {
        fn hash<H: Hasher>(&self, h: &mut H) {
            0u64.hash(h);
        }
    }
    struct Unclonable(Box<[u8]>);
    fn value(n: u64) -> Unclonable {
        Unclonable(n.to_le_bytes().repeat(8).into_boxed_slice())
    }

    let store = Store::with_shards(0, 1);
    // Existing low keys lie in the same probe chain as every new insertion.
    for n in 0..12 {
        store.insert(Key(n), value(n));
    }
    let mut addresses = Vec::new();
    let items = (0..64)
        .rev()
        .map(|n| {
            let v = value(n + 100);
            addresses.push((n, v.0.as_ptr().addr()));
            (Key(n), v)
        })
        .collect();
    store.replace_many_owned(items).unwrap();
    for (n, addr) in addresses {
        store.read(&Key(n), |entry| {
            let v = &entry.unwrap().0;
            assert_eq!(v.as_ptr().addr(), addr, "owned allocation changed for {n}");
            assert_eq!(&**v, &*(n + 100).to_le_bytes().repeat(8));
        });
    }
    let odd = (0..64).filter(|n| n % 2 != 0).map(Key).collect();
    assert_eq!(store.remove_many_owned(odd).unwrap(), 32);
    for n in 0..64 {
        assert_eq!(store.read(&Key(n), |v| v.is_some()), n % 2 == 0);
    }
}
