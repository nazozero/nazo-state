# Benchmark results

The native Rust state engine improves several write and mixed workloads, but
**does not yet outperform both Kevy and Valkey across all important metrics**.
Ordinary dynamic reads and some synchronous persistence results remain weaker.

## Method

Historical measurement revision: `41c99b45d80a5611ce38c6999885c15463cc3c12`,
harness v3, Rust 1.100.1, Intel Xeon Platinum 8573C virtual host, Debian 13,
Linux 6.18.57, 9.7 GiB RAM, ext4 workspace. Release thin LTO, one codegen unit,
default CPU target. Eight logical CPUs (0–7) for the whole process tree.
Kevy Embedded 7.0.0 uses borrowed `get_with`; Valkey 9.2.1 runs over loopback
TCP with client/server CPU and memory counted. Native keys are 16 bytes and
ordinary values are owned dynamic 64-byte payloads. Native integer and
fixed-array layouts are separately identified.

735 validated measurements (245 cases, three rounds), plus 30 longer
confirmation measurements. Main runs: 0.5 s warm-up, 2 s measurement
(5 s for durability), 65,536 keys and 1,024 shards unless stated. Reported
Pxx are medians of per-run sampled quantiles, not pooled distributions;
ranges are observed minima/maxima. Native memory samples 1/64; durable
and Valkey samples every operation. CPU is total process CPU/op; peak PSS
includes the harness. Closed-loop service times exclude arrival scheduling.
No weaker hashing or unsynced acknowledgements are used. See
[reproduction commands](../benchmarks/README.md). Only essential aggregate
data are committed; raw JSONL, CSV, repeated measurements, plots and profiling
archives are omitted. These measurements precede the pre-merge lock-lifetime
correction; they are not a new benchmark of the final commit.

## Ordinary memory operations

Eight workers, uniform keys, 1,024 shards in both embedded engines. M/s =
million logical operations per second; a churn operation is a GETDEL + TTL
SET pair, and NX counts attempts (only winners release the claim).

| Workload | Nazo M/s | Kevy M/s | Nazo / Kevy | Valkey TCP, depth 1 M/s |
| --- | ---: | ---: | ---: | ---: |
| Read hit | 22.881 | 28.266 | 0.81× | 0.1056 |
| 50/50 read/write | 14.914 | 12.704 | 1.17× | 0.1126 |
| Owned overwrite | 9.134 | 10.284 | 0.89× | 0.0905 |
| Live TTL read | 20.574 | 25.155 | 0.82× | 0.1137 |
| GETDEL + TTL SET pair | 8.917 | 2.083 | 4.28× | 0.0526 |
| NX attempt + release if won | 9.500 | 10.217 | 0.93× | 0.0567 |
| Native integer increment | 19.752 | 6.784 | 2.91× | 0.1171 |

| Workload | Engine | P95 µs | P99 µs | P99.9 µs | CPU ns/op | Peak PSS MiB | Minimum samples/run |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Read hit | nazo | 0.444 | 0.491 | 0.997 | 347 | 16.60 | 544,081 |
| Read hit | kevy | 0.367 | 0.416 | 0.636 | 282 | 19.83 | 876,267 |
| 50/50 read/write | nazo | 0.749 | 0.916 | 25.663 | 502 | 17.07 | 172,028 |
| 50/50 read/write | kevy | 1.010 | 1.314 | 31.311 | 576 | 20.04 | 106,547 |
| Owned overwrite | nazo | 0.697 | 0.854 | 27.231 | 614 | 17.20 | 161,606 |
| Owned overwrite | kevy | 0.979 | 1.228 | 33.503 | 695 | 20.04 | 257,467 |
| Live TTL read | nazo | 0.476 | 0.524 | 3.109 | 382 | 16.70 | 621,147 |
| Live TTL read | kevy | 0.428 | 0.478 | 0.704 | 316 | 20.41 | 724,282 |
| GETDEL + TTL SET pair | nazo | 1.109 | 1.407 | 31.647 | 826 | 20.60 | 264,081 |
| GETDEL + TTL SET pair | kevy | 3.479 | 38.687 | 392.959 | 2889 | 44.75 | 42,634 |
| NX attempt + release if won | nazo | 0.946 | 1.195 | 25.087 | 679 | 12.25 | 289,195 |
| NX attempt + release if won | kevy | 0.923 | 1.273 | 31.839 | 673 | 7.12 | 304,734 |
| Native integer increment | nazo | 0.584 | 0.763 | 20.175 | 358 | 9.99 | 246,218 |
| Native integer increment | kevy | 0.722 | 0.915 | 27.391 | 625 | 15.24 | 176,405 |

