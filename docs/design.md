# Engine design

## Decision and evidence

The first engine uses native entries in sharded mutable hash tables. This choice
followed an experiment across eight map variants, three read/write ratios,
uniform and hot-key distributions, multiple worker counts, and three shard
counts. It was not inferred from the words “lock-free” or “zero-copy”. See
[the source review](concurrency-research.md) and
[the reproducible screening experiment](../experiments/README.md).

The engine is not presented as a new lock-free algorithm. The measured hypotheses
are fewer hashes and allocations, selective clock reading, affected-shard
transaction isolation, and expiration bookkeeping with no stale timer queue.
The comparison against a complete engine is separate from the map experiment.

## Native representation and lookup

`Store<K, V, S>` contains a fixed power-of-two array of independently locked
tables. Each record contains its cached 64-bit hash, native key, native value,
and an optional monotonic deadline. The default hash builder is the standard
randomly keyed `RandomState`. Applications may supply another builder explicitly
when their key trust model permits it.

A lookup hashes the borrowed query once, selects its shard, obtains a shared
lock, and passes the same hash to `hashbrown::HashTable`. It tests expiration
only if the record has a deadline. A caller-provided closure sees a reference
to the original value; it need not copy a payload, deserialize it, or increment
an `Arc` count. Its result cannot borrow that protected value.

Repeated-query experiments found a meaningful cost in hashing the same key on
every access. `prepare_read` amortizes that work without weakening the hasher:
its private fields borrow the selected shard and the stable query and retain
the computed hash. A handle can only read its originating store. It retains no
entry pointer, so table growth, deletion and reinsertion require no invalidation
mechanism. Each call still locks, looks up the current entry, and checks TTL.
The prepared benchmark records both setup time and handle storage; ordinary
lookup remains a separate result. Durable prepared reads retain the same health
check as ordinary durable reads.

Shard selection takes bits starting at bit 32. This avoids consuming the low
bucket-index bits and the highest seven fingerprint bits used by the measured
64-bit SwissTable implementation. Choosing the highest bits for both shards and
fingerprints would make every shard's fingerprint filter unnecessarily weak.

Records are held directly in the table. Replacement of an existing key changes
the value in place after the update callback completes; no reclamation epoch or
new immutable map node is required. Keys and values can themselves contain
allocations, as chosen by the application. Resizing a shard still moves its
records and holds that shard's write lock. The implementation does not claim
incremental resizing.

256 shards is the initial default. It balances the measured single-worker path,
concurrent access and empty-store metadata. The explicit constructor allows
capacity reservation and shard selection; 1024 shards performed better in some
eight-worker uniform screening cases. No adaptive splitting mechanism is added
without evidence that its coordination and memory costs improve full workloads.

## Mutation and transactions

The single-key mutation path keeps the located safe bucket index between lookup
and replacement. No insertion, deletion or resize occurs during that interval.
The index is discarded after a structural change. This uses hashbrown's public
safe API; this crate forbids `unsafe` code.

Update callbacks observe immutable entry references and return `Change` values.
They execute once. The engine performs no staged mutation until the callback
returns successfully. Interior mutability, external aliases and callback side
effects cannot be rolled back by the store and are outside that guarantee.

A fixed-size transaction declares its complete key array. The engine hashes
each key once, rejects duplicates, sorts and deduplicates shard IDs, and takes
write locks in increasing shard order. It then samples one monotonic time and
constructs the read view. The callback returns one change per declared key.
All changes publish while all locks remain held. Ordinary single-key operations
use those same locks and therefore cannot cross a transaction's publication.

The commit loop re-probes each key after earlier structural changes, because
an earlier insertion can resize a shared shard. Reusing pre-transaction bucket
indices here would be incorrect. Replaced values and removed records are dropped
after releasing all locks. This keeps expensive destructors out of the protected
publication interval. Hashing, equality and destructors must obey normal Rust
collection contracts; arbitrary panics from those implementations are not a
transaction rollback mechanism.

Only affected shards are acquired. A fixed single-key operation does not pass
through a global transaction gate. Read-only transactions still acquire write
locks in this first implementation; this keeps a single clear isolation path.
Callbacks must not re-enter the same store.

## Expiration without stale timer records

Logical expiry and physical reclamation are separate. Every ordinary operation
checks a record's deadline under its lock. A delayed maintenance call cannot
make an expired value visible or prevent a new conditional claim.

