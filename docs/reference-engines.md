# Valkey and Kevy source study

Inspected 2026-11-28. Findings below distinguish directly read implementation,
executed characterization, and hypotheses to benchmark. No throughput advantage
is inferred solely from an implementation difference.

## Pinned versions

| Project | Version | Commit |
| --- | --- | --- |
| Kevy Embedded, published crates used in benchmarks | 7.0.0 | `e756b61f68c90f889757914eed4ebe608e1ea0dd` (`.cargo_vcs_info.json`) |
| Kevy source tag used for links below | v7.0.0 | `c9ab549dad6970f1ab4816b97e5ef306cb5aef16` (peeled tag) |
| Valkey | 9.2.1 | `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` |

The initial Kevy source read also inspected develop at
`95b6221d041477477318b578daabf03b22d987f9`. Actual reference-adapter tests use
the published `kevy-embedded = "=7.0.0"` crate. Its compiler requirement is
Rust 1.97; local verification used Rust 1.100.1. The published embedded,
store, map and persist crates all identify `e756b61...`; their 286 Rust
source files were compared byte for byte with the linked `v7.0.0` checkout
and are identical. The develop layout must not be substituted for this
stable source: in particular, stable `Entry` still includes weight and
LRU accounting fields.

## Kevy: what the fast path really does

**Concurrency.** `Config::shards` defaults to one, but each configured shard
has its own `RwLock<Inner>`. A correct scaling comparison must include tuned
shard counts. `get` takes a shared lock when no LRU/LFU access update is
required; some other read APIs take an exclusive lock. `get_with` exposes a
borrowed byte slice under that lock. `get_shared_owned` can return shared
bulk storage, and ordinary `get` copies into `Vec<u8>`. The borrowed baseline
must use `get_with`, not copying `get`.

Sources: [ops.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops.rs),
[store.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store.rs).

**Layout and hashing.** `KevyMap` is an open-addressing table with groups of
16 metadata bytes, SSE2/NEON matching, and inline key/value slots. Growth
allocates a doubled table and moves every live entry synchronously.
In stable 7.0.0 the keyspace's `(SmallBytes, Entry)` slot is 72 bytes:
a 24-byte key and a 48-byte `Entry`. `Entry` contains a 32-byte `Value`,
an 8-byte niche-encoded deadline, 4-byte cached weight and 4-byte LRU/LFU
clock. These figures exclude table metadata, unused capacity and heap
payloads. The hash deliberately has no random seed
and declares a single trust domain. A generic engine retaining randomized
hashing must identify this difference rather than silently weakening its
own resistance to adversarial keys for a speed result.

The table also exposes a metadata prefetch API. The store's
`prefetch_for_key` wrapper documents a reactor looking ahead to command
N+1. The direct embedded `get_with` path used here does not call that
wrapper, so the API's presence is not evidence that prefetch explains the
measured direct-read result.

Sources: [map/lib.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-map/src/lib.rs),
[map/grow.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-map/src/grow.rs),
[map/map.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-map/src/map.rs),
[entry.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/entry.rs),
[SmallBytes](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-bytes/src/lib.rs),
[accounting.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/accounting.rs).

**TTL.** Embedded keyspaces explicitly do not enable the cached clock:
reads of expiring entries use current monotonic time. Entries without TTL
do not read a clock. Active reclamation samples the main table, visits at
most eight times the configured sample count per round, clones victim keys,
and then performs deletions. It exits immediately when the maintained TTL
count is zero. Default background reaping runs every 100 ms; manual mode
supports a host-controlled `tick()`. Reaper delay affects physical
reclamation, not logical expiry visibility in this embedded path.

Sources: [shard.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/shard.rs),
[expire.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/expire.rs),
[config.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/config.rs).

**Writes.** Direct `set`, `setnx`, `set_with_ttl`, `incr_by`, and `getdel`
exist. `set` copies its input to owned bytes; `incr_by` formats the delta
for the command log. `commit_write` contains optional AOF, replication,
index/view hooks, an idle-blocker waiter-count load, and eviction/tiering
checks. The minimal core/persist feature selection removes unrelated
subsystems from the comparison. `with_key` can call an underlying owned or
slice API, but mutations through that escape hatch do not automatically
write the AOF. It must not be used to pretend to measure durable writes.

There is no direct combined NX-with-TTL method. The adapter uses one
`dispatch_argv(SET ... NX PX ...)` operation with reusable request storage.
Calling `setnx` and `expire` separately would be an incorrect baseline for
an atomic expiring claim.

Sources: [ops_bonus.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_bonus.rs),
[ops_p2.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_p2.rs),
[store_glue.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store_glue.rs).

**Transactions.** `atomic` uses an undo snapshot for each touched key and
builds owned command-log arguments. `atomic_all_shards` locks every shard
in index order and routes individual operations to their shard. Undo and
command argument preparation also occur for memory-only transactions.
The per-shard log has begin/commit markers; all-shard commit closes those
logs individually, in sequence. Source inspection does not establish a
global durable all-or-nothing decision across logs, so this path must not
be claimed equivalent to one atomic journal record without a dedicated
failure experiment.

