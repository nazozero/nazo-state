# Measurement contract

## Decision and fair controls

The declared 29-job timing plan is 403 fresh processes in cyclic balanced
control order. It asks specific questions instead of a Cartesian product.
Cases, seeds and operation counts are fixed before accepting any timing.
Every control for the same job/round sees the same keys, hash seed (when
supported), insertion order, query order, payload bytes and caller ownership.

| Comparison | Isolated variable or necessary qualification |
|---|---|
| filtered vs recompute | Same HashTable, record, full-hash predicate and Entry API; only resident rehash callback changes |
| cached vs filtered | Same resident hash cache and layout; use or skip full-hash prefilter before exact Eq |
| direct / lean vs cached | Net representation/API/footprint tradeoff, **not** an isolated eight-byte store cost |
| cached vs lazy | Same record/hash/filter; reserve-before-lookup Entry vs delayed absent-only insertion |
| baseline vs filter | Same complete Store API, six extra hash predicates; no new record bytes, locks, indexes or queues |

`fold` is pinned foldhash 0.2.0 FixedState with seed 7+17*round. `sip` is
BuildHasherDefault<DefaultHasher>; its seed is fixed by this implementation.
The latter's round seed changes trace order but not its hash keys. Neither
fixture recommends weakening production RandomState or changing the key trust
model. Prior Q6 synthetic FastBuild is not used for the new decisions.

## Native values and allocation

Normal timing uses a non-Clone 32-byte native value owning 64 heap bytes. Keys
are either u64 or Vec-backed byte strings; long-prefix and front-differing
256-byte keys separate identity equality from length. The large value is
256 native bytes, with a separately measured Box control. Box is not a default
requirement; it is a whole representation tradeoff when native movement grows.

Table build and natural build include caller Key and Value creation. Table
replace/churn stage incoming Keys before timing, but native Value construction,
map growth and retiring Key/Value destruction are inside. Engine churn includes
new Key/Value construction. Query-key fixtures are prebuilt: read timing does
not invent a new Key allocation per call. Natural build follows earlier phases
in the same process, so the allocator is warmed; it is not cold process startup.

Record/table requested bytes, separate GlobalAlloc census and OS RSS/PSS have
different meanings. Timing RSS/PSS includes input vectors, permutation, code
pages and allocator retention. It is a process snapshot, not the isolated
record allocator footprint. Census cannot identify physical cache traffic.

## Workloads and correctness

- Initial map occupancy is 50% or approximately85% for the same power-of-two
  bucket count. The full-capacity case exercises Entry's occupied replacement.
- Churn removes every old key and inserts a distinct new key at fixed live
  count. Capacity can grow because of tombstones; all rows report capacity and
  table allocation size. Logical capacity can decrease without physical shrink.
- Reserve asks for current capacity()+1 additional entries. Thus a prior churn
  resize cannot make the reserve request a no-op. Before-state/request are kept;
  identical represented counts do not imply equal physical arrays across modes.
- Queries are independent shuffled lookups; cyclic iterators avoid a runtime
  integer division per operation. No result-dependent query chain is claimed.
- Whole-engine phases include read hit/miss,95/5 and50/50 periodic read/update,
  two-key transactions, ordinary prepared-query construction+reuse, new-key
  churn, exact live/expired TTL reads, sweep and destruction. Replacements keep
  the same logical value bytes but own fresh non-Clone resources.
- Every phase checks expected checksums, and full state checks verify each
  expected key and all native payload bytes after structural transitions.
  Ownership/panic/full-collision/borrowed-key behavior also has independent tests.

## Time, CPU and tails

Batch timing uses Instant around the entire loop and CLOCK_PROCESS_CPUTIME_ID
outside that interval. Wall and CPU per operation include the complete selected
API, trace indexing, checksum/assertions and requested payload observation.
They are not isolated table-instruction latency or a subtraction-based lock cost.
Initialization, reserve and shrink are separate event durations, not fabricated
per-request tail distributions.

Tail cases are separate processes using one Instant interval per operation.
Vector append/checksum accumulation follow the measured interval. Clock costs
remain in the observed operation; a clock-control distribution is retained and
no percentile is corrected by subtraction. Exact integer-nanosecond histograms
preserve P50/P95/P99/P99.9/max with nearest-rank definitions. The outer CPU/wall
of these sampled runs includes instrumentation and is never pooled with plain
batch throughput. These are single-thread closed-loop API samples, not service
queueing, multicore contention or durable-commit tail guarantees.

## Provenance and evidence limits

Rust1.100.0, Edition2024, native CPU target, same actual executable per stratum.
The runner checks all measured files against an exact Git commit, records
compiler, dependency locks, source SHA256, actual binary SHA256 and environment,
then rechecks source during every run and binary after the campaign. All stdout
and stderr members, including failures, are kept in a lossless compressed
archive; no accepted slow run is discarded. The summary preserves all rounds,
medians and ranges. Independent recalculation is required before handoff.

CPU affinity identifies a logical CPU, not an exclusive physical core. This
shared guest provides actual wall/CPU/OS-memory observations; no PMU/cache-miss
or coherence count is inferred. The #35 formal isolated-hardware gate remains
open. No result here, by itself, establishes an engine win over Kevy/Redis/Valkey
under equivalent persistence. F must apply the complete-system acceptance gate.
