# Round 8: complete engine, measured work removal

## Fixed parents and objective

This continuation of issue #42 starts at F7
`ac8f72426d1563c524b933df5c50b9980f461033`, with P7
`8250e7456092ccb880f4ef38478255d44b47d9f5` and Q7
`934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` independently refreshed from GitHub.
Production main is `306d40af3cbf2fa591ddc7735064078ce2000903`.
The older 558 F7 observations and completed P/Q campaigns are inherited evidence,
not pending experiments. This work uses `research/42-complete-engine-round8`.

The objective is better complete throughput, CPU, memory and P95/P99/P99.9 with
equivalent correctness, semantics and durability. No novelty requirement, new
coordination architecture, timer tree, locator layer or automatic mode is added.
F7 already contains the three requested ingredients: transaction lookup reuse,
atomic conservative expiry summaries, and synchronous rejected-value Drop after
unlock. Q requests preserving the existing direct inline ownership, resident
hash and absent-only lazy insertion. These are retained, not applied twice.

## One source-backed production hypothesis

`Store::transact` unconditionally reserves both `retired_values` and
`retired_records` after every modifying successful callback. Existing-value Put
transactions need no retired-record storage; fresh insertion needs neither.
The callback already produced an owned `[Change<V>; N]` array. Reuse that array
for replaced values, and allocate a retired-record Vec only on a real deletion.
The guard Vec remains unchanged: P7 rejected replacing it with an array.

The hypothesis is not accepted merely because allocation counts fall. Compare
the actual combined engine against F7 and original Baseline in the same linked
program, with native and byte paths, concurrent transactions and ordinary paths.
Retain adverse observations. Do not transfer F7 numbers to new source.

Required invariants: one callback, the full globally ordered lock set, one TTL
observation instant, bucket invalidation on actual structure changes, durable
append/sync before publication, complete publication before releasing locks,
native non-Clone owners and synchronous retirement after all guards are gone.
Existing staged-error and callback-owned destructor boundaries remain explicit.

## Measurement and source analysis

1. Independently count real allocator calls and verify native ownership/Drop,
   not type-size estimates. Keep instrumented census separate from timings.
2. Freeze source and actual release ELF identities before serial measurements.
   Exact Rust 1.100.0, Edition 2024. No writes to old campaign artifacts.
3. Use matched complete byte operations for Nazo, Kevy Embedded 7.0.0,
   Redis 8.12.0 and Valkey 9.2.1. Report in-process and TCP deployments explicitly;
   TCP overhead is an interface cost, not evidence of storage-algorithm superiority.
4. Use key-dependent changing payloads, final full-state verification, separate
   throughput and latency passes, and per-run counts. Preserve all repetitions.
   Every P99.9 assertion requires at least 100,000 measured observations; otherwise
   report it as unavailable. Keep all workload classes separate.
5. Include process CPU, client plus server CPU, RSS/PSS and maintenance work.
   Default 256 shards, fixed affinity, deterministic shuffled run order, no
   retries to select fast outcomes. Shared guest timing is exploratory.
6. Inspect actual source and linked hot paths. Attempt software CPU profiling;
   unsupported PMU/sample events are recorded rather than replaced with guesses.
7. Synchronous persistence comparison starts with equivalent successful writes.
   Read back server settings and verify reopen state. Crash/power-loss durability
   is a separate claim and is not established by clean reopen or config strings.

## Acceptance and publication

Use a reviewable draft PR and a new fixed recovery checkpoint. Preserve minimal
source-bound aggregate evidence and compact histograms, not giant trace dumps.
Do not merge main based on a local microbenchmark or an unresolved ordinary-path
regression. If the specific production change does not survive the full-path
controls, retain the evidence and leave it out of the engine.

Issue #35's physical-host exclusivity, topology and PMU gate remains unresolved.
That limits a final hardware/SLO claim; it does not justify dropping slow runs or
stopping the useful correctness, implementation and diagnostic work available here.
