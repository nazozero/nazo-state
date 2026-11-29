# Executed exploratory evidence and its mathematical consequences

All numbers on this page are **exploratory_unisolated**. The host advertises a
virtual Xeon model, but physical backing, topology and exclusivity are unverified.
`perf_event_open` cycles returns ENOENT. Cycles, retired instructions, cache/branch
misses, TLB and coherence events are unavailable; none is estimated from time.

## Source and evidence ledger

| Matrix | Immutable source | Aggregate rows | Repetitions | Binary SHA-256 |
|---|---|---|---|---|
| C1 broad exploration | `a599a63b8284f3f243430e9f719d9fae6f72dfaf` | 405 throughput + 56 latency + 58 census = 519 | 3 throughput repetitions; separate single tail/census passes | `ffa4bea0ff68c962e208644f042d620120d00b966fb1bb53a48721ac9f109ed6` |
| C2 targeted feedback | `e748e7301283b7c5d0ca4c039e3c926e1117aa6b` | 180 throughput + 8 latency + 8 census = 196 | 5 throughput repetitions; separate single tail/census passes | `5b05252d55415c020e9ab408557562a99c1df9a42434a594e1f7f7042ea78518` |

The CSVs retain every aggregate run. The adjacent `*-provenance.json` files
retain complete source hashes, matrix/seed/order reconstruction, compiler/flags,
environment, semantics and deduplicated absent-PMU descriptions. Each accepted
matrix started with clean harness source and ended with unchanged source and
binary hashes. Seeds differ by repetition but can permute the same request set;
they are not automatically independent workload populations.

The timer includes the declared operation's actual lookup/planning/application
work; fresh-state setup, a separate 1024-operation warmup, final validation and
teardown are outside that interval. The per-case semantic units are authoritative:
a group update, two-operation remove/reinsert pair, three-operation marked cycle
and a full native lookup are different denominators.

## C1: the first discriminator, including negative findings

Selected throughput results, nanoseconds per declared operation; median of three
runs with the complete observed range where shown. Ranges are not confidence
intervals and these values cannot establish physical causation.

| Case / parameters | Median ns | Min–max ns | What can be learned |
|---|---:|---:|---|
| Group word policy, 256 groups | 97.804 | 87.615–169.805 | Source-store support favors the old scalar objective |
| Group line policy, same requests | 191.870 | 172.830–278.520 | A smaller modeled line support does not pay for generic selection here |
| Orbit scan decoder, 64 records / 16 blocks, exact lookup | 332.195 | 195.840–457.969 | Per-block 79-row decode work is exposed |
| Orbit direct decoder, same lookup contract | 159.160 | 151.334–273.889 | 625-byte static decoding removes that scan; global lookup remains |
| Paid explicit home bits, same lookup contract | 39.391 | 37.374–41.244 | The implicit representation still has substantial decode cost |
| Inline-16 minimum-transfer update pair, 64 records / 16 blocks | 1694.433 | 990.686–1696.800 | Same native inline ownership, all planning charged |
| Inline-16 line-envelope update pair | 2231.103 | 1717.300–2296.450 | Fewer address envelopes can require more native transfers and search |
| Marked class finder, N=256, 128-byte key | 93.350 | 86.179–113.806 | Stage-only role-witness work |
| Marked full-key plan, same immutable request | 1937.356 | 1595.618–9884.520 | Full-key absence is still a scan; these two stages are not equivalent engine operations |

The group trace at N=256 contains approximately 5.99970 SC stores and 3.33274
modeled written lines per word-policy operation, versus 6.99976 stores and
2.49996 lines for the line policy. Thus the new objective reduces its line support
by about 25%, while increasing stores by about 16.7%. Both selection work and
extra SC stores matter; the line weight beta=3 is not a fitted hardware penalty.

For the inline-16 pair, the minimum-transfer policy executes 2 survivor transfers,
64 representation bytes and 5.9924 complete-cell line envelopes per pair. The
line policy executes 3.0038 transfers, 96.1216 representation bytes and 5.0038
envelopes. The two-move theorem applies to **each** membership change, so a pair
may legally exceed two. These byte counts are executed source-level transfers
times actual Rust type sizes; they are not off-chip traffic or total compiler
temporary copies.

A later address-receipt check found an additional C1 inline comparison limit:
the minimum-transfer runs start at cell-address phase 48 mod64, while line-policy
runs start at phase 16 mod64. Therefore those C1 timing/envelope differences
combine policy and allocator placement; they are **not a same-geometry policy
ablation**. The actual phases remain in every row. This does not invalidate the
separate same-geometry mathematical counterexample. C3 must explicitly match
layout/phase for its generic-line versus compiled-controller comparison.

The marked finder uses 19 mask tests and 7 bucket reads in this fixture, whereas
the whole plan also probes 768 key slots. The separate census observes 5 allocator
calls and 259 requested allocation bytes per finder/plan invocation. These
allocations are not required by the class-support theorem, and their removal
alone would not solve the global exact-key locator problem.

The fixed marked cycle at N=256 repairs only once in 3906 cycles (two total
survivor moves). It is a retained negative workload result, not evidence that
continuous reorganization costs almost nothing. C2 adds a new adaptive trace.

