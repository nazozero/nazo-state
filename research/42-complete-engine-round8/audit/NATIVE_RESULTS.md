# Native results independently recomputed

All cells are **median [minimum, maximum] across all three runs**. No complete run was discarded. Ratios are computed within each declared repeat before taking their median; they are not ratios of independently selected medians.

The audit accepts 135 complete observations (108 native, 27 lifecycle), 77,760,000 timed native operations, 54 exact histograms / 5,400,000 latency samples, 442,368 native objects and 110,592 lifecycle replacement transactions. The ENOSPC interruption remains: 46 original complete rows are retained byte for byte, one truncated row is archived, and only that incomplete observation was repeated. Source, original ELF and evidence hashes passed. There are 24 retained VmHWM anomalies.

## Decision implications

- The allocation change has a measured scalar tx2 CPU benefit versus F7 in all three repeats, but its P99.9 is worse in two repeats. Ordinary read P99.9 is worse than original Baseline in every repeat. No blanket tail-stability improvement is established.
- inline4096 replacement CPU is worse than F7 in two repeats even though its separately aggregated median is lower. The complete five measured lifecycle stages are slower than Baseline in every repeat in both wall and process CPU. These adverse observations are binding; they are not removed as noise.
- Wide ranges and shared-guest interruption prevent a claim of causal hardware attribution. They do not turn a regression into evidence of equivalence. The present evidence does not support promoting the candidate as a universal no-regression default.

## Native throughput pass: elapsed ns per complete operation

| Workload | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| read | 79.164 [46.080, 146.634] | 40.795 [37.586, 155.069] | 39.151 [33.971, 144.379] |
| overwrite | 91.997 [47.048, 215.634] | 79.058 [62.421, 209.409] | 59.697 [38.560, 204.046] |
| tx2 | 173.784 [154.640, 653.057] | 196.672 [156.645, 254.596] | 172.685 [142.095, 218.656] |
| tx-churn | 425.575 [194.730, 719.293] | 247.581 [197.053, 781.233] | 251.788 [189.319, 822.928] |
| sparse-expire | 7,456.633 [6,953.319, 16,480.809] | 1,709.882 [1,575.772, 5,465.495] | 2,151.668 [1,608.707, 2,841.697] |
| no-due-sweep | 5,290.075 [4,270.448, 11,043.102] | 338.226 [215.652, 400.968] | 264.832 [215.657, 351.758] |

## Native throughput pass: process CPU ns per operation

| Workload | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| read | 68.072 [46.084, 79.170] | 40.660 [37.589, 67.458] | 39.164 [33.974, 66.928] |
| overwrite | 91.706 [47.042, 96.091] | 79.058 [62.090, 90.946] | 59.697 [38.564, 89.785] |
| tx2 | 173.459 [154.617, 304.053] | 187.282 [156.655, 254.293] | 172.127 [142.091, 217.113] |
| tx-churn | 322.241 [194.697, 425.570] | 247.589 [196.972, 343.663] | 239.861 [189.320, 370.449] |
| sparse-expire | 7,362.556 [6,953.763, 7,457.173] | 1,710.118 [1,576.044, 2,546.914] | 2,151.906 [1,608.969, 2,842.035] |
| no-due-sweep | 5,104.864 [4,270.758, 5,290.406] | 338.429 [215.777, 401.118] | 264.963 [215.772, 352.006] |

## Native latency pass: P95 ns

Each cell describes three per-run quantiles, not a pooled percentile. Exact integer histograms include clock overhead and scheduling; no fixed-arrival queue is measured.

| Workload | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| read | 127.000 [115.000, 197.000] | 177.000 [130.000, 344.000] | 145.000 [144.000, 288.000] |
| overwrite | 246.000 [138.000, 297.000] | 129.000 [126.000, 343.000] | 136.000 [131.000, 320.000] |
| tx2 | 387.000 [221.000, 401.000] | 300.000 [235.000, 312.000] | 218.000 [206.000, 350.000] |
| tx-churn | 306.000 [273.000, 558.000] | 370.000 [327.000, 500.000] | 256.000 [243.000, 492.000] |
| sparse-expire | 6,699.000 [5,474.000, 8,314.000] | 2,495.000 [2,110.000, 2,897.000] | 2,367.000 [1,810.000, 2,608.000] |
| no-due-sweep | 4,043.000 [3,952.000, 4,531.000] | 385.000 [229.000, 433.000] | 226.000 [223.000, 469.000] |

## Native latency pass: P99 ns

Each cell describes three per-run quantiles, not a pooled percentile. Exact integer histograms include clock overhead and scheduling; no fixed-arrival queue is measured.

