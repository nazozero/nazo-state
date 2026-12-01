#![forbid(unsafe_code)]
#[allow(dead_code)]
mod store { include!(concat!(env!("OUT_DIR"), "/store.rs")); }
mod durable;
mod journal;
pub use durable::{DurableStore,DurablePreparedRead};
pub use journal::{Layout,Counters};
pub use store::{Change,DuplicateKey,EntryRef,PreparedRead,Store,SweepStats};
#[cfg(test)]
mod tests;
