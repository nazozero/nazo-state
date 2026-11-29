# Complete-engine execution-path review

This is a read-only source review of the frozen R8 engine and comparison paths.
It introduces no implementation, algorithm, structure or measurement. Its purpose
is to identify the work actually performed, distinguish required guarantees from
implementation overhead, and constrain subsequent attribution to the complete
observations. It does not assign CPU percentages from source length or extrapolate
allocation counts into an overall performance result.

**Finding:** the current engine already reuses a single-key lookup and valid
transaction bucket positions, avoids clocks on ordinary permanent-key reads,
skips not-due TTL shards before lock admission, and retires successfully displaced
values after releasing locks. R8 additionally reuses staged transaction values as
retirement storage. The remaining full path still includes hashing, lock traffic,
table probes, ownership work and, in durable mode, encoding, a serialized journal,
sync completion and failure publication. Those costs must be assessed together.

The source input map, upstream source hashes and the exact P8 R1 comparison are
in [COMPLETE_ENGINE_SOURCE_BINDINGS.json](COMPLETE_ENGINE_SOURCE_BINDINGS.json).
The principal engine identity is `src/store.rs` SHA-256
`7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`.
The external adapter is the final `engines.rs` identity
`e67b13a08a73b814f841757315681d04a6efcdf64f98ba80dba53546eb25bfb8`,
qualified with ELF `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4`.

## 1. Measurement boundary precedes the engine

The external worker chooses a key, derives the write/version choice, and then
calls the public adapter operation. The full phase's CPU and throughput include
generation, bookkeeping and maintenance. Per-operation latency starts immediately
before the adapter call and ends after it returns; RNG selection and subsequent
delta accounting are outside that individual latency interval. The throughput
pass has no per-operation clock. These are different views of the same workload,
not interchangeable estimates of engine-only CPU. [H3]

For Nazo byte writes, `d.value(...).to_vec()` is inside the adapter call and before
the store's shard lock. It is therefore part of both measured operation latency
and phase CPU. The discarded `Option<Vec<u8>>` returned by `insert` is destroyed
before the adapter returns. Kevy's borrowed-slice `set` makes its owned copy inside
its shard lock. RESP writes copy request bytes into the client's reusable buffer,
cross TCP, and create/own server-side data. None of these paths is measured only
at the final table assignment. [H1] [H2]

Timed reads consume value length and endpoint fingerprints; full verification and
the terminal scan check complete bytes. Native/Kevy reads can lend a slice under
their lock, whereas a server GET must transport the full reply. The resulting
public-path difference is real, but it cannot be called a table-lookup advantage
or removed by subtracting a guessed TCP baseline. Tx2 is one transaction and churn
is one GETDEL-plus-SET pair. Pipeline latency is whole-batch completion. The
semantic review gives the complete measurement limits. [H1] [H2] [H3] [S]

## 2. Nazo ordinary read

The path is `Store::read -> prepare_read -> PreparedRead::read`. [N1]

1. `RandomState::hash_one(key)` computes the query hash. The same hash chooses
   the shard using middle bits and is passed into the table lookup.
2. A borrowed prepared handle contains the shard reference, query reference and
   hash. Constructing it does not allocate or cache a table position/value.
3. Acquire that shard's shared `parking_lot::RwLock` guard.
4. `HashTable::find(hash, Eq)` searches the table. This is one lookup invocation;
   collisions can still require several control-group or equality examinations.
5. A missing entry has no clock read. A present permanent entry also has no
   clock read. A present TTL entry calls `Instant::now()` and is live only when
   `now < deadline`; it is not physically removed by the read.
6. Invoke the caller once while the shared guard remains held. The borrowed
   value cannot escape through the API's result lifetime. Release the guard
   when the prepared read returns.

There is no engine-mandated heap allocation, value clone, byte decode, expiry
summary update or retirement work on this memory read. The callback may of course
perform its own work. A caller explicitly retaining a `PreparedRead` avoids later
hashing, but still locks, probes and checks the current TTL on every invocation.
The external primary harness calls ordinary `read`, so it does not silently turn
the public key workload into a prehashed-query workload. [N1] [H1]

