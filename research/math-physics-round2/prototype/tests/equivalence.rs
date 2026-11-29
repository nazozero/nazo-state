use nazo_physics_lab::{Change, NEVER, Record, SweepStats};
use nazo_physics_lab::{inbox::InboxSlots, scan::ScanSlots, tree::TreeSlots};
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
};

trait Slots: Send + Sync {
    fn new(n: usize) -> Self;
    fn set(&self, k: usize, now: u64, v: u64, d: Option<u64>) -> Option<u64>;
    fn take(&self, k: usize, now: u64) -> Option<u64>;
    fn read(&self, k: usize, now: u64) -> Option<u64>;
    fn renew(&self, k: usize, now: u64, d: Option<u64>) -> bool;
    fn update<R>(
        &self,
        k: usize,
        now: u64,
        f: impl FnOnce(Option<&Record<u64>>) -> (Change<u64>, R),
    ) -> R;
    fn sweep(&self, now: u64) -> SweepStats;
}

macro_rules! adapter {
    ($ty:ident) => {
        impl Slots for $ty<u64> {
            fn new(n: usize) -> Self {
                Self::new(n)
            }
            fn set(&self, k: usize, t: u64, v: u64, d: Option<u64>) -> Option<u64> {
                self.set_at(k, t, v, d)
            }
            fn take(&self, k: usize, t: u64) -> Option<u64> {
                self.take_at(k, t)
            }
            fn read(&self, k: usize, t: u64) -> Option<u64> {
                self.read_at(k, t, |v| v.copied())
            }
            fn renew(&self, k: usize, t: u64, d: Option<u64>) -> bool {
                self.renew_at(k, t, d)
            }
            fn update<R>(
                &self,
                k: usize,
                t: u64,
                f: impl FnOnce(Option<&Record<u64>>) -> (Change<u64>, R),
            ) -> R {
                self.update_at(k, t, f)
            }
            fn sweep(&self, t: u64) -> SweepStats {
                self.sweep_at(t)
            }
        }
    };
}
adapter!(ScanSlots);
adapter!(TreeSlots);
adapter!(InboxSlots);

struct FlatSlots<V>(TreeSlots<V>);
impl<V> FlatSlots<V> {
    fn new(n: usize) -> Self {
        Self(TreeSlots::new_flat(n))
    }
}
impl<V> std::ops::Deref for FlatSlots<V> {
    type Target = TreeSlots<V>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
adapter!(FlatSlots);

type Model = Vec<Option<(u64, Option<u64>)>>;
fn live(r: &(u64, Option<u64>), now: u64) -> bool {
    r.1.is_none_or(|d| d > now)
}
fn deadline(x: u64) -> Option<u64> {
    match x % 6 {
        0 => None,
        1 => Some(0),
        2 => Some(1),
        3 => Some(2),
        4 => Some(20),
        _ => Some(NEVER - 1),
    }
}

fn step<S: Slots>(s: &S, m: &mut Model, random: u64, now: &mut u64) {
    let k = ((random as usize >> 8) & 0xffff) % m.len();
    let d = deadline(random >> 24);
    match random % 7 {
        0 => {
            let expected = m[k].take().filter(|r| live(r, *now)).map(|r| r.0);
            assert_eq!(s.set(k, *now, random, d), expected);
            m[k] = Some((random, d));
        }
        1 => {
            let expected = m[k].take().filter(|r| live(r, *now)).map(|r| r.0);
            assert_eq!(s.take(k, *now), expected);
        }
        2 => {
            let expected = m[k].as_mut().filter(|r| live(r, *now));
            let success = expected.is_some();
            if let Some(r) = expected {
                r.1 = d;
            }
            assert_eq!(s.renew(k, *now, d), success);
        }
        3 => {
            let visible = m[k].filter(|r| live(r, *now));
            let next = visible.map_or(1, |r| r.0.wrapping_add(1));
            let calls = AtomicUsize::new(0);
            let result = s.update(k, *now, |r| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert_eq!(r.map(|r| r.value), visible.map(|r| r.0));
                (Change::Put(next, d), next)
            });
            assert_eq!(result, next);
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            m[k] = Some((next, d));
        }
        4 => {
            let mut count = 0;
            for r in m.iter_mut() {
                if r.as_ref().is_some_and(|r| !live(r, *now)) {
                    *r = None;
                    count += 1;
                }
            }
            assert_eq!(s.sweep(*now).removed, count);
        }
        5 => {
            *now = now.saturating_add((random >> 32) % 5);
        }
        _ => {
            assert_eq!(s.read(k, *now), m[k].filter(|r| live(r, *now)).map(|r| r.0));
        }
    }
    for (k, r) in m.iter().enumerate() {
        assert_eq!(s.read(k, *now), r.filter(|r| live(r, *now)).map(|r| r.0));
    }
}

fn random_trace<S: Slots>() {
    for n in [1, 2, 3, 63, 64, 65, 129] {
        for seed in 1..=4 {
            let s = S::new(n);
            let mut model = vec![None; n];
            let mut now = 0;
            let mut r = seed * 0x1234_5678_9abc;
            for _ in 0..2_000 {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                step(&s, &mut model, r, &mut now);
            }
        }
    }
}