| Workload | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| read | 171.000 [170.000, 269.000] | 281.000 [169.000, 431.000] | 206.000 [188.000, 368.000] |
| overwrite | 326.000 [186.000, 380.000] | 191.000 [173.000, 432.000] | 184.000 [181.000, 410.000] |
| tx2 | 502.000 [269.000, 506.000] | 394.000 [289.000, 400.000] | 348.000 [254.000, 440.000] |
| tx-churn | 417.000 [386.000, 687.000] | 464.000 [440.000, 621.000] | 360.000 [323.000, 617.000] |
| sparse-expire | 39,644.000 [26,275.000, 85,526.000] | 3,453.000 [2,540.000, 48,109.000] | 2,962.000 [2,161.000, 15,317.000] |
| no-due-sweep | 15,735.000 [15,306.000, 29,379.000] | 437.000 [310.000, 521.000] | 328.000 [292.000, 532.000] |

## Native latency pass: P99.9 ns

Each cell describes three per-run quantiles, not a pooled percentile. Exact integer histograms include clock overhead and scheduling; no fixed-arrival queue is measured.

| Workload | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| read | 301.000 [284.000, 433.000] | 438.000 [272.000, 570.000] | 368.000 [354.000, 536.000] |
| overwrite | 490.000 [312.000, 525.000] | 340.000 [296.000, 596.000] | 347.000 [332.000, 606.000] |
| tx2 | 2,052.000 [623.000, 20,983.000] | 593.000 [508.000, 613.000] | 1,025.000 [425.000, 7,350.000] |
| tx-churn | 2,064.000 [806.000, 2,203.000] | 737.000 [669.000, 1,411.000] | 813.000 [570.000, 1,376.000] |
| sparse-expire | 1,181,342.000 [173,839.000, 12,343,844.000] | 205,049.000 [87,867.000, 240,221.000] | 114,609.000 [86,313.000, 125,890.000] |
| no-due-sweep | 128,135.000 [118,374.000, 193,176.000] | 2,145.000 [588.000, 7,550.000] | 1,856.000 [442.000, 7,369.000] |

## Paired native ratios: candidate / reference

Lower means lower CPU cost or lower P99.9, respectively. The last number is the number of repeats where the candidate is lower; all individual ratios remain in the JSON receipt.

| Workload | CPU / Baseline | CPU / F7 | P99.9 / Baseline | P99.9 / F7 |
|---|---:|---:|---:|---:|
| read | 0.7372 [0.4947, 0.9832]; 3/3 lower | 0.9632 [0.9038, 0.9921]; 3/3 lower | 1.2379 [1.2226, 1.2465]; 0/3 lower | 0.9404 [0.8402, 1.3015]; 2/3 lower |
| overwrite | 0.9344 [0.4205, 1.2690]; 2/3 lower | 0.9615 [0.4878, 0.9872]; 3/3 lower | 1.1122 [0.6776, 1.1543]; 1/3 lower | 1.0206 [1.0168, 1.1216]; 0/3 lower |
| tx2 | 0.9190 [0.7141, 0.9923]; 3/3 lower | 0.9070 [0.8538, 0.9191]; 3/3 lower | 0.4995 [0.0203, 11.7978]; 2/3 lower | 1.6721 [0.7167, 14.4685]; 1/3 lower |
| tx-churn | 1.1496 [0.4449, 1.2320]; 1/3 lower | 0.9688 [0.9612, 1.0779]; 2/3 lower | 0.6667 [0.2587, 1.0087]; 2/3 lower | 0.9752 [0.8520, 1.1031]; 2/3 lower |
| sparse-expire | 0.3095 [0.2158, 0.3860]; 3/3 lower | 1.1159 [1.0209, 1.2583]; 0/3 lower | 0.0970 [0.0102, 0.4965]; 3/3 lower | 0.6140 [0.3593, 1.3043]; 2/3 lower |
| no-due-sweep | 0.0620 [0.0408, 0.0690]; 3/3 lower | 0.8776 [0.6376, 1.2279]; 2/3 lower | 0.0145 [0.0037, 0.0381]; 3/3 lower | 0.9760 [0.2061, 3.1565]; 2/3 lower |

## Replacement transaction wall ns

n=4096; replacement includes construction of 8192 new native values, 4096 complete two-key transactions and synchronous Drop of all 8192 old values. Five-stage totals exclude empty-store construction, validation and memory/JSON recording.

| Native shape | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| scalar | 123.956 [122.598, 272.169] | 164.159 [142.817, 230.820] | 136.074 [112.468, 315.637] |
| owned64 | 330.341 [235.671, 451.498] | 334.920 [268.825, 862.667] | 299.062 [247.813, 397.113] |
| inline4096 | 4,280.591 [3,198.800, 14,857.839] | 4,481.926 [3,228.328, 11,786.074] | 3,447.990 [3,028.349, 21,164.006] |

## Replacement transaction process CPU ns