`DurableStore::read` adds an Acquire health check inside the underlying read
callback, after lookup and before invoking the user callback. It does not decode
the journal or copy stored values. A prepared durable read retains that health
check. Neither API promises that no unrelated persistence failure can occur after
this observation but before the caller receives its result. [N2] [N3]

## 3. Nazo existing-key overwrite and adjacent branches

`insert` constructs a staged `Put` and calls `mutate`; `update` reaches the same
path with a user callback. The concrete byte input was already allocated by the
external adapter. [N1] [H1]

1. Hash the owned incoming key once, route using that hash, and acquire one
   exclusive shard guard.
2. `find_bucket_index` locates the physical resident record once. `get_bucket`
   reads that saved location without a second key search. Logical liveness is
   checked: no clock for permanent entries, one clock for an existing TTL entry.
   An expired resident is presented to the callback as absent.
3. Invoke the callback exactly once to obtain `(Change, R)`. `Keep` returns
   without publication, TTL-summary modification or journal work.
4. For a non-Keep change, execute `before_publish` before changing the record.
   The memory store's hook is an infallible no-op; durable work is described below.
5. For `Put`, `note_expiry` does nothing for `None`. For a deadline it converts the
   deadline to the store-origin tick and lowers the shard's summary when needed,
   using a Relaxed load and Release store under the exclusive guard. It does not
   perform an atomic read-modify-write.
6. Existing-key publication updates the deadline and uses `mem::replace` to move
   the new value into the saved bucket and take ownership of the old value. It
   needs no table growth or additional retirement vector.
7. Explicitly release the shard guard. A live old value is returned to the caller;
   an expired old value is destroyed after unlock. `update` discards an unused
   old value outside the lock. The caller-owned input key and any removed key
   also end after the guard is released on the successful paths.

A missing Put instead uses `insert_unique` and may grow the table. Rehashing
resident entries uses each `Record.hash`; it does not call the user's hash again
for every resident key. `V` is moved, not cloned by the engine; a move of a large
inline `V` can still generate substantial machine-level copying. An actual
Delete takes the removed record, keeps its key/value owned until unlock, and
returns or discards the old value according to liveness. Borrowed-key `remove`
likewise hashes, locks, removes, checks liveness, unlocks, then returns/destroys.
[N1]

The P7 rejected-candidate fix remains present: `insert_if_absent` carries an
unused candidate through `R = Option<V>`, so a rejected candidate is destroyed
after unlock and synchronously before normal return. This does not establish
that every failure or unwind path drops staged user values outside locks.
In particular, a `before_publish` error unwinds locals while the shard guards
are still in scope. The public prohibition on panicking/reentrant hash, equality
and destructors remains in force. [N1] [N2]

## 4. Nazo two-key transaction

The full transaction path is `transaction -> transact`; it is not two independent
single-key updates. The following describes ordinary `N = 2`; larger const-generic
transactions execute the same declared-key protocol. [N1]

1. Hash both keys once. Reject duplicate logical keys before locking, testing
   equality only when their hashes agree. The general duplicate check is pairwise.
2. Derive both shard IDs, sort the order, allocate the existing guard vector with
   capacity `N`, and acquire each distinct shard exactly once in global order.
   A same-shard pair still uses that vector; it does not take the lock twice.
3. Map each declared key to its held guard using binary search. Capture **one**
   `Instant::now()` for all logical entry observations, including transactions
   whose records happen to have no TTL.
4. Find each initial bucket position once and build the callback's entry array
   with the shared observation time. Invoke the callback once, producing its
   existing `[Change<V>; N]` staging array and return value.
5. An all-Keep transaction returns without commit/publication. Otherwise call
   `before_publish(&keys, &changes)` with the complete staged changes while the
   entire affected lock set is still held.
