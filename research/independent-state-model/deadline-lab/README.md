# Exact-deadline component experiment

This harness compares every algorithm in `Kind::ALL` on the same deterministic
deadline traces. It is a fixed-slot, externally serialized component experiment.
It does not measure key lookup, safe concurrent borrowing, transactions,
persistence or complete state-engine performance, and it does not establish
algorithmic originality.

## Run

Use Rust 1.100.0. Build and record compiler/environment details before collecting
results. Keep other benchmark workloads off the selected CPUs.

```sh
cargo +1.100.0 build --release --locked --bin bench
./target/release/bench --n 65536 --ops 1048576 --sweeps 64 --reps 11 --seed 7953778656936710516 > bench.csv
```

`--seed` accepts a decimal `u64`. `--scenario NAME` selects one scenario; the
default is all. `--help` lists arguments. The default seed is fixed. `--ops` is
an upper bound on explicit `set` plus `collect` calls, and `--sweeps` limits
active-phase collections. Internal scans and repairs are not bounded by these
arguments. Actual operation counts are reported, including cases where the
trace uses fewer calls than the requested upper bound. `--ops >= --n + 1` is
required so that full-universe scenarios can execute at least one cycle.
`poisoned_epoch` needs `--ops >= n + ceil(n/64) + 1`; this stronger minimum also
applies when all scenarios are selected. Smaller budgets are rejected instead
of silently measuring an empty active trace. The default is eleven repetitions;
with the current eleven algorithms, each algorithm occupies every run-order
position exactly once within each scenario.

The explicit seed in the example matches the matrix runner. The direct binary's
default seed differs; use the recorded command and source commit to reproduce a
retained run rather than assuming that defaults have remained identical.

No synthetic dataset or per-operation log needs to be retained. The CSV, exact
command, seed, source commit, compiler and machine information reproduce the
trace. Redirect stderr separately if validation/progress messages are wanted.

## Confirmation controls and matrix runner

`active_heap` is an ordinary indexed heap containing only finite timers, with an
inverse position per universe slot. `occupancy_tree` adds one active bitmap per
64-slot group to the conservative group tournament and maintains an exact bound
when the group has zero or one active member. It has no update-coverage history.
These controls test the representation confound identified in round1; neither
is presented as a novel algorithm. See `../CONFIRMATION_PLAN.md` for invariants
and the predeclared confirmation matrix.

The matrix runner defaults to eleven repetitions and accepts `--scenarios` as
`all` or a comma-separated subset. It runs serially, pins one allowed logical
CPU, validates each variant and preserves small per-run aggregates. Build first,
then for the targeted confirmation:

```sh
python scripts/run_matrix.py --output ../results/round2 --cpu 4 --sizes 1048576 --reps 11 --scenarios sparse_occupancy,dense_renew,hot_renew
python scripts/analyze.py --input ../results/round2 --output ../results/round2/summary.md
```

## Workloads

| Scenario | Exact active trace |
|---|---|
| `sparse` | One key is made due and collected per event; other keys have distant deadlines. |
| `dense_renew` | Every key is renewed immediately before each old deadline becomes due; no key expires in the active phase. |
| `hot_renew` | Many monotonically increasing updates affect one key between sweeps; one old lower bound becomes due each cycle. |
| `mass_expiry` | Every key is activated with the current deadline, then all keys are collected, repeatedly. |
| `mixed` | Uniformly selected slots receive forward/backward deadlines, immediate expiration or cancellation, interleaved with cleanup. |
| `stale_clustered` | A contiguous subset of `max(1, n/64)` slots is repeatedly renewed before cleanup; all other deadlines remain distant. |
| `stale_scattered` | Identical deadline/update counts to the clustered case, but the subset is evenly dispersed over the slot universe. |
| `long_pause` | An entire update stream runs without maintenance; one final active cleanup observes expired, renewed and cancelled slots. |
| `sparse_occupancy` | Each 64-slot group starts with one active member and otherwise `NEVER`. Every active member is renewed before its old deadline at each cycle; every extension covers its group's full active set. |
| `poisoned_epoch` | In each group, first shorten its first slot to `now - 1`, then renew every member, including that first slot, to `now + 1`. Cleanup emits nothing despite the historical due assignment. |
| `cold_anchor` | The last valid slot in every group retains a distant deadline. Renew all other members before cleanup; the unchanged anchor prevents complete update coverage. |

