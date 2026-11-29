# C4 native results: compact gates help expiry; lazy repair has a narrower benefit

## Decision

The compact expiry-gate family substantially reduces the measured complete
expiry-cycle cost in this frozen native prototype. The dense side-gate control
is faster than packing the same gate into each descriptor cell. Lazy maintenance
reduces strictly extending renewal cost, but does not win the sparse-expiry
comparison. Ordinary scalar throughput still favors Baseline. These are useful
within-build distinctions, not evidence of a generally superior state engine
or a new universal cache algorithm.

At 65,536 keys the median expire/sweep/reinsert cycle is 27,913 ns for Baseline,
12,762 ns for route/cached, 4,094 ns for inline-eager, and 1,976 ns for side-eager.
The same-side-layout lazy variant costs 2,080 ns. For strictly extending renewal,
inline eager/lazy costs 146.655/130.640 ns and side eager/lazy costs
152.372/136.544 ns. The latter comparisons isolate maintenance policy within a
storage family; the former H0-to-gate comparisons change more than that policy.

## Frozen evidence and independent checks

- Source: `095bd6835349a3b89d384cc74752695ceefed2ff`.
- Actual optimized internal executable SHA-256:
  `e130c07c3768ef36479a82cc9d2bdd2f61b6e816bdc3bbffbefe42d6f721cdbe`.
- Throughput: **294 rows**, raw SHA-256
  `7cb233fc4fce07b621ea561636d0c3791e11f779a86beffb40ae8037435a54ba`.
- Separate all-operation latency: **84 rows**, raw SHA-256
  `46fc95025504cabadbd2c4c55e015086db76474683aea3571827add40bd087e5`.

Both matrices retain manifests and unchanged-source/binary receipts under
`results/c4-internal/` and `results/c4-internal-latency/`. Independent validation
checks every successful exit, per-row binary binding, actual driver mode/key
count/workload, operation count and action unit. All 42 throughput and 12 latency
cross-mode checksum/count/unit groups agree. The latency source manifest exactly
matches throughput. Aggregate checksums do not replace the separate complete
semantic tests.

Independent CSV/JSON summaries preserve all 98 throughput configurations and
28 latency configurations, including minimum/maximum values over three runs.
No slow run is discarded. The exact ELF was preserved before rebuild; its actual
gate paths are retained in `codegen-c4-internal.json`.

## What is matched

Rust 1.100.0 / Edition 2024, one worker, logical CPU 0, 16 shards, deterministic
standard hashing, `u64` keys and values, two sizes and three repetitions. Run
order is shuffled within repetitions. Every invocation has 10,000 warmup actions.
Throughput uses 1,000,000 ordinary actions or 20,000 complete expiry cycles.
The separate latency pass uses 100,000 ordinary actions or 5,000 complete cycles
at 65,536 keys, timing every action. Its shorter request prefix and timer work
prevent treating its elapsed throughput as the no-timer result.

`renew-extend` increments a global sequence from a value above every initial
deadline offset; consequently each individual key's deadline strictly increases,
including across warmup and measurement. Baseline uses a scalar-copy update
because it has no TTL-only API. This state-equivalent scalar comparison does
not establish equal work for large or non-Clone payloads.

`sparse-expire` performs expired renewal, full selected-shard sweep and live
reinsertion: one **three-call cycle**. `stale-expire` performs an expired Put,
a future Put and a full sweep: another three-call cycle whose removed count is
zero. The latter exercises a stale conservative certificate without requiring
the authoritative live record to be removed. Churn is remove/insert; `tx2` is
one two-key atomic transaction. Those units remain explicit in every row.

The four H modes use the same 48-bit fingerprint, runtime anchor, encoded time,
exact native fallback and ownership representation. H1/H2 store the gate inline,
H3/H4 in a `u64` side array. H1/H3 maintain the encoded minimum eagerly; H2/H4
retain a conservative lower bound until observation repairs it. The side modes
do not also maintain a duplicate inline bound.

H0 Packed uses a 61-bit fingerprint plus owner selector; H0 route/cached uses
its earlier exact native minimum representation and scan path. Moving from
either H0 control to a gate changes fingerprint filtering, summary encoding,
summary access and sweep control flow together. That comparison establishes
the complete family's observed effect, not the isolated effect of one novel
packing trick or of laziness. Within H1/H2 and H3/H4, eager versus lazy is the
appropriate maintenance-policy comparison.

## Every throughput configuration

Median phase ns per named action; exact three-run ranges are in the CSV/JSON.
These are amortized phase values, not latency percentiles.

