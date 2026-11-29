//! Native lifetime and TTL checks for the sweep retirement path.

use nazo_state::Store;
use std::borrow::Borrow;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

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

struct NativeKey {
    id: u64,
    drops: Arc<AtomicUsize>,
    blocking: Option<(mpsc::Sender<()>, Arc<Gate>)>,
}

impl Hash for NativeKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl PartialEq for NativeKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for NativeKey {}

impl Borrow<u64> for NativeKey {
    fn borrow(&self) -> &u64 {
        &self.id
    }
}

impl Drop for NativeKey {
    fn drop(&mut self) {
        if let Some((entered, gate)) = &self.blocking {
            let _ = entered.send(());
            gate.wait();
        }
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn sweep_defers_key_drop_even_when_values_need_no_drop() {
    assert!(!std::mem::needs_drop::<u64>());
    assert!(std::mem::needs_drop::<(NativeKey, u64)>());
    let gate = Arc::new(Gate::default());
    let expired_drops = Arc::new(AtomicUsize::new(0));
    let live_drops = Arc::new(AtomicUsize::new(0));
    let (entered_tx, entered_rx) = mpsc::channel();
    let store = Store::with_shards(0, 1);
    store.insert_until(
        NativeKey {
            id: 1,
            drops: expired_drops.clone(),
            blocking: Some((entered_tx, gate.clone())),
        },
        11,
        Instant::now() - Duration::from_secs(1),
    );
    store.insert(
        NativeKey {
            id: 2,
            drops: live_drops.clone(),
            blocking: None,
        },
        22,
    );
    let (finished_tx, finished_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(gate.clone());
        scope.spawn(|| finished_tx.send(store.sweep(1)).unwrap());
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        scope.spawn(|| {
            let live = store.read(&2, |value| value.copied());
            let expired = store.read(&1, |value| value.copied());
            let removed = store.remove(&2);
            progress_tx.send((live, expired, removed)).unwrap();
        });
        let progress = progress_rx.recv_timeout(Duration::from_secs(5));
        let early = finished_rx.try_recv().ok();
        let returned_early = early.is_some();
        let destroyed_early = expired_drops.load(Ordering::Relaxed);
        gate.release();
        let stats =
            early.unwrap_or_else(|| finished_rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert_eq!(progress.unwrap(), (Some(22), None, Some(22)));
        assert!(
            !returned_early,
            "sweep returned before retired key Drop ended"
        );
        assert_eq!(destroyed_early, 0);
        assert_eq!(stats.removed, 1);
    });
    assert_eq!(expired_drops.load(Ordering::Relaxed), 1);
    assert_eq!(live_drops.load(Ordering::Relaxed), 1);
    assert_eq!(store.resident_len(), 0);
    drop(store);
    assert_eq!(expired_drops.load(Ordering::Relaxed), 1);
    assert_eq!(live_drops.load(Ordering::Relaxed), 1);
}

struct NativeValue {
    bytes: Vec<u8>,
    key_drops: Arc<AtomicUsize>,
    value_drops: Arc<AtomicUsize>,
    order_and_content_ok: Arc<AtomicBool>,
    entered: mpsc::Sender<()>,
    gate: Arc<Gate>,
}

impl Drop for NativeValue {
    fn drop(&mut self) {
        self.order_and_content_ok.store(
            self.key_drops.load(Ordering::Relaxed) == 1
                && self.bytes.len() == 4096
                && self.bytes.iter().all(|byte| *byte == 73),
            Ordering::Relaxed,
        );
        let _ = self.entered.send(());
        self.gate.wait();
        self.value_drops.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn sweep_keeps_key_then_value_drop_order_and_waits_after_unlock() {
    let gate = Arc::new(Gate::default());
    let key_drops = Arc::new(AtomicUsize::new(0));
    let value_drops = Arc::new(AtomicUsize::new(0));
    let order_and_content_ok = Arc::new(AtomicBool::new(false));
    let (entered_tx, entered_rx) = mpsc::channel();
    let store = Store::with_shards(0, 1);
    store.insert_until(
        NativeKey {
            id: 7,
            drops: key_drops.clone(),
            blocking: None,
        },
        NativeValue {
            bytes: vec![73; 4096],
            key_drops: key_drops.clone(),
            value_drops: value_drops.clone(),
            order_and_content_ok: order_and_content_ok.clone(),
            entered: entered_tx,
            gate: gate.clone(),
        },
        Instant::now() - Duration::from_secs(1),
    );
    let (finished_tx, finished_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(gate.clone());
        scope.spawn(|| finished_tx.send(store.sweep(1)).unwrap());
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        scope.spawn(|| {
            let absent = store.read(&7, |value| value.is_none());
            let remove_absent = store.remove(&7).is_none();
            progress_tx.send((absent, remove_absent)).unwrap();
        });
        let progress = progress_rx.recv_timeout(Duration::from_secs(5));
        let early = finished_rx.try_recv().ok();
        let returned_early = early.is_some();
        let destroyed_early = value_drops.load(Ordering::Relaxed);
        gate.release();
        let stats =
            early.unwrap_or_else(|| finished_rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert_eq!(progress.unwrap(), (true, true));
        assert!(
            !returned_early,
            "sweep returned before retired value Drop ended"
        );
        assert_eq!(destroyed_early, 0);
        assert_eq!(stats.removed, 1);
    });
    assert!(order_and_content_ok.load(Ordering::Relaxed));
    assert_eq!(key_drops.load(Ordering::Relaxed), 1);
    assert_eq!(value_drops.load(Ordering::Relaxed), 1);
    drop(store);
    assert_eq!(key_drops.load(Ordering::Relaxed), 1);
    assert_eq!(value_drops.load(Ordering::Relaxed), 1);
}

#[derive(Default)]
struct CollisionHasher;

impl Hasher for CollisionHasher {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, _: &[u8]) {}
}

struct InlineValue {
    bytes: [u8; 4096],
}

#[test]
fn sweep_of_nonclone_inline_values_preserves_exact_deadlines_and_survivors() {
    assert!(!std::mem::needs_drop::<(u64, InlineValue)>());
    let store =
        Store::with_hasher_and_shards(0, 1, BuildHasherDefault::<CollisionHasher>::default());
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);
    for key in 0..128_u64 {
        let value = InlineValue {
            bytes: [key as u8; 4096],
        };
        if key < 64 {
            store.insert_until(key, value, past);
        } else if key < 96 {
            store.insert_until(key, value, future);
        } else {
            store.insert(key, value);
        }
    }
    let query = 70;
    let prepared = store.prepare_read(&query);
    let stats = store.sweep(1);
    assert_eq!(stats.shards, 1);
    assert_eq!(stats.examined, 128);
    assert_eq!(stats.removed, 64);
    assert_eq!(store.resident_len(), 64);
    for key in 0..128_u64 {
        store.read(&key, |value| {
            if key < 64 {
                assert!(value.is_none());
            } else {
                assert!(value.unwrap().bytes.iter().all(|byte| *byte == key as u8));
            }
        });
    }
    assert!(prepared.read(|value| value.unwrap().bytes.iter().all(|byte| *byte == 70)));
    let second = store.sweep(1);
    assert_eq!(second.removed, 0);
    assert_eq!(second.examined, 0);
    for key in 0..64_u64 {
        store.insert(
            key,
            InlineValue {
                bytes: [key as u8; 4096],
            },
        );
    }
    assert_eq!(store.resident_len(), 128);
    for key in 0..128_u64 {
        assert!(
            store
                .insert_until(
                    key,
                    InlineValue {
                        bytes: [key as u8; 4096],
                    },
                    past,
                )
                .unwrap()
                .bytes
                .iter()
                .all(|byte| *byte == key as u8)
        );
    }
    assert_eq!(store.sweep(1).removed, 128);
    assert_eq!(store.resident_len(), 0);
    assert_eq!(store.sweep(1).examined, 0);
    assert!(prepared.read(|value| value.is_none()));
}