The one-worker read scaling to eight workers was 4.09× Nazo / 4.66× Kevy.
One-worker write was 5.508 / 3.810 M/s; increment 8.977 / 4.647 M/s.
Short-TTL churn live-return proportions differ (93.08% / 47.33% / 1.65%
for Nazo/Kevy/Valkey); equal TTL is not equal hit rate.

### Longer confirmation

Five rounds of ten seconds after one second warm-up, same ordinary
eight-worker dynamic workload, interleaved engines.

| Workload | Nazo M/s [range] | Kevy M/s [range] | Ratio of medians | Nazo / Kevy P99 µs | Nazo / Kevy P99.9 µs | Nazo / Kevy CPU ns/op |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mixed50 | 14.501 [12.964–14.762] | 12.333 [11.969–12.480] | 1.18× | 0.909 / 1.307 | 24.479 / 30.479 | 511 / 597 |
| write | 15.272 [14.609–15.575] | 10.468 [9.597–10.616] | 1.46× | 0.829 / 1.229 | 23.983 / 37.439 | 487 / 692 |
| incr | 20.143 [18.598–20.938] | 15.737 [14.936–16.203] | 1.28× | 0.750 / 0.894 | 17.663 / 26.095 | 353 / 462 |

The shorter write median favored Kevy; the longer study reverses it.
The original increment advantage (2.91×) shrinks to 1.28×. The precise
cause of the observed cross-round variance was not established.

## Layout, tuning and larger states

Native fixed 64-byte values use the existing generic API, not a separate
engine and not a substitute for variable-length reads.

| Workers | Workload | Nazo array M/s | Kevy M/s | Nazo / Kevy | Nazo / Kevy P99 µs |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | read | 8.723 | 6.827 | 1.28× | 0.227 / 0.352 |
| 1 | mixed50 | 7.962 | 4.972 | 1.60× | 0.248 / 0.466 |
| 1 | write | 8.258 | 3.918 | 2.11× | 0.234 / 0.463 |
| 8 | read | 28.423 | 28.503 | 1.00× | 0.417 / 0.416 |
| 8 | mixed50 | 17.651 | 13.023 | 1.36× | 0.992 / 1.309 |
| 8 | write | 18.955 | 11.104 | 1.71× | 0.768 / 1.212 |

Read tuning: Nazo 256 shards, Kevy 64 shards.

| Workers | Nazo Vec M reads/s | Kevy M reads/s | Nazo / Kevy P99 µs |
| ---: | ---: | ---: | ---: |
| 1 | 5.973 | 8.102 | 0.302 / 0.283 |
| 8 | 23.424 | 31.222 | 0.592 / 0.492 |

At eight workers, tuned ordinary-read CPU cost was 341 / 253 ns/op.
Successful-path two-key transactions (Kevy tuned single shard, Nazo
affected-shard transactions; sampling frequency differs, so not an isolated
algorithmic speed ratio; cross-shard durable failure equivalence unproven):

| Workers | Nazo, 1,024 shards, M transactions/s | Kevy, 1 shard, M transactions/s | Ratio of medians |
| ---: | ---: | ---: | ---: |
| 1 | 4.168 [4.123–4.376] | 1.103 [1.069–1.134] | 3.78× |
| 8 | 9.796 [8.054–10.623] | 0.418 [0.392–0.442] | 23.45× |

1,048,576 keys × 256-byte dynamic values, eight workers; pairs are Nazo/Kevy.

| Workload | M operations/s | Ratio of throughput medians | P99 µs | P99.9 µs | CPU ns/op |
| --- | ---: | ---: | ---: | ---: | ---: |
| read | 10.204 / 9.128 | 1.12× | 1.097 / 1.460 | 27.599 / 34.687 | 782 / 873 |
| mixed50 | 9.670 / 5.656 | 1.71× | 1.140 / 2.171 | 29.327 / 65.727 | 764 / 1271 |
| write | 10.021 / 4.778 | 2.10× | 1.104 / 2.385 | 30.671 / 66.879 | 750 / 1576 |

