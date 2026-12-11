# Session E: completed scalar Search FLAT cosine single-node evidence

The dedicated single-node job [150020518584](https://github.com/nazozero/nazo-state/actions/runs/48795292195/job/150020518584) completed successfully on attempt 1. Workflow head `55bae966ce097f0d35f251edc27768e65172ee9f`, tree `6f9bf61a582559743c0798015586e25cb31d75b0`, measured exactly baseline `1395340ae7d4c9235f27a489a42c68c9feec4766` (tree `1560c8fd012ad41a0f1f6000dc2d154400af66f4`) against scalar query-norm candidate `5699fc94e7710cb2545d1ae94d2f4383583ff3f3` (tree `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79`).

This package concerns Search FLAT cosine queries. “Native” means the direct Search API surface in this harness, and does not mean the separate native Vector capability. No result is extrapolated to graph search, other precision performance, high concurrency, persistent restart, or cross-node performance. The later in-place candidate `8aa3052c…` is a separate source pair and experiment.

## Independent outcome

Both exact-source O3 product builds, both 44-observation functional preflights, and 64 finite cross-node correctness observations completed. All 22 same-baseline AA cells passed the fixed throughput/CPU bounds [0.95,1.05] and P99 bounds [0.85,1.15], including all five TCP server-plus-client CPU bounds [0.95,1.05]. Only then did AB start. AA and AB each contain four balanced pairs per cell, each window nominally five seconds: 352 timed windows plus 88 preflight observations, with no omitted window or retry.

The independent reviewer recomputed every raw histogram, sample P99 bucket bounds, elapsed interval, process CPU tick delta, primary/client/combined CPU cost, RSS/PSS snapshot, ordered schedule, all four pair ratios and their untrimmed median. All 44 saved case summaries agree. The timed windows contain 680,825,648 operations over 1,760.660964910 seconds; this total is dominated by the fast ordinary KV controls and is not a vector-only operation count. The 10,000-operation floor was fixed before the run and is an interpretation boundary, not a statistical-confidence guarantee.

All 12 main finite cosine Hash/JSON cells (d16/d256 × direct Search/embedded/TCP) increased throughput and lowered CPU in every one of the four AB pairs. Their median throughput ratios span 1.197549–1.755585; primary CPU ratios span 0.569600–0.828465, and TCP server-plus-client CPU reaches 0.833368 at the least favorable main cell. These are scoped observations from one fixed runner and four pairs, not an unconditional Pareto-optimality claim.

## Complete AB matrix

All ratios are candidate/baseline. Higher throughput is favorable; lower CPU, sample P99 and memory are favorable. CPU is the observed process (direct/embedded driver with engine, or TCP server); combined CPU adds the TCP client. Memory columns are observed-process RSS/PSS snapshots after the measured report, not peaks. The complete JSON and CSV also retain ready snapshots, combined memory, absolute values, all AA ratios and each individual pair.

| Cell | Throughput | CPU/op | Combined CPU/op | Sample P99 | RSS | PSS | Operations per window: baseline / candidate | All ≥10k |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |
| cosine-hash-d16-native | 1.264485 | 0.790910 | 0.790910 | 0.798990 | 0.984920 | 0.983325 | 12744–13472 / 16952–17024 | yes |
| cosine-hash-d16-embedded | 1.216655 | 0.822711 | 0.822711 | 0.830129 | 0.978557 | 0.975575 | 11424–11496 / 13896–13952 | yes |
| cosine-hash-d16-tcp | 1.197549 | 0.828465 | 0.833368 | 0.881207 | 0.998840 | 0.998159 | 10280–10456 / 12344–12552 | yes |
| cosine-json-d16-native | 1.501621 | 0.666020 | 0.666020 | 0.670417 | 0.968949 | 0.961458 | 23320–23368 / 34864–35184 | yes |
| cosine-json-d16-embedded | 1.337311 | 0.747692 | 0.747692 | 0.751826 | 0.992715 | 0.991801 | 19416–19656 / 25976–26144 | yes |
| cosine-json-d16-tcp | 1.282552 | 0.771559 | 0.778921 | 0.842449 | 0.996183 | 0.996841 | 16328–16696 / 21032–21384 | yes |
| cosine-hash-d256-native | 1.715668 | 0.582745 | 0.582745 | 0.593694 | 0.965268 | 0.958646 | 4936–4944 / 8464–8496 | **no** |
| cosine-hash-d256-embedded | 1.610182 | 0.621434 | 0.621434 | 0.638740 | 0.982057 | 0.980117 | 4816–4824 / 7720–7768 | **no** |
| cosine-hash-d256-tcp | 1.570677 | 0.633241 | 0.638727 | 0.651099 | 0.999437 | 0.998968 | 4600–4616 / 7200–7296 | **no** |
| cosine-json-d256-native | 1.755585 | 0.569600 | 0.569600 | 0.574128 | 0.986352 | 0.983098 | 3360–3368 / 5896–5912 | **no** |
| cosine-json-d256-embedded | 1.648693 | 0.606298 | 0.606298 | 0.619141 | 0.981674 | 0.980771 | 3288–3304 / 5416–5432 | **no** |
| cosine-json-d256-tcp | 1.610081 | 0.615966 | 0.620221 | 0.644932 | 1.013202 | 1.015526 | 3192–3208 / 5136–5152 | **no** |
| cosine-singleton-native | 1.300039 | 0.770751 | 0.770751 | 0.701738 | 0.997563 | 1.000053 | 1429248–1433336 / 1846528–1863160 | yes |
| cosine-empty-native | 1.088941 | 0.918368 | 0.918368 | 0.957112 | 0.990487 | 0.988175 | 3580128–3607056 / 3810496–3945144 | yes |
| control-l2-native | 1.004352 | 0.995730 | 0.995730 | 1.006367 | 0.984226 | 0.982297 | 33352–33752 / 33560–33800 | yes |
| control-ip-native | 1.004272 | 0.995781 | 0.995781 | 1.003145 | 0.988917 | 0.983719 | 32840–33904 / 33632–34192 | yes |
| control-update-native | 1.089382 | 0.918032 | 0.918032 | 0.942486 | 0.992551 | 0.988296 | 37984–39072 / 41120–42688 | yes |
| plain-kv-native | 1.004350 | 0.994677 | 0.994677 | 0.968911 | 1.009125 | 1.014110 | 30478720–31988936 / 31826952–31898640 | yes |
| plain-kv-embedded | 0.987036 | 1.012234 | 1.012234 | 1.059281 | 0.990348 | 0.985425 | 3661848–3756912 / 3662504–3732976 | yes |
| plain-kv-tcp | 1.000722 | 0.992699 | 0.986637 | 1.002881 | 1.005709 | 1.004807 | 176008–186288 / 175832–190608 | yes |
| cosine-zero-singleton-native | 1.013291 | 0.987161 | 0.987161 | 1.013027 | 0.969530 | 0.962392 | 1292824–1418936 / 1401240–1409400 | yes |
| cosine-zero-many-native | 0.997771 | 1.002623 | 1.002623 | 1.021755 | 0.979793 | 0.980135 | 4944–4952 / 4928–4944 | **no** |

All six main d256 cells, and the zero-many negative control, include windows below 10,000 samples. Their lower observed P99 ratios cannot establish a stable tail-latency improvement. The d16 cells clear that floor, but four paired windows remain descriptive evidence rather than a general tail guarantee.

## Counterexamples and attribution limits

The JSON d256 TCP cell increases median RSS by about 1.32% and PSS by about 1.55%, while improving throughput/CPU. This prevents a claim of componentwise memory improvement across all measured cells. RSS/PSS are snapshots and allocator/process layout can influence them; no peak-memory conclusion follows.

The singleton and empty cases show throughput ratios 1.300039 and 1.088941. A one-point query does not remove repeated norm work, and an empty query does not prepare a norm at all. Those observations cannot be attributed solely to eliminating redundant norms. The source change also changes generated-code control flow/layout, and the study does not isolate compiler effects or all runner variation. Both cases are retained as attribution limits, not discarded or used to manufacture a mechanism-only claim.

The negative controls remain fully visible. L2/IP and plain native/TCP KV are near parity. Plain embedded KV has throughput 0.987036, CPU 1.012234 and sample P99 1.059281; the four pairs have only one favorable throughput/CPU pair. The zero-singleton case has two favorable throughput/CPU pairs; zero-many has none, throughput 0.997771 and CPU 1.002623. This study does not establish a zero-query improvement. The update control improves its measured maintenance transaction, but includes source checks, model construction and exact query validation; it is not a pure storage-write throughput measurement.

No AA-bias subtraction, sample trimming, retry, parameter change or automatic performance acceptance occurred. All AA throughput medians are 0.993262–1.024348, primary CPU 0.956574–1.006780, and P99 0.961735–1.019376. The report intentionally retains `performance_acceptance: null`.

## Exact-source, compiler and response evidence

The original 1,152-member ZIP was streamed completely with CRC and SHA-256 validation. All six product/driver ELFs were hashed without extraction or execution. The two source snapshots match before/after, exact feature closures match, and six actual product compiler commands establish O3, LTO off, debug 0, codegen-units 128, test=false. Driver commands and linked build records agree. This profile is independent of normal CI's ThinLTO/service-CGU override and is not labeled a fully default release profile.

The dedicated finite three-primary correctness companion independently recalculates 64 complete observations from integer disagreement distances, JSON minimum non-null point, local distance/sequence/key prefix and global distance/key ordering, filters, inclusive ranges and pagination. It reconstructs full typed RESP2 and RESP3 frames, matches the actual raw request/response traces and query blobs, and verifies four nonoverlapping three-primary lifetimes with 12 exits. All source-pair frames agree. This is finite correctness evidence only.

Timed individual response frames are not archived; the frozen drivers validate full responses on each operation and retain aggregate digests/completion flags. The independent auditor validates their recorded output, source/build identity and finite fixtures, and does not claim independent replay of every timed query. Histogram and model-validation overhead, CPU tick granularity, snapshot timing, loopback TCP and single-runner scope remain in the raw declaration and records.

The separate scalar cross-node performance job 150020518536 rejected its entire panel at the original AA gate and ran zero AB windows. Its failure remains final in the previously published scalar partial package. The overall workflow therefore has mixed job outcomes; this successful single-node job does not turn the cross-node panel or whole workflow green.

## Retained artifact and portable verification

Original artifact 16532840121 is 67,358,969 ZIP bytes, SHA-256 `ac4857263cd9ff740bb2f92fca85ad5fdb5e45278e2ebf5d682ee3617e91bd65`. The original GitHub artifact metadata, complete completed-job log and run/jobs snapshots are included. `artifacts/scalar-study-nonelf-members.zip` is a newly derived archive, not the original ZIP container: 3,197,829 bytes, SHA-256 `a4edbe7460311b6e1b8999640dc5096701271d859ac6174e6195c008633c9342`. It retains all 1,146 non-ELF members byte for byte. The six excluded ELF hashes/sizes/CRCs and all original member records are in the manifests and original independent review.

Run `python3 verify.py`. It checks the package manifest and all retained members, verifies unchanged numeric/helper ASTs and source, runs the trusted portable independent reviewer, and compares every numerical/build report to the original full-ZIP audit. It also reruns the independent 64-frame finite correctness model. `--output /path/to/receipt.json` saves a new portable receipt.

The portable entry **rehashes zero excluded ELFs**. It links six prior full-stream hash receipts to the same build/runner records and labels that limit explicitly. Only archive I/O and output-scope labeling differ in `reviews/verify_scalar_nonelf.py`; the numerical observation function, entire original numerical helper, product compiler/source loop and stage/raw metric loop are preserved. Original review programs and results remain unchanged. No archived harness or product is executed by verification. The full scratch ZIP is retained until publication is confirmed separately.