6. Publish changes in declared-key order. A saved index is reused only while its
   shard has undergone no structural insertion/removal. Value/deadline replacement
   keeps positions valid. Real deletion or missing-key insertion invalidates that
   shard's remaining positions, and later keys in it are located again. An
   absent Delete does not invalidate an unchanged table.
7. An existing Put swaps its new value with the stored value. The old value stays
   in that same callback-created `Change` slot. A missing Put replaces its slot
   with `Keep` and moves the new value into the table; table growth can allocate.
8. Only a Delete that actually finds a record needs `retired_records`. The vector
   starts empty and unallocated; on the first real deletion it reserves `N`
   records, then receives each removed record. It is never drained during this loop.
9. After **all** publication, execute `drop(locked)`, then `drop(changes)`, then
   `drop(retired_records)`. Thus displaced values/records are synchronously
   destroyed only after the whole declared lock set is released. Return only
   after those destructors complete.

The R8 storage change removes two unconditional retirement-vector allocations
from non-Keep transactions and introduces no extra large-value array or unsafe
guard storage. Replacement/new/absent-delete transactions need only the retained
guard-vector allocation, excluding callback values and any table growth. Real
deletions additionally allocate the one lazy record vector. The allocation census
establishes this for its concrete types; it is not a universal byte-size formula
for arbitrary `K`/`V` or a whole-engine speed result. [N1] [R]

Reusing a position after structural change, unlocking only some affected shards
before publication completes, running the callback again after contention, or
retiring old values in the background would each change a correctness/lifetime
property. The current normal path preserves them. On a commit error no staged
change has been published; staged candidates and the callback result may still
be destroyed before the held guards unwind. This error-path limitation was not
removed by retirement reuse. [N1] [R]

## 5. Nazo TTL sweep

Logical expiration and physical reclamation remain separate. Reads enforce the
deadline even when the sweeper has not visited a shard. [N1]

1. Clamp the shard-position budget and obtain the rotating start with a Relaxed
   cursor `fetch_add`. Capture one `Instant` for the sweep and encode its tick.
2. For each position, load the shard's conservative earliest-expiry summary with
   Acquire. If it lies after the observed tick, skip lock acquisition and the table.
3. For a due shard, acquire its exclusive guard and recheck the summary under
   the guard. Another completed sweep may already have made the shard not due.
4. Traverse resident entries of a still-due table through `extract_if`. Remove
   deadlines `<= now`, and compute the earliest remaining deadline. Collected
   records occupy a temporary vector only when there are removals; capacity and
   movement depend on the actual removals and `Record` size.
5. Publish the new summary with Release, including the distinct no-expiry sentinel.
   Release the shard guard before destroying collected expired records. Then
   advance to the next shard position.

The summary is a lower bound: renewing or deleting the earliest entry can leave
it conservatively early until a scan repairs it. That can cause an extra due
scan, not a late logical read. No timer record is appended on every renewal.
The summary is one atomic scalar per aligned shard. Work is bounded by visited
positions and the capacity of due tables, not by elapsed time; `examined` reports
resident-entry count, not an exact count of control bytes/cache lines inspected.
[N1]

`DurableStore::sweep` checks journal health and invokes this same physical cleanup.
It does not append a new delete for each expiration: the persisted absolute
deadline already determines whether the value is logically live after reopen.
Removing deadline encoding or logical read checks because a periodic sweep exists
would weaken the contract. [N2]

## 6. Nazo successful synchronous write

For the external durable `insert`, the memory mutation described above is nested
inside the following durability path. The affected shard guards stay held through
encoding, waiting and actual synchronization. [N2] [N3] [N4]

1. `DurableStore::change` checks the shared failure flag, then enters `mutate`.
2. After locating and staging the change, its `before_publish` callback captures
   `SystemTime::now()` and `Instant::now()`. Both are currently taken even for
   a permanent Put. A TTL deadline is converted to an absolute wall timestamp;
   an already-expired staged Put is encoded as Delete.
