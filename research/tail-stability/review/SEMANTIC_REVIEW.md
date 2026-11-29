# Independent semantic review: checkpoint read admission

Reviewed against parent `ac8f72426d1563c524b933df5c50b9980f461033`.
Static reviewer: `tail_source_audit`; 2026-11-30, Asia/Shanghai.
The author is responsible for candidate-positive and broader test receipts.
This reviewer independently ran the two negative controls recorded below;
no performance benchmark was run and no measured gain is claimed here.

## Production change

The meaningful change in `DurableStore::checkpoint` is the acquisition of all
shards with `upgradable_read()` instead of `write()`. `Committer::checkpoint`
has documentation/error wording changes only. The snapshot encoder, WAL frame,
checksum, file synchronization, replacement/rename, directory synchronization,
poisoning, ordinary reads and mutations are unchanged.

**Disposition: no semantic blocker identified under the existing documented
contract.** The detailed source argument and dependency hashes are in
[SOURCE_AUDIT.md](../SOURCE_AUDIT.md). The following points were independently
rechecked against the actual patch:

- All engine mutations require a shard write guard. An upgradable guard
  excludes them, so borrowed snapshot inputs cannot change.
- Checkpoints acquire shard zero first and only one upgradable guard can exist
  on that shard. Two checkpoints cannot serialize or replace the journal at
  the same time. A plain `read()` substitution would not preserve this property.
- All transactions and checkpoints acquire locks in increasing shard order.
  If a checkpoint waits at shard j, it holds only smaller shards. A conflicting
  transaction that already owns j can only need shards greater than j, not
  the checkpoint's prefix. Following this relation cannot form a cycle.
  No upgradable guard is upgraded, so no read-to-write conversion cycle exists.
- A nonempty durable append retains a write guard until synchronization and
  publication finish. Obtaining all upgradable guards therefore drains active
  or queued appends before entering the committer. An empty/all-Keep
  transaction has no append. The committer's existing journal and queue
  assertions remain effective.
- A reader admitted during checkpoint sees resident state that was already
  committed. Its original health check still occurs under its shard read
  guard. A read completing before a concurrent I/O failure becomes known is
  consistent with the prior health-check contract; no response-time global
  health guarantee is added or weakened.
- An encoding error releases the guard vector before another mutation can
  proceed, without poisoning an untouched journal. I/O errors still poison
  the committer. No fallible I/O or health check is removed.
- Key/value borrowing and non-Clone ownership are unchanged. Concurrent
  serialization and reads are shared-reference access under the existing
  non-mutating-serialization and `Sync` requirements. Callback side effects
  and unsupported logical interior mutation remain outside the contract.

## New test review

`tests/checkpoint_read_progress.rs` uses the actual public store and actual
serialization. Its test-only control object is an out-of-band scheduling
instrument; it does not alter the logical serialized payload.

| Test | Actual coverage | Boundary |
|---|---|---|
| `paused_checkpoint_permits_reads_but_excludes_mutations` | Pauses checkpoint inside `Serialize` after all guards are acquired; ordinary and prepared reads proceed, an expired value remains absent, a writer callback cannot enter before release; checks reopen state, for 1 and 16 shards | The TTL entry is already expired before checkpoint. This is not a live-to-expired transition during the pause. The writer assertion observes callback entry, not a lock-wait duration. |
| `concurrent_checkpoints_remain_serialized` | Holds the first serialization; checks the second cannot finish or increase the serializer count before release; joins both successful calls and checks recovered payload | The 100 ms interval is a bounded negative progress observation, not an exhaustive scheduler proof. Plain shared guards should fail this control by allowing snapshot overlap. |
| `encoding_error_releases_checkpoint_guards_without_poisoning` | Forces a real serializer error, then reads, mutates, checkpoints successfully and reopens both values | Does not inject an I/O error or power failure; existing persistence/crash tests cover their own narrower failure scenarios. |

The gate's release guard is a local inside the `thread::scope` body. On body
failure it releases the paused serializer before the scope joins child threads,
avoiding a permanent test hang. Normal execution explicitly releases the gate
before progress assertions and joins. The old exclusive implementation is an
appropriate negative control for read progress; a plain shared implementation
is a distinct negative control for checkpoint serialization. Negative-control
failures must be reported as observations only after actually running them.

The tests do not prove bounded writer fairness, general lock starvation
freedom, stable P99.9, power-loss durability or cross-engine equivalence.

## Executed negative controls

Both controls were actually executed in an independent checkout at the fixed
parent, using an exact copy of the author's test file, Rust 1.100.0, offline
release compilation and one Cargo job. The main research checkout and the
separate parent benchmark tree were not modified. Full commands, compiler
identity, test/source SHA-256, bounded logs and exits are in
[negative-controls.json](negative-controls.json).

| Variant | Selected test | Observed result |
|---|---|---|
| Original all-write-guard checkpoint | `paused_checkpoint_permits_reads_but_excludes_mutations` | Exit 101; expected assertion `checkpoint blocked ordinary or prepared reads`; test completed in 5.00 s; no timeout. |
| Parent with only checkpoint `.write()` changed to `.read()` | `concurrent_checkpoints_remain_serialized` | Exit 101; expected assertion `second checkpoint overtook the paused first one`; test completed in 0.00 s as rounded by the test harness; no timeout. |

The first control also logged a child `SendError` after the main progress
assertion unwound and dropped the result receiver. This secondary panic is
retained in the receipt, not hidden; the primary expected assertion and normal
test-process termination establish the failed progress witness without a hung
paused serializer. Including compilation, elapsed times were 46.962 s and
16.100 s respectively; those are verification durations, not engine latency.

The first control confirms that the test distinguishes the proposed admission
change from the original behavior. The second independently rejects the naive
shared-guard alternative. Neither is a cross-engine tail-performance result.

## Required performance interpretation

Reader admission does not imply a general latency improvement. Concurrent
readers can compete with encoding for CPU and memory bandwidth. A read callback
started during checkpoint can outlive it and delay a queued writer. Report
writer latency and checkpoint completion alongside read latency, throughput
and CPU, including drain after the scheduled arrival window. Separate failures
or unfinished requests cannot be omitted from the denominator.

The pinned `parking_lot 0.13.0` source permits ordinary reads while a checkpoint
owns an upgradable guard, even when a writer is queued: the writer cannot
reserve `WRITER_BIT` until `UPGRADABLE_BIT` clears. After release, no strict
scheduler bound or automatic eventual-fairness guarantee follows. Broader
fair-unlock policy changes are outside this minimal patch.
