# PR #158: command-family isolation and current Native regressions

This is an incremental, independently validated change. The global architecture,
module isolation and performance task remains open. Main is
`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; the inherited PR production source is
`3207c15d75d926846fde6d3e368d4de81a4dca3d`.

## Production change

Family argument validation now obtains the exact child from the existing compact
command metadata. It no longer allocates a lowercased `parent|child` string or
initializes the rich `COMMAND` catalog just to validate a child. Unknown-child
handling, arity, case handling, binary argument errors, RESP2/RESP3 replies and
later `COMMAND` behavior remain covered by common parent/candidate oracles.
The production patch is one function, +5/-6 lines; its SHA256 is
`b0ca5ae67279c23b8bbfb9de6483a46d759bfd8c81f07efc183680fd220b05bb`.

The common test source was rebuilt after this workspace recovery. The measured
parent is `3aaf4e89116980be9f9b5874c9ff2e24e3e7348d`, candidate
`71c6dee7c1e4b6799bcc816015a83a9de58d9d1a`. Full-source-manifest CI descendants
`004c181bb22782801623bc53dacf08ccbd5dc1c4` and
`5f2866bb94c12438297091bb0146ed960536614b` contain identical product/test bytes.
Those were research branches, not additional PRs.

## Actual correctness and allocation evidence

Both CI arms passed the correctness and release-correctness jobs, including
Clippy, full-workspace tests, disabled Sentinel/Vector/TimeSeries/Probabilistic
TCP/embedded boundaries, reduced-capability checks, and release WAL/admission
fault checks. The runs are
[parent](https://github.com/nazozero/nazo-state/actions/runs/48757508826) and
[candidate](https://github.com/nazozero/nazo-state/actions/runs/48757522541).
Five new shared oracles ran in each arm: two private family tests, one embedded
contract and two TCP contracts. The relevant full test binaries reported server
lib 125 passed/1 ignored, embedded 12 passed, Lua runtime 4 passed, and TCP
65 passed. The separate optimized-correctness and native-service jobs were
skipped on these research pushes; they are not reported as passes.

The fresh allocation experiment built one **normal**, full-feature server
library per arm with Rust 1.100.0, O0/debug0/assertions+overflow checks enabled.
It captured exact-path dependency identities, directly linked the same observer,
then ran three modes three times in separate processes per arm: 18 processes,
294 completed phases, all 16 allocation counters retained. These are allocation
diagnostics, not O0 throughput measurements. The observer forwards to System and
counts the calling thread only. Caller-owned ByteStore construction/destruction
and other threads are outside that scope.

| Phase / lifecycle | Parent | Candidate |
|---|---:|---:|
| First successful FUNCTION FLUSH: alloc calls | 18,356 | 4 |
| First successful FUNCTION FLUSH: alloc requested bytes | 1,766,316 | 4,720 |
| Flush-first lifecycle: alloc calls | 18,602 | 18,574 |
| Flush-first lifecycle: alloc requested bytes | 1,812,289 | 1,812,064 |
| Arity-first lifecycle: alloc calls | 18,596 | 18,574 |
| Arity-first lifecycle: alloc requested bytes | 1,811,753 | **1,812,064** |
| Unknown-only lifecycle: alloc calls | 18,544 | 18,526 |
| Unknown-only lifecycle: alloc requested bytes | 1,810,428 | 1,810,284 |
| Final scoped net requested bytes, every mode | 2,409,600 | 2,409,600 |

All three repeats of each role/mode have identical counters. The candidate's
first actual `COMMAND COUNT` still builds the full catalog (18,354 alloc calls
and 1,519 realloc calls); that work is retained in the same process and counted.
The arity-first lifecycle requests **311 more alloc bytes**, despite fewer
allocation calls. The constructor's observed 3-byte difference occurs before
the changed validation code and is not attributed to it. Final net bytes are
equal. The process-global catalog outlives the measured runtime drop.

The supported result is separation of ordinary family validation from an unused
rich catalog and fewer temporary allocations on repeated family validation.
It is not a claim of lower lifetime RSS, universally fewer total bytes, higher
throughput, lower CPU or improved P99. The source author independently wrote a
second counter recomputation; that is independent of the executor and original
validator, not a third-party review. Separate source peers are retained.

The earlier r1 formatting failure and r2 common-test Clippy failures are retained.
The r3 correction changes only common tests; it does not relax assertions or
alter the production patch. Historical pre-recovery observations are not used
as passes for this reconstructed source pair.

## Fresh Native baseline: severe regressions remain

The same recovered source was also built at O3, ThinLTO, debug1, core CGU1 with
the original checked driver. Main, PR defaults, full server storage capabilities,
and a same-ELF duplicate of the full arm ran 108 cells: 9 workloads x 4 roles x
3 shuffled blocks, 64 keys, 8-byte keys, 32-byte values, 256 shards, Memory mode,
P16 for scalar workloads, nominal 1.5 seconds and at least 1,000 batches. Reply
and final-state checks passed in all 108 cells. The raw records and independently
recomputed paired ratios are in the evidence archive.

| Workload | Full / main throughput change | Full / main CPU per operation change | Full / main batch P99 change |
|---|---:|---:|---:|
| GET | -7.77% | +8.20% | +12.48% |
| SET | **-68.09%** | **+214.87%** | **+235.14%** |
| Failed SET NX | -38.59% | +63.18% | +117.03% |
| Hash 50/50 | -30.14% | +43.67% | +64.09% |
| Mixed 80/20 | -31.66% | +46.47% | +46.90% |
| Mixed 50/50 | -49.02% | +95.38% | +119.96% |
| Push | +54.63% | -34.14% | -35.05% |
| Queue of 8 | -46.32% | +85.20% | +138.50% |
| Queue of 8,192 | +7,923.99% | -98.75% | -98.71% |

These are medians of within-block paired ratios, not ratios of pooled totals.
The large-queue improvement must be preserved. Default PR SET is already
48.94% below main; compiling all storage features adds another 37.26% reduction
relative to that default arm. Full storage features means JSON/Search/watch,
Vector, TimeSeries and Probabilistic are compiled, with no active indexes in
these cases; it does **not** mean the TCP/Lua command stack was exercised.

The host is shared and the cross-session lock is advisory. Same-ELF A/A had
material block variation: GET +25.24%, +1.55%, -3.49%; push -8.16%, +10.30%,
+0.27%; queue8192 -20.05%, -6.92%, -4.34%. Small paired medians are not a noise
bound or a causal attribution. The severe directional SET/NX/hash regressions
motivate further work; they are not accepted as complete.

P99 is the whole checked batch, not individual-command or open-loop queueing
latency. CPU and RSS/PSS include the driver and embedded store. Memory is sampled
after setup/warmup and histogram touching, not process startup. The original r1
runner retained raw per-process counts and quantiles but discarded histogram
bins; this archive does not invent bins for it. Later experiments use a separate
runner revision that preserves the already-written bins after measurement.

## Evidence and continuation

`evidence.tar.gz` retains raw JSON/logs, source/feature/build identities, the
allocation observer and recipe, the original Native driver/runner, exact source
patches, CI logs, and failure records. `evidence-index.json` lists every included
file with byte size and SHA256 plus the archive identity. Product executables,
registry sources and build caches are deliberately omitted; binary hashes are
recorded and sources/toolchain/contracts permit reproduction. Absolute local
paths in receipts identify the actual run; they are historical locations, not
a guarantee that mutable caches remain at those paths.

The next independent experiments address redundant access lookups, memory-usage
summary coupling, unused Search routing, equal-width HSET encoding and lazy Lua
workers. Compiled-out Search persistence semantics, full-build resource isolation,
actual TCP/embedded performance, active-feature negative controls and final
combined correctness/performance review remain open. This commit neither closes
the task nor merges PR #158.
