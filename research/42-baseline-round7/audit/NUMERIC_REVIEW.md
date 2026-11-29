# Complete-path numeric audit and acceptance decision

Scope note: this audit was completed before the separately identified P Drop
adoption. References to current files mean the files at this audit, preserved
in `57f07a0`; later source and its correctness gates are in
`../POST_MEASUREMENT.md`. The 450 observations are not relabeled.

Source: `0c3f24eae79a6b86b495834d4e7562ad46414f57`.
Evidence: `results/complete-paths/{manifest,build-receipt,receipt}.json`,
`runs.jsonl`, and `summary.csv`. Machine-readable checks are in
`NUMERIC_CHECKS.json`.

**The retained evidence is internally consistent. It does not establish a
general-purpose default without regressions, or superiority over Kevy.**
The sweep improvement is substantial within its measured contract, while
ordinary reads, concurrent byte workloads and several service tails retain
adverse results. No observation was dropped or rerun by this reviewer.

This is internal cross-review. The reviewer authored the transaction-index
change, but did not author the benchmark/runner. Arithmetic was recomputed
from the JSON rows without importing the runner's summarizer. No engine,
benchmark, compiler or hardware-counter experiment was run during this audit.

## Completeness and arithmetic

- All **450** rows match the declared argv, ordinal and plan: **150** unique
  configurations, exactly repetitions 0, 1 and 2 each. The independently
  reconstructed matrix matches: 252 native, 180 byte and 18 lifecycle runs.
- All **14** measured source hashes match both the fixed Git commit and the
  current files. Build-before/build-after maps, build-log/receipt hashes and
  the actual ELF agree. The recorded compiler is Rust 1.100.0.
- **1,296** throughput, ns/operation and process-CPU/operation equations were
  recomputed. All **1,479** CSV cells have the correct coverage, count, minimum,
  median and maximum from their three retained runs. No summary row is missing
  or duplicated. Successful stderr is empty in all 450 rows.
- **207** latency processes contain **34,200,000** pooled observations. All
  sample counts and **225** byte-worker distributions match their configuration;
  P50 <= P95 <= P99 <= P99.9 <= max everywhere. Each worker has 100,000 samples.
  Throughput runs report no service percentiles. Lifecycle and dense expiry
  do not invent P99.9 from their small batch counts.
- Native model checksums, final key/resident counts, byte payload coverage,
  worker read/write counts, and native creation/destruction counts pass their
  retained checks. All **48** matched cross-control checksum groups agree.
  This verifies the source's executed assertions and retained receipts;
  discarded per-key final states and raw latency vectors cannot be independently
  reconstructed. In particular, this audit does not recompute percentile ranks
  from original per-operation samples or prove concurrent linearizability.

## Measured improvements and retained adverse results

The following values are medians of three runs for 65,536 keys and 256 shards.
Throughput ns/operation and service-time P99.9 come from separate processes;
their medians must not be treated as measurements from one shared run.

| Native operation | Baseline ns/operation | Candidate ns/operation | Baseline P99.9 ns | Candidate P99.9 ns |
|---|---:|---:|---:|---:|
| Ordinary read | 34.987 | 38.982 | 401 | 383 |
| Negative lookup | 28.340 | 22.979 | 232 | 282 |
| Delete/reinsert pair | 114.293 | 105.905 | 480 | 586 |
| Existing-value two-key transaction | 203.969 | 181.571 | 517 | 564 |
| Structural two-key transaction | 218.305 | 200.826 | 635 | 682 |
| No-due sweep, all 256 shards | 5,244.054 | 230.599 | 76,259 | 462 |
| One expiration, full sweep and reinsertion | 6,162.175 | 1,626.675 | 137,219 | 74,384 |

The ordinary-read average is 11.42% higher, despite a slightly lower service
P99.9 in the independent pass. Conversely, lower average churn/transaction times
do not remove their worse P99.9 observations. No-due sweeps are about 22.74x
faster and the complete sparse-expiry cycle about 3.79x faster in the displayed
configuration. These are workload-specific improvements, not a valid exchange
rate for accepting regressions elsewhere. The due shard still undergoes its
complete native scan; this is not proof that all sparse-reclamation costs have
been eliminated.