3. Build a borrowed operation describing key/value/deadline and serialize with
   Postcard into an owned byte vector. Single-key encoding uses a stack operation
   slice; a durable transaction also constructs its operation vector. No stored
   `K` or `V` clone is required, but serialization reads/copies their representation.
   Serialization completes before acquiring the global commit mutex.
4. `Committer::append` locks state, checks health, assigns a monotonic ticket and
   pushes the encoded buffer into the pending vector. The uncontended source path
   has the outer entry health check, an admission health check and a loop health
   check; wake/recheck cycles can add more. These are real Acquire observations.
5. A caller taking the available journal becomes leader. It takes the queued
   buffers and releases the commit mutex while doing I/O. Other callers may enqueue
   and wait on the condition variable, retaining their own affected shard locks.
6. `Journal::append_batch` marks its handle poisoned during the attempt. For each
   transaction it computes CRC32 over the serialized payload and writes a separate
   20-byte length/complement/checksum header followed by payload. The two
   `write_all` calls may themselves retry partial writes. Then **one `sync_data`**
   covers that batch. Group commit can share a sync; it does not acknowledge a
   ticket merely because its bytes were enqueued or written to a user-space buffer.
7. Leadership reacquires commit state, publishes the completed ticket frontier
   on success or failure state on error, restores the journal, releases state and
   wakes waiters. Each follower must observe its own ticket completed and health
   before returning from append. No caller thread is an optional detached flusher.
8. Only after successful append does `mutate`/`transact` publish staged memory
   changes. It then releases shard guards and handles normal-path retirement.
   `DurableStore` performs its final health check before returning success.

The encoded payload and batch-vector allocations, CRC scan, file writes, mutex
traffic, completion frontier and waiter wakeups are distinct from typed-value
retirement. Removing a retirement allocation does not remove these costs. The
single journal is a global serialization point, while encoding remains outside
its mutex and unrelated reads retain their shard-local path. The actual sharing
of fsync, queue depth and waiting time require observations; the source alone
does not quantify them. [N2] [N3] [N4]

Serialization failure precedes journal mutation and does not poison the store.
An append/sync error may already have reached storage; the store fails closed and
requires reopen. A final health error can also observe another shard's failure
after this operation's own sync/publication. Therefore “an error means nothing
changed anywhere” is not the native durable contract. Failure publication and
waiter wakeup cannot be deleted as redundant checks without changing that contract.
[N2] [N3] [N4]

Opening/reopening also locks the directory, validates framing and CRCs, discards
only an incomplete final frame, decodes operations, and synchronizes required file
and directory state. Checkpoint is an explicit all-shard operation with replacement
file sync, rename and directory sync; it is not performed by the current durable
write tier. Those recovery/checkpoint responsibilities cannot be inferred from
the hot-write timing or silently replaced by a clean-close assumption. [N2] [N4]

## 7. What the peer paths actually do

The following is a source-level mapping of the pinned public adapters. Upstream
file names in this section refer to the exact package/version files and SHA-256s
in the source-binding artifact, not a newer branch. [B] [H1]

### Kevy Embedded 7.0.0

- **Read:** the reference uses `get_with`, not allocating `get`. With the default
  zero memory limit it selects a shared `std::sync::RwLock`, routes with
  `shard_idx`, and calls `get_shared_with`. The map receives the key rather than
  a hash carried by the routing API. Its entry lookup checks TTL, then lends the
  bytes to the callback. Permanent entries skip a clock; embedded shard creation
  leaves cached clocks disabled, so TTL entries read a fresh clock. Typed string
  variants still need their dispatch/type checks. Sources: embedded `ops.rs`,
  `store.rs`, `shard.rs`; core `string.rs`, `entry.rs`.
- **Overwrite:** `set` checks the shutdown/write gate, takes an exclusive shard
  guard and calls `value.to_vec()` under it. Core `string_set.rs` selects its
  value representation, probes the no-eviction fast path once for an ordinary
  live overwrite, moves out the old value, updates memory/TTL accounting and
  retires the displaced value. The default embedded instance installs no runtime
  bio-drop sender, so this retirement is inline while the outer shard guard is
  still held. The 64-byte noninteger workload uses the SmallBytes string branch;
  values above the 64-byte bulk threshold have a different representation.
