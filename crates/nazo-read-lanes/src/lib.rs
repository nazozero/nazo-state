//! Independent shared indicators. Exclusive access always owns primary first.
use parking_lot::{
    RawRwLock as Base,
    lock_api::{self, RawRwLock, RawRwLockUpgrade, RawRwLockUpgradeDowngrade},
};
use std::cell::Cell;
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering::*},
};
type R = <Base as RawRwLock>::SharedGuard;
type W = <Base as RawRwLock>::ExclusiveGuard;
type U = <Base as RawRwLockUpgrade>::UpgradableGuard;
const LANES: usize = 8;
const ENABLED: usize = 3;

/// Only an upgradable guard can advance the mode. No writes may intervene
/// between the overlapping read samples that trigger fan-out.
#[inline]
pub fn read<T>(lock: &RwLock<T>, charge: impl FnOnce(usize)) -> RwLockReadGuard<'_, T> {
    let sample = TICK.get().wrapping_add(1);
    TICK.set(sample);
    if sample & 1023 == 0 {
        maybe_enable(lock, charge);
    }
    lock.read()
}
#[cold]
fn maybe_enable<T>(lock: &RwLock<T>, charge: impl FnOnce(usize)) {
    // SAFETY: inspect the indicator and status only, without touching data.
    let raw = unsafe { lock.raw() };
    if raw.hot.load(Relaxed) == ENABLED || !raw.main.is_locked() || raw.main.is_locked_exclusive() {
        return;
    }
    if let Some(_g) = lock.try_upgradable_read() {
        let level = raw.hot.load(Relaxed);
        if level == ENABLED {
            return;
        }
        if level + 1 == ENABLED {
            raw.lanes.get_or_init(|| {
                let lanes = Box::new(std::array::from_fn(|_| Line(Base::INIT)));
                charge(std::mem::size_of::<Slots>());
                lanes
            });
        }
        raw.hot.store(level + 1, Release);
    }
}
#[repr(align(64))]
struct Line(Base);
type Slots = [Line; LANES];
pub struct Raw {
    main: Base,
    hot: AtomicUsize,
    lanes: OnceLock<Box<Slots>>,
}
thread_local! {
    static INDEX: usize = {
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        NEXT.fetch_add(1, Relaxed)%LANES
    };
    static TICK:Cell<u32>=const{Cell::new(0)};
}
impl Raw {
    #[inline]
    fn slot(&self, idx: usize) -> &Base {
        if idx == LANES {
            &self.main
        } else {
            &self.lanes.get().unwrap()[idx].0
        }
    }

