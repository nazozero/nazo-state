# Round seven: remove work from the complete Baseline

Parent issue: #42. Source baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
Round-six evidence remains fixed at `564a15be867ba8c7c8d2f621bf1d637641317dce`;
P at `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9` and Q at
`dcd79a70eea2dbd3939fddb242e87d7d79342efc`, freshly checked on 2026-11-29.
Do not replay their completed campaigns. Main is not a publication target.

## Acceptance objective

The final objective is materially better complete-path throughput, CPU, memory
and P95/P99/P99.9 than Kevy Embedded, Redis and Valkey at equivalent semantics,
correctness and durability. Originality and mathematical complexity earn no
credit. Local wins cannot offset hidden regressions. This finite stage tests
two concrete deletions; it does not claim that the final objective is attained.

1. Reuse transaction bucket positions obtained before the callback, only until
   that locked shard has a structural change. Preserve callback count, the
   single post-admission TTL instant, commit order, and lock-external Drop.
2. Replace the existing per-shard expiration lower bound with an atomic scalar
   in the same shard. A sweep can skip an unready shard without taking a read
   lock. Due shards still take the write lock and scan exact native deadlines.
   No extra dictionary, timer queue, location layer or record field is added.

An ordered TTL tree was considered, then stopped before implementation:
`docs/expiry-experiment.md` already contains severe renewal and dense-expiry
counterevidence. Its fixed-slot tests are not a full-engine proof, but they are
sufficient reason to try the smaller existing-summary change first.

## Inherited boundaries

Keep native non-Clone K/V, exact full-key comparison, scoped borrowing,
linearizable single-key operations, declared-key transactions, synchronous
owned extraction, exact exclusive TTL and existing persistent publication.
Keep inline Swiss, randomized public-default hashing and local RwLocks.
P's fixed-participant reader admission and Q's color routing are not integrated.
Large inline objects still require full growth and destruction accounting.

## New evidence only

One optimized executable contains the frozen Baseline, transaction-only source
and combined candidate. A finite same-process-interface matrix covers normal
read, miss, live TTL, overwrite, churn, value and structural transactions,
renewal, no-due sweep, sparse and dense expiry. Byte operations use Kevy's
borrowed public API for the common contract. Ordinary operation tails use
separate processes with at least 100,000 samples; dense batches and complete
lifetimes report their actual sample counts without invented P99.9.

Record complete run order, argv, source hashes, actual ELF, wall/process CPU,
RSS/PSS, final state and all adverse runs. Three repetitions, no best-run
selection. Reuse existing deployment/durable benchmark infrastructure for
available Redis/Valkey and acknowledged-sync checks; do not equate TCP removal
with an algorithm win or cross-log commits with atomic durable transactions.

Rust is exactly 1.100.0, Edition 2024. Current guest has no verified physical
reservation or PMU admission (#35). Real guest measurements are exploratory;
no physical counters, independent-arrival SLO or power-loss result is inferred.
