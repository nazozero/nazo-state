# C repeat run 48774323348: independent archive recheck

## Outcome

No product execution or benchmark rerun was performed. An independently written parser checked all three original ZIPs, 504 measured windows and 252 AA/AB pairs, with 2,011,192 checks and zero inconsistencies. This validates recorded arithmetic and evidence integrity, not performance adoption. The 36 functional-smoke windows remain outside the 504 measured-window count; the original auditor had already checked them and the source/build receipts. No ELF recompilation or independent ELF-byte rehash is claimed.

All three jobs completed with `completed_diagnostic_aa`. Frozen baseline was 3207c15d75d926846fde6d3e368d4de81a4dca3d, tracking was 9e426c48db70d85ffaf9a74dccb7d412cedb6b8c, array was f8b1f20333d3e535996a6b93324d32ba67ac94cd. Profile is full functionality on that source, Rust 1.100.0, O3 / LTO off / CGU128; this is not default ThinLTO or latest integration-head validation.

## Measurement and semantic limits

- Every measured window retained verified final state; all 96 durable windows retained verified reopen. No performance client had fewer than 1,000 batches.
- Tracking isolated Write had 17/24 windows with at least one client below the declared 5 seconds; tracking two-reactor Write had 19/24. Clients stopped at 56,667 batches, the conservative cap derived from the 512 MiB WAL budget. Actual logged WAL was much smaller (max among short windows: 103,025,840 B isolated and 117,055,472 B SMT); do not say the physical WAL reached 512 MiB. Minimum client durations were 4.550462879 and 4.152555637 seconds. Both Write cells remain ineligible for positive claims.
- Isolated Sync AA was outside declared bounds: throughput 0.896494 and P99 1.282908. Its AB throughput 0.970489 and P99 1.184895 remain diagnostic.
- Array TCP4 n8 AA CPU was 1.051280, just outside 1.05. Do not round to a pass or claim its AB gain.
- AA gate medians are not a causal noise subtraction. AB is paired B/A followed by the median; no cross-run or topology pooling, no AA correction. P99 is closed-loop whole-batch latency.

## Complete 21-cell summary

Ratios are candidate / baseline; higher throughput is favorable, lower CPU/P99/PSS is favorable. T+ counts strictly positive throughput pairs, with six pairs in each cell. Quality failures and AA failures are retained.

| Study | Case | Throughput | Server CPU/op | Batch P99 | Total CPU/op | Server PSS | T+ | Eligibility |
|---|---|---:|---:|---:|---:|---:|---:|---|
| tracking-isolated | none-tcp4-p16-resp2 | 1.013242 | 0.984548 | 0.988493 | 0.991932 | 1.004471 | 5/6 | eligible for review |
| tracking-isolated | peer-tcp4-p16-resp2 | 1.020072 | 0.980363 | 0.981897 | 0.986899 | 0.998270 | 6/6 | eligible for review |
| tracking-isolated | self-tcp4-p16-resp2 | 1.013178 | 0.986602 | 0.988893 | 0.989860 | 0.992487 | 5/6 | eligible for review |
| tracking-isolated | peer-tcp4-p16-resp3 | 1.022875 | 0.977761 | 0.979539 | 0.984690 | 0.999876 | 6/6 | eligible for review |
| tracking-isolated | mixed50-peer | 1.027427 | 0.973456 | 0.975676 | 0.989458 | 1.005326 | 5/6 | eligible for review |
| tracking-isolated | write-mixed50-peer | 0.995734 | 1.004051 | 1.004446 | 1.007309 | 0.994564 | 1/6 | diagnostic: duration cap |
| tracking-isolated | sync-mixed50-peer | 0.970489 | 1.004604 | 1.184895 | 1.004159 | 0.999548 | 1/6 | diagnostic: AA commands_per_second,p99_us |
| tracking-two-reactor-smt | none-tcp4-p16-resp2 | 0.969064 | 1.015461 | 1.048890 | 1.011125 | 0.995277 | 2/6 | eligible for review |
| tracking-two-reactor-smt | peer-tcp4-p16-resp2 | 1.000226 | 1.005730 | 1.007479 | 1.004492 | 1.002213 | 3/6 | eligible for review |
| tracking-two-reactor-smt | self-tcp4-p16-resp2 | 0.992347 | 1.007935 | 1.005466 | 1.006817 | 1.000254 | 1/6 | eligible for review |
| tracking-two-reactor-smt | peer-tcp4-p16-resp3 | 0.993942 | 1.006653 | 1.008796 | 1.004311 | 0.987915 | 2/6 | eligible for review |
| tracking-two-reactor-smt | mixed50-peer | 1.007694 | 0.992345 | 0.995308 | 0.994192 | 1.003383 | 4/6 | eligible for review |
| tracking-two-reactor-smt | write-mixed50-peer | 1.012014 | 0.988295 | 0.993962 | 0.990406 | 1.011322 | 5/6 | diagnostic: duration cap |
| tracking-two-reactor-smt | sync-mixed50-peer | 0.994063 | 0.994663 | 0.949946 | 0.994790 | 1.000131 | 2/6 | eligible for review |
| array-isolated | mget-n4-wire32768-resp2 | 1.001396 | 0.998026 | 1.005829 | 0.999840 | 1.008007 | 3/6 | eligible for review |
| array-isolated | mget-n8-wire32768-resp2 | 1.000191 | 0.999984 | 1.005184 | 0.997883 | 0.999162 | 3/6 | eligible for review |
| array-isolated | mget-n16-wire32768-resp2 | 1.001328 | 0.997946 | 0.990803 | 0.999009 | 1.002675 | 3/6 | eligible for review |
| array-isolated | mget-n8-wire65536-resp3 | 1.001598 | 0.997410 | 1.009767 | 1.000406 | 1.001123 | 3/6 | eligible for review |
| array-isolated | tcp4-mget-n8-wire32768 | 1.007215 | 0.992818 | 0.986465 | 0.998504 | 0.996230 | 3/6 | diagnostic: AA cpu_ns |
| array-isolated | tcp4-mget-n9-wire32768 | 0.991097 | 1.008957 | 1.028333 | 1.007410 | 1.000708 | 1/6 | eligible for review |
| array-isolated | mget-n8-below-entry-32764 | 1.002503 | 0.996359 | 0.996880 | 1.000338 | 0.995814 | 4/6 | eligible for review |

