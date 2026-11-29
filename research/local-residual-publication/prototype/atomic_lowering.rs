#![forbid(unsafe_code)]
//! Isolate language-level atomic operations for exact-target assembly inspection.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};

pub fn load_u64(value: &AtomicU64) -> u64 {
    value.load(SeqCst)
}

pub fn store_u64(value: &AtomicU64, next: u64) {
    value.store(next, SeqCst);
}

pub fn store_u32(value: &AtomicU32, next: u32) {
    value.store(next, SeqCst);
}
