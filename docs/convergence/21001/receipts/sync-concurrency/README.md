# Borrowed snapshots racing durable owned batches

Run the external application against the clean, detached #83 source. The helper
creates a temporary consumer crate outside the production workspace, resolves
its path dependency, checks registry versions/checksums against the fixed core
lockfile and compiles with Rust 1.100.0. It uses one locally owned directory on
the specified filesystem per layout.

```sh
python3 run.py --source /path/to/clean/c0e4b1f2 --data-root /path/on/ext4 --out /fresh/receipt
```

For the one-shard store both keys necessarily share a guard. For the 16-shard
store the driver tests candidate keys until an update on the second key
successfully finishes while another thread still holds the first key's read
guard. This positive observation establishes different shards for the
selected pair despite independently randomized hash seeds. The update returns
Keep and creates no WAL frame.

Both layouts hold first a writer's replacement and then its removal inside its
Serialize implementation after the write guards have been acquired. A reader
attempts a reverse-order snapshot with a repeated key. Each time it stays
pending throughout the 40 ms hold after signalling readiness. Resuming the
writer yields the complete pair for replacement and all empty for removal.

In a separate finite stress stage the writer commences each of 16 blocks
alongside a reader under a barrier. Per block the writer executes eight whole
two-key replacements and eight whole removals. The reader takes 256 snapshots.
Every even stored value identifies its generation and its paired odd value
must be exactly one greater, while repeated positions must agree. Valid live
epochs must also fall inside that block. The block ends with a second barrier.
The log records live/empty snapshot counts for every block. Stress ordering
among the calls is scheduled by the OS. This fixture also reopens the final
absent state, writes and closes another full generation, then reopens and reads
that exact generation. Its independent WAL parser verifies the two-operation
count and CRC/length for all 259 frames in each layout.

This is a functional check of the inline native durable path, outside the
performance comparisons. Once finished the helper removes only its owned
temporary database directories. The receipt includes executable and source
hashes, lock receipt, storage conditions, per-layout counters and WAL digests.