Executed `benchmarks/src/bin/kevy_characterize.rs` results on 7.0.0:

- A closure returning `Err` restores the old value.
- A closure that writes and panics, caught with `catch_unwind`, leaves the
  write visible. The source has no unwind rollback; its lock helper
  recovers poisoning.
- With eight shards, 61 of 64 one-key `atomic` writes were not visible to
  the ordinary routed GET. `atomic` locks shard zero; there is no key
  argument selecting another shard. `atomic_all_shards` made all 64
  writes visible. Benchmarks therefore use one shard with `atomic` or
  the correctly routed `atomic_all_shards` API.

Sources: [ops_atomic.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_atomic.rs),
[ops_atomic_all.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_atomic_all.rs),
[aof_txn.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof_txn.rs).

**Durability.** The default is EverySec, not durable-on-ack. Always invokes
flush plus `sync_data`; transaction groups defer the sync until their end.
`fsync_aof` is an explicit durability barrier. Direct TTL SET records its
relative TTL and then the absolute deadline as separate calls, so Always
can perform two syncs. Ordinary direct writes mutate memory before logging;
an I/O error is not a rollback guarantee. Durable comparison uses
`AppendFsync::Always`, fresh directories, and acknowledged commit checks.

Sources: [aof.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof.rs),
[store_persist.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store_persist.rs).

## Valkey 9.2.1

The current table is not the historical simple chained dictionary. It
uses cache-line buckets, seven entry pointers per 64-bit bucket, compact
hash metadata, and incremental two-table rehashing. Entries remain
user-defined pointer targets. Default hashing is seeded SipHash.

I/O workers parse/read/write through queues. Completed read jobs return
to the main thread, which calls `processPendingCommandAndInputBuffer` and
executes commands. Removing transport from an embedded design eliminates
real deployment work, but a direct-call versus TCP ratio is not proof of
a superior hash-table algorithm.

Sources: [hashtable.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/hashtable.c),
[io_threads.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/io_threads.c),
[networking.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/networking.c).

TTL combines access-time checks with budgeted active expiry scans. The
active cycle adapts to the stale fraction, caps work by time, and includes
hash-field expiry. A standalone generic state engine need not carry these
additional data types, but comparisons must use a shared operation subset.

`MULTI/EXEC` executes queued commands without another client's interleaving.
It does not roll back successful commands following an execution-time
error; the code continues through the queue. A stronger transaction
contract needs a separate matched workload and cannot be equated with
arbitrary rollback-capable closures.

Sources: [expire.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/expire.c),
[multi.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/multi.c).

With AOF Always, the event loop flushes AOF before sending pending replies.
The flush groups buffered commands, calls `fdatasync` on Linux, and exits on
write/sync failure rather than acknowledge unsynced state. EverySec uses
background synchronization and can postpone writes during an ongoing sync;
it is not an equivalent baseline for Always. Use `appendfsync always`,
`no-appendfsync-on-rewrite no`, and include server CPU/memory in totals.

Sources: [aof.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/aof.c),
[server.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c).

## Experiments justified by these observations

1. Compare Mutex, RwLock and nonblocking table designs with the same
   randomized hasher, values, payload-consumption work and workload seed.
   Include uniform, hot-key, growth, read-only and write-heavy cases.
2. Compare borrowed byte lookup to borrowed byte lookup. Report a native
   typed workload separately; removing parsing is an API advantage, not
   an equivalent string-operation measurement.
3. Test affected-shard transactions against all-shard locking. Stage writes
   before publication so closure failure does not need full value clones.
   Test panic and I/O-error paths, not just successful commits.
4. Evaluate expiry indexing only against measured scan cost. Lazy stale
   heap entries can grow without bound under repeated TTL refresh, so a
   faster lookup cannot justify unbounded auxiliary memory. Logical
   deadlines must remain exact even when reclamation is budgeted.
5. Measure fsync and batch sizes explicitly. Group commit may amortize sync
   without relaxing successful-return durability, but enqueue-only return
   would change the contract. Do not infer stable-storage hardware behavior
   from a process kill or a temporary filesystem alone.
6. Label Valkey TCP depth one and pipelined tests separately. Pipeline
   throughput is useful, but batch completion latency cannot stand in for
   independent request P99.9. Include the generator's resource cost and
   server process; use identical total CPU budgets for the deployment test.

## Reproducible reference adapter checks

`benchmarks/src/kevy_reference.rs` contains the direct Kevy adapter;
`benchmarks/src/resp.rs` is a standard-library TCP RESP2 client. The client
reuses request and bulk-reply storage and supports explicit pipeline sends.
The characterization binary can be run with
`cargo run --manifest-path benchmarks/Cargo.toml --bin kevy_characterize`;
the observed output is retained in `benchmarks/results/kevy-characterization.txt`.
API smoke rows and command/invariant outcomes are in
`benchmarks/results/smoke.jsonl`, with the validation method described in
`benchmarks/README.md`. These short checks do not establish performance.

This environment isolates the network namespace of each command. The
benchmark starts Valkey and its clients in one process tree; a server
started in an earlier separate tool command is not an accessible loopback
endpoint for a later command.