Large-state peak PSS for Nazo was 422.6–423.0 MiB versus 409.7–411.9 MiB
for Valkey including TCP client and server. Oversubscribed 32-worker
mixed50 on eight CPUs: 12.792 / 11.059 M/s, P99 0.956 / 1.341 µs, but
P99.9 703.999 / 602.623 µs. Single-hot-key mixed CPU: 2115 / 1603 ns/op.

## Valkey and paced arrivals

Best measured pipeline (depth 128, one I/O thread, eight clients):

| Operation | M commands/s, median [range] | Batch P95 ms | Batch P99 ms | Batch P99.9 ms | CPU ns/command | Peak PSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| read | 1.3107 [1.1885–1.4197] | 1.180 | 1.560 | 2.906 | 1098 | 17.83 |
| write | 1.0746 [1.0018–1.1217] | 1.323 | 1.760 | 3.351 | 1292 | 17.93 |

Pipeline percentiles are whole-batch completion times. The depth-one TCP
baseline measures deployment overhead, not an equivalent in-process
hash-table algorithm. At 1M offered mixed operations/s, both embedded engines
issued all scheduled arrivals; Nazo/Kevy scheduled-arrival P99 was
2.279 / 2.331 ms, despite service P99 0.971 / 1.369 µs. Valkey depth one
completed 110,129/s, with 88.9868% unissued. Bounded-worker pacing is not an
unbounded open-loop queue.

## Synchronous persistence

1,024 keys. Nazo waits for synced WAL publication; Kevy uses
`AppendFsync::Always`, Valkey `appendfsync always`.

| Workload | Workers | Nazo logical ops/s [range] | Kevy logical ops/s [range] | Valkey logical ops/s [range] |
| --- | ---: | ---: | ---: | ---: |
| write | 1 | 1,228.9 [1,113.5–1,378.0] | 1,325.9 [990.5–1,728.5] | 936.5 [823.2–1,171.4] |
| write | 8 | 5,172.6 [4,409.1–6,109.7] | 5,789.0 [4,078.8–6,028.1] | 2,969.3 [2,292.1–3,561.7] |
| churn | 1 | 738.0 [544.0–749.2] | 636.6 [583.0–671.1] | 1,061.3 [707.8–1,131.9] |
| churn | 8 | 2,169.4 [2,056.0–2,936.2] | 1,906.7 [1,835.7–2,060.2] | 1,527.7 [1,421.2–2,452.6] |
| incr | 1 | 1,305.2 [1,017.0–1,569.9] | 1,277.5 [1,129.9–1,477.3] | 1,031.8 [799.8–1,262.4] |
| incr | 8 | 4,514.0 [4,307.6–6,071.5] | 5,559.0 [5,508.9–6,063.4] | 3,268.6 [2,225.4–3,933.7] |

Eight-worker latency and resources:

| Workload | Engine | P95 ms | P99 ms | P99.9 ms | CPU µs/op | Peak PSS MiB | Minimum samples/run |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| write | nazo | 3.195 | 5.386 | 11.772 | 59.864 | 3.93 | 22,050 |
| write | kevy | 2.304 | 3.762 | 6.029 | 84.275 | 10.33 | 20,420 |
| write | valkey | 3.863 | 7.877 | 17.203 | 766.251 | 11.09 | 11,464 |
| churn | nazo | 7.700 | 10.822 | 16.343 | 113.312 | 4.09 | 10,285 |
| churn | kevy | 7.504 | 10.813 | 18.858 | 212.878 | 10.65 | 9,183 |
| churn | valkey | 9.773 | 14.574 | 22.413 | 1888.148 | 11.33 | 7,110 |
| incr | nazo | 3.946 | 5.202 | 8.360 | 51.970 | 3.94 | 21,551 |
| incr | kevy | 2.396 | 3.830 | 7.545 | 88.489 | 10.34 | 27,549 |
| incr | valkey | 3.439 | 4.956 | 10.961 | 663.820 | 11.00 | 11,139 |