    #[inline(never)]
    unsafe fn release(&self, idx: usize, g: R) {
        unsafe { self.slot(idx).unlock_shared(g) }
    }
    #[inline(never)]
    fn join(&self) -> Option<(usize, R)> {
        let i = INDEX.with(|n| *n);
        let lane = self.slot(i);
        if let Some(g) = lane.try_lock_shared() {
            if self.hot.load(Acquire) == ENABLED {
                return Some((i, g));
            }
            // SAFETY: rejected reader still owns this lane.
            unsafe { lane.unlock_shared(g) };
        }
        None
    }
    #[inline(always)]
    fn take<const TRY: bool>(&self) -> Option<(usize, R)> {
        if self.hot.load(Acquire) == ENABLED
            && let Some(guard) = self.join()
        {
            return Some(guard);
        }
        let g = if TRY {
            self.main.try_lock_shared()?
        } else {
            self.main
                .try_lock_shared()
                .unwrap_or_else(|| self.after_conflict())
        };
        Some((LANES, g))
    }
    #[cold]
    fn after_conflict(&self) -> R {
        // Admission lost to a writer. Avoid immediately contending with its
        // pending release. Keep a finite budget before the normal parking path.
        if TICK.get() < 8 {
            return self.main.lock_shared();
        }
        TICK.set(0);
        for _ in 0..2 {
            for _ in 0..16 {
                std::hint::spin_loop();
            }
            if let Some(g) = self.main.try_lock_shared() {
                return g;
            }
        }
        self.main.lock_shared()
    }
    // Called only while holding main exclusively. No reader can republish hot.
    // Drain each lane: later entrants acquire from this release and must see
    // disabled or a subsequent promotion. No protected data accessed on rejection.
    #[cold]
    fn drain<const TRY: bool>(&self) -> bool {
        if self.hot.swap(0, Release) != ENABLED {
            return true;
        }
        for Line(lane) in self.lanes.get().unwrap().iter() {
            let g = if TRY {
                let Some(g) = lane.try_lock_exclusive() else {
                    self.hot.store(ENABLED, Release);
                    return false;
                };
                g
            } else {
                lane.lock_exclusive()
            };
            unsafe { lane.unlock_exclusive(g) };
        }
        true
    }
}
// SAFETY: all active readers hold either main or a validated shared lane.
// A writer holds main exclusively through revocation, drain and mutation.
// Upgradable guards always use main. Tokens identify the exact acquired lock.
unsafe impl RawRwLock for Raw {
    const INIT: Self = Self {
        main: Base::INIT,
        hot: AtomicUsize::new(0),
        lanes: OnceLock::new(),
    };
    type SharedGuard = (usize, R);
    type ExclusiveGuard = W;
    #[inline]
    fn lock_shared(&self) -> Self::SharedGuard {
        self.take::<false>().unwrap()
    }
    #[inline]
    fn try_lock_shared(&self) -> Option<Self::SharedGuard> {
        self.take::<true>()
    }
    #[inline]
    unsafe fn unlock_shared(&self, (idx, g): Self::SharedGuard) {
        if idx == LANES {
            unsafe { self.main.unlock_shared(g) }
        } else {
            unsafe { self.release(idx, g) }
        }
    }
    #[inline]
    fn lock_exclusive(&self) -> W {
        TICK.set(0);
        let g = self.main.lock_exclusive();
        if self.hot.load(Relaxed) != 0 {
            self.drain::<false>();
        }
        g
    }
    #[inline]
    fn try_lock_exclusive(&self) -> Option<W> {
        let g = self.main.try_lock_exclusive()?;
        if self.hot.load(Relaxed) != 0 && !self.drain::<true>() {
            unsafe { self.main.unlock_exclusive(g) };
            return None;
        }
        Some(g)
    }
    #[inline]
    unsafe fn unlock_exclusive(&self, g: W) {
        unsafe { self.main.unlock_exclusive(g) }
    }
    fn is_locked(&self) -> bool {
        self.main.is_locked()
            || self
                .lanes
                .get()
                .is_some_and(|s| s.iter().any(|l| l.0.is_locked()))
    }
    fn is_locked_exclusive(&self) -> bool {
        self.main.is_locked_exclusive()
            && self
                .lanes
                .get()
                .is_none_or(|s| s.iter().all(|l| !l.0.is_locked()))
    }
}
unsafe impl RawRwLockUpgrade for Raw {
    type UpgradableGuard = U;
    fn lock_upgradable(&self) -> U {
        self.main.lock_upgradable()
    }
    fn try_lock_upgradable(&self) -> Option<U> {
        self.main.try_lock_upgradable()
    }
    unsafe fn unlock_upgradable(&self, g: U) {
        unsafe { self.main.unlock_upgradable(g) }
    }
    unsafe fn upgrade(&self, g: U) -> W {
        let w = unsafe { self.main.upgrade(g) };
        if self.hot.load(Relaxed) != 0 {
            self.drain::<false>();
        }
        w
    }
    unsafe fn try_upgrade(&self, g: U) -> Result<W, U> {
        let w = unsafe { self.main.try_upgrade(g) }?;
        if self.hot.load(Relaxed) != 0 && !self.drain::<true>() {
            return Err(unsafe { self.main.downgrade_to_upgradable(w) });
        }
        Ok(w)
    }
}
pub type RwLock<T> = lock_api::RwLock<Raw, T>;
pub type RwLockReadGuard<'a, T> = lock_api::RwLockReadGuard<'a, Raw, T>;
pub type RwLockWriteGuard<'a, T> = lock_api::RwLockWriteGuard<'a, Raw, T>;
pub type RwLockUpgradableReadGuard<'a, T> = lock_api::RwLockUpgradableReadGuard<'a, Raw, T>;
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        panic::AssertUnwindSafe,
        sync::{Arc, Barrier, mpsc},
        thread,
        time::Duration,
    };

    fn promote<T: Send + Sync>(l: &RwLock<T>) {
        thread::scope(|s| {
            let _r = l.read();
            s.spawn(|| {
                for _ in 0..ENABLED {
                    maybe_enable(l, |_| {});
                }
            })
            .join()
            .unwrap();
        });
        assert_eq!(unsafe { l.raw() }.hot.load(Relaxed), ENABLED);
    }
    #[test]
    fn revoke_does_not_pass_a_borrow() {
        let l = RwLock::new(vec![5u8; 4096]);
        promote(&l);
        let held = l.read();
        assert!(l.try_write().is_none());
        assert!(l.is_locked());
        let (tx, rx) = mpsc::channel();
        thread::scope(|s| {
            s.spawn(|| {
                l.write().fill(9);
                tx.send(()).unwrap();
            });
            let limit = std::time::Instant::now() + Duration::from_secs(5);
            while unsafe { l.raw() }.hot.load(Acquire) != 0 {
                assert!(std::time::Instant::now() < limit);
                thread::yield_now();
            }
            assert!(rx.try_recv().is_err());
            assert!(held.iter().all(|&v| v == 5));
            assert!(l.try_read().is_none());
            drop(held);
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        assert!(l.read().iter().all(|&v| v == 9));
        assert!(!l.is_locked());
    }
    #[test]
    fn fail_upgrade_then_retry() {
        let l = RwLock::new(17);
        promote(&l);
        let r = l.read();
        let u = l.upgradable_read();
        let u = RwLockUpgradableReadGuard::try_upgrade(u).unwrap_err();
        assert_eq!(*u, 17);
        assert_eq!(unsafe { l.raw() }.hot.load(Relaxed), ENABLED);
        drop(r);
        *RwLockUpgradableReadGuard::upgrade(u) = 42;
        assert_eq!(*l.read(), 42);
    }
    #[test]
    fn one_charge_repeated_revocations_and_unwind() {
        let l = RwLock::new(());
        let charged = AtomicUsize::new(0);
        for _ in 0..20 {
            let r = l.read();
            for _ in 0..ENABLED {
                maybe_enable(&l, |n| {
                    charged.fetch_add(n, Relaxed);
                });
            }
            drop(r);
            assert!(
                std::panic::catch_unwind(AssertUnwindSafe(|| {
                    let _g = l.read();
                    panic!("reader")
                }))
                .is_err()
            );
            assert!(l.try_write().is_some());
        }
        assert_eq!(charged.load(Relaxed), std::mem::size_of::<Slots>());
    }
    #[test]
    fn concurrent_publish_revoke_with_more_readers_than_lanes() {
        const N: usize = LANES + 3;
        let l = Arc::new(RwLock::new([0u64; 32]));
        let ready = Barrier::new(N + 1);
        promote(&l);
        thread::scope(|s| {
            for _ in 0..N {
                s.spawn(|| {
                    ready.wait();
                    for _ in 0..12000 {
                        let g = read(&l, |_| {});
                        assert!(g.iter().all(|w| *w == g[0]));
                    }
                });
            }
            ready.wait();
            for i in 1..=4000 {
                if i % 8 == 0 {
                    let _g = l.read();
                    for _ in 0..ENABLED {
                        maybe_enable(&l, |_| {});
                    }
                }
                if let Some(mut g) = l.try_write() {
                    g.fill(i);
                } else {
                    l.write().fill(i);
                }
            }
        });
        assert_eq!(*l.read(), [4000; 32]);
    }
}
