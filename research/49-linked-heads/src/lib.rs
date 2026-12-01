//! Research-only direct state store for cooperating local Linux processes.
mod disk;
mod format;
mod native;
pub use native::{Change, EntryRef, Native, Owner, ReclaimStats};
#[cfg(test)]
mod disk_cases;
