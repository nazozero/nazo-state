//! #42 matched fresh lookup and one-word current-key hints.
//! Both implementations exercise the same exact-key/TTL/native-value contract.
use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash, Hasher};
use std::marker::PhantomPinned;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Eq, PartialEq, Hash)]
struct Key(u64);
impl Borrow<u64> for Key {
    fn borrow(&self) -> &u64 {
        &self.0
    }
}

#[derive(Clone, Default)]
struct CountCollisions(Arc<AtomicUsize>);
struct CollisionHasher;
impl Hasher for CollisionHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, _: &[u8]) {}
}
impl BuildHasher for CountCollisions {
    type Hasher = CollisionHasher;
    fn build_hasher(&self) -> Self::Hasher {
        self.0.fetch_add(1, Ordering::Relaxed);
        CollisionHasher
    }
}

struct Native {
    incarnation: u64,
    drops: Arc<AtomicUsize>,
    _pin: PhantomPinned,
}
impl Drop for Native {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

type Boxed = integrated_state::Store<Key, Native, CountCollisions, false, false, false, false, 4>;
type Arena = integrated_arena::Store<Key, Native, CountCollisions, 4>;

macro_rules! check_controls {
    ($store:expr, $hasher:expr, $drops:expr) => {{
        let store = $store;
        let hasher = $hasher;
        let drops = $drops;
        let mut births = 0;
        let mut make = |incarnation| {
            births += 1;
            Native {
                incarnation,
                drops: Arc::clone(&drops),
                _pin: PhantomPinned,
            }
        };
        let key = 7u64;
        let prepared = store.prepare_read(&key);
        let narrow = store.prepare_narrow_read(&key);
        #[cfg(target_pointer_width = "64")]
        assert_eq!(size_of_val(&narrow), 4 * size_of::<usize>());
        assert!(narrow.read(|v| v.is_none()));
        // A previous miss never serves as a cached absence certificate.
        store.insert(Key(key), make(1));
        assert_eq!(narrow.read(|v| v.unwrap().incarnation), 1);
        let before = hasher.0.load(Ordering::Relaxed);
        assert_eq!(narrow.read(|v| v.unwrap().incarnation), 1);
        assert_eq!(hasher.0.load(Ordering::Relaxed), before);
        assert_eq!(store.read_direct(&key, |v| v.unwrap().incarnation), 1);
        assert_eq!(hasher.0.load(Ordering::Relaxed), before + 1);
        assert_eq!(store.read(&key, |v| v.unwrap().incarnation), 1);
        assert_eq!(hasher.0.load(Ordering::Relaxed), before + 2);

        // Complete hash collisions, growth and local reordering all happen
        // while the already resolved hint remains alive.
        for i in 100..228u64 {
            store.insert(Key(i), make(i));
        }
        for i in (100..228u64).step_by(3) {
            assert_eq!(store.remove(&i).unwrap().incarnation, i);
        }
        assert_eq!(narrow.read(|v| v.unwrap().incarnation), 1);
        assert_eq!(prepared.read(|v| v.unwrap().incarnation), 1);
        assert_eq!(store.read_direct(&key, |v| v.unwrap().incarnation), 1);
        assert!(store.read_direct(&999u64, |v| v.is_none()));

        // The old coordinate can be occupied by a different key after remove.
        drop(store.remove(&key).unwrap());
        store.insert(Key(999), make(999));
        assert!(narrow.read(|v| v.is_none()));
        assert!(prepared.read(|v| v.is_none()));
        store.insert(Key(key), make(2));
        assert_eq!(narrow.read(|v| v.unwrap().incarnation), 2);
        assert_eq!(store.read_direct(&key, |v| v.unwrap().incarnation), 2);

        // Positive hints do not override native Instant expiration.
        assert!(store.renew(Key(key), Some(Instant::now() - Duration::from_secs(1))));
        assert!(narrow.read(|v| v.is_none()));
        assert!(store.read_direct(&key, |v| v.is_none()));
        store.insert_until(
            Key(key),
            make(3),
            Instant::now() + Duration::from_secs(3600),
        );
        assert_eq!(narrow.read(|v| v.unwrap().incarnation), 3);
        assert_eq!(store.read_direct(&key, |v| v.unwrap().incarnation), 3);

        let calls = AtomicUsize::new(0);
        assert!(store.read_direct(&888u64, |v| {
            calls.fetch_add(1, Ordering::Relaxed);
            v.is_none()
        }));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        drop(store);
        assert_eq!(drops.load(Ordering::Relaxed), births);
    }};
}

#[test]
fn boxed_direct_and_narrow_paths_validate_current_exact_identity() {
    let hasher = CountCollisions::default();
    let drops = Arc::new(AtomicUsize::new(0));
    check_controls!(
        Boxed::with_hasher_and_shards(0, 1, hasher.clone()),
        hasher,
        drops
    );
}

#[test]
fn arena_direct_and_narrow_paths_validate_current_exact_identity() {
    let hasher = CountCollisions::default();
    let drops = Arc::new(AtomicUsize::new(0));
    check_controls!(
        Arena::with_hasher_and_shards(0, 1, hasher.clone()),
        hasher,
        drops
    );
}

macro_rules! check_guard {
    ($store:expr, $narrow:expr) => {{
        let store = $store;
        let drops = Arc::new(AtomicUsize::new(0));
        store.insert(
            Key(7),
            Native {
                incarnation: 1,
                drops: Arc::clone(&drops),
                _pin: PhantomPinned,
            },
        );
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (removed_tx, removed_rx) = mpsc::channel();
        thread::scope(|scope| {
            let reader_store = &store;
            let reader_drops = &drops;
            scope.spawn(move || {
                let read = |value: Option<&Native>| {
                    let value = value.unwrap();
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    assert_eq!(value.incarnation, 1);
                    assert_eq!(reader_drops.load(Ordering::Relaxed), 0);
                };
                if $narrow {
                    reader_store.prepare_narrow_read(&7u64).read(read);
                } else {
                    reader_store.read_direct(&7u64, read);
                }
            });
            entered_rx.recv().unwrap();
            scope.spawn(|| {
                drop(store.remove(&7u64).unwrap());
                removed_tx.send(()).unwrap();
            });
            assert!(matches!(
                removed_rx.recv_timeout(Duration::from_millis(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            release_tx.send(()).unwrap();
            removed_rx.recv().unwrap();
        });
        assert_eq!(drops.load(Ordering::Relaxed), 1);
    }};
}

#[test]
fn direct_and_narrow_guards_cover_non_clone_borrows_until_callback_returns() {
    for narrow in [false, true] {
        check_guard!(
            Boxed::with_hasher_and_shards(0, 1, CountCollisions::default()),
            narrow
        );
        check_guard!(
            Arena::with_hasher_and_shards(0, 1, CountCollisions::default()),
            narrow
        );
    }
}

#[test]
fn boxed_and_arena_hints_have_equal_width_for_sized_and_unsized_queries() {
    let sized_boxed = Boxed::with_hasher_and_shards(0, 1, CountCollisions::default());
    let sized_arena = Arena::with_hasher_and_shards(0, 1, CountCollisions::default());
    let sized_b = sized_boxed.prepare_narrow_read(&7u64);
    let sized_a = sized_arena.prepare_narrow_read(&7u64);
    assert_eq!(size_of_val(&sized_b), size_of_val(&sized_a));
    let boxed = integrated_state::Store::<String, u64>::new();
    let arena = integrated_arena::Store::<String, u64>::new();
    boxed.insert(String::from("same key"), 7);
    arena.insert(String::from("same key"), 7);
    let b = boxed.prepare_narrow_read("same key");
    let a = arena.prepare_narrow_read("same key");
    assert_eq!(size_of_val(&b), size_of_val(&a));
    assert_eq!(b.read(|v| v.copied()), a.read(|v| v.copied()));
    assert_eq!(boxed.read_direct("same key", |v| v.copied()), Some(7));
    assert_eq!(arena.read_direct("same key", |v| v.copied()), Some(7));
}
