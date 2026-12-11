# Session E: completed incremental in-place cosine study

## Disposition and observed tradeoff

**Hold `8aa3052c` as a universal replacement for `5699fc94`.** All twelve many-point finite cosine cells have higher median throughput and lower median CPU in this sample, including substantial embedded/TCP gains at dimension 256. The singleton negative control is materially worse in every pair: throughput **0.8792588846445686**, CPU **1.137446697701887**, and P99 **1.1446110945135837**. Primary-process resident PSS median ratios rise in **19 of 22** cells; combined-process PSS rises in **18 of 22**. These observations do not support a broad Pareto or no-regression claim.

This disposition retains the positive cells and all negative controls. It does not label the separate cross-node candidate as regressed: the cluster performance job stopped at its original A/A validity gate and executed **zero A/B windows**. It also does not infer an original `1395 → 8aa` result by multiplying ratios from separate source pairs and runners. There was no follow-on experiment, retry, gate adjustment, trimming or bias subtraction.

The single-node job completed its protocol successfully. Independent review verified **440 run rows**, **44 paired case summaries**, **64 complete typed cluster correctness frames**, and the four local service plans (**3,328 source writes, 32 complete query responses and four postchecks**). A successful CI status means the declared sequence and gates completed; A/B improvement was not an automatic acceptance condition. Raw evidence is in [scalar-independent-review.json](reviews/scalar-independent-review.json), [scalar-review-summary.json](reviews/scalar-review-summary.json) and [ab-case-metrics.csv](reviews/ab-case-metrics.csv).

## Exact source, build and run identity

