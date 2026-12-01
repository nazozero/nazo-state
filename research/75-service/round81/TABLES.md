# Round 81 / final paired results

All medians are across three balanced pairs. Ratios are medians of within-pair candidate/baseline ratios, with min/max and candidate win count. Values below are deployed TCP/RESP service measurements, not engine-only costs. No unmeasured cache or scheduler explanation is asserted.

## Fixed work, Pipeline64

Each process completes 100,352 validated writes; A uses one connection / same-key INCR, B four independent SET64B connections. Latency is common batch send to each decoded response, including FIFO and storage.

| Site / arm | Total op/s | Server / total CPU us/op | Server CPU cores | Server / total RSS KiB | Server / total PSS KiB | P95 / P99 / P99.9 ms | Error / refused |
|---|---:|---:|---:|---:|---:|---:|---:|
| A baseline | 654.6 | 38.82 / 63.41 | 0.0254 | 3768 / 30912 | 2083 / 20297 | 98.633 / 128.779 / 260.522 | 0 / 0 |
| A candidate | 611.4 | 41.27 / 67.03 | 0.0252 | 2736 / 29232 | 1015 / 18609 | 107.249 / 145.363 / 329.215 | 0 / 0 |
| B baseline | 817.8 | 32.00 / 57.37 | 0.0262 | 6892 / 33760 | 5210 / 22724 | 303.790 / 337.901 / 379.909 | 0 / 0 |
| B candidate | 798.3 | 35.32 / 60.05 | 0.0279 | 2816 / 29104 | 1098 / 17940 | 311.816 / 352.494 / 448.930 | 0 / 0 |

| Site | Throughput ratio; wins | Server CPU ratio; wins | Total CPU ratio; wins | Response P99.9 ratio; wins |
|---|---:|---:|---:|---:|
| A | 0.969 [0.891, 0.984]; 0/3 | 1.061 [1.060, 1.100]; 0/3 | 1.059 [1.037, 1.099]; 0/3 | 0.996 [0.912, 1.264]; 2/3 |
| B | 0.975 [0.943, 1.010]; 1/3 | 1.104 [1.078, 1.137]; 0/3 | 1.044 [1.039, 1.098]; 0/3 | 1.177 [0.977, 3.198]; 1/3 |

## Open cold GET with Sync SET writer

Each process offers 120,000 GETs independently over 24 seconds (5,000/s), with client FIFO cap 128; concurrent writer uses Pipeline64. Total throughput/CPU denominator includes actual completed GET + SET; this is fixed offered read load, not identical total completed workload. No maximum-throughput claim.

| Site / arm | Total op/s | Server / total CPU us/op | Server CPU cores | Server / total RSS KiB | Server / total PSS KiB | P95 / P99 / P99.9 ms | Error / refused |
|---|---:|---:|---:|---:|---:|---:|---:|
| A baseline | 5588.1 | 5.05 / 16.19 | 0.0282 | 3328 / 93880 | 1599 / 60556 | 4.332 / 7.350 / 44.556 | 0 / 529 |
| A candidate | 5632.0 | 9.15 / 26.03 | 0.0515 | 2840 / 91280 | 1107 / 62060 | 0.011 / 0.035 / 1.839 | 0 / 0 |
| B baseline | 5730.4 | 5.02 / 17.51 | 0.0287 | 3380 / 92984 | 1690 / 60169 | 3.419 / 8.055 / 14.017 | 0 / 0 |
| B candidate | 5742.3 | 9.45 / 27.01 | 0.0543 | 2776 / 90456 | 1098 / 62155 | 0.019 / 0.135 / 2.067 | 0 / 0 |

| Site | Throughput ratio; wins | Server CPU ratio; wins | Total CPU ratio; wins | Response P99.9 ratio; wins |
|---|---:|---:|---:|---:|
| A | 1.007 [0.994, 1.015]; 2/3 | 1.804 [1.779, 1.879]; 0/3 | 1.608 [1.487, 1.622]; 0/3 | 0.039 [0.031, 0.065]; 3/3 |
| B | 1.002 [0.991, 1.012]; 2/3 | 1.886 [1.770, 2.090]; 0/3 | 1.623 [1.495, 1.685]; 0/3 | 0.147 [0.111, 0.186]; 3/3 |

