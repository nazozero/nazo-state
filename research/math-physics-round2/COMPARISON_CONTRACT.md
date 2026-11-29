# Whole-engine comparison contract and remaining gates

Cutoff: 2026-11-29, Asia/Shanghai. This file is an executable research plan and
source audit, not a benchmark result. Existing round-two prototypes are only
fixed-slot, explicit-tick, non-durable controls. They cannot enter a table of
equivalent whole-engine performance yet.

## Frozen comparator identities

| Comparator | Identity verified | Build requirement |
| --- | --- | --- |
| Nazo-State Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` | Rust 1.100.0, locked dependencies, same target/profile as the candidate |
| Kevy Embedded | crates.io `kevy-embedded = 7.0.0`; official `v7.0.0` tag resolves to `c9ab549dad6970f1ab4816b97e5ef306cb5aef16` | Rust 1.100.0; explicit feature/shard/TTL/persistence configuration |
| Valkey | `9.2.1`, commit `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` | Record its C compiler, allocator, flags and binary hash; it cannot literally use a Rust compiler |
| Algorithm controls | scan, flat/tree conservative minima, eager/deferred indexed heaps and their adaptive bulk variants in this branch | Same Rust 1.100.0 binary and fixed-slot contract |

The official GitHub releases and tag objects were queried during this session.
Kevy's latest release endpoint returned v7.0.0, published 2026-10-01. Valkey's
9.2.1 release says November 25 and its GitHub publication timestamp is November
26 UTC. Keep event and publication dates distinct. These pins need refreshing
before a later formal campaign rather than silently replacing the tested code.

Primary references:

- [Kevy release](https://github.com/goliajp/kevy/releases/tag/v7.0.0).
- [Valkey release](https://github.com/valkey-io/valkey/releases/tag/9.2.1).
- [Baseline benchmark harness](https://github.com/nazozero/nazo-state/tree/306d40af3cbf2fa591ddc7735064078ce2000903/benchmarks).
- [Kevy persistence contract](https://kevy.golia.jp/docs/persistence/).
- [Valkey persistence contract](https://valkey.io/docs/topics/persistence/).

## Match the observable contract before comparing time

| Operation family | Comparable restricted contract | Exclusions or required evidence |
| --- | --- | --- |
| Byte lookup | Exact bytes, equal key/value sizes and hit ratio; borrowed embedded lookup separately from returned copies | A socket response and a borrowed native value have different unavoidable work. Report transport-inclusive server measurements separately. |
| Single-key updates | Same conditional result, previous-value ownership/copy policy, TTL boundary and error behavior | Do not replace an opaque once-only native callback with a retryable scalar CAS and call it equivalent. |
| TTL | Same logical deadline visibility and clock model; measure renewal, shortening, expiration and eventual physical cleanup | An explicit supplied tick is not automatically equivalent to real time sampled after a lock. Pay expired-key notification draining where required by the API. |
| Multi-key transactions | Same successful history, isolation and all-or-nothing outcome for the declared finite operation set | Valid-integer increment tests do not establish arbitrary callback/abort/panic equivalence. |
| Durable transactions | Same visibility-before-ack ordering, crash atomicity and acknowledged-write survival | `always` by itself establishes neither common multi-file atomicity nor sync-before-observation. |
| Native lifetime | Borrow lifetime, replacement/remove ownership and destruction behavior explicitly matched | Bytes and reference-counted snapshots cannot silently replace arbitrary non-Clone native values. |

Use the baseline's retained adapters only after revalidating these contracts.
The frozen first round already separates ordinary/prepared reads, copies/native
borrows, successful/rejected claims, and non-atomic churn. Preserve that care.

### A concrete cross-shard durability gate

The v7.0.0 `atomic_all_shards` source was read directly at the pinned commit and
checked against the cached published crate. It takes all shard write locks,
executes the closure, then calls `commit_group_all`. That helper opens each
shard's group, appends its frames, and calls `end_group` **sequentially for each
shard**. `Aof::end_group` places a per-file commit marker before its flush/sync.

Sources:

- [atomic_all_shards and commit_group_all](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_atomic_all.rs).
- [AOF group framing](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof_txn.rs).
- [Per-shard restoration](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/shard_restore.rs).

In the ordinary independent-file crash model, consider a transaction changing
one key in each of two shards. Crash after shard 0's commit marker is durable
and before shard 1's marker is written. Independent replay can retain shard
0's change and discard shard 1's unfinished group. This is a source-derived
counterexample to inferring *cross-shard crash atomicity* merely from runtime
locking plus per-shard group sync. It does not refute successful-return
durability, and this session did not execute an instrumented crash at that
instruction. A separate coordinator/recovery rule would have to exclude the
trace before durable cross-shard results could be treated as equivalent.

Therefore keep the existing first-round exclusion of durable cross-shard
comparisons. A one-shard restricted transaction comparison may proceed only
after its own callback/error/visibility checks. Do not weaken Nazo's
sync-before-publication contract just to fill a comparison table. This is a
measurement gate, not a public defect report or an external issue submission.

## Required candidate integration before formal benchmarking

1. Implement arbitrary keys/dynamic capacity without invalidating native borrows
   or stable slot identities. Prove resize publication, generations/reuse and
   finite progress. All allocation and migration work must be charged.
2. Define clock admission at lock/transaction boundaries and checked deadline
   arithmetic. Preserve expired-value behavior and once-only callbacks.
3. Supply one execution witness for transaction visibility, TTL and persistence.
   Check log synchronization before every newly visible durable state, and
   recover partial/crashed transactions according to the same contract.
4. Differentially check the supported common API; retain a separating history
   for every rejected comparison. Re-run the relevant baseline tests with the
   exact compiler, plus new adversarial histories for changed mechanisms.
5. Only then reuse the `benchmarks` adapters. Known bare maps can remain
   mechanism controls; no bare-map ratio is a full-engine result.

## Physical resource admission

The current host exposes nine virtual CPUs and lacks usable CPU-topology/cgroup
control. Hardware PMU instruction/cycle collection did not succeed. Neither
exclusive physical cores nor an exclusive host/storage device can be verified.
Consequently **no formal run has been admitted**. Do not reinterpret affinity,
low observed load or a quiet time window as physical exclusivity.

A future formal run needs an exclusive-machine reservation or equivalent
operator-verifiable physical ownership, with its evidence recorded before the
run. Pin each engine and client to reserved physical cores; account for SMT
siblings, IRQ/background work, NUMA placement, caches/memory bandwidth and the
storage device. Record topology, microcode, kernel, governor/turbo settings,
memory limits, filesystem/mount/device/cache behavior and actual affinity.
CPU frequency may be fixed or measured, but it must not differ silently among
comparators. Validate PMU availability before calling counters physical costs.

Persist a pre-run manifest and source checkpoint; reject a result as formal if
the recorded reservation or semantic gate is absent. These are facts to
establish, not a boolean command-line override that certifies the environment.

## Minimum informative campaign once admitted

- Equal offered traces and operation counts across engines; randomized paired
  ordering, independent repetitions, predefined warmup/measurement windows.
- Uniform, Zipf/hotspot, single-key and partitioned workloads; read/write mix;
  shortens versus extensions; sparse, clustered and mass expiry; growth/shrink
  and delete/reinsert. Include writer/cleaner overlap and sustained arrival rates.
- Measure successful/rejected operations separately, foreground latency and
  complete maintenance costs, cleanup backlog, retained records and drain time.
  Do not use a fixed-operation closed loop alone to claim loaded-system tails;
  include a specified open-loop arrival process and report missed arrivals.
- CPU cycles/instructions and cache/coherence events where supported, with
  event definitions and multiplexing status. Record user/system CPU separately.
  Logical index probes are not hardware instructions or memory traffic.
- Known layout, actual allocation/retirement high-water marks, RSS/PSS and
  payload-owned bytes as distinct quantities. Include stacks, index capacity,
  pending drops and native reader retention in the appropriate scope.
- Durable cases include all flushes, syncs, recovery and checkpoint work; use
  explicit fault models. Process kills do not simulate power failure.
- Report Valkey server/client cores separately and together; disclose transport,
  pipeline depth and I/O-thread settings. Tune supported comparators rather than
  forcing a weak default that predetermines the outcome.
- Retain raw samples and failure traces, all build/runtime manifests and every
  exclusion. Increase repetitions only to resolve a stated uncertainty.

No numerical acceptance threshold or expected speedup is asserted before an
original candidate and its comparable semantics exist.

## Stronger controls identified after the component measurements

The new dynamic-directory audit identifies Ctrie linearizable structural
snapshots as an inventory-construction control, alongside split-ordered lists,
ordinary segmented stable storage and forwarding traversal. A weak iterator
alone is not a sufficient comparison if a candidate promises a finite exact
initial membership set. Charge snapshot-induced later path copying, retained
roots, identity protection and eventual retirement. Reference-sharing JVM
implementations do not automatically match arbitrary native Rust ownership.

For multi-state coordination, SSN/ESSN are direct controls for compact
serializability certificates. The branch's 4,165-graph experiment checks only
their static sufficient criterion and a deliberately unsound simplification.
It neither builds these engines nor establishes equal opacity, once-only
callback semantics or sync-before-publication durability. Their source-level
and runtime assumptions must be admitted separately before any timing ratio.

See `sources/DYNAMIC_DIRECTORY_PRIOR_ART.md`,
`sources/TRANSACTION_CERTIFICATES.md` and
`models/TRANSACTION_CERTIFICATES_REVIEW.md`. Do not use these theoretical
controls to fill a whole-engine performance table without implementations and
the already stated semantic/hardware evidence.
