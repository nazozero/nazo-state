# Tail stability: independent source audit

Audited parent: `ac8f72426d1563c524b933df5c50b9980f461033` (F round 7).
Audit date: 2026-11-30, Asia/Shanghai. This document records source deductions
and falsifiable experiments, not measured speedups. The auditor changed no
production source, ran no heavy workload, and made no remote mutations.

## Main finding: checkpoint excludes readers unnecessarily

[`DurableStore::checkpoint`](../../src/durable.rs) takes every shard's write
guard in increasing shard order, builds a list of borrowed operations,
serializes it, writes a replacement WAL, synchronizes it, renames it and
synchronizes the directory. None of those steps mutates the resident tables.
The guards nevertheless exclude all ordinary and prepared reads throughout
the entire snapshot and filesystem operation. A slow filesystem operation
therefore becomes a global read pause, even for keys unrelated to recent
writes. This causal blocking relationship follows from the code; its observed
frequency and percentile contribution still require measurement.

The minimum candidate is to acquire **upgradable read guards** instead of write
guards for the checkpoint. No upgrade is performed. All shards remain protected
from mutation until the same journal operation completes. Ordinary reads use
their existing implementation and gain admission during the checkpoint.

### Why ordinary shared read guards alone are incorrect

Two checkpoint calls could both obtain every ordinary read guard, then race at
[`Committer::checkpoint`](../../src/commit.rs). While one owns the journal,
the other sees `state.journal == None` and returns `InvalidInput`. The original
all-write-lock implementation serializes those calls. Merely changing
`write()` to `read()` would introduce a new concurrent-call failure.

An upgradable guard is unique on each shard. Acquiring the first shard therefore
serializes checkpoint calls without a new mutex, new field, changed journal
protocol, or additional ordinary-operation work. The remaining shards use the
same guard type so the existing vector and encoding loop can remain simple.

### Exact dependency behavior matters

The pinned dependency is `parking_lot 0.13.0`, with `lock_api 0.5.0`.
Its local source was inspected, including `RawRwLock::try_lock_shared_fast`,
`try_lock_upgradable_fast`, `lock_exclusive_slow`, `lock_upgradable_slow` and
`unlock_upgradable`:

- Ordinary shared admission rejects `WRITER_BIT`, not `UPGRADABLE_BIT`.
- Upgradable admission rejects either `WRITER_BIT` or `UPGRADABLE_BIT`.
- A waiting writer cannot reserve `WRITER_BIT` while `UPGRADABLE_BIT` exists.
- Dropping an upgradable guard removes its reader count and upgradable flag,
  then wakes parked contenders when needed.

Consequently a writer queued behind an active upgradable checkpoint does **not**
by itself block newly arriving ordinary readers. This differs from a plain
shared guard: a writer can reserve its writer bit while existing plain readers
remain. Applying the usual plain-reader writer-preference explanation to the
upgradable candidate would be wrong.

The same dependency's changelog says automatic eventual fairness was removed
in 0.13.0. The current documentation describes unfair unlocking by default and
explicit fair-unlock APIs. An argument based on 0.12's automatic fairness
interval would not describe this executable. This audit does not recommend
switching all releases to fair unlock: P already retained adverse throughput
and CPU evidence for that broader policy.

## Safety and semantic argument for the candidate

1. **All mutation is excluded.** `insert`, `update`, `remove`, declared-key
   transactions and `sweep` mutate tables under shard write guards. Each
   upgradable checkpoint guard excludes those writers, just as the original
   write guard did. The serialized references cannot observe an engine mutation.
2. **The journal is quiescent when the snapshot begins.** Every nonempty durable
   mutation retains at least one write guard through encoding, append, sync and
   publication. A checkpoint that owns a guard on every shard cannot overlap
   that interval. Empty/all-Keep transactions enqueue no frame. Thus the
   existing journal-present / pending-empty precondition still holds.
3. **Concurrent checkpoints remain serialized.** Shard count is nonzero by
   construction. Only one checkpoint may hold shard zero's upgradable guard.
   It retains that guard through journal replacement. A second checkpoint
   cannot enter the snapshot operation before the first releases it.
4. **Lock order is unchanged.** Transactions acquire distinct shard indices in
   increasing order. A checkpoint does likewise. A waiter holding a shard can
   wait only for a larger shard. A cycle between engine operations is therefore
   impossible under the existing non-reentrant-callback contract. Single-key
   operations and sweep hold one write guard at a time. The journal is acquired
   after shard protection, never before it.
