# Independent result review: all C2/C3 external byte observations

Date: 2026-11-29. Reviewer: theory/source agent, not the external implementation
or measurement author. **PASS for the stated complete trace, final-state,
source/ELF and retained-result checks. No general replacement is supported.**
This review did not execute an engine or repeat a performance run.

## 1. Exact audit scope

The independent receipt is [c2-external-independent-checks.json](c2-external-independent-checks.json).
It checks **672 retained rows**: C2 throughput 288, C2 tails 288, appended
Baseline-default throughput 48, and appended tails 48. The checker performed
163,158 checks with zero failures. All 672 raw observer receipts were available
and checked against their captured stdout, before/after actual-ELF hashes,
observer digest, resource fields and declared logical CPU masks.

Both C2 campaigns bind measured source `a3afa0c9bb227fd829f8ea0b6c16d76f01847163`
by file contents. Later manifest commits preserve those same measured bytes.
C3 plan source is `572289e8c6df01c376f8f953f8bb6a5403bb7272`; its separately
checked plan hash is
`b687c3220b0f3395cadbe2f66c0c73b389bc4b235103c063c467c9356acabbf5`.
Every campaign used the same actual six-engine ELF:

`34da3b93748e4e245a610287ed2c660de4e537880b6bcf6be17e2f2f2d333d9b`.

The source/ELF checks completed before the subsequently authorized pure export
formatting in the old Box/Arena crates. Historical measured bytes remain bound
to Git and the receipt; a later workspace is not substituted for that source.

The independent Rust 1.100.0 / Edition 2024 oracle imports no measured code.
Its 28 cached predictions cover four short smoke inputs plus 24 formal input
combinations; read/TTL-read/write/mixed policies and six engines share each
input traversal. It executed **94,203,200 semantic worker steps**, predicted
every worker checksum/read/write/trace digest, and independently folded every
expected key and every payload byte into each endpoint. All 96 prior author
Python-smoke oracle hashes and every formal row matched. This was independent
input/state reconstruction, not re-execution of the roughly 2.604 billion
reported measured engine operations.

The external author additionally read the new oracle against the specification
and found no RNG/payload/FNV mismatch; that was a supplementary author source
crosscheck, not this reviewer's execution evidence or a third-party audit.

## 2. Complete ranges, without dropping adverse repeats

[c2-external-independent-summary.json](c2-external-independent-summary.json)
and [the CSV](c2-external-independent-summary.csv) retain **224 configuration
summaries**, each with all three actual repeats and min/median/max for phase
throughput, CPU, wall time, RSS/PSS endpoints, setup, destruction, validation,
whole-process resources, and every available P50/P95/P99/P99.9/max. The separate
summarizer verifies all input hashes against the accepted checker receipt; it
does not build or replay anything.

C2 compares matched **16 shards**. C3 measures the existing Baseline default
**256 shards**, in a later same-ELF campaign. C3 therefore strengthens the
available implementation control, but its differences are not a contemporaneous
randomized causal experiment with C2. Those configurations remain separately
named everywhere below. All tables use median [minimum, maximum] of three
complete runs, never a percentile pooled across repetitions.

### One worker, uniform ordinary reads

This is a direct required-path discriminator: arbitrary fresh keys, borrowed
64-byte values, no TTL and no prepared handle. Phase CPU is ns per completed
operation, not hardware instructions. Process PSS includes common input/driver
state and is not allocator live bytes.

