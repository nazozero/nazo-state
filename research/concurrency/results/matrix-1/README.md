# Matrix 1: initial mechanism screening

Source checkpoint: `76764af88a0266097c6f69be996580025c3b6fdf`. See [environment.json](environment.json) for exact source/binary hashes, hardware and Rust 1.100.0 details.

All 216 processes completed and passed their pair-equality and final lost-update checks. Values below are millions of operations/second: median [minimum, maximum] of three runs. These are 750 ms closed-loop samples following 200 ms warmup, not a stable production capacity result.

**Review decision:** preserve these results, but do not promote huge hot-pair ratios as general algorithm superiority. Some contended runs vary by tens of times; the two-cell control takes two locks while the workload always addresses fixed pairs. A second matrix adds one-lock-per-pair Mutex/RwLock controls and a separate 63-bit generation candidate, with 2 s measurement windows.

## Equal-cell mechanism comparison

Both columns use 64 bytes/cell and direct cell indices. The packed candidate is SC; AR was rejected before this run.

### 1 workers

| Workload | Packed SC | Per-cell RwLock |
|---|---:|---:|
| point-hot-read | 239.160 [186.076, 282.029] | 39.907 [32.114, 41.312] |
| pair-hot-read | 81.293 [28.862, 117.298] | 26.310 [24.032, 29.562] |
| pair-uniform-read | 136.316 [109.094, 152.894] | 26.848 [22.986, 27.764] |
| pair-hot-95r | 83.678 [78.056, 140.671] | 25.268 [18.061, 26.259] |
| pair-hot-50r | 35.684 [9.860, 49.439] | 27.623 [17.782, 29.232] |
| pair-hot-write | 26.902 [20.704, 28.196] | 27.888 [26.024, 28.346] |
| pair-disjoint-95r | 140.653 [123.231, 143.882] | 29.718 [25.116, 29.971] |
| pair-disjoint-write | 28.432 [27.520, 29.325] | 25.540 [24.717, 26.245] |

### 4 workers

| Workload | Packed SC | Per-cell RwLock |
|---|---:|---:|
| point-hot-read | 606.303 [594.503, 849.919] | 11.129 [9.100, 16.775] |
| pair-hot-read | 537.401 [244.589, 626.882] | 3.736 [2.645, 16.150] |
| pair-uniform-read | 300.622 [286.679, 327.004] | 15.753 [13.318, 20.195] |
| pair-hot-95r | 24.746 [24.214, 28.575] | 1.779 [1.170, 1.998] |
| pair-hot-50r | 4.913 [3.853, 5.242] | 0.828 [0.601, 18.761] |
| pair-hot-write | 4.650 [2.643, 4.906] | 0.981 [0.824, 3.172] |
| pair-disjoint-95r | 335.694 [335.480, 469.937] | 88.853 [59.027, 91.251] |
| pair-disjoint-write | 81.258 [54.401, 89.395] | 73.621 [55.290, 88.668] |

### 8 workers

| Workload | Packed SC | Per-cell RwLock |
|---|---:|---:|
| point-hot-read | 720.822 [690.911, 1137.188] | 9.131 [8.529, 13.235] |
| pair-hot-read | 793.457 [393.358, 847.003] | 3.535 [3.427, 4.002] |
| pair-uniform-read | 652.718 [216.131, 666.021] | 38.310 [33.709, 39.238] |
| pair-hot-95r | 19.197 [18.970, 35.852] | 0.223 [0.122, 0.329] |
| pair-hot-50r | 3.808 [2.552, 5.239] | 0.309 [0.050, 2.985] |
| pair-hot-write | 2.924 [2.454, 3.001] | 0.087 [0.086, 0.175] |
| pair-disjoint-95r | 340.170 [339.456, 646.445] | 86.732 [80.303, 121.071] |
| pair-disjoint-write | 113.025 [104.091, 116.884] | 96.501 [69.209, 116.573] |

## Full baseline Store context

Store includes hashing, table access and the existing exclusive-lock transaction API. These rows are not an isolated synchronization comparison.

| Workload | 1 worker | 4 workers | 8 workers |
|---|---:|---:|---:|
| point-hot-read | 38.500 [37.074, 41.069] | 10.962 [10.236, 11.656] | 8.689 [7.863, 10.803] |
| pair-hot-read | 11.427 [11.410, 11.443] | 0.506 [0.391, 1.104] | 0.069 [0.065, 0.083] |
| pair-uniform-read | 9.068 [5.769, 9.873] | 10.621 [10.135, 12.512] | 3.891 [1.416, 12.392] |
| pair-hot-95r | 9.704 [6.348, 10.329] | 0.913 [0.264, 1.764] | 0.204 [0.060, 5.500] |
| pair-hot-50r | 6.325 [4.767, 9.508] | 0.535 [0.452, 0.916] | 0.080 [0.077, 1.965] |
| pair-hot-write | 8.264 [7.961, 8.884] | 1.379 [0.386, 1.758] | 0.095 [0.037, 0.330] |
| pair-disjoint-95r | 10.944 [10.348, 11.005] | 25.070 [20.783, 37.170] | 32.015 [21.147, 62.998] |
| pair-disjoint-write | 8.340 [4.644, 8.742] | 30.555 [29.750, 31.588] | 39.802 [31.036, 44.893] |

## Interpretation gates

- All exact per-run counts, sampled quantiles, per-worker operation extrema and whole-process CPU/RSS are in [runs.csv](runs.csv). No operation-level sample dump is retained.
- Whole-process resources include warmup, initialization, sample sorting and validation. They are not exact per-timed-operation CPU costs.
- In hot mixed workloads, some write-p99 values come from only a handful of write samples; those values are retained but cannot establish a stable write tail.
- A fixed-pair lock can exploit workload knowledge unavailable to an arbitrary-footprint primitive. It is still a required competent control for this particular benchmark.
- No hardware coherence counters were collected, so lock convoy/cache migration explanations remain hypotheses.
- The representation is scalar-only; no generic ownership, reclaim, TTL or durable engine speedup follows.
