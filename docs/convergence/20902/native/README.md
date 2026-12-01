# Native Memory cost controls for the combined #81 candidate

Baseline `ce9613752e4dcde5eaca050302e612e53300a7e2`, candidate
`89df60b57653f0ac139e5770e752e524cf85a49d`. These are separate, fresh builds
of the unchanged native driver from
[`bbdb8121:research/cli-pipe/admission/ordinary_cost.rs`](https://github.com/nazozero/nazo-state/blob/bbdb8121e89a28ead95422bfda134c0030f6f1a7/research/cli-pipe/admission/ordinary_cost.rs).
Its Git blob is `7b93437e20b8370c8233ebb6f5d03d0e3b917359` and its SHA-256 is
`e415f99c3fabf3be7447dedacc452445a31a707df5572d9a755f8d889ae90880`.
The driver was put in a scratch source checkout as an example. The release
profile and root lockfile of each pinned commit were used with the persistence
feature. All measured calls are to the in-memory Store. The health-check
failure path and the durable I/O path have separate correctness coverage.
There is no unrelated benchmark code in the production candidates.

Six adjacent pairs per operation ran baseline first in odd repetitions and
candidate first in even repetitions. Each arm and operation starts a
fresh process with an independently randomized hash table, 16 shards, and
1,024 prefilled keys. One worker is pinned to guest CPU 0 in this run. There is
no extra warm-up, per-operation sampling, network traffic or background thread.
Each process completes 25,000,000 scalar GET hits or 25,000,000 overwrites via
Store::update, or 5,000,000 two-key transactions via the static native
Store::transaction. Both mutable workloads execute user callbacks. The
unmodified driver verifies its aggregate state checksum after the timer.

Each raw row records the actual N, whole-loop wall and process CPU nanoseconds,
and final checksum. Report throughput = N/wall and CPU/op = CPU/N. Each pair uses
candidate divided by baseline. The summary is the median of the six paired ratios.
The frozen regression review boundaries are throughput below 0.95 or CPU/op
above 1.05 at the paired median. Retain all repetitions, particularly adverse
individual ratios. This bounded throughput/CPU panel does not record native
latency quantiles or memory usage. Timed work runs under the shared repository
experiment lock, serially with the timed wire panel. The guest exposes CPU
affinity. Physical exclusivity and host scheduling coverage are unknown.

## Reproduction

From a repository containing both commits and the pinned #79 driver, with the
locked Rust dependencies and toolchain installed:

```sh
run_dir=$(mktemp -d)
git show bbdb8121e89a28ead95422bfda134c0030f6f1a7:research/cli-pipe/admission/ordinary_cost.rs > "$run_dir/ordinary_cost.rs"
python3 native209.py build --repo "$PWD" --driver "$run_dir/ordinary_cost.rs" --directory "$run_dir"
python3 native209.py measure --cpu 0 --directory "$run_dir"
```

Choose an allowed guest CPU for a different host. Executable hashes identify
these specific builds. Fresh source staging paths can affect debug information.

## Observed results

All 36 independent processes completed. Each arm executed 330,000,000 operations across three workloads. All recorded counts and checksums matched. Each cell lists throughput ratio followed by process CPU/op ratio, candidate divided by baseline. Bold marks an individual pair outside a median review boundary.

| Round | Arm order | Scalar GET | Update | Two-key transaction |
|---|---|---:|---:|---:|
| 1 | baseline → candidate | 1.3825 / 0.7234 | 1.0322 / 0.9689 | 0.9750 / 1.0106 |
| 2 | candidate → baseline | 1.1473 / 0.8716 | 1.0059 / 0.9940 | 1.0075 / 0.9926 |
| 3 | baseline → candidate | 0.9796 / 1.0216 | **0.8885 / 1.1254** | 0.9846 / 1.0156 |
| 4 | candidate → baseline | 1.0800 / 0.9259 | **0.6972 / 1.4343** | 0.9577 / 1.0442 |
| 5 | baseline → candidate | **0.9428 / 1.0606** | 1.1387 / 0.8784 | **0.9231 / 1.0832** |
| 6 | candidate → baseline | 0.9951 / 1.0050 | 1.0222 / 0.9777 | 0.9888 / 1.0106 |
| **Paired median** |  | 1.0376 / 0.9654 | 1.0140 / 0.9858 | 0.9798 / 1.0131 |

GET round 5, update rounds 3 and 4, and two-key transaction round 5 crossed the individual 5% marker in both measures. GET rounds 3 and 6 and two-key transaction rounds 1, 3, 4 and 6 also moved adversely within the marker. All six paired medians stayed within the review boundaries. Two-key transaction was slower in five of six pairs.

Update round 4 had the largest adverse movement. The candidate ran first, completing the 25,000,000 updates in 479,548,785 ns wall and 479,527,017 ns process CPU (19.1811 ns CPU/op). The baseline then completed them in 334,336,980 ns wall and 334,328,107 ns process CPU (13.3731 ns CPU/op). Both final checksums were 25,523,776. The excess was also present in process CPU time. The receipts contain no hardware counters, CPU-frequency samples, allocator or hash-seed trace, or host scheduling data to identify the cause. This round contributes in full to both paired medians.

The native checksum, process clock and throughput sentinel ran on an AMD EPYC 9V74 guest, Linux 6.18.64 x86_64, with available guest CPUs 0–8. Each measurement used CPU 0.
