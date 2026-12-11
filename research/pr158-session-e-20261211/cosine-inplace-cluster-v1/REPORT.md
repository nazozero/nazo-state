# Session E: incremental cosine cluster experiment, closed A/A failure

## Finding

The predeclared A/A validity gate failed before any A/B window. Both A/A aliases executed the identical `5699fc94` baseline server binary. At dimension 256, the independent median paired server CPU ratio is **1.0555899841138627** and the server-plus-client CPU ratio is **1.0563341937043054**; both exceed the fixed upper bound **1.05**. The dimension-16 case passed all original and combined CPU gates. No retry, gate change, bias subtraction or replacement experiment was performed.

This artifact supplies **no candidate performance comparison** for `5699fc94 → 8aa3052c`. It cannot establish a speedup, regression, Pareto improvement, or cross-node performance equivalence for the candidate. The original failed records are preserved in full apart from the four explicitly excluded executable bodies.

The GitHub job failure is the intended stop on an unsuccessful A/A calibration. The independent evidence audit passed: every completed window, histogram, process counter, paired ratio, source receipt, actual compiler flag, finite reply and process cleanup record matched its stated contract. There were no incomplete windows or child failures in this artifact.

## Identity and provenance

- [Workflow run 48802012398](https://github.com/nazozero/nazo-state/actions/runs/48802012398).
- [Cluster job 150044787012](https://github.com/nazozero/nazo-state/actions/runs/48802012398/job/150044787012), completed with failure at **2026-12-11 14:39:30 UTC** (**22:39:30 Asia/Shanghai**).
- Research commit `7b8f29c0d1ab262fc8019a875e0ef7247dc70d56`, tree `470daf6e53c9bd426cf7a330aa884cd2a9446536`, branch `research/pr158-session-e-cosine-inplace-benchmark-20261211`.
- Baseline product commit `5699fc94e7710cb2545d1ae94d2f4383583ff3f3`, tree `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79`.
- Candidate product commit `8aa3052c902ba23257fcc59b21bb217742c8c6cc`, tree `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f`, expected parent `5699fc94e7710cb2545d1ae94d2f4383583ff3f3`.
- Original artifact **16532276985**, name `session-e-cosine-inplace-cluster-perf-48802012398-1`, **58,135,290 bytes**, SHA-256 `12874c9e07e8c9e18452beb865b896633f0d7659dc1c52895ed73c5ab7835be0`.

The raw run, jobs and artifacts API responses are retained under `raw-github/`. The complete decoded GitHub job log is preserved losslessly as gzip with an uncompressed SHA/byte receipt. The API run tree and job checkout SHA match the published research identity. At capture time the separate single-node job was still running; this report makes no claim about its final outcome.

## Exact workload and execution order

This separate job used three freshly started and joined primaries for every window, loopback networking, Memory mode, RESP2 and one sequential validating Python client. It used Hash FLOAT32 FLAT cosine with K=10:

| Case | Documents per primary | Total documents | Dimension | Query cycle |
|---|---:|---:|---:|---:|
| cluster-hash-cosine-d16 | 1,024 | 3,072 | 16 | 8 queries |
| cluster-hash-cosine-d256 | 256 | 768 | 256 | 8 queries |

The observed sequence was four source/case preflight clusters, then sixteen A/A clusters (two cases × four alternating pairs × two aliases), then a stop. This is **20 fresh clusters**, **16 timed windows**, **65,764 timed operations** and **80.010956521 seconds** of measured intervals. A/B windows: **0**. All three primaries were joined during cleanup before the next cluster started.

Every cluster retained 24 exact typed preflight replies: eight queries at each of three coordinators. The audit independently verified **480 complete replies**, including **96** from the four initial source/case clusters. It reconstructed the query bytes, signed-vector fixture, integer disagreement distances, local distance/sequence/key prefix and global distance/key merge. The coordinates are ±1, so dimensions 16 and 256 produce exact dyadic cosine values. The preflight validates the exercised finite paths; it does not establish all-input equivalence or persistence guarantees.

Each timed query compared the full typed response in the frozen reviewed harness. Individual timed responses were not logged to disk; that all-reply assertion is supported by the reviewed code, complete process results and retained histogram/operation records rather than an archive of all 65,764 individual frames.

## Independent A/A recomputation

Ratios are `baseline_b / baseline_a`. Each summary is the untrimmed median of four paired ratios, preserving the original alternating execution order. Throughput and CPU gates are [0.95, 1.05]; P99 is [0.85, 1.15]. Combined server-plus-client CPU has the additional fixed [0.95, 1.05] gate. PSS and RSS are descriptive and were not added as acceptance gates.

| Case | Throughput ratio | Three-server CPU ratio | Combined CPU ratio | P99 ratio | Operations per window | A/A result |
|---|---:|---:|---:|---:|---:|---|
| cluster-hash-cosine-d16 | 0.995095470 | 1.012395227 | 1.013291511 | 1.012959043 | 4,315–4,444 | Pass |
| cluster-hash-cosine-d256 | 1.023354844 | 1.055589984 | 1.056334194 | 0.974865603 | 3,813–4,027 | Fail |

For dimension 256, the four server CPU ratios are **0.9722394769, 1.1174622427, 1.2051186836, 0.9937177256**. The corresponding combined CPU ratios are **0.9549232662, 1.1206689666, 1.2070333286, 0.9919994208**. These are comparisons of the same baseline binary and remain visible as the negative calibration evidence; they are not attributed to the candidate.

All sixteen windows were below the fixed **10,000-operation P99 floor**. Their descriptive sample P99 values are retained, but no stable tail-improvement claim is supported. The floor itself would not be a confidence guarantee even if met. Four pairs are a bounded observational sample, not a general workload distribution.

CPU is reconstructed from Linux process ticks (100 Hz), summing all three servers and separately reporting the client. Server CPU includes cluster maintenance during the observation interval. The recorded quantization bounds remain per process and in aggregate. Client and server CPU are not silently substituted for each other.

The following whole-process PSS values are independent absolute medians, provided for scale. They are not the denominators used to calculate the paired ratios.

| Case | Identical-baseline alias | Three servers PSS, KiB | Python client PSS, KiB | Combined PSS, KiB |
|---|---|---:|---:|---:|
| cluster-hash-cosine-d16 | baseline_a | 56,195.0 | 19,883.0 | 76,084.0 |
| cluster-hash-cosine-d16 | baseline_b | 55,912.0 | 19,893.5 | 75,793.5 |
| cluster-hash-cosine-d256 | baseline_a | 54,883.5 | 20,253.5 | 75,140.0 |
| cluster-hash-cosine-d256 | baseline_b | 56,467.5 | 20,237.0 | 76,704.5 |

These are resident snapshots after each timed interval. They are not peak memory, retained vector storage alone, or a candidate memory improvement. RSS sums can double-count shared pages; serial snapshot timing is retained in the raw records.

## Build, source and semantic checks

Both products were built at the same absolute source path with **Rust/Cargo 1.100.0** on host `x86_64-unknown-linux-gnu`. The independent review checked actual verbose rustc commands and Cargo artifact JSON for all three product targets (core library, server library and server binary), not just requested environment settings. It confirmed **O3**, **LTO off**, **debug 0**, **128 codegen units**, release production mode and the exact feature closures. The declared job limit was two build jobs.

Core features: `fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`.

Server features: `default,probabilistic,sentinel,timeseries,vector`.

The baseline source manifest retained 2,420 tracked files and the candidate retained 2,421; before/after maps, HEAD, tree and clean status were unchanged. Server and service-driver bodies were streamed for SHA/CRC verification without extraction or execution. Every cluster's running binary receipt matched its corresponding frozen server. All reviewed executable helper hashes and the sixteen original helper pins were checked.

The job's exact optimized semantic receipt was bound to candidate `8aa3052c`, the eight core features, the O3 profile and all **eleven** required cosine/selection test names. The separately audited semantic job passed 60 Search tests; the semantic ZIP is not duplicated in this cluster-only package. This package preserves the semantic receipt consumed by the job, and does not represent it as a new semantic test execution.

## Preservation contract

`cluster-members-nonelf.zip` is a **new container** of **3,886,442 bytes**, SHA-256 `050b07dab62ecdec354dba6a523e56b1e7b9e24b1eeaf5e9ffa53a0db61c7ce0`. It preserves all **532 non-ELF members**, totaling **20,616,060 uncompressed bytes**, byte for byte from the original artifact.

The full original manifest covers **536 members / 305,918,508 uncompressed bytes**, including four ELF bodies. The excluded bodies are the baseline/candidate server and service-driver executables, totaling **285,302,448 bytes**. Their original member SHA, byte counts and CRC receipts are preserved. The original GitHub ZIP container bytes and those four ELF bodies are **not** included. The derived archive has a different identity and is never presented as the original ZIP.

No original source map, Cargo JSON, compiler stderr, command log, fixture plan, histogram, process snapshot, setup trace, raw result, summary or failure record was omitted from the retained non-ELF members.

## Offline verification

Run from any working directory with Python 3.11 or newer, standard library only:

```sh
python3 /path/to/this/package/verify.py --output /tmp/cosine-inplace-cluster-verification.json
```

The verifier checks package file receipts, GitHub provenance and the raw log, streams all 532 retained members, binds the four absent ELF identities to their original full-stream receipts, and independently recalculates all sixteen timed windows, two plans, twenty cluster lifetimes, 480 finite replies and every paired summary. It compares the full numeric/source/oracle result to the original independent audit.

The original reviewer is included unchanged. A separate portable copy changes only archive I/O, absent-ELF receipt handling and explicit preservation-scope metadata. The diff and AST proof show unchanged numeric functions and raw-window/paired-summary loops. The offline output explicitly reports **zero excluded ELF bodies rehashed** and **no original ZIP container rehash**. It executes no archived harness, Rust build or product and makes no network request. `portable-validation.json` records the one required successful offline verification performed before handoff.

## Limits and related closed evidence

This case concerns a one-client, loopback, Hash-only finite workload. It measures neither JSON updates, persistence, cross-host network behavior, arbitrary vector distributions, peer-only byte traffic nor concurrent-client saturation. Those absent dimensions must not be inferred from this A/A outcome.

The source pair is incremental **5699 → 8aa**. It cannot be combined mechanically with another source pair to claim an original **1395 → 8aa** performance result. The [older scalar cosine cluster study, run 48795292195](https://github.com/nazozero/nazo-state/actions/runs/48795292195/job/150020518536), also closed at its original A/A gate; its results were not retried or replaced here. The [ordinary capability study, run 48793310835](https://github.com/nazozero/nazo-state/actions/runs/48793310835), closed at the union A/A gate after retaining its earlier reduced A/B observations. The [published session E evidence commit a393b01c](https://github.com/nazozero/nazo-state/commit/a393b01c49148f021f5eda6f3bb38b128afabb74) preserves those separate prior records. Older failed Box and continuation studies remain separate evidence, including [run 48771722935](https://github.com/nazozero/nazo-state/actions/runs/48771722935) and [run 48771503867](https://github.com/nazozero/nazo-state/actions/runs/48771503867).

The current result closes this cluster experiment without a candidate performance verdict. Further integration decisions must use the separate correctness evidence and any independently completed performance study within its own exact source pair and stated scope.