Clustered/scattered differ only in spatial placement. Renewals and shortenings
are classified by comparing finite stored deadlines, even when a deadline is
already logically due before cleanup. Activations are `NEVER -> finite`;
cancellations are `finite -> NEVER`. Inactive slots remain part of the fixed
record capacity; this is not a record-slot allocation/deallocation workload.
An active-only index may still grow its metadata during activation.
There are eleven scenarios. The three coverage stress cases above distinguish
low occupancy, historical-minimum contamination and incomplete coverage from
the favorable dense-renewal case. The final partial group uses only valid slots.
All three have zero active-phase expirations; final drainage still accounts for
all remaining finite deadlines. In `poisoned_epoch`, the first assignment is a
genuine shortening, followed by extension. It cannot be removed merely as an
unchanged-deadline no-op.

## Correctness gate and order

For each scenario, an independent `Vec<u64>` model computes every expected
collection set and final deadline. Before timing, **all** algorithms replay the
trace with `Index::<true>`: every collection is sorted and compared exactly,
then every final slot is checked. Work counters come from this separate pass.

Each algorithm then receives one complete untimed warmup replay. Measured
repetitions use `Index::<false>`, so logical counters compile away. Starting
algorithm order rotates with scenario and repetition. Each replay starts from
a newly constructed index, and its construction time is recorded separately.

Timed output is consumed through `black_box` and an order-independent digest.
The digest and output counts are compared to the reference; this anti-elimination
check does not replace the exact-set correctness gate.

## Timing and cost accounting

| Column | Meaning |
|---|---|
| `setup_ns` | Index construction and output-buffer reservation; separate from active work. |
| `elapsed_ns` | Complete active trace: all updates, all cleanup, dispatch, instrumentation clocks, output clearing and output checksums. This is the primary active-phase measurement. |
| `set_ns` | Sum of timings around update batches. These batches contain all updates between collections. |
| `cleanup_ns` | Sum of timings around active `collect` calls, excluding output checksums. |
| `max_cleanup_ns` | Largest observed active cleanup call; a diagnostic, not a percentile or worst-case guarantee. |
| `drain_ns` | Separately measured final cleanup at `NEVER - 1`, including output handling/checksum. |
| `drain_removed` | Remaining finite-deadline slots emitted by final drainage. |
| `lifecycle_ns` | Paired `elapsed_ns + drain_ns`; exposes work that would otherwise remain deferred after the active trace. |

**Sparse update timing is clock-dominated diagnostic instrumentation.** That
scenario has one set between sweeps, so `set_ns / sets` is not an estimate of
isolated setter latency. Per-cleanup clocks also matter for very short cleanup
calls. Use the complete trace and work counts to interpret small timing values.
The same instrumentation and trace boundaries apply to every algorithm.

Final drainage is mandatory and distinct from active cleanup. The reference
derives its exact expected set from remaining finite deadlines. The separate
validation pass compares this set exactly and checks that every slot becomes
`NEVER`. Timed drainage checks its count/digest and the empty final state.
Drainage immediately follows the active timed phase, without an intervening
full-state scan that would artificially warm the index. Its work counters are
reset and reported as `drain_*`; it is excluded from `collections`, `removed`,
`cleanup_ns` and `max_cleanup_ns` of the active phase.

`lifecycle_ns` is the measured active-plus-eventual-drain experiment, not a
prediction of a natural production workload. It excludes fixture generation,
correctness checks, warmup, index construction and final index destruction.
Index setup is visible separately; no retained slot/index allocation is claimed
to have been freed by deadline collection.

## Memory and logical work

`record_bytes` is the allocated vector payload for actual deadlines.
`initial_metadata_bytes` records additional index metadata after construction.
`metadata_bytes` is measured after final drainage. The current implementations
never shrink capacity, so it reports retained peak metadata payload, including
growth during activation. These values use `Index::metadata_bytes` and exclude
transient overlap during reallocation, allocator headers, stack objects, the
trace/reference fixture, RSS, keys, values or a complete engine footprint.
`output_bytes` reports the common preallocated collection-output buffer.

`record_reads`, `record_writes`, `summary_reads`, `summary_writes`, `repairs`,
`certifications`, `expired` and `rebuilds` are logical instrumented events,
**not hardware instructions, cache misses or memory-bus transactions**. Their
`drain_*` counterparts report final drainage alone. Counter meanings follow
the source implementation; timing counters are disabled.
