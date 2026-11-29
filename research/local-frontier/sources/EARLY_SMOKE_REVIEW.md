# Development smoke: first native complete path

This is an early execution discriminator, **not** an accepted comparative
performance result. It ran one repetition, three conditions, four backends,
separate throughput/latency processes, and 30 ms requested windows: 24
processes in 1.513 s. All 72 returned role rows passed affinity, native
payload/version, final increment and paired-transaction checks. The independent
arithmetic script checked 24 stdout hashes, 4,620 numeric summary cells and 780
empty cells. See [receipt](../results/development-smoke/receipt.json),
[exact raw processes](../results/development-smoke/raw.jsonl) and
[summary](../results/development-smoke/summary.csv).

The original executable is preserved locally as `target/release/bench-early`;
its digest and every executable source digest are in the receipt. This run
preceded the admission-cut optimization. The working source was not a clean
HEAD, so the receipt's starting HEAD alone is not its source identity. The
subsequent checkpoint must retain those exact source bytes; the manifest, not a
later implementation, identifies this smoke.

The first point-read and disjoint-write observations are reversals. In the
64-key single-reader throughput process, Projected reported 17.032 M reads/s,
same-layout Locked 30.249 M/s and the actual Baseline 29.251 M/s. In the
1,024-key 3R/4W disjoint process, writes were 17.281, 26.796 and 25.314 M/s,
respectively. These are individual short runs with different actual read and
write pressure, not stable effect estimates. They justify retaining the simple
controls and eliminating redundant computation before a larger experiment.

The mixed and hot pair conditions also produced very small reader sample pools
and long pauses: some latency runs had only 14 or 31 reader samples. No useful
P99.9 claim can be made from these runs. One 30 ms hot-pair run had operation
latency above 35 ms. Pauses, actual rates and window overruns remain in the raw
evidence; they are not dropped as outliers or called a proven algorithmic cause.

The early harness started each worker's own duration after the start barrier.
Before the formal exploratory campaign, replace that with one coordinator-set
Instant shared through `OnceLock`, so delayed workers consume the same global
window instead of creating a later independent window. Keep final join,
validation and native destruction in the lifecycle endpoint. The early data
must retain their original timing definition.

The later actual-ELF inspection found another limitation: the early
`version as u8` fill permits `calloc` when that byte is zero, including initial
values. Its logical bytes are initialized, but this does not prove that every
page was physically written. The formal source uses the common nonzero fill
`(version as u8) | 1` and verifies retained `malloc` plus `memset` in the actual
constructor. No early timing is relabelled as that corrected experiment.

No claim of memory-model verification follows from this smoke. The independent
proof/model and deterministic native-lifetime tests are separate gates. There
is no physical-host exclusivity or PMU claim.