Concurrent byte controls use four workers, 16B keys and 64B values:

| Byte workload | Baseline M operations/s | Candidate M operations/s | Kevy M operations/s | Baseline P99.9 ns | Candidate P99.9 ns | Kevy P99.9 ns |
|---|---:|---:|---:|---:|---:|---:|
| Read | 16.427 | 14.059 | 18.682 | 15,895 | 6,503 | 2,388 |
| 50% read / 50% write | 7.702 | 6.285 | 7.266 | 20,994 | 28,645 | 34,098 |
| Write | 7.445 | 7.462 | 5.982 | 23,479 | 29,297 | 39,887 |
| Live-TTL read | 12.355 | 11.290 | 13.474 | 13,897 | 3,440 | 6,378 |

CPU also prevents a claim that the lower byte-read throughput is solely a
waiting artifact. Four-worker read medians are 206.761 / 218.084 / 181.211
process CPU ns/operation for Baseline / candidate / Kevy; the corresponding
mixed-workload medians are 419.485 / 432.596 / 467.169. These are independent
per-metric medians, not one selected representative run. Different public
default hashers and complete APIs remain part of the byte-path comparison.

## Variation and outliers are part of the result

Candidate native negative-lookup throughput records are retained in original
repeat order:

| Repeat / ordinal | Wall ns/operation | Process CPU ns/operation |
|---|---:|---:|
| 0 / 143 | 193.708013 | 193.815429 |
| 1 / 278 | 22.978779 | 22.982010 |
| 2 / 319 | 22.513883 | 22.517342 |

The maximum/minimum average-time ratio is **8.60x**. The adverse run consumes
CPU as well as wall time; there is no evidence here assigning its cause to
scheduling, an engine defect, frequency, or another particular mechanism.
It must not be discarded as noise. Candidate `tx2` also ranges from
140.142341 to 282.575692 ns/operation, a 2.02x range. Large variation occurs in
other controls too, including single-worker Baseline mixed traffic
113.920885–409.025324 ns/operation. Three shared-guest repetitions do not prove
stable default behavior or a causal explanation for these ranges.

## Resource and charging boundaries

Store construction is **outside** lifecycle stage timers. It has only a
`memory_constructed` endpoint. The timed stages include `V::make`, insertion
from the already constructed empty store, growth from N to 2N, owned removal
and actual value Drop, and dropping the empty Store. Their sum must not be
called a lifecycle total including Store construction. Value counting uses
the same relaxed atomics for every engine and is included in those timings.

Native and byte throughput also exclude Store setup, initial population, key
and trace preparation, warmup, final-state verification and Store destruction.
Byte thread construction is outside the timed CPU/wall interval; barrier
admission/completion overhead is included. Supplied byte keys/target payloads
are prepared, while per-write owned value copying remains inside the operation.

RSS/PSS remain process observations containing harness and allocator/thread
state, not isolated engine allocation totals. Byte populated-memory medians
are close but include the shared key/target buffers; they do not establish a
universal memory advantage. Kevy's post-Store-drop observation can overlap its
documented detached teardown, so that endpoint is not a fair synchronous
reclamation comparison.

In **42 of 450** processes, reported `VmHWM` endpoints decrease in observation
order. For example ordinal 14 reports 15,704 KiB after growth/removal and
15,616 KiB after Store drop. The values and field name remain unchanged in
the raw evidence; their cause was not investigated in this audit. They must
not be used as an exact monotonic lifetime-peak proof. RSS/PSS endpoint values
are not altered to compensate.

## Acceptance decision

The sweep changes and transaction position reuse have usable scoped evidence.
The evidence does **not** support promoting the combined candidate as a
universally faster or regression-free default. It also does not establish
complete-engine superiority over Kevy, equivalent synchronous persistence,
fixed-arrival SLOs, physical isolation or PMU-based attribution. Preserve the
complete range and failures in the research checkpoint, and base any later
promotion on the specific contract and unresolved regression being tested.
