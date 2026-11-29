# Comparator contracts and tail-latency methodology

Review date: 2026-11-30, Asia/Shanghai. This is an independent source review,
not a performance result. The Nazo input is F's fixed
`ac8f72426d1563c524b933df5c50b9980f461033`. No comparator source was modified.

## 1. Scope of a valid comparison

Use two explicitly named comparisons:

| Comparison | Operation boundary | What it can establish |
| --- | --- | --- |
| Embedded memory API | Nazo `Store::read` / `insert` and Kevy `get_with` / `set` | Complete native API cost for the common byte-value workload |
| Deployed byte service | Embedded API above versus Redis/Valkey RESP over a persistent TCP connection | End-to-end deployment cost, including transport and reply copies |

The second comparison is useful to the embedding decision, but a native API
winning over a TCP round trip does not identify an engine algorithm advantage.
Nazo native `V`, borrowed callbacks, owned return values and Redis byte replies
are not interchangeable lifecycle contracts. Use identical byte keys and
payload validation for the shared workload and retain native lifetime tests
separately. Do not silently replace a callback borrow with an allocating `get`.

No currently available shared guest establishes physical CPU exclusivity,
cache-coherence event counts or power-loss behavior. Record actual affinity,
compiler, executable hashes, CPU time and operating-system counter availability.
A failed PMU read is an unavailable observation, not a zero event count.

## 2. Frozen source inputs

