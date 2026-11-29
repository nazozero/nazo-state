# Independent numerical validation: protocol and accounting

Status: **PASS WITH ACCOUNTING LIMITS**, executed once from published source
`f369a076f23ef8396a2f23d820f7a4a55403f396` (C8), Python 3.12.14.
No completed benchmark was rerun. The independently reconstructed arithmetic,
sampling plan and model counts agree with every retained row.

Validator SHA256: `1d440d8f01c633909602425fc068c1451c4d6cfb23111faf3ce2cf9169ddbc20`.
Result: `evidence/numerical-validation.json`, SHA256
`581d7937f080cb89182e20f0fa7ab93012a08b4f4f56a1622183da616f26e8b9`.
Historical measurement source remains C5
`3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`; C8 is the checker source,
not a new measurement source.

## Verified numerical coverage

- 228 result rows and 228 corresponding sample records; no missing/duplicate job.
- All **933,888** raw latency samples decoded, checksum-checked, labelled by
  reconstructed operation kind, and matched to their exact stratum position.
- 36 unique deterministic traces, **4,718,592** independently replayed operations;
  the 228 retained runs represent **29,884,416** operations in total.
- 456 read/write distributions; all 1,710 nonnull quantile/max values and 570
  null values for empty classes agree with independent nearest-rank calculation.
- Every read/final digest, read/write count, total hint-update count, pending-log
  scan count, active flush count and sampled flush count matches.
- Original source hashes, build/run manifest consistency, Rust 1.100.0 identity,
  Edition 2024, job order, command identities and nonnegative child counters pass.
- Zero new benchmark runs; PMU fields remain null and formal admission remains false.

This verifies consistency of the retained evidence. It does not retroactively
observe physical timing, prove every historical read from its checksum, or
supply any missing metric.

## Frozen execution and repeat verification

```sh
python research/round2-complexity/scripts/validate_screen_independent.py
```

The executed audit read the original `build-screen.json`, `screen.manifest.json`, all
228 `screen.jsonl` rows and all 228 compressed `screen.samples.jsonl` records.
It exclusive-created `evidence/numerical-validation.json`; it never edits its
inputs or invokes `screen`, Cargo, Rust, Z3, or any hardware measurement.
On any failed assertion it exits without a success result. Inspect that exact
failure, checkpoint the correction, and rerun only the numerical validator.
An existing result is preserved; use `--stdout` for an independently reviewed
repeat validation without replacing evidence.

## Independent reconstruction

The validator does not import either producer script. It enumerates finite
subsets using combinations and integer binomial coefficients instead of the
Rust mask-filter and Lucas-parity construction. It rebuilds each of the 36
unique traces, checks its oracle digest and final vector digest against all
variants, independently computes the SplitMix stratum offsets, decodes every
canonical unsigned-varint sample and verifies its SHA256. Read/write labels,
all sample positions, counts, and nearest-rank P50/P95/P99/P99.9/max must agree.

Lazy costs use the closed-form write-prefix relation: after W writes, the
pending length is zero if W=0, otherwise `1+(W-1) mod limit`. Active flushes are
`floor((W-1)/limit)` for W>0. Hence active flushed entries plus the final pending
entries equal W exactly. This is independent of the producer's mutable pending
counter loop and includes the final drain. Query scans sum the pending length
at each read. The query-word and hint-update counts include explicit initial
hint formation, support preparation, and the remaining final-maintenance work.
They are source-model counts, not hardware events. The ledger separately
records raw XOR RMWs, update-side support indices, group owner-table lookups,
lazy append/application counts and lazy coefficient evaluations; a query's
payload/hint word count does not include the separately counted log scan.
Vector-header access and compiled instructions are not reconstructed.

## Accounting correction identified during preparation