- **Post-write and durable work:** `commit_write` calls the optional AOF, optional
  configured hooks and the post-write eviction/demotion entry points. Default
  zero-memory/no-tier settings keep their actual policy work inactive, but the
  public path remains the implementation being compared. When persistence is
  enabled, `Parts` borrows the command slices for AOF encoding. A new V2 AOF has
  checksummed command envelopes. Ordinary Always append flushes its writer and
  calls `sync_data` under that shard guard. The embedded public `set` changes its
  in-memory keyspace before this append; a failed append is consequently not an
  equivalent rollback/publication model to Nazo's staged hook. Sources:
  `store_glue.rs`, `kevy-persist/aof.rs`, `string_set.rs`, `bio_drop.rs`.
- **Tx2:** one-shard configurations use `atomic`; multiple-shard configurations
  use `atomic_all_shards`, which locks **every** shard in order. The transaction
  snapshots touched keys, maintains a touched-key set, records owned command
  arguments and applies each increment through the guarded context. These public
  API paths also maintain undo/log structures in the memory workload. They are
  not bypassed by the adapter. The multi-shard commit routine iterates guards/logs;
  its durable per-shard grouping is not a universal cross-shard crash-atomic
  promise. Durable tx2 is excluded from this campaign. Sources: `ops_atomic.rs`,
  `ops_atomic_all.rs`, especially `snap`, `log_arg` and `commit_group_all`.
- **TTL/churn:** the reference uses real `getdel`, `set_with_ttl` and manual `tick`.
  TTL SET computes a deadline and the public facade prepares its TTL logging
  form; maintenance also drains the expired-key notifications without an external
  consumer. Clock checks and cleanup are retained. Durable byte-write workloads
  have no TTL/tick, so their manual reaper configuration leaves automatic rewrite
  inactive. Sources: `ops_p2.rs`, `ops_bonus.rs`, `store_tick.rs`, `reaper.rs` and
  the checked-in reference adapter.

Nazo's two-key transaction retaining only affected locks and Kevy's public
all-shard API retaining all locks are genuine API/implementation differences.
Replacing Kevy's operation with two independent increments or using shard-zero
`atomic` on a multiple-shard store would invalidate the atomic-success comparison.
No such substitution is present. Conversely, the peer's extra undo/type/accounting
work cannot be claimed to have a particular performance share without measurement.
[H1] [B] [S]

### Redis 8.12.0 and Valkey 9.2.1

Each worker owns a live TCP connection with Nagle disabled. `resp::Client` clears
and reuses a request vector, encodes RESP lengths/arguments, writes the request,
and reads/parses the complete reply through a buffered socket. The value buffer
is resized/reused; a growth can allocate. There is no workload retry, reconnect,
per-command connection setup or hidden additional round trip. [H2]

On the server, GET performs database lookup, expiry/type handling and bulk reply
construction. SET performs its condition/expiry path, publishes owned server data,
updates server bookkeeping and queues its reply. The pinned Redis SET source
already reuses a dictionary link from its write lookup; a claim that its ordinary
overwrite necessarily repeats the full initial lookup would be inaccurate.
Valkey has its own lookup/set helpers and value-ownership handling. These sources
do not justify assigning either server a guessed allocation/probe count for its
entire command. Sources: each server's `t_string.c`, `db.c`, `networking.c`. [B]

Tx2 sends one preloaded `EVALSHA`. The script executes the two valid integer
increments in one server script invocation. Redis enters its Lua call path;
the pinned Valkey version dispatches through its scripting-engine interface.
Script lookup/setup, conversion/validation, both command executions and one TCP
reply remain in the operation. There is no script load per measured transaction.
The finite successful integer workload is shared; generic script failure is not
an all-or-nothing rollback contract equivalent to Nazo's staged callback.
Sources: adapter `PAIR`, both `eval.c` files and `t_string.c`. [H1] [B]