n=4096; replacement includes construction of 8192 new native values, 4096 complete two-key transactions and synchronous Drop of all 8192 old values. Five-stage totals exclude empty-store construction, validation and memory/JSON recording.

| Native shape | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| scalar | 124.073 [122.677, 274.635] | 164.442 [143.037, 231.813] | 136.498 [112.594, 313.493] |
| owned64 | 331.194 [236.145, 453.948] | 335.936 [269.276, 863.424] | 300.513 [248.156, 397.769] |
| inline4096 | 4,281.580 [3,200.020, 6,567.460] | 4,482.733 [3,229.372, 5,920.608] | 3,449.118 [3,029.262, 6,648.681] |

## Five lifecycle stages: total measured wall ms

n=4096; replacement includes construction of 8192 new native values, 4096 complete two-key transactions and synchronous Drop of all 8192 old values. Five-stage totals exclude empty-store construction, validation and memory/JSON recording.

| Native shape | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| scalar | 1.559 [1.526, 3.876] | 1.995 [1.673, 4.928] | 1.746 [1.467, 3.161] |
| owned64 | 3.256 [3.172, 5.044] | 4.070 [3.763, 6.665] | 3.562 [3.346, 25.575] |
| inline4096 | 71.625 [62.746, 316.405] | 149.656 [60.604, 287.322] | 83.728 [66.837, 851.844] |

## Five lifecycle stages: total process CPU ms

Sums are formed within each run from the five independently verified stage CPU intervals, then summarized. They are not sums of per-stage medians.

| Native shape | Baseline | F7 | Candidate |
|---|---:|---:|---:|
| scalar | 1.566 [1.532, 3.902] | 2.000 [1.677, 4.957] | 1.752 [1.470, 3.162] |
| owned64 | 3.264 [3.183, 5.077] | 4.085 [3.639, 6.674] | 3.569 [3.121, 9.960] |
| inline4096 | 71.644 [62.767, 143.129] | 139.741 [60.604, 149.638] | 83.736 [66.852, 246.966] |

## Paired native lifecycle ratios

| Shape | Metric | Candidate / Baseline | Candidate / F7 |
|---|---|---:|---:|
| scalar | replacement CPU | 1.1127 [0.9075, 1.1415]; 1/3 lower | 0.8301 [0.7872, 1.3524]; 2/3 lower |
| scalar | five-stage wall | 0.9611 [0.8155, 1.1199]; 2/3 lower | 0.8754 [0.6414, 0.8763]; 3/3 lower |
| scalar | five-stage CPU | 0.9595 [0.8104, 1.1186]; 2/3 lower | 0.8756 [0.6380, 0.8766]; 3/3 lower |
| owned64 | replacement CPU | 1.0509 [0.6620, 1.2010]; 1/3 lower | 0.8946 [0.4607, 0.9216]; 3/3 lower |
| owned64 | five-stage wall | 1.1228 [1.0274, 5.0708]; 0/3 lower | 0.8891 [0.5344, 6.2832]; 2/3 lower |
| owned64 | five-stage CPU | 1.1215 [0.9561, 1.9618]; 1/3 lower | 0.8577 [0.5348, 2.4381]; 2/3 lower |
| inline4096 | replacement CPU | 0.9466 [0.8056, 1.0124]; 2/3 lower | 1.0680 [0.6758, 1.1230]; 1/3 lower |
| inline4096 | five-stage wall | 1.1690 [1.0652, 2.6923]; 0/3 lower | 1.3816 [0.4466, 2.9648]; 1/3 lower |
| inline4096 | five-stage CPU | 1.1688 [1.0651, 1.7255]; 0/3 lower | 1.3817 [0.4468, 1.7673]; 1/3 lower |

## Lifecycle individual stages: wall ms