The following were inspected directly from previously obtained source trees.
The three Kevy crates' `.cargo_vcs_info.json` all identify commit
`e756b61f68c90f889757914eed4ebe608e1ea0dd` in
[`goliajp/kevy`](https://github.com/goliajp/kevy/tree/e756b61f68c90f889757914eed4ebe608e1ea0dd).

| Source | Identified version / identity | Principal inspected files |
| --- | --- | --- |
| Kevy Embedded | 7.0.0, source commit above | `crates/kevy-embedded/src/{ops.rs,config.rs,shard.rs,reaper.rs,store_glue.rs,store_inner.rs,ops_atomic.rs,ops_atomic_all.rs}` |
| Kevy storage/persistence | 7.0.0, same source commit | `crates/kevy-store/src/clock.rs`; `crates/kevy-persist/src/aof.rs` |
| Redis | `src/version.h`: 8.12.0; `src/release.h`: `215f2e33`, dirty 0 | `src/{aof.c,expire.c,lazyfree.c}`, `redis.conf` |
| Valkey | 9.2.1 source directory; build release header reports SHA `00000000`, dirty `513943` | `src/{aof.c,expire.c,lazyfree.c}`, `valkey.conf` |

The Valkey build header is **not** evidence of a clean upstream checkout. Actual
run reports must bind executable hashes rather than infer reproducibility from
the version string. Source hashes for independent identification:

| File | SHA-256 |
| --- | --- |
| Redis `src/aof.c` | `1a4628d3d85624dff644e7f42136728b84a20b65f27e6b6e84e981dde13c4e95` |
| Redis `src/expire.c` | `bc94073c50db488ebabf4141d9ef0763087020ecdae5a4037ee7f2db550ef22d` |
| Redis `src/lazyfree.c` | `b4693464f631f2de0ed5d0ba1c905bfcb877202f6263c54b9a079e7609424028` |
| Valkey `src/aof.c` | `d6ab8d7a05178d4d20671530d3e348555629a2bc1cf6ad8af28b17c6cd78bf7f` |
| Valkey `src/expire.c` | `d144973ade6399968b4fdce8b085b14b99b8c8a72596973bfc2b3612f06791ee` |
| Valkey `src/lazyfree.c` | `540de7281b48914dd9594a4edbf36ce011a4712b4267a2d1bd26d49c5c10e6a4` |

## 3. Kevy paths that materially affect the comparison

### Borrowed reads, input copies and locks

`ops.rs::Store::get` converts the result to owned bytes. `get_shared_owned`
may instead transfer an `Arc` owner. `get_with` lends bytes to a callback while
holding the shard guard. The latter matches a Nazo borrowed read that consumes
the same bytes inside its callback. Configure the same callback oracle; merely
checking an arbitrary byte or a length is insufficient to detect wrong-key
answers.

With `maxmemory == 0` or an eviction policy that does not update LRU/LFU state,
`get_with` takes the shared shard lock. LRU/LFU and tiering can change the lock
path. Set `maxmemory = 0`, disable unrelated tier/index features, and record
the chosen features and settings. `Store::set` creates an owned value from
the input slice under its write guard, updates the keyspace, logs if enabled,
then performs post-write eviction/demotion checks. Nazo byte writes must also
pay for the owned payload they retain. Reusing ownership on only one side
would be a separate application specialization.

Kevy defaults to one shard. Compare explicit shard counts; an equal-count
experiment and each engine's supported deployment configuration answer
different questions. A shard count does not mean the key hash functions or
the physical key-to-shard mapping are identical. A single-key hotspot is a
portable exact contention case; arbitrary multi-key shard-local assumptions
need validation.

The frozen tail harness specifically constructs Nazo with
`Store::with_shards`, using its default randomly keyed `RandomState`; it does
not select `kevy_hash::FxHasher`. In the inspected Kevy 7.0.0 source,
`KevyHash for [u8]` calls the two-stream `hash_bytes_pipelined`, while the
`std::hash::Hasher` implementation of `FxHasher` retains a distinct single-state
absorption path. Equal byte keys or shard counts therefore do not establish
hash-algorithm parity. The separate Q8 custom-hasher comparison must not be
attributed to this harness.

### Time and maintenance

`shard.rs::fresh_keyspace` intentionally avoids a cached clock. In the native
build, a TTL lookup reads a fresh monotonic `Instant`; no-TTL keys skip it.
`kevy-store::clock` represents in-memory deadlines as monotonic nanoseconds.
`ttl_ms` returns whole milliseconds, while persistence writes absolute
millisecond expiry commands. It is incorrect to assume Kevy's in-memory TTL
resolution is only one millisecond. Redis/Valkey command TTLs and persisted
deadline precision need a common millisecond contract for cross-engine tests.

The default background reaper sleeps for 100 ms, then visits every shard.
Its default configuration is 20 samples and at most 16 rounds per shard.
`reaper.rs::shard_upkeep` takes the write guard for expiry and other upkeep.
The `EverySec` fsync handed back by that method executes after dropping the
shard guard. AOF rewrite has distinct snapshot/tee, unlocked spill, and locked
completion phases; the initial snapshot and final diff are still paid work.

For no-TTL/no-persistence API comparison, manual reaping is a legitimate strong
control because there is no required expiry work. For TTL workloads, switching
to manual mode without doing equivalent reclamation would hide cost. Measure
foreground latency, cumulative maintenance CPU, resident expired objects and
time to complete required reclamation together. Do not call a partially reaped
sampled tick equivalent to a complete Nazo sweep.

### Acknowledgement and lifecycle boundaries

`Store::set` keeps the shard write guard through `commit_write`. In the normal
nonqueued `Fsync::Always` path, `kevy-persist::Aof::append` flushes the buffered
file and calls `sync_data` before returning. The successful single-key public
API acknowledgement is suitable for a sync-on-ack comparison. The default
`EverySec` is not. For the benchmark disable staging/driver modes unless their
reply barrier is separately verified, and record that configuration.

`atomic` groups one shard's changes and fsyncs once. `atomic_all_shards` groups and
syncs the participating shard files separately. This does **not** establish
the same crash-atomic cross-shard single-record contract as Nazo's WAL; the
benchmark must not award a durable transaction winner without resolving that
semantic difference. Also, a synchronous success path does not prove identical
post-I/O-error state: Kevy applies the mutation before `commit_write`, whereas
Nazo stages durable publication.

At final owner destruction, `store_inner.rs::DropGuard` joins the reaper and
flushes files, then detaches keyspace entries and starts a
`kevy-embedded-free` thread to free them. Return from the last handle's `drop`
is therefore not the same event as completion of all object reclamation. Do
not compare that return time to Nazo's synchronous final object destruction.

## 4. Redis/Valkey deployment and maintenance controls

Use a private fresh server directory/port and persistent client connections.
Capture actual `CONFIG GET` settings and `INFO` before and after every group;
defaults from a file are not proof of a running server's settings. At minimum
record `appendonly`, `appendfsync`, `save`, `no-appendfsync-on-rewrite`, automatic
AOF rewrite, I/O thread count, `hz`, dynamic scheduling, maxmemory, eviction
policy and every lazyfree option.

The inspected source configuration files differ materially: Valkey 9.2.1 lists
the lazy eviction, expiry, server deletion, user deletion and user flush options
as `yes`; Redis 8.12.0 lists the corresponding options as `no`. Explicitly
select synchronous reclamation when the contract requires return-after-free,
or measure the queued free work through completion. The lazyfree paths have
their own pending counters and background work. Large allocation bytes alone
are not the lazyfree threshold: Valkey's path estimates freeing effort and
checks a threshold of 64 plus ownership conditions.

`src/aof.c::flushAppendOnlyFile` in both sources handles `always` through a
synchronous fsync path. Retain `no-appendfsync-on-rewrite no`; enabling the
exception changes the durability promise during rewriting. Group commit may
legitimately amortize sync among parallel arrivals. Do not force one fsync per
request if the exposed semantics allow group commit. The official persistence
documentation confirms the group-commit behavior. [1][2]

Expiry is incremental and time-budgeted. Redis 8.12.0 and Valkey 9.2.1 expose
distinct expiry implementations in `src/expire.c`; describe the inspected
version rather than repeat an old sample-count formula as the current exact
algorithm. The built-in latency events can help distinguish command time,
expiry, fsync, AOF writes and fork. They are coarse event diagnostics, not a
replacement for a client request distribution. [3][4]

Use equal total CPU budgets, including the load generator. Report both server
CPU and client-plus-server CPU where possible. Native process CPU already
includes its driver/pacer, so comparing it only to Redis server CPU is not an
equivalent accounting boundary. If `/proc` sampling is unavailable, retain
that limitation rather than silently treat `getrusage(RUSAGE_SELF)` as server
CPU. Keep filesystem type explicit: successful sync on tmpfs or a virtualized
filesystem is not a controlled persistent-media or power-loss experiment.

## 5. Open-loop measurement acceptance

Define the offered arrival schedule independently of completion. For each
operation retain intended arrival `a`, actual invocation `s`, and completion
`c`. Report `c-a` as response latency, `s-a` as queue/dispatch delay, and `c-s`
as observed API service latency. The last quantity includes time descheduled
inside the call; it is not pure on-CPU engine cost.

The intended-time principle follows the original wrk2 methodology, which also
warns that OS sleep behavior constrains timing accuracy. This work does not
reuse wrk2's HTTP protocol or claim its accuracy for nanosecond operations. [5]

Implementation requirements:

1. A slow call must not reset the next intended arrival, remove future arrivals
   or convert the remainder into completion-driven load. Fixed per-worker
   arrival lanes are valid if labelled as such; they are not a shared global
   queue with unconstrained dispatch.
2. At the end of the arrival interval, drain already offered work or explicitly
   count every canceled/timed-out/unstarted arrival. Never compute a success
   percentile over survivors and call it the all-request tail.
3. Count offered, completed during the interval, completed after it, failures,
   late invocations and remaining backlog. Report both interval throughput and
   time-to-drain. A low offered rate is not a saturation throughput result.
4. Run an identical no-op control. At low rates, thread sleep/wakeup can dominate
   embedded operations. Do not subtract no-op P99 from engine P99: quantiles do
   not subtract. If distributions are dominated by the pacer, classify the
   result as a scheduling limit instead of an engine improvement.
5. Preallocate observation storage and avoid locks shared by all sample writers.
   Keep every completed sample, including adverse windows. Use a separate CPU
   or uninstrumented throughput control to reveal timing overhead; per-call
   clocks and histogram writes are paid harness work.
6. Print read and write distributions separately, plus the all-request
   distribution. A mixed P99.9 can conceal a regression of a rare operation.
   Print sample count and expected upper-tail count for every reported group.
   One or ten points above a quantile do not establish a stable tail.
7. Retain per-second windows and per-run ranges. A pooled histogram can hide a
   periodically bad second. Three repetitions describe three runs, not a
   hardware-independent confidence interval, especially with correlated
   pauses or an uncontrolled guest.
8. Pair/rotate implementation order. Keep all fixed-plan observations. Confirm
   any root cause by an intervention or deterministic progress witness rather
   than a coincident CPU or context-switch counter alone.

## 6. Minimal checkpoint candidate: independent review

The F baseline's `DurableStore::checkpoint` acquires every shard with `.write()`,
then only reads the records to encode a snapshot and replace the journal. That
excludes ordinary readers for encoding plus file synchronization. Logical
writes must remain excluded until the snapshot is installed, but readers need
not be excluded from immutable records.

The minimal candidate is all-shard `upgradable_read()` in the existing shard
order. Independent inspection of parking_lot **0.13.0** `raw_rwlock.rs` confirms:

- Upgradable acquisition rejects another upgradable reader or a writer. This
  serializes checkpoints without a new mutex or a new normal-operation field.
- Exclusive acquisition checks `WRITER_BIT | UPGRADABLE_BIT` before setting
  `WRITER_BIT`. A waiting writer cannot establish that bit while the upgradable
  guard is held.
- Shared acquisition rejects `WRITER_BIT`, not `UPGRADABLE_BIT`; ordinary reads
  can enter during the checkpoint, including with a queued writer.
- Every logical writer needs an exclusive shard guard. Once all upgradable
  guards are held, no logical writer or commit can remain active, preserving
  the existing Committer checkpoint precondition. Global acquisition order is
  unchanged, and there is no attempted upgrade.

A plain `.read()` replacement is insufficient: it allows concurrent
checkpoints to overlap, and the current committer intentionally rejects one
while its journal is temporarily owned by the other. Ordinary shared locks
also allow a queued writer to set the writer bit and gate new readers. The
upgradable candidate avoids both changes and leaves commit/wake logic alone.

The remaining performance risk must be measured, not dismissed: newly admitted
reader callbacks can extend past checkpoint completion, so the next writer
must wait for those borrowers. Arbitrarily slow callbacks give no bounded
writer-latency guarantee. Concurrent reader/serialization work can also affect
checkpoint duration, cache/memory pressure and CPU. The acceptance experiment
must report checkpoint completion time and writer as well as reader tails.
Read-only wins do not authorize an unqualified mixed-workload claim.

Deterministic validation should pause an actual snapshot serialization while
holding its guards; demonstrate read progress, write exclusion, serialization
of a second checkpoint, and successful reopen. A version with the original
write guards should fail the reader-progress witness. Separately run real
snapshot encoding and filesystem sync under a fixed open-loop workload. The
paused-serializer test proves the access mechanism; it is not itself a disk
latency measurement. Ownership of this implementation belongs to the tail
research issue and was communicated to the persistence track before editing.

## Primary web references

1. [Redis persistence](https://redis.io/docs/latest/management/persistence/):
   sync policies and group commit.
2. [Valkey persistence](https://valkey.io/topics/persistence/): sync policies
   and group commit.
3. [Redis latency monitoring](https://redis.io/docs/latest/operate/oss_and_stack/management/optimization/latency-monitor/):
   event names and monitor scope.
4. [Valkey latency monitoring](https://valkey.io/topics/latency-monitor/):
   event names, event granularity and command/I/O thread distinction.
5. [wrk2 author repository](https://github.com/giltene/wrk2): intended-arrival
   latency measurement, coordinated omission and OS-sleep accuracy limitation.
6. [Kevy fsync type](https://docs.rs/kevy-config/latest/kevy_config/enum.AppendFsync.html):
   queried page identifies 7.0.0; the frozen crate source above is authoritative
   for this experiment.

Direct opens of the version-qualified Kevy Store and parking_lot 0.13.0 docs
failed through the web retrieval tool. Their claims here are based on the
locally inspected exact source, not a claim that inaccessible pages were read.
