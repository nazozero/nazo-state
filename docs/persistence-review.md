# Persistence path review

This is a final static review of the production sources at
`41c99b45d80a5611ce38c6999885c15463cc3c12`. It covers
[`commit.rs`](../src/commit.rs), [`journal.rs`](../src/journal.rs),
[`durable.rs`](../src/durable.rs), and the mutation/publication paths in
[`store.rs`](../src/store.rs). The review found no reproducible blocking defect
under the [documented contract](semantics.md). No production or measurement source
was changed in this pass, and no tests or profiling were run alongside the frozen
local performance study.

The result is source analysis supported by the existing executable tests. It is
not a formal proof, a power-cut experiment, or evidence that every filesystem and
device implements the required sync guarantees. The earlier independent review
and its resolved findings remain in [review.md](review.md).

## Commit and publication

| Path | Ordering checked | Consequence |
| --- | --- | --- |
| Queue entry | Health check, checked ticket increment, payload insertion and ticket publication occur under one coordinator mutex. | An accepted ticket has exactly one queue entry; ticket overflow cannot wrap or touch the WAL. |
| Batch election | A caller takes the only `Journal`, the complete pending queue and its last ticket under that mutex. | There is one writer, and the captured watermark covers exactly the selected frames. |
| Durable completion | `append_batch` writes complete transaction frames and calls `sync_data`; only successful return advances `completed`. | A notification or queue insertion cannot acknowledge unsynced bytes. |
| Waiting caller | Each caller tests failure and its own completed ticket while holding the coordinator mutex; the condition-variable wait releases that same mutex atomically. | A wake-up is a reason to recheck predicates, not an acknowledgement; the completion notification cannot be lost between checking and waiting. |
| Publication | The core calls its fallible `before_publish` hook before applying staged changes, while retaining the affected shard locks. | Durable changes become visible only after successful journal completion. |
| Leadership handoff | A leader finishes the batch containing its own request, returns journal ownership, wakes followers and returns to its caller. | It can publish and release its business locks instead of indefinitely flushing later requests while retaining them. |

A batch is a sync optimization, not a larger transaction. Each transaction keeps
its own length, checksum and payload frame. After an interrupted batch, recovery
may retain a prefix of complete unacknowledged transactions; it must not retain
only some operations from one transaction. Each public transaction is serialized
as one vector of operations in one frame. Recovery decodes that entire vector
and rejects unconsumed trailing bytes before applying it to the private, not-yet-
returned store. A later recovery failure never publishes a partially opened
`DurableStore`. See the implementations of `append`, `append_batch`,
`DurableStore::transaction`, and `DurableStore::open_with_shards` in the files above.

### Why publication can differ from WAL order

Callers acquire their declared shard sets before entering the commit queue, and
hold those guards through journal synchronization and memory publication. Two
requests that hold an overlapping shard cannot be eligible for the same batch
at the same time. This applies to all declared transaction keys, including keys
whose returned change is `Keep`, not just the keys actually changed.

Consequently, requests that can publish in a different order have disjoint shard
sets. Their mutations commute. Reads or later transactions touching a request's
keys remain blocked until that request publishes and releases its guards.
Multiple changes within one transaction publish while all its guards remain
held. This is the necessary link between a durable ticket and the core's
isolation guarantee; a standalone queue implementation would not establish it.
The relevant code is `Store::mutate` and `Store::transact` in
[`store.rs`](../src/store.rs), together with the durable hooks in
[`durable.rs`](../src/durable.rs).

## Failure, unwinding and ambiguous results

`Journal` sets its local poison flag before append/checkpoint I/O and clears it
only after the complete success sequence. A write, sync, rename or directory-sync
error therefore leaves that handle unusable. The committer publishes a failure
flag with `Release`, discards pending byte buffers and wakes all followers.
Readers and subsequent operations observe the flag with `Acquire`. Followers
check failure before the completion watermark, so they do not publish staged
state after learning that the writer has failed. This ordering is implemented in
`Leadership::finish`, `Leadership::drop`, and `Committer::append` in
[`commit.rs`](../src/commit.rs).

