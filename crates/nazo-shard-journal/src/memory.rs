//! A shard's incremental snapshot contract.

use std::sync::Arc;

pub type Row = (Arc<[u8]>, Arc<Vec<u8>>);

/// All calls for a particular shard are serialized by its owner. Different
/// shards share no lock. Snapshot rows own their byte buffers, so the caller
/// can perform file I/O after releasing the shard.
///
/// A scan begins at exactly the state seen by `begin_snapshot`. Each key at
/// that cut must be returned once, even if writers subsequently remove or
/// replace it. There is at most one scan in progress per shard. Implementations
/// must bound each scan step by `limit` units of traversal; an entire table
/// scan under the shard's lock would stall writers. Implementations must keep
/// apply atomic and infallible, and must neither re-enter the engine nor do
/// blocking I/O while called under its shard lock.
pub trait ShardState: Default + Send + 'static {
    fn get(&self, key: &[u8]) -> Option<&[u8]>;
    fn apply(&mut self, key: Arc<[u8]>, value: Option<Arc<Vec<u8>>>);
    fn begin_snapshot(&mut self);
    /// Append owned rows to `out`, inspecting at most `limit` positions
    /// including any holes in the implementation. Return true on the last
    /// chunk (including an empty cut); repeated calls after that append no rows.
    /// The caller must supply a nonzero limit.
    fn snapshot_chunk(&mut self, limit: usize, out: &mut Vec<Row>) -> bool;
    /// Complete or abandon the active scan. Drop the result outside the shard
    /// lock, especially on error when many preserved values may still be held.
    fn end_snapshot(&mut self) -> impl Send + 'static;
}
