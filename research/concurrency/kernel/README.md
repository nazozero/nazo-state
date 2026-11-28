# Fixed-cell synchronization experiment

This is a restricted concurrency kernel, not a replacement for `Store<K,V>`.
The first comparison isolates shared read-side writes. It combines established
ordered two-phase reservation and versioned double collection, with no novelty
claim. Rust 1.100.0 and the Cargo lockfile are required for reproduction.

## Exact object and cost hypothesis

The object is a fixed array of `u32` values. A read returns a scalar; a snapshot
returns an owned array; a transaction reserves its complete distinct index set,
calls `FnOnce` once, and publishes replacements together from an observer's
perspective. A callback panic leaves the old state. There is no insertion,
deletion, reclamation, arbitrary `V`, borrowed zero-copy payload, TTL, or disk I/O.

An atomic cell packs value bits 0..31, generation bits 32..62 and a writer bit 63.
A generation is incremented on every successful writer transaction, even if
the value is unchanged. Generation exhaustion is rejected **before** callback
execution; it never wraps. At one million writes/second to one cell, 31 bits
last only about 35.8 minutes. This representation is therefore not a general
long-running engine representation. It exists to isolate a physical cost.

Writers lock all declared cells in increasing index order. A successful CAS
retains each old packed word for rollback. After the callback, all remaining
steps are fixed-size integer operations and atomic stores; no user code runs.
All cells were reserved before the first new cell is published. Readers reject
locked words and require two identical full collections for multi-cell results.

| Operation | Packed kernel, no contention | Equal-cell `RwLock` control |
|---|---|---|
| Point read | One unlocked atomic load | Shared-lock acquire and release RMWs |
| k-cell snapshot | 2k loads and equality validation | k shared acquisitions and k shared releases |
| k-cell transaction | k successful CAS, k publication stores, sorting | k exclusive acquisitions/releases, sorting |
| Reclamation | Absent because identities/storage never change | Absent for the same reason |

The SC reference uses SeqCst for every atomic operation. The AR experiment used
Acquire loads, AcqRel successful CAS and Release stores. Independent review
**rejected AR before accepted measurements**: two readers can double-collect
opposite orders of two independent writes (IRIW). Native pair stress and initial
finite pair models passed, demonstrating the insufficiency of those properties.
AR remains in source only for falsification; the measurement CLI excludes it.
No lock-free/wait-free claim is made: stopped writers can block their cells,
readers can retry indefinitely, and sorted ownership prevents circular waits
but not scheduler starvation.

## Predeclared measurement matrix

- Backends: packed SC, per-cell `parking_lot 0.13.0`
  `RwLock`, and the fixed-baseline full `Store` as a **context** comparison.
- Identical fixed logical cells: 4,096 scalar cells, pair i = `(2i, 2i+1)`.
- Identical padding for packed and per-cell locks: 64 bytes/cell, 262,144 bytes
  total. Padding is intentionally charged to both; it is not a compact-layout win.
- Scenarios: point hot reads; hot pair reads; uniformly selected pair reads;
  hot pairs at 95/50/0 percent reads; disjoint pairs at 95/0 percent reads.
- Threads: 1, 4, 8. Three repetitions, shuffled backend/scenario order with
  recorded seeds. Each process warms for 200 ms and measures for 750 ms.
  Measurement resets each worker's RNG to the recorded per-run seed and uses
  a common start instant/deadline after every warmup completes; backend speed
  cannot shift the measured request prefix through a longer warmup prefix.
- Every pair read checks equal values. Each update increments both cells.
  The final sum must equal twice the total warmup + measured update count.
- Latencies are closed-loop, sampled every 1,024 operations with worker offsets.
  Report sample counts and p50/p95/p99/p99.9; low-count p99.9 is not a stable tail
  estimate. This experiment does not measure fixed-arrival end-to-end latency.
  Pooled percentiles are accompanied by separate read/write sample counts and
  p99 values. `sampled_max_ns` is only the maximum sampled operation.
- Report per-worker operation extrema to expose unfairness; the stop check is
  every 256 operations, so elapsed time may exceed the nominal interval.
- The full `Store` includes hashing, hash-table probes, transaction allocations,
  and exclusive locks for its existing all-`Keep` transaction API. This is why
  mechanism claims must use the per-cell shared-lock control, not only `Store`.

Plan change before measurement: remove AR after the independent IRIW counterexample.
Independent measurement review also corrected warmup-dependent measured RNG state
and per-worker-clock denominators before runs. Further changes must address a
recorded correctness or fairness defect.

## Commands

```sh
cargo +1.100.0 test --manifest-path research/concurrency/kernel/Cargo.toml --locked
cargo +1.100.0 clippy --manifest-path research/concurrency/kernel/Cargo.toml --all-targets --locked -- -D warnings
cargo +1.100.0 build --release --manifest-path research/concurrency/kernel/Cargo.toml --locked --bin measure
research/concurrency/kernel/target/release/measure packed-sc pair-hot-95r 4 750 9001
python3 research/concurrency/run_matrix.py --output /tmp/nazo-concurrency-matrix
```

The SC proof obligations and independent review are recorded at the parent
research-directory level, together with weak-memory models and counterexamples.

## Targeted follow-up, declared after matrix 1

Matrix 1 exposed two concrete remaining questions: the packed generation has
only 31 bits, and two independent locks can be a weak control for a workload
whose accesses always use the same pairs. Contended rows also show large
run-to-run spread. Before interpreting large ratios, add these controls:

- `split-sc`: a separate SC atomic stamp and SC atomic scalar payload, 63-bit
  nonwrapping generation, 64 bytes/cell. Reads require 3k loads rather than 2k,
  and writers perform an additional SC payload store. This is a known sequence
  validation construction; it does not solve generation reuse or generic borrows.
- `pair-rwlock` and `pair-mutex`: one competent lock per fixed pair, 128 bytes/pair
  to match the other controls. These exploit the benchmark's fixed pair footprint
  and do not implement arbitrary overlapping key-set transactions.

Measure all five controls together on `pair-hot-read`, `pair-hot-95r`,
`pair-hot-write`, `pair-disjoint-write`, at 1 and 8 workers, three repetitions,
200 ms warmup and 2 s timed windows (120 runs). Keep the same per-operation
sampling policy and expose its sometimes-small write sample counts. The longer
window is not a guarantee of stable tails or fair scheduling.

```sh
python3 research/concurrency/run_matrix.py --output /tmp/nazo-concurrency-matrix-2 \
  --milliseconds 2000 --threads 1 8 \
  --backends packed-sc split-sc rwlock pair-rwlock pair-mutex \
  --scenarios pair-hot-read pair-hot-95r pair-hot-write pair-disjoint-write
```