`screen.rs` times `store.drain()` but not `drop(store)` or `Shape` destruction.
The historical raw evidence cannot yield a destruction-inclusive data-structure
lifecycle time. A full-lifecycle value therefore remains **unmeasured/null**.
The whole-child wall/CPU envelope includes process completion and broad setup,
validation, formatting and I/O; it cannot isolate this missing component.
Whole-child CPU summaries retain that scope and are never normalized or
relabeled as hot-loop CPU cost.

GroupParity retains no runtime Shape, but its constructor uses Shape for mask
lookup and legality checks. A support-setup total charging only eager/lazy
would omit this actual group preprocessing. The validator charges the recorded
Shape construction to eager/lazy/group in its required-support measured
subtotal. It also preserves an all-executed measured subtotal charging Shape
to every variant, since every recorded executable invocation constructed it.
Neither subtotal is relabelled as a complete lifecycle measurement.

The primary descriptive denominator remains `active_ns + drain_ns`. All
constructor, support and child-process timings stay visible. All three
repetitions are retained; the report takes the median of each run's metric and
retains its range. A median of run quantiles is not a pooled percentile.

## Evidentiary limits

The actual historical binary is not retained; matching recorded binary hashes
is a provenance consistency check, not a rebuild. Source hashes are verified
against the exact original C5 commit. Successful per-slot assertions are
retained, but per-read raw values and final vectors were not emitted; the
64-bit digest is not a collision-free proof. Vector capacities are
source-reported, with allocation overhead/RSS absent. Shared-host timing and
sampled tails remain exploratory. No PMU, exclusive-hardware or complete-engine
claim follows from this validation.

`main` keeps Shape alive for every variant. A zero reported required runtime
Shape capacity for direct/pair/group/nazo does not mean zero actual process
Shape allocation. Neither a peak-memory total nor an RSS estimate can be
reconstructed by summing the two capacity fields.

## Exact costs of these representations

These are logical source counts for the literal prototypes, including their
support representation. They are not universal lower bounds on other encodings.
RIR reads require both hint/raw words and the corresponding stored support
indices; a log scan additionally reads entries and evaluates a coefficient.

| k,d | Data words L | Hint words H | Initial hint XORs | Hints updated per write F | Query payload/hint words Q | Stored support indices |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 2,1 | 6 | 5 | 18 | 3 | 4 | 42 |
| 3,1 | 20 | 7 | 80 | 4 | 13 | 340 |
| 4,2 | 70 | 37 | 770 | 11 | 28 | 2730 |

The corresponding Shape construction performs 32/128/512 mask-popcount
classifications and 96/680/10,080 support-membership tests for these three
shapes. These counts exclude allocator internals and compiled instruction
selection. Initial payload cloning and initial hint formation are within the
recorded constructor interval; support construction has its own interval.

For example, k=3,d=1, 95% requested reads, repetition 0 contains exactly
124,500 reads and 6,572 writes. Both eager and either lazy variant eventually
perform **26,288** maintenance hint RMWs, in addition to initial formation of
80 hint contributions. Lazy8 applies 26,272 of those RMWs in active flushes
and 16 in the final drain; lazy64 applies 26,112 actively and 176 in the final
drain. Lazy8 scans 558,451 pending entries and lazy64 scans 4,049,259. These
are complete ledger terms for these retained paths: deferral did not remove
hint maintenance in this implementation. A different mathematical relation
that eliminates either term remains an open research direction.

## Descriptive timings: all 76 parameter/variant groups

Unit: **million operations/second**, median of the three separate runs,
using `operations / (active_ns + drain_ns)`. Shared-host, warmed, instrumented,
fixed-slot u64 kernels only. The table is a compact rendering of the 76 full
summaries in the JSON; every run's original evidence is retained. There is no
outlier removal. The Nazo column is contextual generic-store code, with a
stronger service implementation, and is not an equal-service engine ranking.