5. **No value is published before sync.** No mutation/WAL code changes. Checkpoint
   still writes and syncs the replacement file, renames it and syncs the
   directory before returning. Subsequent writers remain excluded until then.
6. **A permitted read observes already committed state.** Resident state is not
   changed by checkpoint. Reads retain their original guard, exact TTL check,
   callback contract and atomic journal-health check. They may finish during a
   successful checkpoint. A read concurrent with a not-yet-reported I/O error
   may finish before failure becomes known, just as a read on an unrelated
   shard could overlap a failing ordinary append before. After the committer
   marks failure, future health checks still fail closed.
7. **TTL remains exact.** Each ordinary read checks its own monotonic deadline
   after admission. The checkpoint continues to capture one wall/monotonic
   time pair after all guards are acquired and writes absolute deadlines.
   A value can expire while serialization is running; its future read is
   absent and recovery uses the recorded absolute deadline. Cleanup/renewal
   cannot modify the resident record during snapshot construction.
8. **Borrowing remains valid.** Both serialization and a read callback use shared
   references. Sharing the store across threads already requires the applicable
   `Send`/`Sync` bounds through its lock-protected contents. The contract says
   serialization must not mutate stored values, and all logical mutations must
   use the mutation API. Interior mutations or external callback side effects
   were never covered by transactional snapshot/rollback guarantees.
9. **Panic cleanup remains RAII.** If encoding fails or panics before journal
   replacement, the guard vector releases its acquisitions. No replacement
   frame was acknowledged. I/O failure keeps the existing fail-stop journal
   behavior. No unsafe code or long-lived borrowed value is introduced.

This is a proof over the audited code's published contract, not a proof of
bounded scheduling latency or exhaustive weak-memory behavior.

## What must be measured to avoid transferring the tail

Allowing reads to proceed can make snapshot encoding compete for CPU, cache
and memory bandwidth. More importantly, a long read callback admitted during
a checkpoint can remain active after that checkpoint releases its guard, so a
queued writer may then wait for that reader. The checkpoint itself never
upgrades and need not wait for such readers to exit, but the writer does.

Therefore reader percentiles alone cannot decide adoption. A paired campaign
must report offered and achieved throughput, arrival-to-completion latency,
process CPU per completion, every checkpoint's elapsed duration and start/end,
and separately the writes' latency. Persistent updates still wait for real
synchronization. A slower checkpoint or writer tail must not disappear inside
a read-heavy aggregate.

Use both a normal mixed stream and a diagnostic split of read lanes and write
lanes. In a normal mixed lane, its first blocked write delays later scheduled
reads from the same lane even if the engine could admit those reads. That is
real queueing for that lane, but does not independently establish reader lock
admission. The diagnostic split can establish the mechanism without replacing
the mixed-stream system result.

Minimum proposed gates:

- A controllably paused serializer shows an ordinary read and prepared read
  complete before release, while a same-shard mutation does not.
- A second concurrent checkpoint cannot enter serialization before the first
  finishes; both calls eventually succeed, then a subsequent mutation survives
  reopen. This specifically excludes the naive plain-read alternative.
- Expiration still becomes visible to reads while checkpoint is paused.
- Existing checkpoint replacement, failure-poisoning and crash-recovery tests
  pass, with no deleted `sync_data`, `sync_all`, rename or health check.
- Open-loop paired runs include periodic genuine checkpoints with full payload
  validation, no checkpoint warm-up work quietly excluded from timed windows,
  and a separate no-checkpoint control.
- Repeat the same trace and offered load against both source variants; include
  all adverse repeats. At least 100,000 observations are needed to provide even
  100 observations in the top 0.1%, and that count alone does not make a stable
  P99.9 estimate or independence guarantee.
- Checkpoint completion and queued-writer drain must be observed after arrivals
  stop. Never discard the unfinished tail or label late dispatch as low latency.

## Other tail mechanisms: source map and ownership

