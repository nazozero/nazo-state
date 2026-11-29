//! Compile independently to inspect precise atomic lowering, not a benchmark.
#![forbid(unsafe_code)]
use std::sync::atomic::{AtomicU64, Ordering};
#[inline(never)]
pub fn load_sc(a: &AtomicU64) -> u64 {
    a.load(Ordering::SeqCst)
}
#[inline(never)]
pub fn load_acquire(a: &AtomicU64) -> u64 {
    a.load(Ordering::Acquire)
}
#[inline(never)]
pub fn load_relaxed(a: &AtomicU64) -> u64 {
    a.load(Ordering::Relaxed)
}
#[inline(never)]
pub fn store_sc(a: &AtomicU64, v: u64) {
    a.store(v, Ordering::SeqCst);
}
#[inline(never)]
pub fn store_release(a: &AtomicU64, v: u64) {
    a.store(v, Ordering::Release);
}
#[inline(never)]
pub fn store_relaxed(a: &AtomicU64, v: u64) {
    a.store(v, Ordering::Relaxed);
}
#[inline(never)]
pub fn swap_acqrel(a: &AtomicU64, v: u64) -> u64 {
    a.swap(v, Ordering::AcqRel)
}