| Site / arm | Writer completed (median) | Generator P95 / P99 / P99.9 ms | Schedule-to-response P95 / P99 / P99.9 ms | Max sampled server TCP rx / tx bytes |
|---|---:|---:|---:|---:|
| A baseline | 15744 | 0.062 / 1.882 / 6.803 | 4.617 / 8.023 / 44.616 | 825 / 4544 |
| A candidate | 16960 | 0.063 / 1.209 / 6.413 | 0.075 / 1.340 / 6.553 | 0 / 76 |
| B baseline | 19200 | 0.089 / 6.504 / 13.612 | 4.201 / 11.027 / 21.900 | 125 / 1425 |
| B candidate | 19520 | 0.088 / 6.154 / 12.076 | 0.121 / 6.343 / 12.242 | 0 / 96 |

TCP begins at actual send; schedule-to-response also includes load-generator lateness. Both include protocol, reactor scheduling, queueing and engine work. Quantiles cannot be subtracted to obtain engine-only cost. Baseline A refused 529/360,000 offers; candidate A refused zero. All other final open rows refused zero. All final latency rows have at least 100,000 completed samples. Client CPU includes the controller/sampler and writer, but its substantial Python/protocol cost prevents attributing all total-CPU delta to the engine.


## Memory and full lifecycle supplements

Memory uses 1,048,576 validated GETs/process, Pipeline64, no per-operation clock. Both ELF files start one service thread. Three pairs are a limited regression screen, not proof of all native or Memory workloads.

| Arm | Memory op/s | Server / total CPU us/op | Server RSS / PSS KiB | Full lifecycle server / total CPU us/write |
|---|---:|---:|---:|---:|
| baseline | 1865484 | 0.125 / 0.581 | 3564 / 1895 | 38.62 / 61.96 |
| candidate | 1900116 | 0.121 / 0.570 | 3600 / 1931 | 41.81 / 66.67 |

Memory paired throughput: 1.019 [0.962, 1.048]; 2/3; server CPU: 0.965 [0.941, 1.027]; 2/3; total CPU: 0.981 [0.955, 1.041]; 2/3.
Full lifecycle paired server CPU: 1.054 [0.988, 1.087]; 1/3; total CPU: 1.021 [0.937, 1.106]; 1/3.
Lifecycle uses 4,096 INCR per process and includes directory/WAL creation, startup, setup, validation, teardown and child CPU through wait; excludes TCP TIME_WAIT wall duration. Steady tables explicitly exclude this lifecycle envelope.

## Software cost controls

Interposed real syscalls and /proc context switches are diagnostic processes, separate from ranking. Counts include setup/final validation within the service context. They are evidence of added work, not an exact CPU-time attribution or hardware cache measurement.

| Arm | Median writer commands | read + recv | write + send | epoll wait | epoll add / mod / del | voluntary / involuntary switches |
|---|---:|---:|---:|---:|---:|---:|
| baseline | 3392 | 1790 | 11911 | 3440 | 4 / 0 / 0 | 10647 / 40 |
| candidate | 3520 | 28333 | 38836 | 28235 | 60 / 0 / 56 | 41600 / 2429 |
Same-ELF one-shot: 4,096 correct sequential GETs, epoll MOD = 4096.
Same-ELF level: 4,096 correct sequential GETs, epoll MOD = 0.

The accepted local refinement removes per-response one-shot rearming. The remaining design still performs a bounded lane handoff/completion and eventfd notification for every durable command, without reducing sync count or journal work. Its measured CPU penalty is not evidence that sync-before-publish itself necessarily requires this overhead.

## Correctness and sync count


- A: 4 sync-count processes, each 1,024 commands / 1,024 real synchronizations; 12 held-sync controls retained.
- B: 4 sync-count processes, each 1,024 commands / 1,024 real synchronizations; 12 held-sync controls retained.
- Final A semantic/client/bounds panel and six focused error/recovery/regression panels passed; final B 11 admission/error-isolation controls passed.
- Test/check outcomes are retained in CHECKS.md. Source receipts record every compiler input and actual single-CPU thread affinities.
- Initial one-shot screen is retained separately with prototype patch; it used 100 ms kernel queue sampling, so it is not pooled into final 1 s queue-sampling comparisons.
- All server memory figures are sampled process RSS/PSS; client totals include writer/controller. Sampled TCP payload is separate and is not complete kernel socket memory.
- No new one-hour endurance, physical power-loss, direct engine nanosecond breakdown, or broad competitor performance claim is made.