| Path | Confirmed work/serialization | Research decision |
|---|---|---|
| Ordinary read | Hash/locate, shared-lock counter acquisition/release, callback under the read guard; clock only for a TTL record | Preserve path. A slow callback blocks conflicting writes by contract. CPU/cache-coherence root causes require separate measurements, not an inference from atomic instructions alone. |
| Single-key update | `FnOnce` callback and durable prepublication work run while one write guard is held | Preserve atomicity. Moving arbitrary callbacks or fsync outside the guard would change semantics without a publication protocol. |
| Rejected conditional insert | F already returns rejected `V` through its result and synchronously drops it after unlock | Already adopted from P; do not repeat the modification. |
| Replacement/removal | Replaced values and removed keys/records normally leave the guard before their destruction | Preserve owning return and synchronous completion. No detached cleanup presented as equivalent. |
| Commit-hook error/panic | Staged changes and callback results can be destroyed during unwinding/error propagation before a local guard is dropped | A real source path, but a failure-path study rather than a normal-success speedup. P documented this boundary; do not broaden its current patch without ownership coordination. |
| Declared-key transaction | Retired-value and retired-record vectors allocated under the full lock set | P8 is already evaluating reuse of `[Change<V>; N]`; do not duplicate. |
| Growth/churn | `HashTable::insert_unique` may allocate and relocate records while its shard is locked; absent-only insertion avoids gratuitous growth on replacement | Q8 owns capacity evolution and large native value studies. No forced sharding/layout rewrite here. |
| Due-shard sweep | Full due table scan and collection of expired records under one write guard; Drop outside that guard, then next shard | `shard_budget` limits positions, not time or entries. Concentrated expiry can pause one shard. TTL direction owns bounded-sweep proposals; reuse its fixed evidence. |
| Sweep/expiry read summary | Atomic summary avoids admission to not-yet-due shards; fresh scan under write guard rechecks exact deadlines | Retain F's measured sparse-expiry benefit. Do not add maintenance metadata to ordinary no-TTL reads. |
| Group commit | Caller holds affected shards while queueing, waiting for a ticket and syncing. Each batch wakes waiters; payload buffers are dropped after leadership is released but before the calling mutation returns | Measure before changing. A shared queue or wakeup is not itself proof of a scheduler tail root cause. S owns WAL/batching work. |
| Snapshot construction | A temporary operation-reference vector and encoded byte vector, both with possible allocation/growth, while every shard is protected | S owns serialization/snapshot costs. Upgradable protection changes only unnecessary reader exclusion; it does not remove snapshot cost. |
| Background work | Engine has no implicit thread/runtime; host explicitly calls sweep/checkpoint | A benchmark must declare maintenance cadence, worker assignment and whether delayed maintenance debt is included. |

## Evidence identity

The production-source hashes below are for the parent inspected before the
candidate edit; later benchmark source must be frozen separately.

| Parent artifact | SHA-256 |
|---|---|
| `src/store.rs` | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| `src/durable.rs` | `c8b6599b0ef9a7fcc3e88e37b1888ab412e4ec213b18ba54095d438b148a4c83` |
| `src/commit.rs` | `f2bfb453b4814b47f85c7d0e4a1f2be35b0ea432eaa49484abde9ab798a280f6` |
| `src/journal.rs` | `24b4544f0ef929ca688fe9eb210716809c1e836a78d1a7de12f3f4968a311a45` |
| `Cargo.lock` | `75212611e1156262b124f99c60b5f088cf32aed03e522d9b15d91f25168ec980` |
| `docs/semantics.md` | `072dd53ac36b3152321c8f7eca04c77dcc7b0727582f1da20ce4ac87defa81fc` |
| `parking_lot-0.13.0/src/raw_rwlock.rs` | `a4f071d3dd00512a07bc7301ea14b50aa28a2f12bfa04566b1d44f2d4d55e794` |
| `parking_lot-0.13.0/src/rwlock.rs` | `4f89c2f73207e7db5fe31ee91a12eb909fcc3c7fe3724ca064ab2cf4ecb69ea0` |
| `parking_lot-0.13.0/CHANGELOG.md` | `ab81443f8089746f8617b0e55963f6e29f63a8050ad86f543c8e6e84a1310506` |
| `lock_api-0.5.0/src/rwlock.rs` | `d797b7cdb2a8074790b7a979eb6c07f294b9d97feea3b55d7a1abb00f7ed3693` |

Dependency files were read from the cached crate sources named by the lockfile;
they were not copied into the research deliverable. No hardware-PMU observation,
cache-coherence reduction, physical-core exclusivity, durability-on-power-loss
validation, or cross-engine performance victory is claimed by this source audit.
