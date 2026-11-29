# C1 external byte screen: preserved evidence and decisions

## Scope and binding

Source checkpoint: `ab9e82515015ee72a8666e3de815ec739bd75397`.
Actual optimized executable SHA-256:
`3ac39b7d9e40479e78fd38a055cf623fc4730388e97e5c83151a61a00b7fc615`.
Rust 1.100.0 / Edition 2024, release profile with thin LTO and one codegen unit.
The actual timed joint worker and replacement callee were inspected; exact
addresses/instruction excerpts are retained in `codegen-c1.json`. Reads retain
hashing, full-key location, shared-lock RMW, record/payload memory loads and the
conditional clock call. Mixed writes retain allocation/copy, mutation, actual
record stores, minimum repair and old-value release. This confirms emitted work;
it is not a PMU instruction count or a concurrency proof.

The two compact matrices contain **45 runs and 9,000,000 measured operations**,
plus 900,000 separate warmup operations. Every retained invocation completed
without operation errors. Each matrix passed before/after source, executable
and Valkey-binary checks. All observations, including slow repetitions, remain.

Contract: one worker, logical CPU 0, 4,096 exact 16-byte keys, 64-byte payloads,
16 shards, 200,000 measured operations and 20,000 warmup operations per run.
Each engine/operation has three repetitions; run order is shuffled within each
matrix/repetition. Identical request seeds are used across engines. Construction
uses each engine's declared default hash policy; independent randomized hashes
mean this is not an exact same-geometry policy experiment. Valkey and its client
share the same allowed logical CPU, and communicate over loopback TCP depth one.

All numbers below are **elapsed phase time divided by operation count**, including
loop/coordination cost. They are not P50 or individual request latency. This was
the no-per-operation-timer pass. Physical exclusivity, topology and hardware PMU
remain unavailable. No formal performance claim is established.

## Retained measurements

| Engine / representation | Read ns/op, median [min–max] | 50% read / 50% SET ns/op, median [min–max] | Live TTL read ns/op, median [min–max] |
|---|---:|---:|---:|
| Joint witness | 52.944 [51.921–57.398] | 70.722 [68.574–114.414] | 84.846 [78.022–86.264] |
| Joint witness + cached minimum | 51.432 [50.891–53.152] | 72.619 [72.103–73.841] | 81.357 [75.754–81.416] |
| Route-only + cached minimum | 53.033 [52.459–53.502] | 67.424 [64.460–68.862] | 81.702 [75.545–84.855] |
| Baseline through original adapter | 80.895 [74.532–94.640] | 89.644 [86.907–95.603] | Not measured in this matrix |
| Kevy Embedded 7.0.0 | 66.229 [65.739–77.932] | 129.975 [91.629–258.175] | Not measured in this matrix |
| Valkey 9.2.1, TCP depth one | 13,687.147 [13,477.929–25,431.431] | 15,674.744 [11,967.768–16,490.021] | Not measured in this matrix |

Exact rows and source manifests are in `results/c1-candidates/` and
`results/c1-references/`; the derived exact summary is
`results/c1-external-summary.csv`. The two matrices use the same C1 binary, but
were sequential blocks rather than one interleaved six-engine campaign. Native
phase durations are short, and the observed ranges make precision claims
inappropriate. In particular, the slow joint mixed repetition and broad Kevy
mixed/Valkey read ranges are not deleted as outliers.

## What this resolves

The joint and route-only representations have nearly equal ordinary read cost
in this narrow screen. The shared expiry witness is not itself a demonstrated
read-speed contribution. Mixed writes do not establish a joint advantage:
route-only/cached has the lower median, and one joint repetition is much slower.
Live-TTL reads do not invoke the cell-minimum sweep predicate, so they cannot
demonstrate the claimed expiry-fusion benefit. The specialized sparse-expiry,
renewal and sweep experiments must answer that question.

The result motivates two concrete refinements rather than another broad screen:

1. Both candidate and matched cached-minimum control must avoid unnecessary
   repair when an unchanged/noncritical deadline cannot invalidate the existing
   certificate. Otherwise an apparent advantage could reflect deliberately
   redundant maintenance in a control.
2. For actual expiry selection, separate the cost of two dependent boxed deadline
   reads from one cached scalar or one selected owner. A smaller explicit
   metadata count does not by itself imply lower physical read cost.

The observed candidate/Baseline difference cannot yet be assigned to the new
algorithm. C1 deliberately reused the original Baseline adapter, which has an
operation-time memory/durable enum dispatch. The candidate adapter is monomorphic.
The next source revision uses an equally monomorphic volatile-byte Baseline.
That is a changed benchmark; C1-vs-later absolute time must not be described as
a candidate improvement. The within-build direct controls carry the comparison.

The Valkey result includes transport, command parsing and a separate server's
operation. It is an observed deployment cost for the matched byte result, not
evidence that this layout beats Valkey's internal table by the displayed ratio.
No durability, crash atomicity, arbitrary transaction, native owned-return or
multicore superiority follows from these byte-tier measurements.

## Resource evidence and a retained measurement defect

The external wrapper sampled every 50 ms. Most native phases last 10–25 ms;
many wrapper invocations recorded only an initial pre-steady-state memory sample.
Also, this guest's `/proc/.../task/.../children` enumeration did not reveal the
known Valkey child. Consequently the wrapper fields named
`process_tree_rss_peak_observed_kib` and `process_tree_pss_peak_observed_kib`
are incomplete and **excluded from total-memory analysis**. The original rows
remain unchanged, with `results/c1-resource-corrections.json` recording the
failure and the accepted replacement interpretation.

The Rust driver separately queried the client and the explicitly known server
PID before and after each timed phase. These actual endpoint observations remain
usable. The following table uses the maximum of the two summed endpoints for
each run, then the median of three runs. It is not a continuous peak:

| Engine / representation, read case | Endpoint total RSS KiB | Endpoint total PSS KiB |
|---|---:|---:|
| Joint witness | 2,756 | 2,042 |
| Joint witness + cached minimum | 2,796 | 2,082 |
| Route-only + cached minimum | 2,880 | 2,166 |
| Baseline original adapter | 2,856 | 2,140 |
| Kevy | 3,424 | 2,712 |
| Valkey client + server | 9,588 | 7,887 |

All native engines are linked into the same research executable. These process
footprints include harness/runtime/code pages and are not standalone production
binary memory or a precise allocation census. RSS can double-count shared pages;
PSS is reported alongside it. The small candidate differences do not establish a
portable memory advantage.

Timed CPU comes from `/proc` counters with **10 ms resolution per process**.
Several native phases are approximately one or two ticks long; computed mean
core counts can exceed one through quantization/window error even though the
process is restricted to logical CPU 0. Those ratios are not evidence of more
than one physical core and are not used for efficiency ranking. Actual CPU
seconds and resolution are retained. The next targeted throughput pass must be
longer before CPU-per-operation differences are interpreted. Hardware cycles,
instructions, misses and coherence remain null/unavailable.

## Validation boundary

The adapter smoke covered 18 small cases with exact matching checksums and no
operation errors; C1 retained timing kept the same observations at larger count.
The screen consumes payload length and first/last bytes; it does not validate
every byte or prove complete end-state semantics. The separate state-machine,
forced-collision, native-drop, TTL, transaction and recovery tests are required.
The machine-code review establishes that the measured path was not erased by
LTO; it does not upgrade these benchmark checks into a formal correctness proof.