fn short_histories<S: Slots>() {
    // Ten explicit actions, length four; all 10,000 histories per control.
    // Seeds encode a fixed operation/slot/deadline, without sampling a PRNG.
    let encode = |op: u64, slot: u64, deadline: u64, advance: u64| {
        let base = (advance << 32) | (deadline << 24) | (slot << 8);
        base + (op + 7 - base % 7) % 7
    };
    let actions = [
        encode(0, 0, 2, 0),
        encode(0, 1, 3, 0),
        encode(0, 0, 0, 0),
        encode(2, 0, 1, 0),
        encode(2, 1, 4, 0),
        encode(1, 0, 0, 0),
        encode(3, 1, 2, 0),
        encode(5, 0, 0, 1),
        encode(4, 0, 0, 0),
        encode(6, 1, 0, 0),
    ];
    for mut code in 0..10_000 {
        let s = S::new(3);
        let mut model = vec![None; 3];
        let mut now = 0;
        for _ in 0..4 {
            step(&s, &mut model, actions[code % 10], &mut now);
            code /= 10;
        }
    }
}

#[test]
fn scan_differential() {
    random_trace::<ScanSlots<u64>>();
    short_histories::<ScanSlots<u64>>();
}
#[test]
fn tree_differential() {
    random_trace::<TreeSlots<u64>>();
    short_histories::<TreeSlots<u64>>();
}
#[test]
fn inbox_differential() {
    random_trace::<InboxSlots<u64>>();
    short_histories::<InboxSlots<u64>>();
}

#[test]
fn flat_differential() {
    random_trace::<FlatSlots<u64>>();
    short_histories::<FlatSlots<u64>>();
}

fn concurrency<S: Slots>() {
    let s = Arc::new(S::new(16));
    for k in 0..16 {
        s.set(k, 0, 0, None);
    }
    let calls = AtomicUsize::new(0);
    let start = Barrier::new(9);
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let s = &s;
            let calls = &calls;
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for i in 0..2_000 {
                    // Half the operations share one key; half have disjoint keys.
                    let k = if i % 2 == 0 { 0 } else { worker + 1 };
                    s.update(k, 0, |r| {
                        calls.fetch_add(1, Ordering::Relaxed);
                        (Change::Put(r.unwrap().value + 1, None), ())
                    });
                }
            });
        }
        start.wait();
        for _ in 0..200 {
            assert_eq!(s.sweep(0).removed, 0);
        }
    });
    assert_eq!(calls.load(Ordering::Relaxed), 16_000);
    assert_eq!(s.read(0, 0), Some(8_000));
    for k in 1..=8 {
        assert_eq!(s.read(k, 0), Some(1_000));
    }

    // All writers finish before sweep. Every due record is immutable during it.
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let s = &s;
            scope.spawn(move || {
                for i in 0..500 {
                    s.set(worker, 0, i, Some(5 + (i % 3)));
                }
                s.set(worker, 0, 100, Some(5));
            });
        }
    });
    assert_eq!(s.sweep(5).removed, 8);
    assert_eq!(s.sweep(NEVER).removed, 0);
}
#[test]
fn scan_concurrent_updates() {
    concurrency::<ScanSlots<u64>>();
}
#[test]
fn tree_concurrent_updates() {
    concurrency::<TreeSlots<u64>>();
}
#[test]
fn inbox_concurrent_updates() {
    concurrency::<InboxSlots<u64>>();
}

#[test]
fn flat_concurrent_updates() {
    concurrency::<FlatSlots<u64>>();
}

fn certificate_races(make: fn(usize) -> TreeSlots<u64>) {
    let s = make(32);
    std::thread::scope(|scope| {
        for worker in 0..4 {
            let s = &s;
            scope.spawn(move || {
                for i in 0..5_000 {
                    let k = worker * 8 + (i % 8);
                    s.set_at(k, 0, i as u64, Some(1 + (i as u64 % 101)));
                    s.renew_at(k, 0, Some(1000));
                }
            });
        }
        for _ in 0..2_000 {
            s.sweep_at(50);
        }
    });
    s.assert_quiescent_bounds();
    for k in 0..32 {
        s.set_at(k, 0, k as u64, Some(2));
    }
    s.assert_quiescent_bounds();
    assert_eq!(s.sweep_at(2).removed, 32);
    s.assert_quiescent_bounds();
}

#[test]
fn tree_certificate_survives_repair_races() {
    certificate_races(TreeSlots::new);
}

#[test]
fn flat_certificate_survives_repair_races() {
    certificate_races(TreeSlots::new_flat);
}

#[test]
fn tree_ownership_boundaries_and_callback_panic() {
    struct Native {
        bytes: Box<[u8]>,
    }
    let s = TreeSlots::new(3);
    let v = Native {
        bytes: vec![7; 4096].into_boxed_slice(),
    };
    let ptr = v.bytes.as_ptr();
    s.set_at(0, 0, v, Some(1));
    assert!(s.renew_at(0, 0, Some(NEVER - 1)));
    s.read_at(0, 0, |v| assert_eq!(v.unwrap().bytes.as_ptr(), ptr));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.update_at(0, 0, |_| -> (Change<Native>, ()) {
                panic!("callback");
            });
        }))
        .is_err()
    );
    assert_eq!(s.take_at(0, 0).unwrap().bytes.as_ptr(), ptr);
    s.set_at(
        1,
        0,
        Native {
            bytes: Box::new([]),
        },
        Some(NEVER - 1),
    );
    s.set_at(
        2,
        0,
        Native {
            bytes: Box::new([]),
        },
        None,
    );
    assert_eq!(s.sweep_at(NEVER - 1).removed, 1);
    assert_eq!(s.sweep_at(NEVER).removed, 0);
    assert!(s.read_at(2, NEVER, |v| v.is_some()));
    assert_eq!(TreeSlots::<u64>::new(0).sweep_at(NEVER).removed, 0);
}