The `Leadership` guard restores the journal ownership slot and notifies waiters
if the leader unwinds. No user callback, `Serialize` implementation or user value
destructor executes while that guard is flushing a batch: the queue owns byte
vectors. Normal synchronous calls have no asynchronous cancellation boundary.
A process abort or kill is handled by reopening the WAL, not by an in-process
RAII guarantee.

An error is deliberately ambiguous. Some complete frames can reach storage before
an I/O failure. A successfully synced caller can also observe a later global
failure before its final health check, and return an error despite its mutation
being durable. Recovery may contain such a mutation. Applications cannot treat
`Err` as proof that a transaction was absent and blindly retry a non-idempotent
operation. This is already part of the [durability contract](semantics.md).

Normal and prepared durable reads check the failure state under their shard read
protection before invoking the user's read callback. The prepared-query path
therefore does not bypass fail-stop behavior. Public mutations perform a health
check before work and after publication; their commit hook performs another
check when entering the queue. `sweep` and `resident_len` check health before their
respective observation/reclamation operations. A call concurrent with a newly
reported failure may already have observed the preceding healthy state; this is
not a promise of instantaneous cancellation of every running call. These paths
are visible in [`durable.rs`](../src/durable.rs).

Encoding errors and deadline-conversion errors before queue entry do not touch
the WAL and do not poison an otherwise healthy journal. Ticket exhaustion also
returns before queueing; reopening resets the in-memory ticket sequence. These
cases differ from an uncertain I/O outcome without requiring a second log format.

## Checkpoint exclusion and durable replacement

`DurableStore::checkpoint` acquires every shard in increasing order, matching the
order used by transactions. All normal journal append callers still own at least
one affected shard until they finish publication; empty and all-`Keep`
transactions enqueue nothing. Acquiring every shard therefore excludes active
and pending append callers. The private committer method also requires journal
ownership to be available and the pending queue to be empty. That check is a
guard on the caller's all-shards precondition, not a general concurrent-checkpoint
protocol. See both checkpoint methods in [`durable.rs`](../src/durable.rs) and
[`commit.rs`](../src/commit.rs).

The lock order is shards first, coordinator second. A leader performs file I/O
without taking another business shard. Returning journal ownership never requires
an additional shard lock. The reviewed paths contain no coordinator-to-shard
acquisition that reverses this order.

With all shards held, the checkpoint encodes the live state at one expiration
instant. `Journal::checkpoint` then performs the following sequence:

1. Create or truncate `checkpoint.tmp` in the state directory.
2. Write the versioned file header and one checksummed snapshot frame.
3. `sync_all` the replacement file.
4. Rename it over `state.wal` in the same directory.
5. `sync_all` the directory.
6. Adopt the replacement file as the next append target and clear local poison.

Failure before rename leaves the old WAL authoritative. Failure after rename
makes the outcome uncertain, so no later append is accepted by that handle. After
process termination, recovery opens `state.wal`; a leftover temporary file is
never promoted merely because it exists. Under the required rename/sync
semantics, the old and replacement WALs each encode a complete state. Reopening
also synchronizes the selected file and directory before returning a writer.
These operations and their error propagation are in
[`Journal::open` and `Journal::checkpoint`](../src/journal.rs).

Directory ownership uses a separate `.lock` file held for the journal's lifetime.
Replacing the WAL inode therefore does not release ownership or let a second
cooperating instance open the directory. Lock acquisition precedes WAL recovery.
The test `checkpoint_replaces_history_and_preserves_directory_lock` checks this
across replacement. Applications must not unlink or replace the lock file,
rewrite the WAL externally, or otherwise bypass that cooperative ownership rule.

## Recovery, corruption and TTL

The WAL has an eight-byte magic/version and a 20-byte frame header containing a
little-endian length, its bitwise inverse and a CRC32 of the payload. Recovery
rejects an incomplete or unknown file header, a full header with inconsistent
length fields, a complete payload with a checksum mismatch, and an invalid typed
payload. It does not skip corruption and search for another frame. Only a final
short frame header or a final payload shorter than its validated length is
truncated. The subsequent `open` file sync covers that truncation before any new
writer is returned. See `recover` in [`journal.rs`](../src/journal.rs).