| k,d | Requested read % | Direct | Eager | Pair | Lazy8 | Lazy64 | Group | Nazo context |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2,1 | 100 | 241.741 | 129.034 | 167.351 | 121.940 | 107.963 | — | 40.977 |
| 2,1 | 95 | 203.684 | 102.289 | 125.590 | 30.462 | 13.758 | — | 43.059 |
| 2,1 | 50 | 105.665 | 76.292 | 106.561 | 38.623 | 12.402 | — | 40.962 |
| 2,1 | 0 | 270.231 | 143.246 | 177.681 | 112.586 | 110.029 | — | 44.468 |
| 3,1 | 100 | 242.714 | 77.226 | 178.779 | 80.654 | 56.692 | 43.647 | 42.778 |
| 3,1 | 95 | 209.392 | 87.896 | 165.973 | 18.334 | 6.589 | 43.565 | 46.924 |
| 3,1 | 50 | 121.371 | 67.866 | 94.412 | 29.837 | 8.713 | 47.623 | 38.159 |
| 3,1 | 0 | 273.580 | 135.073 | 163.712 | 104.494 | 108.685 | 172.241 | 39.657 |
| 4,2 | 100 | 248.685 | 65.007 | 172.448 | 54.336 | 61.452 | — | 44.343 |
| 4,2 | 95 | 224.145 | 59.380 | 166.375 | 22.445 | 8.311 | — | 41.395 |
| 4,2 | 50 | 124.245 | 46.052 | 96.901 | 21.013 | 11.723 | — | 41.894 |
| 4,2 | 0 | 289.649 | 88.327 | 174.104 | 90.656 | 75.160 | — | 45.191 |

This table describes the current implementations on tiny data sets. Neither
an ordering here nor missing general-engine features resolves the broader
mathematical question. The evidence supports exact costs for the current
representations and exposes which terms a new construction must change.

## Setup and final maintenance stay visible

Illustration: k=3,d=1, 95% requested reads; nanoseconds, medians of three runs.
The final column is the median of each run's **summed** subtotal, not a sum of
independently selected medians. Required support is charged to eager/lazy/group;
the all-executed subtotal charging Shape to every variant remains in JSON.
Store/Shape destruction is missing, so neither subtotal is a full lifecycle.

| Variant | Constructor ns | Required support setup ns | Active + drain ns | Drain alone ns | Required measured subtotal ns |
| --- | ---: | ---: | ---: | ---: | ---: |
| direct | 68 | 0 | 625,964 | 40 | 626,032 |
| eager | 212 | 9,097 | 1,491,212 | 34 | 1,500,250 |
| pair | 141 | 0 | 789,720 | 36 | 789,861 |
| lazy8 | 265 | 10,308 | 7,148,984 | 403 | 7,159,662 |
| lazy64 | 329 | 10,163 | 19,892,122 | 565 | 19,903,115 |
| group | 785 | 9,337 | 3,008,675 | 34 | 3,019,019 |
| nazo | 769 | 0 | 2,793,258 | 35 | 2,794,027 |

Read/write P50/P95/P99/P99.9 and sampled maxima were verified separately for
every run and remain in the original rows and JSON summaries. These are not
unsampled operation maxima or stable population tail estimates. Whole-child
CPU times and their ranges also remain in JSON, with process-wide scope.

## Memory and remaining measurements

The recorded required runtime Shape capacities are 1,200 / 5,568 / 41,776 bytes
for the three shapes; these are source-reported capacities including object
and Vec buffers, not allocator metadata or physical memory measurements. For
k=3,d=1, store capacities are direct 184, eager 272, pair 288, lazy8 432,
lazy64 1,328 and group 768 bytes. Eager/lazy add the 5,568-byte runtime support.
The baseline store capacity is unknown. Actual processes also retain common
Shape, trace, samples and oracle allocations, so these values are not RSS.

The validated evidence provides no physical PMU events, physical exclusivity,
NUMA placement, allocation profiler, separately timed destruction or complete
engine equivalence. Those fields remain absent. No fresh performance matrix
is justified merely to fill a descriptive table; future experiments require
a new mathematical discriminator and the originally specified admission.