Each shard stores one conservative earliest-deadline bound. A new earlier
deadline lowers the bound. Deleting a record or renewing it to a later deadline
does not repair the bound immediately: it may become early, but never late.
The bound is an atomic count of nanoseconds from the store's creation instant;
the largest integer means no deadline and finite values saturate one below it.
Saturation and pre-origin deadlines can cause early scans, never skipped expiry.
The write guard serializes both lowering and upward repair of this scalar.
An unready shard needs no sweep lock. A due shard takes its write guard and
rechecks the bound before scanning exact native `Instant` deadlines.
When a caller sweeps a due shard, one table pass removes expired records and
recomputes the exact minimum of the survivors. Removed values are destroyed
after the shard lock is released.

This trades an occasional early scan for O(1) expiry metadata per shard and
no per-renewal timer allocation. Repeated renewal of one long-lived key does not
create an unbounded heap of obsolete timers. A shard without deadlines requires
no scan. The design does not promise a fixed-time sweep: its budget is a number
of shard positions, and a due shard requires O(table capacity) work. Large
synchronized expirations, very large shards and sparse expirations matter. The
[expiry experiment](expiry-experiment.md) compares this path against a bounded
generation heap and an exact tree index. It finds a substantial single-shard
sparse-expiry weakness as well as an advantage for frequently renewed entries.

The host decides when to call `sweep`. There are no hidden threads, executor
dependencies or cached-clock freshness assumptions in the memory engine.

## Optional synchronous persistence

`DurableStore<K, V>` reuses the same table, lock and mutation machinery. Serde and
Postcard apply only to journal encoding and recovery; live reads use native
values. The memory-only crate feature set does not include serialization.

For a durable write, the affected shard locks remain held while the complete
staged change set is encoded, appended as one checksummed journal frame, and
synced. Only then are the changes applied to memory. Encoded buffers enter a
shortly held coordinator mutex in ticket order. A caller which obtains journal
ownership writes the currently queued complete frames and synchronizes them
together. Other callers can enqueue while the owner is in I/O. Successful sync
advances the completed-ticket watermark and wakes waiters. A caller succeeds
only when its own ticket is covered; the owner returns leadership after one
batch rather than retaining its business locks while serving an endless queue.

There is no dedicated writer, formation delay or minimum group size. A lone
caller synchronizes its own transaction immediately. A small RAII guard returns
ownership, marks the coordinator failed and wakes all waiters if the owner
unwinds. No user callback or serializer runs while this guard owns the journal.
Tests verify that eight already queued transactions use one real sync and cannot
acknowledge before it completes.

Lock order is always affected shards in increasing order, followed by the
coordinator. Writers in the same queued group already hold their shard sets, so
those sets are disjoint. Their in-memory publication order can differ from WAL
order without changing the result. Overlapping transactions cannot queue until
the earlier transaction releases its shards. Checkpointing acquires every shard
first; consequently no writer can still own or await the journal at that point.

One frame contains a complete transaction. The frame header carries its length,
the bitwise inverse of that length, and a CRC32 of the payload. The file begins
with a versioned magic. Recovery rejects invalid complete records; an incomplete
final append is truncated to the previous valid boundary. Checksums detect
accidental damage; they are not authentication against a malicious file editor.

An append or checkpoint I/O failure poisons the durable handle. Its result can
be uncertain on disk, so the application must close and reopen before using it
again. Serialization failure occurs before append and does not poison the log.
No memory-only escape hatch exposes the underlying store.

The directory has a stable `.lock` inode. This matters because a checkpoint
replaces the WAL inode. The checkpoint writes and syncs a complete snapshot to
a temporary file in the same directory, atomically renames it, syncs the
directory, and then switches the live journal file. Parent directory creation
and journal initialization are also synced. Only operating systems and file
systems supporting these operations can provide this persistence contract;
the implementation returns errors instead of silently relaxing it.

Deadlines are encoded as UTC timestamps, preserving downtime across recovery.
The wall clock must be trustworthy across restarts; running entry checks use
the monotonic clock. Clock conversion is subject to the sampling interval
between wall and monotonic clocks. Checkpointing is explicit and blocks affected
operations while encoding and syncing; it is not described as a background or
incremental checkpoint.

The first implementation synchronized each transaction separately. The measured
concurrent-writer bottleneck motivated the caller-driven grouping above. Its
same-contract comparison is retained separately from the original screening
runs. Incremental checkpoints remain unimplemented; their extra state and
failure transitions need their own evidence.

## Validation boundaries

The [semantic contract](semantics.md) is tested with sequential models,
concurrent histories, lock-order and panic cases, expiry/renewal races,
checksummed recovery, torn final frames, real I/O failures and child-process
termination. A process kill does not emulate power loss, controller cache loss
or filesystem corruption. Performance and stability claims refer to the exact
retained experiments and their recorded duration, not an inferred production
service life.