## C2: sufficient-statistic selection and sustained repair

The source changes are proved in `theory-seals.md` §6 and explained in the audit.
The fused policy uses the same geometry, alpha=1/beta=3, SC publication and exact
canonical epsilon as the generic line policy. It changes neither the intended
logical update nor the store trace. Zero remains inadmissible as the final seal
parameter. Full six-u16 requests, zero components and equal-cost ties are covered.

Throughput at 256 groups; median and full range of five runs, ns/group operation:
The work columns are per-operation averages for the shared repetition-0 trace
(seed 1312905807), not statistics pooled across different request sequences.

| Variant | Median ns | Min–max ns | Mean source SC stores | Mean modeled written lines |
|---|---:|---:|---:|---:|
| Word policy | 100.555 | 91.867–112.571 | 5.99970 | 3.33274 |
| Generic line policy | 127.249 | 119.064–158.007 | 6.99976 | 2.49996 |
| Fused canonical line policy | 67.323 | 62.601–87.593 | 6.99976 | 2.49996 |
| RwLock group control | 24.540 | 23.708–35.686 | Lock internals not counted by the explicit-source atomic metric | Different representation; no coded-line claim |

The generic/fused median ratio here is 1.890, and fused elapsed time is about
47.1% lower. This is a within-C2 exploratory observation; it is not an isolated
physical speedup estimate or a cross-checkpoint ratio. The mathematical equality
of choices isolates an implementation cost worth removing, while the still
faster lock control keeps the absolute performance frontier visible. Smaller
selection cost does not prove that the chosen physical-support objective is the
right one for a shared multicore cache regime.

Fused versus the old word policy also changes selector implementation: the word
policy still uses generic mode selection. That comparison cannot isolate the
hardware merit of the line objective. A specialized six-leaf word selector and
matched shared-reader workloads are stronger next controls. The same-choice
generic-line/fused comparison is the cleaner observation in the current matrix.

At N=1 the fused/generic medians are 65.948/127.192 ns; at N=4096 they are
66.302/146.894 ns. Complete ranges and all repetitions are in the retained CSV.

For `marked-churn`, every measured cycle at N=16,256,4096 and key lengths 8,128
executes exactly two survivor transfers; the minimum and maximum are both two.
At N=256/key=128, all 3906 cycles repair, with 7812 moves. Exact key/native values
and capacity are restored between cycles. Target choice and current-kind read,
full-key checks, paths and index relinks are charged. At this setting the median
is 3077.590 ns/cycle with range 2982.857–27944.436; the wide upper observation
remains in the record. N=4096/key=128 has median 39488.951 ns. This points back
to the unresolved locator/metadata-work problem, not to increasing recourse:
the survivor bound stayed constant while total work and time grew.

Do not interpret the old fixed cycle versus churn as an algorithm speedup or
regression under identical input: they are different declared workloads. The
purpose is to make sustained reorganization measurable.

## Tails and calibration limits

Each retained latency pass samples all 100,000 operations. Timer cost remains
included; these are nearest-rank closed-loop service percentiles, without an
independent arrival process. A single empirical P99.9 is not a stable tail SLA.

Selected C2 latency observations at 4096 groups, nanoseconds:

| Variant | P50 | P95 | P99 | P99.9 | Maximum |
|---|---:|---:|---:|---:|---:|
| Word | 134 | 178 | 207 | 363 | 143554 |
| Generic line | 166 | 215 | 241 | 330 | 215496 |
| Fused line | 92 | 107 | 125 | 169 | 81194 |
| RwLock group | 55 | 59 | 61 | 77 | 91070 |

C1 had several maximum service samples exceeding 4 ms; native two-key control
reached 35.508 ms. C2 marked-churn N=4096 reached 9.649 ms. Such observations
reinforce the limitation of this environment; they are preserved rather than
trimmed. Without correlated scheduler/PMU traces they cannot all be assigned to
one hardware or OS cause.

The calibration suite also executes equal-key comparisons, dependent/independent
streams, packed/padded disjoint atomics and native allocation. It verifies actual
logical affinity per worker. Its ranges, different interval scopes and unavailable
physical topology prevent assigning those sweeps to named L1/L2/LLC/NUMA regimes.
See `HARDWARE_MODEL.md` for the admission and held-out calibration method.

## Reproduction

Use the corresponding fixed source checkout. C1 broad command is in `RESUME.md`.
C2 used:

```sh
python3 research/hardware-round4/tools/run.py --profile explore --repetitions 5 --cpus 0,1,2,3,4,5,6,7 --tails --census --case group-gauge-word --case group-gauge-line --case group-gauge-fused --case group-lock --case marked-finder --case marked-plan --case marked-cycle --case marked-churn --output research/hardware-round4/work/c2-targeted
python3 research/hardware-round4/tools/retain.py research/hardware-round4/work/c2-targeted --name c2-targeted
python3 research/hardware-round4/tools/summarize.py research/hardware-round4/results/c2-targeted.csv
```

Adjust the CPU mask only to a real recorded available allocation. Changing it
creates a new environment receipt; it does not reproduce physical exclusivity.
No inherited run is relabeled as formal after the fact.