| Keys | Action | Baseline | Packed | Route/cached | Inline eager | Inline lazy | Side eager | Side lazy |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 4,096 | Read | 25.057 | 37.341 | 37.885 | 41.038 | 37.737 | 38.811 | 40.778 |
| 4,096 | Miss | 21.785 | 24.789 | 29.639 | 22.885 | 23.393 | 24.281 | 25.410 |
| 4,096 | Strict renewal extension | 59.204 | 87.164 | 86.281 | 93.765 | 77.651 | 94.968 | 83.058 |
| 4,096 | Two-key transaction | 104.201 | 164.806 | 124.025 | 156.302 | 161.677 | 167.468 | 128.945 |
| 4,096 | Remove/insert cycle | 50.378 | 94.440 | 93.271 | 91.391 | 98.348 | 90.581 | 85.899 |
| 4,096 | Expiry/sweep/reinsert cycle | 1131.473 | 856.434 | 823.937 | 702.025 | 634.518 | 554.874 | 574.809 |
| 4,096 | Expired Put/live Put/sweep cycle | 981.244 | 824.757 | 810.893 | 654.002 | 626.495 | 523.553 | 516.463 |
| 65,536 | Read | 33.620 | 57.005 | 54.994 | 83.004 | 60.951 | 58.653 | 61.817 |
| 65,536 | Miss | 23.307 | 29.373 | 37.366 | 23.599 | 28.549 | 26.915 | 26.363 |
| 65,536 | Strict renewal extension | 93.622 | 144.996 | 141.998 | 146.655 | 130.640 | 152.372 | 136.544 |
| 65,536 | Two-key transaction | 141.606 | 235.319 | 183.412 | 212.101 | 212.182 | 220.764 | 187.901 |
| 65,536 | Remove/insert cycle | 69.932 | 132.693 | 143.989 | 144.460 | 134.174 | 128.915 | 128.959 |
| 65,536 | Expiry/sweep/reinsert cycle | 27913.344 | 24887.547 | 12761.842 | 4094.022 | 4127.834 | 1976.333 | 2079.594 |
| 65,536 | Expired Put/live Put/sweep cycle | 26238.601 | 24918.560 | 12494.311 | 4031.346 | 3810.435 | 1840.987 | 1912.354 |

The compact side gate's expiry result is robust to the observed three-run ranges:
side-eager sparse expiry spans 1,852–2,086 ns/cycle, while route/cached spans
12,053–12,775 and Baseline spans 26,851–31,054. Inline gate ranges remain broader
and slower than the side variants in this case. This supports selecting the
compact side structure for this workload, even though inline storage eliminates
an auxiliary array.

Lazy strict renewal reduces the 65,536-key median by about 11% inline and 10%
on the side. The retained ranges overlap, and three guest runs are not a
significance test. The matching source rule avoids upward certificate repair
during extension, making this a focused empirical support for that transition
choice rather than a claim about every workload.

Ordinary read medians remain worse than Baseline, as do scalar transaction and
churn medians. Inline-eager's 65,536-key read values range from 56.419 to
84.762 ns/op; all are retained. Reading does not perform eager/lazy maintenance,
so an eager/lazy read difference cannot itself be credited to deferred repair.
Variation and compiled layout remain relevant alternative explanations.

## Separate closed-loop tails

The table reports the **median of three individual runs' P99 values**, with each
run's P99 range. Repetitions are not pooled and timer overhead is not subtracted.

| Mode | Strict-renewal P99 ns, median [range] | Sparse full-cycle P99 ns, median [range] |
|---|---:|---:|
| Baseline | 277 [201–315] | 167994 [98674–301524] |
| Packed | 320 [316–321] | 109147 [107995–329563] |
| Route/cached | 433 [326–447] | 29154 [24585–39824] |
| Inline eager | 365 [359–388] | 16903 [7109–33207] |
| Inline lazy | 270 [236–349] | 8285 [7337–22985] |
| Side eager | 342 [315–477] | 1998 [1941–2011] |
| Side lazy | 290 [282–298] | 2422 [2400–2572] |

The mutation benefit and observation cost are distinct: the side-lazy renewal
tail is lower than side-eager here, while its sparse-cycle P99 is higher. The
data therefore do not support saying lazy repair wins all tails. The broad
inline and H0 cycle ranges also prevent reducing the result to a single number.

Every ordinary series contains 100,000 samples and may report descriptive P99.9.
Every cycle series contains only 5,000 samples: **all 42 cycle rows retain
P99.9=null**. No percentile is reconstructed or relabelled outside the frozen
driver. Exact P50/P95/P99/P99.9/max and all three-run ranges for read, renewal,
sparse expiry and stale expiry remain in the independent latency summary.

## Actual optimized path and remaining physical limits

The actual C4 ELF, shared by throughput and latency, retains the timed caller's
renew/sweep/reinsert calls and checksum consumption. When benchmark operation
timing is disabled, only that instrumentation is skipped; the real expiry
operations still execute their necessary clock observations.

In the inline-lazy sweep, addresses `0x898a9` onward reconstruct the gate from
four fixed high-word fragments, compare it and advance a 64-byte cell stride.
In the side-lazy sweep, `0x8b139` loads the contiguous `u64` gate with index scale
eight; rejection bypasses native-owner loads. A failed gate reaches the actual
owner and exact-deadline fallback, followed by native removals and releases.
Shared/exclusive lock RMWs and real mutation paths remain. These emitted paths
are evidence about work and address dependencies, not retired instruction,
cache-miss, stall or coherence counts.

The guest still lacks physical reservation, independently verified topology and
usable hardware PMU. Wrapper CPU includes construction/warmup/teardown; wrapper
memory is sampled and not an allocation census. No cross-checkpoint absolute
time difference is assigned to an algorithm. The separate external byte screen
tests ordinary access, one/four-worker completion, client/server resources and
tails; it cannot establish durable publication, arbitrary transaction, or native
owned-return superiority over Kevy and Valkey. #35 remains open.