For Always durability, both source trees' `beforeSleep` flush AOF before pending
client replies. Their write-handler barriers prevent an Always reply from slipping
through the same input/output event-loop turn before that sync point. The Always
branch invokes `redis_fsync`/`valkey_fsync` (fdatasync on this Linux path); a sync
failure takes a fatal server exit path. This can amortize synchronization across
commands accumulated in an event-loop batch; it is not correctly modeled as an
unconditional one-fsync-per-logical-command count. Sources: `networking.c::installClientWriteHandler`,
`server.c::beforeSleep`, `aof.c::flushAppendOnlyFile`. [B]

The final performance adapter sets and reads back AOF/always, no skip-fsync on
rewrite, no eviction, and automatic AOF rewrite percentage zero. Nazo does not
call its explicit checkpoint; Kevy is manual and has no tick in these durable
write workloads. This is the declared append-only synchronous-write tier. The
separate crash checker used its own recorded configuration and does not claim
that it disabled automatic server rewrite. [H1] [S] [C]

TCP scheduling, request/reply parsing and transfer, server execution/maintenance,
and successful durability completion are necessary costs of the selected server
API. Their client-plus-server CPU is charged. They must neither be removed from
the score nor interpreted as proof that one hash table is faster. Pipelining and
I/O-thread tuning remain separately labelled scenarios. [H2] [H3] [S]

## 8. P8 R1 equivalence and differences

