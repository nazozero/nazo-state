//! Compiler evidence only; not a hardware performance measurement.
use std::sync::atomic::{AtomicU64,Ordering};
#[unsafe(no_mangle)]
pub fn round4_load_sc(value:&AtomicU64)->u64 {value.load(Ordering::SeqCst)}
#[unsafe(no_mangle)]
pub fn round4_store_sc(value:&AtomicU64,next:u64) {value.store(next,Ordering::SeqCst)}
#[unsafe(no_mangle)]
pub fn round4_fetch_add(value:&AtomicU64)->u64 {value.fetch_add(1,Ordering::Relaxed)}