## Interpretation and next step

Tracking isolated peer RESP2/RESP3 retained repeatable small positives: throughput 1.020072 / 1.022875, server CPU 0.980363 / 0.977761, total CPU 0.986899 / 0.984690; both throughput and server CPU were favorable in all six pairs. RESP2 P99 improved in five pairs and RESP3 in six. Same-ELF AA was within declared bounds (T 1.005119 / 1.011822). This is stronger evidence for this restricted single-reactor case than the first short-window result, but does not establish broad adoption.

Two-reactor SMT did not reproduce the peer benefit: RESP2 T 1.000226, RESP3 0.993942, self 0.992347; the ordinary none control was T 0.969064, server CPU 1.015461, P99 1.048890, with four of six throughput pairs lower and five of six CPU pairs higher. Its AA passed, although two AB throughput pairs were higher and the six-pair spread is retained. This is an adverse observation, not a proven attribution to one machine-code effect. Keep the candidate pending rather than promoting the isolated result across scheduling topologies.

Array SmallVec no longer has a persuasive general benefit in this longer-window run. Single-client n4/n8/n16 and 64 KiB ratios are near 1. TCP4 n9 is T 0.991097 / CPU 1.008957 / P99 1.028333, with five of six throughput pairs lower. n8 has an AA failure. The prior claim that two fewer allocations implies a service-level improvement is not supported. Framing compaction is a distinct hypothesis and should stay on its own frozen-source comparison.

If tracking is pursued, only the unresolved durability and multi-reactor adverse boundaries justify a new focused experiment. The prior 21-cell run should be preserved as complete evidence, never overwritten or mixed with the next run. The conservative Write cap needs a predeclared budget/duration choice before such a run; no retrospective threshold relaxation.

## Actual reactor activity

On two-reactor SMT, all 144 measured Memory/Sync windows recorded both nazo-io-0 and nazo-io-1 with positive kernel CPU tick deltas. Workers were pinned to server CPUs [0,2], clients used [1,3], so the two physical cores are shared with their SMT siblings. Observed Memory worker CPU per outside-observation window was 4.33–4.99 s; Sync was 0.69–0.78 s. Write still had no named worker threads and remained a single-reactor control. The isolated experiment also had no named worker threads; its main thread handles the one reactor. Positive CPU proves activity during the observation interval, not exact command assignment, connection balance, or cross-worker SyncGroup batching.

## PSS composition

Array n8/64 KiB still showed low/high PSS modes within the exact same baseline ELF. AA baseline_a ranged 11,202–13,762 KiB; Pss_Anon stayed 1,432–1,440 KiB and AnonHugePages was zero throughout. Most mode difference was in Pss_File (9,766–12,322 KiB). In AB, baseline and candidate each had one low PSS observation (11,203 / 11,263 KiB); paired PSS median was 1.001123. This narrows the observed accounting difference to file-backed PSS in these samples, but does not prove why the mappings differ or imply a production memory gain/regression. No old PSS samples are removed.

## Artifact identities

| Variant | Bytes | SHA-256 |
|---|---:|---|
| tracking-isolated | 8976352 | 3dafb7232df15fd6fc37d2daa14c5c70e7442ffb438003cee44c05a632c5ac49 |
| tracking-two-reactor-smt | 8666266 | 0d443cd0d7a3090dcce6ce964cff452b9d593951c2e1f5b0404ecef13a52e9bf |
| array-isolated | 6736334 | 899b78b505797a533c26a3190accb8e94a1580080730176de315759d9fb6d9a2 |

## Local review files

- independent_recheck.py: portable independent ZIP reader and arithmetic check; use the CLI in README.md.
- evidence/independent-recheck.json: full recheck result, all ratios/pairs, observed duration failures, per-window worker activity, and full memory mode observations.
- archives/: exact sequential original ZIP bytes; restore using restore_archives.py and artifact-manifest.json. The original prior audit error is retained in prior-audit/ and detailed in README.md.