- [Run 48802012398](https://github.com/nazozero/nazo-state/actions/runs/48802012398), research commit `7b8f29c0d1ab262fc8019a875e0ef7247dc70d56`, tree `470daf6e53c9bd426cf7a330aa884cd2a9446536`.
- [Single-node job 150044787176](https://github.com/nazozero/nazo-state/actions/runs/48802012398/job/150044787176), success at **2026-12-11 15:10:23 UTC / 23:10:23 Asia/Shanghai**. The parent workflow concluded failure because its separate cluster performance job failed its A/A gate.
- Baseline product: `5699fc94e7710cb2545d1ae94d2f4383583ff3f3`, tree `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79`.
- Candidate product: `8aa3052c902ba23257fcc59b21bb217742c8c6cc`, tree `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f`, expected parent `5699fc94e7710cb2545d1ae94d2f4383583ff3f3`.
- Original artifact **16535493688**, `session-e-cosine-inplace-study-48802012398-1`: **67,401,501 bytes**, SHA-256 `e8e34a04c829e35c86ff931ab5785e277c948636961a6cd36e13e3a022b73d5c`.

Both products used the same absolute source path. Before/after tracked-file maps, clean status, HEAD and tree were unchanged. The audit checked actual verbose rustc commands and Cargo artifact records for core library, server library and server binary: Rust/Cargo **1.100.0**, host `x86_64-unknown-linux-gnu`, **O3 / LTO off / debug 0 / 128 codegen units / two build jobs**, production mode. This is the declared release profile, not an extrapolation to every release-profile choice.

Core features were exactly `fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`; server features exactly `default,probabilistic,sentinel,timeseries,vector`. Driver source, flags, linked-library identities and ELF hashes matched. The consumed optimized semantic receipt is bound to this exact candidate, the eight core features and all eleven required cosine/selection tests. The [separate optimized semantic job](https://github.com/nazozero/nazo-state/actions/runs/48802012398/job/150042260123) passed 60 Search tests; its full proof is separate evidence, not a new test execution in this packet.

## Preserved protocol and coverage

| Observed stage | Rows or observations | Scope |
|---|---:|---|
| Baseline preflight | 44 rows | 22 cases, two identical aliases, one 1 ms pair |
| Candidate preflight | 44 rows | Same complete case set and aliases |
| Three-primary correctness | 64 frames | Both sources, RESP2/3, Hash/JSON, eight cases |
| A/A | 176 timed rows | 22 cases, four alternating pairs, 5 s per window |
| A/B | 176 timed rows | Same cases/order, four alternating pairs, 5 s per window |

A/A completed before A/B and passed all original throughput/primary-CPU bounds **[0.95, 1.05]**, P99 bounds **[0.85, 1.15]**, and the extra TCP combined-CPU bounds **[0.95, 1.05]**. Four untrimmed paired ratios determine each median. RSS/PSS remained descriptive measurements, not additional gates. All stage names, roles, durations, case ordering, helper hashes and original sixteen helper pins matched the predeclared protocol.

Finite data used signed-unit coordinates at dimensions 16/256. Hash used one point per document; JSON used a leading null and three points. Adjacent inserted documents shared vectors while keys ran in reverse order, exercising sequence/key ties. The ten boundary/control cells cover singleton, empty, L2, IP, changed JSON write/refresh/query, three ordinary KV surfaces, zero singleton and zero-many behavior. The Native update tail verifies all 64 source rows, with write/refresh/source-verification/query counts equal to the measured operations.

The independent local service-plan checker decoded original seed/query RESP bytes rather than importing a generator. It recomputed mismatch counts, JSON minima, insertion sequence and full projected replies using integer arithmetic and exact decimal long division. The independent finite cluster checker recomputed local prefixes, global merging, radius, pagination and full RESP2/RESP3 frames; four nonoverlapping cluster lifetimes and twelve joined process exits were verified. These are finite correctness observations, not a persistence or arbitrary-input proof. Per-query validation executes in the reviewed driver, but individual timed responses are not all archived.

## All twenty-two A/B cells

Ratios below are **candidate / baseline**, each the median of four paired ratios. Higher throughput and lower CPU/P99/PSS indicate the favorable direction within that metric. Native/embedded primary CPU is the measured driver process; TCP primary CPU is the server and total CPU includes the separate client. The complete precision, raw ratios, absolute medians and per-pair records remain in JSON/CSV.

| Case | Throughput | Primary CPU | Total CPU | P99 | Primary PSS | 10k P99 floor |
|---|---:|---:|---:|---:|---:|---|
| cosine-hash-d16-native | 1.037410 | 0.965093 | 0.965093 | 0.929559 | 1.010503 | met |
| cosine-hash-d16-embedded | 1.053096 | 0.948428 | 0.948428 | 0.942867 | 1.012557 | met |
| cosine-hash-d16-tcp | 1.046139 | 0.955097 | 0.956160 | 0.948829 | 1.002325 | **below** |
| cosine-json-d16-native | 1.079391 | 0.925579 | 0.925579 | 0.950179 | 1.030836 | met |
| cosine-json-d16-embedded | 1.091989 | 0.915016 | 0.915016 | 0.906894 | 1.025397 | met |
| cosine-json-d16-tcp | 1.062159 | 0.935504 | 0.945248 | 0.886128 | 1.007439 | met |
| cosine-hash-d256-native | 1.005849 | 0.994674 | 0.994674 | 0.971460 | 0.996763 | **below** |
| cosine-hash-d256-embedded | 1.170554 | 0.854195 | 0.854195 | 1.001263 | 1.011742 | **below** |
| cosine-hash-d256-tcp | 1.167545 | 0.855126 | 0.856016 | 0.861739 | 0.992550 | **below** |
| cosine-json-d256-native | 1.009774 | 0.989799 | 0.989799 | 0.973798 | 1.013830 | **below** |
| cosine-json-d256-embedded | 1.185750 | 0.843231 | 0.843231 | 0.822837 | 1.020132 | **below** |
| cosine-json-d256-tcp | 1.176922 | 0.846455 | 0.848199 | 0.843367 | 1.004863 | **below** |
| cosine-singleton-native | 0.879259 | 1.137447 | 1.137447 | 1.144611 | 1.018235 | met |
| cosine-empty-native | 1.000850 | 1.000162 | 1.000162 | 0.997629 | 1.012473 | met |
| control-l2-native | 0.998426 | 1.001541 | 1.001541 | 0.994737 | 1.008574 | met |
| control-ip-native | 1.003393 | 0.995658 | 0.995658 | 0.999958 | 1.006530 | met |
| control-update-native | 1.021849 | 0.978714 | 0.978714 | 0.988195 | 1.054944 | met |
| plain-kv-native | 1.021942 | 0.978538 | 0.978538 | 0.945274 | 1.015391 | met |
| plain-kv-embedded | 0.997365 | 1.001718 | 1.001718 | 0.999700 | 1.006265 | met |
| plain-kv-tcp | 1.022030 | 0.972467 | 0.969154 | 0.976370 | 0.997544 | met |
| cosine-zero-singleton-native | 1.009547 | 0.990540 | 0.990540 | 0.992726 | 1.031197 | met |
| cosine-zero-many-native | 0.999922 | 1.000000 | 1.000000 | 1.003356 | 1.010002 | **below** |

At dimension 16, finite throughput ratios range **1.0374–1.0920**. At dimension 256, Native gains are **1.00585** (Hash) and **1.00977** (JSON), while embedded/TCP ratios range **1.16755–1.18575**. No correction was applied for the unrelated ordinary-path movements. Hash dimension-256 Native improves throughput/CPU in three of four pairs; the other eleven finite-many cells do so in all four.

### Exact pair directions

Each entry counts the favorable direction out of four pairs. Equality is not counted as improvement; full higher/lower/equal counts are retained in [ab-pair-directions.json](reviews/ab-pair-directions.json). P99 directions in low-sample cells remain descriptive.

| Case | Throughput higher | Primary CPU lower | P99 lower | Primary PSS lower |
|---|---:|---:|---:|---:|
| cosine-hash-d16-native | 4/4 | 4/4 | 4/4 | 0/4 |
| cosine-hash-d16-embedded | 4/4 | 4/4 | 4/4 | 0/4 |
| cosine-hash-d16-tcp | 4/4 | 4/4 | 4/4 | 2/4 |
| cosine-json-d16-native | 4/4 | 4/4 | 4/4 | 0/4 |
| cosine-json-d16-embedded | 4/4 | 4/4 | 4/4 | 1/4 |
| cosine-json-d16-tcp | 4/4 | 4/4 | 4/4 | 1/4 |
| cosine-hash-d256-native | 3/4 | 3/4 | 3/4 | 2/4 |
| cosine-hash-d256-embedded | 4/4 | 4/4 | 2/4 | 0/4 |
| cosine-hash-d256-tcp | 4/4 | 4/4 | 4/4 | 3/4 |
| cosine-json-d256-native | 4/4 | 4/4 | 3/4 | 0/4 |
| cosine-json-d256-embedded | 4/4 | 4/4 | 4/4 | 0/4 |
| cosine-json-d256-tcp | 4/4 | 4/4 | 3/4 | 2/4 |
| cosine-singleton-native | 0/4 | 0/4 | 0/4 | 1/4 |
| cosine-empty-native | 2/4 | 2/4 | 2/4 | 1/4 |
| control-l2-native | 2/4 | 2/4 | 2/4 | 2/4 |
| control-ip-native | 3/4 | 3/4 | 2/4 | 1/4 |
| control-update-native | 4/4 | 4/4 | 3/4 | 1/4 |
| plain-kv-native | 4/4 | 4/4 | 4/4 | 1/4 |
| plain-kv-embedded | 2/4 | 2/4 | 2/4 | 1/4 |
| plain-kv-tcp | 3/4 | 3/4 | 3/4 | 3/4 |
| cosine-zero-singleton-native | 4/4 | 4/4 | 3/4 | 0/4 |
| cosine-zero-many-native | 2/4 | 1/4 | 0/4 | 1/4 |

### Singleton and update absolute values

| Cell / metric | Baseline absolute median | Candidate absolute median |
|---|---:|---:|
| Singleton throughput, ops/s | 300,720.871760 | 264,937.102034 |
| Singleton CPU, ns/op | 3,318.686969 | 3,766.925303 |
| Singleton P99, ns | 3,327 | 3,807 |
| Singleton PSS, KiB | 5,234 | 5,329 |
| Update throughput, ops/s | 5,814.419962 | 5,912.833770 |
| Update CPU, ns/op | 171,963.681119 | 169,112.873399 |
| Update P99, ns | 215,551 | 212,479 |
| Update PSS, KiB | 5,728 | 5,986.5 |

The singleton's four throughput ratios are **0.8830126086, 0.8761368371, 0.8763105549, 0.8822072144**; CPU ratios **1.1324829624, 1.1413703592, 1.1434342942, 1.1335230362**; P99 ratios **1.1340113670, 1.1401389308, 1.6155695822, 1.1490832582**. The large third-pair P99 value is retained. All singleton windows exceed the sample floor, but four pairs still do not establish a universal tail distribution.

The update cell improves throughput and CPU in all four pairs, P99 in three, and PSS in one. Its paired PSS ratio is **1.0549437045**. Absolute medians and median paired ratios are different statistics: dividing the two absolute columns need not reproduce the ratio or its direction in every near-neutral case.

### TCP client-inclusive costs

| TCP case | Server CPU ratio | Client CPU ratio | Combined CPU ratio | Server PSS ratio | Combined PSS ratio |
|---|---:|---:|---:|---:|---:|
| cosine-hash-d16-tcp | 0.955097 | 0.979831 | 0.956160 | 1.002325 | 0.999715 |
| cosine-json-d16-tcp | 0.935504 | 1.113758 | 0.945248 | 1.007439 | 1.003512 |
| cosine-hash-d256-tcp | 0.855126 | 0.891179 | 0.856016 | 0.992550 | 0.993706 |
| cosine-json-d256-tcp | 0.846455 | 0.933821 | 0.848199 | 1.004863 | 1.000772 |
| plain-kv-tcp | 0.972467 | 0.965201 | 0.969154 | 0.997544 | 0.994537 |

No client cost was hidden inside an alternative server-only conclusion. The CSV also retains absolute CPU/PSS values for both roles, including separate client PSS derived per window before taking its median.

## P99 sample limits and attribution controls

Eight A/B cells fail the fixed rule that **every window must have at least 10,000 operations**:

| Cell | Baseline operations per window | Candidate operations per window |
|---|---:|---:|
| cosine-hash-d16-tcp | 9,944–10,232 | 10,344–10,656 |
| cosine-hash-d256-native | 7,376–7,488 | 7,440–7,512 |
| cosine-hash-d256-embedded | 6,032–6,104 | 6,888–7,176 |
| cosine-hash-d256-tcp | 5,480–5,648 | 6,424–6,560 |
| cosine-json-d256-native | 5,152–5,168 | 5,200–5,216 |
| cosine-json-d256-embedded | 4,208–4,248 | 4,976–5,032 |
| cosine-json-d256-tcp | 3,920–4,000 | 4,600–4,728 |
| cosine-zero-many-native | 4,216–4,232 | 4,216–4,232 |

Their histograms and descriptive P99 ratios remain evidence, but this study makes no stable-tail improvement claim for them. Passing the floor is not itself a confidence guarantee. In particular, the large service dimension-256 throughput/CPU gains do not automatically establish a P99 gain; Hash dimension-256 embedded P99 is **1.001263** with mixed pair directions and low counts.

Ordinary Native KV moves by **1.0219416484** throughput, **0.9785383165** CPU and **0.9452736318** P99, favorable in all four pairs, although it does not exercise cosine computation. That observation limits a purely algorithmic attribution, especially for the small Native dimension-256 differences. Embedded KV is **0.9973654934** throughput / **1.0017184336** CPU, with two favorable pairs in each metric. L2 is similarly near neutral with two favorable pairs. Empty and zero-many controls remain mixed; zero-many CPU has two exact-equality pairs, one lower and one higher. None of these control movements is subtracted or discarded.

## Resident memory and binary size

Primary PSS median ratios rise in 19/22 cells and total PSS in 18/22. The complete absolute medians are retained below; each column is independently summarized and is not a substitute for paired ratios.

| Case | Baseline primary PSS, KiB | Candidate primary PSS, KiB | Baseline total PSS, KiB | Candidate total PSS, KiB |
|---|---:|---:|---:|---:|
| cosine-hash-d16-native | 10,813.0 | 10,950.0 | 10,813.0 | 10,950.0 |
| cosine-hash-d16-embedded | 23,884.5 | 24,202.5 | 23,884.5 | 24,202.5 |
| cosine-hash-d16-tcp | 25,230.0 | 25,289.0 | 30,616.5 | 30,608.0 |
| cosine-json-d16-native | 7,555.5 | 7,782.5 | 7,555.5 | 7,782.5 |
| cosine-json-d16-embedded | 19,482.5 | 20,048.5 | 19,482.5 | 20,048.5 |
| cosine-json-d16-tcp | 22,003.0 | 22,166.5 | 26,198.0 | 26,290.0 |
| cosine-hash-d256-native | 10,643.5 | 10,641.0 | 10,643.5 | 10,641.0 |
| cosine-hash-d256-embedded | 23,426.5 | 23,602.0 | 23,426.5 | 23,602.0 |
| cosine-hash-d256-tcp | 24,687.0 | 24,589.0 | 30,107.5 | 29,983.5 |
| cosine-json-d256-native | 12,700.5 | 12,860.5 | 12,700.5 | 12,860.5 |
| cosine-json-d256-embedded | 22,751.0 | 23,260.0 | 22,751.0 | 23,260.0 |
| cosine-json-d256-tcp | 24,208.5 | 24,334.5 | 29,435.5 | 29,410.5 |
| cosine-singleton-native | 5,234.0 | 5,329.0 | 5,234.0 | 5,329.0 |
| cosine-empty-native | 5,078.0 | 5,170.5 | 5,078.0 | 5,170.5 |
| control-l2-native | 10,602.5 | 10,691.0 | 10,602.5 | 10,691.0 |
| control-ip-native | 10,551.0 | 10,635.0 | 10,551.0 | 10,635.0 |
| control-update-native | 5,728.0 | 5,986.5 | 5,728.0 | 5,986.5 |
| plain-kv-native | 5,098.5 | 5,176.5 | 5,098.5 | 5,176.5 |
| plain-kv-embedded | 9,871.0 | 9,908.5 | 9,871.0 | 9,908.5 |
| plain-kv-tcp | 12,446.5 | 11,538.0 | 16,067.5 | 15,212.0 |
| cosine-zero-singleton-native | 5,267.0 | 5,431.0 | 5,267.0 | 5,431.0 |
| cosine-zero-many-native | 10,628.0 | 10,656.5 | 10,628.0 | 10,656.5 |

PSS/RSS were sampled from complete processes after measurement and before teardown. They include runtime, fixture/driver and code-page costs; they are not peak memory or intrinsic index storage. The representation change does not justify replacing these observations with an assumed memory saving. Static ELF bytes are a different measure: Native driver **15,906,608 → 15,906,888**, server **75,779,784 → 75,780,064**, service driver **66,871,128 → 66,871,472**. All six original bodies were streamed for CRC/SHA/length verification without extraction or execution.

## Preservation, recovery and offline verification

The original artifact has **1,152 members / 336,296,281 uncompressed bytes**. `members-nonelf.zip` preserves all **1,146 non-ELF members / 19,180,337 bytes** byte for byte. It is a **new ZIP container**, **3,259,444 bytes**, SHA-256 `bc7d4636e9bf42f1d9ece3817b9f700e2d15ec5afd20dc3f94578e7393e0f5a6`. The original container and six ELF bodies (**317,115,944 bytes**) are excluded; their complete original hash/size/CRC receipts remain explicit evidence. All source maps, Cargo JSON, compiler stderr, commands, plans, histograms, process snapshots, stdout/stderr, correctness observations and summaries are preserved.

A temporary executor replacement occurred while the workflow ran. Previously completed evidence was already durable and was restored from canonical E commit `f1fbfb28` (tree `a0f951d3`). The current artifact was downloaded once after recovery. Original independent reviewer files were recovered from published evidence, adapted copies were restored to their exact pre-recovery SHA values before reading new results, and originals plus diffs are retained. No product build, workload, study rerun or result-driven protocol change occurred during this review.

Run from any working directory with Python 3.11 or newer:

```sh
python3 /path/to/this/package/verify.py --output /tmp/e158-inplace-single-verification.json
```

The offline verifier checks package and GitHub receipts, streams all 1,146 retained members, binds six absent ELF identities to prior full-stream receipts, recalculates all 440 rows and 44 summaries, and independently reconstructs the 64 cluster frames plus 32 local service responses. Its full numeric/build/model reports must equal the original independent reports. The numeric observation function, complete build loop, complete stage/statistics loop and independent helper bytes are unchanged in the portable adapter; the diff and AST proof identify only member I/O and explicit scope-label changes. It reports **zero excluded ELF bodies rehashed offline** and **no original ZIP container rehash**. It executes no archived harness or product and makes no network request. `portable-validation.json` records the single required successful portable check before handoff.

The CSV is a newly derived table with explicit LF line endings; original member bytes were not normalized. Raw API responses and a lossless compressed job log are included. This completed packet can be reviewed without an old scratch path, executable bodies or the live GitHub artifact.

## Remaining boundaries and related evidence

These are fixed Memory-mode fixtures, one validating client per surface and four pairs per case. They do not establish persistent recovery performance, concurrent-client saturation, a universal vector distribution, graph-search performance, all precisions' performance, or independent native Vector-module speedups. No new candidate performance conclusion is available for cross-node queries: [the separate cluster job](https://github.com/nazozero/nazo-state/actions/runs/48802012398/job/150044787012) closed with its original A/A rejection, preserved in `cosine-inplace-cluster-v1`.

Earlier records remain separate: [scalar source-pair run 48795292195](https://github.com/nazozero/nazo-state/actions/runs/48795292195), [ordinary capability run 48793310835](https://github.com/nazozero/nazo-state/actions/runs/48793310835), [Box A/A failure 48771722935](https://github.com/nazozero/nazo-state/actions/runs/48771722935), and [continuation 48771503867](https://github.com/nazozero/nazo-state/actions/runs/48771503867). Their negative controls and failed gates are not overwritten by these positive cells. The current study is closed without a universal adoption recommendation or a follow-on experiment.