Small durable sample counts limit extreme-tail precision. In a separate
36-measurement paired A/B (three rounds, 3 s measured, 0.5 s warm-up,
same 1,024 keys/shards, eight CPU budget), caller-driven group commit
improved Nazo's own serial sync throughput:

| Workload, eight workers | Serial ops/s | Group ops/s | P99 serial / group ms |
| --- | ---: | ---: | ---: |
| write | 1326.8 | 5208.6 | 170.656 / 4.678 |
| churn | 715.2 | 2966.2 | 284.951 / 6.889 |
| increment | 1277.2 | 5893.2 | 176.423 / 3.838 |

These are internal A/B results, not cross-engine wins. A source-only copy of
the serial baseline is retained for the reproduction script; no per-run
data is committed.

## CPU profiles and stability

Six actual independent CI read/write/churn callchain recordings obtained
6,992 valid samples, zero reported lost samples. Nazo read samples included
shared-lock acquisition, lookup and payload inspection; overwrite samples
included `Store::mutate` (67.54%) and `cfree` (19.03%). These on-CPU
samples include setup/warm-up and overlapping inline context; they are not
wall-latency fractions or causal attribution across hosts. Profiling can be
rerun using the [workflow](../.github/workflows/profile.yml).

Local five-minute retained-instance churn (ten 30-second windows, worker
and maintenance threads restart between windows), eight workers, 20 ms TTL,
100 ms maintenance. All 30 windows had zero operation errors.

| Engine | Completed churn pairs | Measured seconds | Observed span, seconds | Window peak PSS first → last, MiB | Window peak PSS range, MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| nazo | 2,879,816,832 | 300.006723 | 301.041267 | 22.145 → 23.672 | 22.145–23.672 |
| kevy | 587,819,776 | 300.009114 | 301.154482 | 48.602 → 58.391 | 48.602–71.195 |
| valkey | 14,343,795 | 300.012474 | 301.057652 | 16.794 → 11.935 | 11.892–16.794 |

Local 60 s checkpoint observation: 11 checkpoints, 336,217 acknowledged
increments exactly recovered over 1,024 keys, checkpoint duration min/median/max
4.477/9.402/15.954 ms. Independent [30-minute CI observations](https://github.com/nazozero/nazo-state/actions/runs/46158723643)
passed for all four jobs; 33,907,365 acknowledged increments recovered exactly
over 1,024 keys, 359 checkpoints, min/median/max 2.518/3.979/688.089 ms.
Checkpoint pauses the whole store. CI storage differs from the local
comparison; rates are not pooled. Finite memory traces, clean reopen and
SIGKILL do not prove absence of leaks or physical power-loss durability.

## Research conclusions and corrections

- [Concurrent structure experiments](concurrency-research.md): a supported
  Papaya portable barrier configuration materially improved initial mutation
  results. Lock-free maps still need missing-key and transaction coordination.
- [Read-path experiments](../experiments/read-paths.md): prepared query reuse
  improved 8-worker reads from 25.634 to 39.357 M/s, but the 65,536 handles
  take 1.5 MiB and 0.568 ms median setup. Alignment and extra sharding did
  not establish a robust universal read advantage.
- [Native value layout](../experiments/native-inline.md): fixed arrays avoid
  payload allocation; not all tail quantiles improved.
- [Expiry experiment](expiry-experiment.md): 54 runs/1,782 oracle comparisons;
  sparse single-shard expiry was 10.46× slower than a bounded heap. The
  simple scan remains appropriate for the tested small, renewal-heavy shards.
- V1's adjacent random streams and V2's missing Kevy expiry-event consumer
  were corrected before the v3 study; invalidated timing rows are not retained
  or used for ranking. [Kevy source audit](kevy-expiry-notifications.md).
  The interrupted first confirmation was excluded; all 30 completed rerun
  measurements passed. Only key findings survive the repository cleanup.

Remaining priorities are ordinary reads, synchronous durability throughput
and tails, hot-key contention, sparse expiry, checkpoint pauses, and broader
storage-fault and long-duration validation. See [semantics](semantics.md),
[design](design.md), [implementation review](review.md) and
[persistence review](persistence-review.md).