| Engine / configuration | Throughput, Mops/s | CPU, ns/op | End-of-phase PSS, KiB |
| --- | ---: | ---: | ---: |
| Baseline 16 | 7.393 [4.582, 7.704] | 135.264 [129.808, 218.117] | 19,750 [19,750, 19,810] |
| Baseline 256 (later C3) | 7.078 [6.512, 7.105] | 141.241 [140.746, 150.284] | 19,790 [19,726, 19,790] |
| Box direct H4 | 5.917 [3.329, 5.985] | 169.012 [167.074, 300.400] | 19,101 [19,098, 19,166] |
| Arena direct H4 | 5.806 [5.395, 6.144] | 170.695 [162.774, 185.010] | 18,170 [18,162, 18,170] |
| Direct-native H4 | 5.759 [5.479, 5.760] | 173.609 [165.852, 182.515] | 22,242 [22,182, 22,242] |
| Grouped Swiss 64 / 16 shards | 3.830 [3.609, 6.034] | 247.354 [165.744, 269.593] | 24,550 [23,938, 25,102] |
| Kevy 7.0.0 / 16 shards | 10.686 [9.481, 10.824] | 93.564 [92.384, 105.470] | 21,326 [21,286, 21,354] |

Kevy has the fastest throughput median in this case. Grouped Swiss does not
recover its extra location level on this path. Direct native storage alone
also does not remove the whole read-path regression. The ranges remain visible;
these figures do not isolate an individual load or attribute shared-guest
variation to one algorithmic cause.

### Four workers, uniform mixed reads/overwrites

| Engine / configuration | Throughput, Mops/s | CPU, ns/op |
| --- | ---: | ---: |
| Baseline 16 | 9.809 [5.346, 11.074] | 314.017 [300.335, 370.483] |
| Baseline 256 (later C3) | 12.961 [12.808, 13.101] | 278.802 [273.418, 281.695] |
| Box direct H4 | 8.180 [7.135, 9.511] | 369.708 [354.761, 394.386] |
| Arena direct H4 | 9.185 [8.880, 9.391] | 357.269 [353.054, 361.349] |
| Direct-native H4 | 10.044 [9.751, 10.262] | 325.596 [325.093, 336.428] |
| Grouped Swiss 64 / 16 shards | 9.518 [8.495, 10.143] | 357.747 [323.608, 358.001] |
| Kevy 7.0.0 / 16 shards | 7.246 [7.226, 9.856] | 328.013 [318.788, 335.515] |

The separate tail pass for exactly this workload retains 100,000 observations
per worker and 400,000 within-run pooled observations. The next table gives
microseconds. This is operation duration in the declared closed loop, including
clock overhead; it is not an arrival-process service guarantee.

| Engine / configuration | P95, us | P99, us | P99.9, us |
| --- | ---: | ---: | ---: |
| Baseline 16 | 0.443 [0.421, 0.520] | 0.606 [0.570, 0.729] | 43.515 [2.487, 47.536] |
| Baseline 256 (later C3) | 0.427 [0.388, 0.440] | 0.523 [0.474, 0.541] | 1.527 [0.802, 1.612] |
| Box direct H4 | 0.502 [0.488, 0.597] | 0.790 [0.747, 2.587] | 58.376 [47.723, 83.487] |
| Arena direct H4 | 0.547 [0.521, 0.589] | 0.873 [0.824, 0.966] | 69.158 [56.555, 73.450] |
| Direct-native H4 | 0.485 [0.471, 0.490] | 0.697 [0.673, 0.711] | 60.098 [56.337, 73.318] |
| Grouped Swiss 64 / 16 shards | 0.513 [0.506, 0.627] | 0.780 [0.774, 0.903] | 37.356 [26.925, 65.354] |
| Kevy 7.0.0 / 16 shards | 0.438 [0.434, 0.485] | 0.624 [0.617, 0.671] | 11.392 [5.963, 23.080] |

Baseline 256 has a materially better observed mixed-workload endpoint in this
later campaign. The broad C2 ranges and noncontemporaneous configuration change
limit causal attribution. None of the smaller tail medians establishes a
universal or hardware-isolated ranking. In particular, P99.9 cannot be inferred
from aggregate throughput or a single maximum.

## 3. All 16 workload/worker/distribution conditions

