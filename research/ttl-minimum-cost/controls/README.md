# Exact expiration-index controls

This executable compares complete **single-threaded TTL/index operations** on a
native map. It is not the concurrent `Store`, an asynchronous server, or a durable
engine. Root-level Issue #50 experiments cover those complete engine paths
separately. No timing result from this executable can be attributed to `Store`.

## Strong controls and source identity

| Engine | Implementation | Costs retained |
|---|---|---|
| `direct` | Exact record deadline plus conservative minimum; scan the whole map only when possibly due | Stale-minimum scans, native record destruction, map retained capacity |
| `heap` | Indexed binary min-heap with reusable timer-node arena and eager O(log n) cancellation/update | Resident handle, timer-node arena, heap indices, free-list capacity, sift work, exact map lookup on removal |
| `wheel` | Unmodified Tokio-util 0.7.20 six-level bitmap timing-wheel core plus local doubly-linked arena adapter | Resident handle, 384 wheel slots, timer-node arena, cancellation, cascade and exact map lookup on removal |

`heap` is a conventional indexed heap control, implemented here and independently
testable. It is stronger than an unbounded lazy-generation heap: every live timer
has exactly one indexed node, and cancellation removes it immediately. There are
no hidden stale timer records or omitted heap rebuilds.

The mature wheel core is vendored byte-for-byte at commit
[`5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483`](https://github.com/tokio-rs/tokio/tree/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/tokio-util/src/time/wheel).
The three original `.rs` files, their MIT license, blob IDs, URLs and SHA-256
digests are under `src/time/wheel/`. `src/time/mod.rs` suppresses only a newly
enabled Clippy formatting lint and dead-code warnings around that module; it
does not alter the upstream source. This is the **mature wheel core with a local
storage adapter**, not a measurement of the public `DelayQueue` wrapper.

All controls use the same deterministic `DefaultHasher`, arbitrary 16-byte keys,
full key equality, native non-Clone 40-byte value, exact optional deadline,
read/renew/put contract, trace and independent `BTreeMap` oracle. There is no
key-as-array-index shortcut in an operation. Direct records have no unnecessary
timer-handle field; heap and wheel records retain the handle each needs. Those
layout and metadata costs are part of the comparison, not normalized away.

## Exact clock and operation contract

Time is supplied by a deterministic **integer nanosecond** trace. Every read
checks `now < deadline` exactly. Renew/cancel only affects a currently live
record, preserves the native value, and cannot resurrect an expired resident.
Every sweep reclaims all records due at its supplied observation time. An
already-expired put/renew is removed eagerly by all controls, consistently.

The unchanged Tokio wheel uses integer `u64` ticks internally. Its comments refer
to milliseconds because that is its upstream application. Here one tick is one
nanosecond: there is **no rounding or weakened visibility precision**, but the
maximum supported scheduling horizon is consequently only `(1 << 36) - 1`
nanoseconds, about **68.72 seconds**. All trace deadlines fit this range. An
out-of-range insertion fails rather than saturating. This restricted component
comparison does not supply arbitrary-range `Instant` scheduling or establish a
production replacement for the existing store. No wall clock is read by any
engine operation. The root experiment separately measures actual clock costs.

The wheel's `remove` runs before changing its deadline; linked arena slots are
reused only after unlinking. `poll` uses the upstream occupancy bitmap and
cascades. The adapter implements `peek_earliest` correctly, but the benchmark
does not call it: no linear list search is added to ordinary polling.

## Workloads

| Workload | Included operations |
|---|---|
| `no-ttl` | Permanent reads, same-state cancellation and empty maintenance |
| `sparse` | One renewal, read, advance/full sweep, and owned reinsertion per cycle; one actual expiration amid permanent residents |
| `burst` | Set every resident's deadline, concentrated full expiration, recreate all native records; all population work is charged |
| `renew-min` | Extend the earliest deadline immediately before each old deadline; sweeps delete nothing until the final drain, exposing conservative-summary debt |
| `renew-far` | Random far-future renewal, repeated maintenance and final full drain |
| `cancel` | Random cancel/read/rearm/read, repeated maintenance and final full drain |

Trace lengths are rounded up to complete cycles. JSON reports both requested and
actual operations, with exact counts for reads, renewals, puts and sweeps. The
last full drain is included in measured work; it does not hide a remaining TTL
obligation. Retained empty capacity is reported before and after dropping the
model. Type sizes/capacities are nominal representation facts, not measured
allocator bytes. RSS/PSS include the common trace, oracle result and harness;
the before/populated/completed/post-drop snapshots preserve this scope.

## Build, validation and execution

Use exact Rust 1.100.0, as pinned by the repository. This crate is an isolated
workspace; no root dependency or production source is changed.

```sh
cargo +1.100.0 test --manifest-path research/ttl-minimum-cost/controls/Cargo.toml --locked
cargo +1.100.0 clippy --manifest-path research/ttl-minimum-cost/controls/Cargo.toml --locked --all-targets -- -D warnings
cargo +1.100.0 build --release --manifest-path research/ttl-minimum-cost/controls/Cargo.toml --locked
research/ttl-minimum-cost/controls/target/release/nazo-ttl-controls direct sparse 4096 100000 throughput
```

Arguments: `direct|heap|wheel WORK KEYS REQUESTED_OPS throughput|latency`.
The root agent serializes and randomizes formal campaigns; the control author
does not run a concurrent campaign. Sparse/minimum-extension direct scans with
large key populations are intentionally expensive, so choose the campaign size
before running rather than truncating an unfavorable configuration.

The finite default campaign is prepared by `runner.py`: 108 primary runs
(`4096 keys × 6 workloads × 3 engines × 2 phases × 3 repeats`, 400,000 requested
operations), plus 27 throughput stress runs (`65536 keys × sparse/renew-min/burst
× 3 engines × 3 repeats`, 100,000 requested operations). It acquires
`/tmp/nazo-state-round5-timing.lock` before building and holds the same exclusive
lock throughout serial measurement. It freezes source before/after the actual
build, hashes the measured ELF, checks both before every process, and records
fixed-seed randomized order. Do not launch it concurrently outside that lock.

```sh
python research/ttl-minimum-cost/controls/runner.py --plan-only --output /tmp/ttl-control-plan
python research/ttl-minimum-cost/controls/runner.py --output research/ttl-minimum-cost/results/controls
```

Use a new output directory for every explicitly named campaign. The runner does
not overwrite, resume, retry or replace failed observations. It independently
recomputes all per-kind and combined quantiles from the exact histograms,
preserves every successful row in deterministic `runs.jsonl.gz`, and retains
failure output separately. The compact `summary.csv`, `receipt.json`,
`manifest.json`, and source/ELF build receipt bind the complete outcome. Only a
`status: complete` receipt with all 135 rows supports the full default campaign.

Throughput has no per-operation timestamp. Latency is a separate pass, with
nearest-rank P50/P95/P99 and P99.9 only when a distribution contains at least
100,000 observations. Every latency pass retains exact per-kind integer-ns
histograms, so published quantiles can be independently reconstructed. A
concentrated burst may have far too few sweep samples for a sweep P99.9 even if
the aggregate operation count is large. Output must be redirected to a file;
histograms are deliberately included in JSON rather than discarded.

The checksum checks every operation's return in order; final state verification
compares every key, value sequence, all native payload bytes, deadline and
physical residency against the independent oracle. Tests additionally compare
every intermediate prefix of six adverse traces and cover exact deadline
equality, level boundaries, cancellation, shortening, freed-slot reuse,
expired residents and immediate expiry. The two upstream wheel-level tests
remain intact. Those tests are correctness evidence, not benchmark runs.

## Interpretation limits

These are safe Rust index adapters around one non-concurrent map. They do not
replace shard synchronization, borrow protection, transaction observation times,
durable publication, restart clocks or the production atomic summary. Index
microbenchmarks cannot justify adding per-record timer handles to the default
engine. Adoption still requires a measured full-path bottleneck and the root's
full engine controls. This executable makes no originality claim.