| Shape | Stage | Baseline | F7 | Candidate |
|---|---|---:|---:|---:|
| scalar | insert_n | 0.472 [0.428, 1.027] | 0.444 [0.346, 1.176] | 0.463 [0.457, 0.722] |
| scalar | grow_n_to_2n | 0.357 [0.304, 1.096] | 0.514 [0.491, 2.343] | 0.362 [0.298, 0.574] |
| scalar | replace_all_pairs | 0.508 [0.502, 1.115] | 0.672 [0.585, 0.945] | 0.557 [0.461, 1.293] |
| scalar | remove_and_drop_2n | 0.252 [0.223, 0.596] | 0.337 [0.231, 0.410] | 0.341 [0.229, 0.532] |
| scalar | drop_empty_store | 0.021 [0.019, 0.043] | 0.028 [0.020, 0.055] | 0.023 [0.022, 0.040] |
| owned64 | insert_n | 1.017 [0.630, 1.210] | 0.939 [0.644, 1.081] | 0.885 [0.632, 3.562] |
| owned64 | grow_n_to_2n | 0.751 [0.692, 1.128] | 0.997 [0.993, 2.014] | 1.050 [0.805, 20.283] |
| owned64 | replace_all_pairs | 1.353 [0.965, 1.849] | 1.372 [1.101, 3.533] | 1.225 [1.015, 1.627] |
| owned64 | remove_and_drop_2n | 0.404 [0.355, 1.001] | 0.518 [0.442, 0.718] | 0.466 [0.362, 0.469] |
| owned64 | drop_empty_store | 0.035 [0.034, 0.049] | 0.049 [0.032, 0.065] | 0.033 [0.032, 0.036] |
| inline4096 | insert_n | 19.863 [17.520, 149.764] | 27.697 [19.809, 133.835] | 21.352 [19.890, 382.385] |
| inline4096 | grow_n_to_2n | 30.881 [29.783, 96.105] | 94.407 [25.854, 97.934] | 45.982 [32.453, 361.079] |
| inline4096 | replace_all_pairs | 17.533 [13.102, 60.858] | 18.358 [13.223, 48.276] | 14.123 [12.404, 86.688] |
| inline4096 | remove_and_drop_2n | 1.237 [0.604, 6.569] | 1.167 [0.569, 1.781] | 0.829 [0.776, 13.599] |
| inline4096 | drop_empty_store | 2.112 [1.737, 3.109] | 4.500 [1.148, 9.024] | 1.443 [1.314, 8.093] |

## Lifecycle individual stages: process CPU ms

| Shape | Stage | Baseline | F7 | Candidate |
|---|---|---:|---:|---:|
| scalar | insert_n | 0.477 [0.433, 1.034] | 0.446 [0.347, 1.186] | 0.465 [0.458, 0.724] |
| scalar | grow_n_to_2n | 0.357 [0.305, 1.098] | 0.515 [0.492, 2.346] | 0.363 [0.298, 0.577] |
| scalar | replace_all_pairs | 0.508 [0.502, 1.125] | 0.674 [0.586, 0.950] | 0.559 [0.461, 1.284] |
| scalar | remove_and_drop_2n | 0.253 [0.224, 0.599] | 0.338 [0.231, 0.413] | 0.342 [0.230, 0.536] |
| scalar | drop_empty_store | 0.021 [0.019, 0.045] | 0.028 [0.020, 0.063] | 0.023 [0.022, 0.042] |
| owned64 | insert_n | 1.032 [0.633, 1.214] | 0.941 [0.646, 0.952] | 0.886 [0.633, 2.135] |
| owned64 | grow_n_to_2n | 0.752 [0.692, 1.130] | 0.999 [0.995, 2.016] | 0.821 [0.806, 6.079] |
| owned64 | replace_all_pairs | 1.357 [0.967, 1.859] | 1.376 [1.103, 3.537] | 1.231 [1.016, 1.629] |
| owned64 | remove_and_drop_2n | 0.406 [0.355, 1.005] | 0.519 [0.444, 0.722] | 0.468 [0.364, 0.479] |
| owned64 | drop_empty_store | 0.035 [0.034, 0.050] | 0.050 [0.032, 0.066] | 0.034 [0.033, 0.037] |
| inline4096 | insert_n | 19.869 [17.526, 62.415] | 27.700 [19.812, 65.745] | 21.345 [19.893, 108.598] |
| inline4096 | grow_n_to_2n | 30.884 [29.786, 48.132] | 42.920 [25.843, 97.904] | 45.986 [32.457, 104.877] |
| inline4096 | replace_all_pairs | 17.537 [13.107, 26.900] | 18.361 [13.228, 24.251] | 14.128 [12.408, 27.233] |
| inline4096 | remove_and_drop_2n | 1.239 [0.608, 2.563] | 1.170 [0.572, 1.785] | 0.832 [0.778, 2.064] |
| inline4096 | drop_empty_store | 2.114 [1.739, 3.118] | 4.502 [1.150, 5.041] | 1.445 [1.316, 4.194] |

## Memory and reproduction

Whole-process RSS/PSS, every snapshot range, all individual repeats and paired ratios are retained in NATIVE_NUMERIC_REVIEW.json. These include traces, sample buffers, models/JSON and allocator retention; do not relabel them as precise engine-owned bytes. Native inline4096 PSS after replacement and after complete native removal remains about 53,3xx KiB for all controls, before the empty table is destroyed; the candidate has not demonstrated a material reduction of that retained capacity.

Recompute without measuring:

```sh
python research/42-complete-engine-round8/audit/verify_native.py --directory research/42-complete-engine-round8/results/native --output research/42-complete-engine-round8/audit/NATIVE_NUMERIC_REVIEW.json
python research/42-complete-engine-round8/audit/render_native_review.py
```