The length is bounded by the remaining file before allocating or reading the
payload; conversion to the current address space is checked. CRC32 is accidental
corruption detection, not authentication or proof against deliberately chosen
collisions. The code does not impose an application schema migration system or
a hostile-input memory budget: reopening requires the same compatible key/value
schema, and sufficiently large valid records require sufficient memory.

Durable TTLs store absolute `SystemTime` deadlines and map them to a monotonic
deadline using a captured wall/monotonic pair on reopen. An expired `Put` removes
any earlier replayed value for that key instead of simply being skipped. A put
whose deadline has already passed before encoding is logged as a deletion.
Checkpoint filters expired entries using one captured monotonic instant.
These details prevent the earlier version of a key from reappearing merely
because a later overwrite expired; the integration test
`expired_overwrite_never_revives_previous_value` exercises this case in
[`tests/persistence.rs`](../tests/persistence.rs).

Downtime accounting still relies on a trustworthy wall clock. Arbitrary clock
rollback across restarts is outside that guarantee. Within a running store,
visibility uses monotonic deadlines and does not depend on how promptly physical
cleanup runs. The supported clock model is specified in
[semantics.md](semantics.md), not inferred from successful throughput runs.

## Executable evidence and remaining limits

The existing tests relevant to this review are:

| Evidence | What it checks | What it does not establish |
| --- | --- | --- |
| Journal framing/tail tests in [`journal.rs`](../src/journal.rs) | Empty frames, transaction boundaries, every tested cut of a final header/payload, complete checksum/length corruption rejection and subsequent append after tail repair. | Every possible filesystem torn-write or device-corruption pattern. |
| Real descriptor/path failures in [`journal.rs`](../src/journal.rs) and [`commit.rs`](../src/commit.rs) | A read-only descriptor rejects actual writes; blocked temporary creation and a failed rename poison the handle; every queued follower wakes on batch failure. | Directly injected `sync_data`, `sync_all` or post-rename directory-sync errors. Those branches were reviewed, not independently fault-injected. |
| Group-commit tests in [`commit.rs`](../src/commit.rs) | Eight deliberately queued callers share one real sync; 8 × 32 accepted frames replay exactly once; leader unwinding, checkpoint handoff and ticket exhaustion. | Scheduler fairness, all thread interleavings or formal linearizability proof. |
| Public API tests in [`tests/persistence.rs`](../tests/persistence.rs) | Typed multi-key recovery, TTL overwrite behavior, checkpoint/reappend and fail-stop visibility through ordinary/prepared reads and mutations. | Arbitrary application-defined `Hash`, `Eq`, `Drop` or Serde behavior. |
| ACK/kill tests in [`journal.rs`](../src/journal.rs), [`commit.rs`](../src/commit.rs) and [`tests/crash.rs`](../tests/crash.rs) | Buffered complete ACKs are collected after killing child writers; every acknowledged frame survives; token-consumption/receipt transactions recover together; a kill around checkpoint-temporary-file creation preserves acknowledged state. | Physical power loss, loss of the kernel page cache, exact coverage of every checkpoint syscall boundary, or a broad hardware failure matrix. |

The correctness workflow associated with the reviewed branch commit completed
successfully: [CI run 46158483898](https://github.com/nazozero/nazo-state/actions/runs/46158483898).
Its configured gates include no-default-feature tests, all-feature debug/release
tests, formatting, Clippy, benchmark tests and experiment compilation; see
[the workflow](../.github/workflows/ci.yml). The workflow uses a pull-request
checkout, so the checked-out merge SHA must be distinguished from the branch SHA
when reproducing its exact binary. Earlier local executions also exercised the
real journal on the workspace filesystem. This review itself did not rerun those
gates during timed experiments.

The generic-value trust boundary remains material: key hashing/equality and
destructors must obey the collection contract and must not panic or re-enter;
serialization must not mutate stored values; callbacks must not re-enter the
store. Interior mutation through shared references or external aliases is outside
transaction rollback and durability. Publication can allocate after syncing, and
the implementation does not promise recovery from process-wide allocator
failure. A successful finite checkpoint soak and a clean reopen, when available,
add useful operational evidence but cannot turn these scoped checks into a claim
of indefinite stability or power-loss validation.