The following descriptive counts use all 16 throughput configuration medians
per comparison. A count is not a significance test. The ratio range spans all
conditions: throughput is candidate/reference (larger is faster), CPU is
candidate/reference (smaller consumes less process CPU per operation). All
three repeats still appear in the full summaries. “Separated throughput range”
means candidate minimum exceeded reference maximum for that condition; it is
not a confidence interval. Baseline 256 is always the later C3 control.

| Candidate | Reference | Faster throughput medians / 16 | Lower CPU medians / 16 | Separated throughput ranges / 16 | Throughput ratio range | CPU ratio range |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Box direct H4 | Baseline 16 | 3 | 3 | 0 | 0.638–1.114 | 0.897–1.379 |
| Box direct H4 | Baseline 256, later | 3 | 2 | 0 | 0.615–1.018 | 0.982–1.326 |
| Box direct H4 | Kevy 16 | 8 | 7 | 6 | 0.467–1.634 | 0.721–1.806 |
| Arena direct H4 | Baseline 16 | 0 | 0 | 0 | 0.749–0.968 | 1.012–1.346 |
| Arena direct H4 | Baseline 256, later | 2 | 2 | 0 | 0.709–1.041 | 0.961–1.281 |
| Arena direct H4 | Kevy 16 | 8 | 7 | 4 | 0.543–1.458 | 0.763–1.824 |
| Direct-native H4 | Baseline 16 | 8 | 8 | 0 | 0.655–1.106 | 0.905–1.558 |
| Direct-native H4 | Baseline 256, later | 4 | 4 | 2 | 0.708–1.142 | 0.875–1.443 |
| Direct-native H4 | Kevy 16 | 8 | 8 | 5 | 0.539–1.665 | 0.669–1.856 |
| Grouped Swiss 64 / 16 shards | Baseline 16 | 1 | 0 | 0 | 0.518–1.002 | 1.022–1.829 |
| Grouped Swiss 64 / 16 shards | Baseline 256, later | 0 | 0 | 0 | 0.541–0.978 | 1.089–1.751 |
| Grouped Swiss 64 / 16 shards | Kevy 16 | 7 | 5 | 2 | 0.358–1.644 | 0.698–2.644 |

Grouped Swiss has no lower CPU median than either Baseline configuration and
no higher throughput median than the default-256 control in these byte cases.
Its sparse-expiry mechanism may still be useful in the separate native suite;
that local property does not compensate for these ordinary byte-path costs by
itself. This conventional grouped control is a valid experiment, not a required
new production architecture.

Direct-native has some hot-workload improvements and eight higher throughput
medians against Baseline 16, but none of those C2 throughput ranges is completely
separated in its favor; uniform write/read regressions remain. Arena's lower
process PSS is accompanied by slower operation medians. Box and all native
variants have workload-dependent advantages against Kevy, not general wins.
Kevy is itself a byte-operation reference: its measured wins/losses do not
establish the non-Clone native ownership, atomic multi-key, expiry-removal or
durable contract required of the state engine.

## 4. Limits checked rather than hidden

No individual latency samples were retained. The checker verifies their
reported counts, ordered quantiles, maxima and pooled-worker bounds; it cannot
independently re-sort those samples. The bound executable performed every-key,
every-byte final comparisons; the audit verifies their independently predicted
endpoint digest and declarations rather than reading a process-memory dump.
Repeated overwrites are idempotent targets, and timed reads inspect endpoints;
these checks do not claim arbitrary-history linearizability.

Process CPU uses CLOCK_PROCESS_CPUTIME_ID outside procfs memory bookkeeping.
The coarser enclosing procfs delta, whole-process CPU and lifecycle durations
remain separate. Process PSS/RSS, sampled peaks and wait4 high water retain
different scopes; no allocator-live total or PMU event is inferred from them.
The physical-isolation/PMU admission under #35 remains blocked.

The evidence accepts the new strong controls and rejects a universal engine
replacement. Preserve the mature Baseline and required ordinary semantics;
future work needs a specific remaining complete-path cost, not a new structure
or an additional matrix merely to seek a favorable result.