The pinned P source is [commit 68c0777e523d7790cf0be2b379184b6be9d8baa6](https://github.com/nazozero/nazo-state/blob/68c0777e523d7790cf0be2b379184b6be9d8baa6/src/store.rs).
Its fetched blob SHA-1 `2668d131dcd3eccf423d49c794778da9079d2d8f` was independently
recomputed from the retrieved bytes. Its content SHA-256 is
`df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b`.
The complete diff to this frozen file is retained in [B].

The production paths are the same retirement-reuse design: mutable callback
staging array; existing Put swaps old values into it; missing Put moves out through
`Keep`; only actual Delete reserves/pushes removed records; full guard release
precedes synchronous destruction. Hashing, lock order, location invalidation,
single transaction observation time and before-publication commit remain the same.

The only executable production-source difference in that comparison is P's
`retired_records.is_empty()` versus this candidate's `capacity() == 0` before
`reserve_exact(N)`. They have the same behavior here: the vector starts as
`Vec::new()`, first actual Delete reserves and immediately pushes, and nothing
ever removes elements before final Drop. `Record` is non-zero-sized even for
zero-sized K/V because it contains the hash and deadline. For `N = 0` there can
be no real Delete; for a real first deletion `N > 0` and the successful reserve
establishes nonzero capacity, followed by nonzero length. Thus the predicates
select the same first deletion. This does not assert identical assembly or a
measured performance difference between the two spellings.

P additionally includes
`failed_transaction_drops_staged_native_owners_without_publication`, an owner
drop-count/payload failure test in `src/store.rs`; that exact test is absent here.
The current tree instead retains its existing before-publication unit test and
the separately introduced transaction-retirement integration tests, including
serialization failure, mixed structural changes and slow Drop. These are related
coverage, not an assertion that the test files are byte-identical. P's source is
fixed; its planned campaign is not imported as completed performance evidence.
[B] [R]

## 9. Required work and unresolved attribution

| Work present in the path | Guarantee or responsibility it serves | What this review permits concluding |
| --- | --- | --- |
| Hash/equality, collision-safe lookup, resident hashes on growth | Correct key identity and table placement | A reused position removes a specific redundant search only while its validity holds; source calls are not measured probe/cache-miss counts. |
| Shared/exclusive locks, global acquisition order, full transaction lock set | Borrow lifetime, exclusion and atomic observation | Lock traffic remains real. It cannot be deleted to improve throughput while keeping the same API. Its share of CPU/tails is unresolved here. |
| One transaction time and current logical TTL checks | A consistent transaction observation and correct expiration | Permanent reads already avoid clocks. The unconditional transaction and durable-encoding clocks remain visible costs; this review does not authorize a new metadata/clock bypass. |
| Exclusive-guard TTL-summary publication and due-shard recheck | Conservative skip admission without stale timer queues | Safely-live TTL passes qualify that subset. Sparse-expiry/reclamation behavior must use its own complete observations. |
| Ownership transfer and synchronous retirement after unlock | Non-Clone values, exact Drop and caller-visible completion | Two retirement allocations are removed. Large inline movement, callback construction and deallocation still count; allocation improvement alone is insufficient. |
| Encoding, frame boundaries/CRC, stable-write completion and recovery validation | Durable acknowledged state and corruption detection | These are part of the successful synchronous path, not optional instrumentation. Their resource shares and group-commit effectiveness require attribution. |
| Failure-state publication, tickets and waiter wakeups | No ambiguous failed journal continues accepting success; waiters terminate | Source identifies coordination; it does not prove each health observation is removable or that all peer error contracts match. |
| Server framing, TCP and reply ordering | The actual client-visible server API and Always acknowledgment boundary | Full public-path throughput/CPU includes them. They cannot be subtracted to manufacture an engine-only ranking. |

Concrete remaining attribution questions are bounded by the observed paths:
table probing/locality versus lock admission in reads; allocation/movement versus
lock-held work in overwrites and native inline-value transactions; due-scan and
retirement costs in TTL cleanup; encode/CRC/copy versus journal waiting/sync in
durable writes; and client/server scheduling versus command/VM work in RESP
comparisons. They are questions about measured workloads, not proposals to open
new algorithm or structure searches. [N1] [N2] [N3] [N4] [H1] [H2]

The native complete-path review already retains unfavorable results alongside
the allocation census. Those observations cannot be erased because the source
patch is small or the scalar transaction allocation count improved. In particular,
large-value lifecycle behavior and tail distributions need their own complete
evidence; assigning their changes to `swap`, hashing or allocator policy from
source alone would be unsupported. The separate CI/source-profile review owns
profile attribution; no old/new CI sample is reinterpreted here. [R] [NR]

The comparable durability conclusion remains successful synchronous byte writes
plus the separately witnessed process-SIGKILL acknowledged-prefix recoveries.
The clean-reopen qualification, selected SIGKILL cases, and source review do not
turn the engines' distinct failure/publication behavior into full I/O-error or
power-loss equivalence. Comprehensive performance conclusions must stay inside
the shared, actually tested contract. [S] [C]

## Source references

[N1]: ../../../src/store.rs
[N2]: ../../../src/durable.rs
[N3]: ../../../src/commit.rs
[N4]: ../../../src/journal.rs
[H1]: ../bench/src/engines.rs
[H2]: ../bench/src/resp.rs
[H3]: ../bench/src/main.rs
[B]: COMPLETE_ENGINE_SOURCE_BINDINGS.json
[S]: EXTERNAL_SEMANTIC_REVIEW.md
[R]: RETIREMENT_REVIEW.md
[NR]: NATIVE_REVIEW.md
[C]: ../crash/RESULTS.md

- [N1] `src/store.rs`: `PreparedRead::read`, `mutate`, `transact`, `sweep`.
- [N2] `src/durable.rs`: `change`, `append`, `transaction`, `checkpoint`, `read`.
- [N3] `src/commit.rs`: ticket admission, leadership, success/failure publication.
- [N4] `src/journal.rs`: framed append, sync, directory lock, recovery/checkpoint.
- [H1], [H2], [H3]: exact final public adapters, RESP transport and phase timing.
- [B]: nine repository files, 31 pinned upstream files, P8 blob identity and diff.
- [S], [R], [NR], [C]: separate semantics, retirement, native-result and crash evidence.
