//! Targeted native tests for the final rejected-candidate Drop patch.
//! Adapted from the earlier Stack/Fair suite to the actual nazo_state::Store.
//! Timeouts are failure bounds for positive progress witnesses, not proofs that
//! a competing thread has reached an internal lock instruction.

use nazo_state::Store;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Default)]
struct RouteHasher(u64);

impl Hasher for RouteHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 << 32)
    }
}

#[derive(Default)]
struct Gate {
    released: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.changed.wait(released).unwrap();
        }
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

struct ReleaseOnDrop(Arc<Gate>);

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

struct Native {
    id: usize,
    bytes: Vec<u8>,
    name: String,
    drops: Arc<Vec<AtomicUsize>>,
    block: Option<(mpsc::Sender<()>, Arc<Gate>)>,
    finished: Option<Arc<AtomicBool>>,
}

impl Native {
    fn new(id: usize, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            bytes: vec![(id as u8).wrapping_add(1); 257],
            name: format!("native-{id}"),
            drops: drops.clone(),
            block: None,
            finished: None,
        }
    }

    fn check(&self) {
        assert_eq!(self.name, format!("native-{}", self.id));
        assert!(
            self.bytes
                .iter()
                .all(|&byte| byte == (self.id as u8).wrapping_add(1))
        );
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.check();
        self.drops[self.id].fetch_add(1, Ordering::Relaxed);
        if let Some((entered, gate)) = self.block.take() {
            let _ = entered.send(());
            gate.wait();
        }
        if let Some(finished) = &self.finished {
            finished.store(true, Ordering::Release);
        }
    }
}

fn drop_counts(count: usize) -> Arc<Vec<AtomicUsize>> {
    Arc::new((0..count).map(|_| AtomicUsize::new(0)).collect())
}

fn check_all_dropped_once(drops: &[AtomicUsize]) {
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.load(Ordering::Relaxed), 1, "native id {id}");
    }
}

fn store<V>(capacity: usize, shards: usize) -> Store<u64, V, BuildHasherDefault<RouteHasher>> {
    Store::with_hasher_and_shards(
        capacity,
        shards,
        BuildHasherDefault::<RouteHasher>::default(),
    )
}

#[test]
fn owned_remove_follows_last_borrow_and_another_shard_progresses() {
    let drops = drop_counts(3);
    let state = store(2, 2);
    state.insert(0, Native::new(0, &drops));
    state.insert(1, Native::new(1, &drops));
    let payload = state.read(&0, |value| value.unwrap().bytes.as_ptr().addr());
    let last_borrow_use = AtomicBool::new(false);
    let release = Arc::new(Gate::default());
    let (entered_tx, entered_rx) = mpsc::channel();
    let (remover_started_tx, remover_started_rx) = mpsc::channel();
    let (removed_tx, removed_rx) = mpsc::channel();
    let (unrelated_tx, unrelated_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(release.clone());
        scope.spawn(|| {
            state.read(&0, |value| {
                let value = value.unwrap();
                value.check();
                entered_tx.send(()).unwrap();
                release.wait();
                value.check();
                assert_eq!(value.bytes.as_ptr().addr(), payload);
                assert_eq!(drops[0].load(Ordering::Relaxed), 0);
                last_borrow_use.store(true, Ordering::Release);
            });
        });
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        scope.spawn(|| {
            remover_started_tx.send(()).unwrap();
            let owned = state.remove(&0).unwrap();
            let borrow_finished = last_borrow_use.load(Ordering::Acquire);
            removed_tx.send((borrow_finished, owned)).unwrap();
        });
        remover_started_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        // This is a different physical shard, and completes while
        // the scoped reader is deliberately retained.
        scope.spawn(|| {
            let old = state.insert(1, Native::new(2, &drops)).unwrap();
            assert_eq!(old.id, 1);
            drop(old);
            unrelated_tx.send(()).unwrap();
        });
        let unrelated_progressed = unrelated_rx.recv_timeout(Duration::from_secs(5)).is_ok();
        release.release();
        assert!(unrelated_progressed, "a different shard did not progress");
        let (borrow_finished, owned) = removed_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            borrow_finished,
            "owned V escaped before the callback's final access"
        );
        assert_eq!(owned.id, 0);
        assert_eq!(owned.bytes.as_ptr().addr(), payload);
        owned.check();
        drop(owned);
    });
    drop(state);
    check_all_dropped_once(&drops);
}

#[test]
fn rejected_candidate_drop_does_not_keep_its_shard_locked() {
    let drops = drop_counts(4);
    let state = store(2, 2);
    state.insert(0, Native::new(0, &drops));
    state.insert(2, Native::new(1, &drops));
    let release = Arc::new(Gate::default());
    let (dropping_tx, dropping_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::channel();
    let finished = Arc::new(AtomicBool::new(false));
    let mut rejected = Native::new(2, &drops);
    rejected.finished = Some(finished.clone());
    rejected.block = Some((dropping_tx, release.clone()));
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(release.clone());
        let state_ref = &state;
        scope.spawn(move || {
            assert!(!state_ref.insert_if_absent(0, rejected, None));
            assert!(
                finished.load(Ordering::Acquire),
                "false returned before candidate Drop finished"
            );
        });
        dropping_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        scope.spawn(|| {
            let old = state.insert(2, Native::new(3, &drops)).unwrap();
            assert_eq!(old.id, 1);
            drop(old);
            progress_tx.send(()).unwrap();
        });
        let progressed = progress_rx.recv_timeout(Duration::from_secs(5)).is_ok();
        release.release();
        assert!(progressed, "rejected native Drop retained the shard lock");
    });
    assert_eq!(state.read(&0, |value| value.unwrap().id), 0);
    drop(state);
    check_all_dropped_once(&drops);
}

#[test]
fn accepted_and_expired_candidates_keep_native_ownership_without_cloning() {
    let drops = drop_counts(4);
    let state = store(0, 2);
    let first = Native::new(0, &drops);
    let first_address = first.bytes.as_ptr().addr();
    assert!(state.insert_if_absent(0, first, None));
    state.read(&0, |value| {
        let value = value.unwrap();
        value.check();
        assert_eq!(value.bytes.as_ptr().addr(), first_address);
    });
    assert!(!state.insert_if_absent(0, Native::new(1, &drops), None));
    assert_eq!(drops[1].load(Ordering::Relaxed), 1);
    assert_eq!(drops[0].load(Ordering::Relaxed), 0);
    let owned = state.remove(&0).unwrap();
    assert_eq!(owned.id, 0);
    assert_eq!(owned.bytes.as_ptr().addr(), first_address);
    drop(owned);
    state.insert_until(
        1,
        Native::new(2, &drops),
        Instant::now() - Duration::from_secs(1),
    );
    let replacement = Native::new(3, &drops);
    let replacement_address = replacement.bytes.as_ptr().addr();
    assert!(state.insert_if_absent(1, replacement, None));
    assert_eq!(drops[2].load(Ordering::Relaxed), 1);
    state.read(&1, |value| {
        let value = value.unwrap();
        assert_eq!(value.id, 3);
        assert_eq!(value.bytes.as_ptr().addr(), replacement_address);
        value.check();
    });
    drop(state);
    check_all_dropped_once(&drops);
}
