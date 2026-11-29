# C2 complete paired measurements

F7 is the inherited complete Baseline; C1 is the retirement-only control; C2 adds reverse guard release on the admitted normal paths. All three come from the same frozen ELF and the same complete 144-process panel. Original observational C1 results are not mixed into these comparisons.

Each cell is **median [minimum, maximum] across three repeats**. These ranges are descriptive, not confidence intervals. Every ratio uses matching condition, pass and repeat directly; a ratio of medians or a product of median ratios is not substituted. No cross-condition winner is declared.

Throughput and CPU come from the throughput pass. Role tails come from the separate instrumented latency pass. Empty roles and P99.9 with fewer than 100,000 role samples remain unavailable.

## Absolute throughput and CPU

| Condition | Variant | Mops/s ↑ | Process CPU ns/op ↓ |
|---|---|---:|---:|
| pair-scalar-hot8 | F7 | 0.07243 [0.0652, 0.07364] | 1.704e+04 [1.638e+04, 1.798e+04] |
| pair-scalar-hot8 | C1 | 0.0691 [0.06669, 0.07071] | 1.723e+04 [1.644e+04, 1.819e+04] |
| pair-scalar-hot8 | C2 | 2.022 [1.993, 2.047] | 2306 [2093, 2360] |
| pair-vec64-hot | F7 | 0.07012 [0.06391, 0.07109] | 1.747e+04 [1.717e+04, 1.823e+04] |
| pair-vec64-hot | C1 | 0.07162 [0.06824, 0.07495] | 1.692e+04 [1.574e+04, 1.76e+04] |
| pair-vec64-hot | C2 | 1.584 [1.526, 1.617] | 2863 [2745, 3019] |
| pair-vec64-shard | F7 | 0.06319 [0.05154, 0.06523] | 1.894e+04 [1.809e+04, 2.134e+04] |
| pair-vec64-shard | C1 | 0.05723 [0.05589, 0.05891] | 2.012e+04 [1.957e+04, 2.031e+04] |
| pair-vec64-shard | C2 | 0.9053 [0.8938, 0.9375] | 4951 [4658, 5145] |
| pair-vec64-uniform | F7 | 4.974 [4.833, 5.061] | 993.6 [974.9, 1005] |
| pair-vec64-uniform | C1 | 4.725 [3.299, 4.903] | 993.2 [914.5, 1072] |
| pair-vec64-uniform | C2 | 6.748 [6.067, 7.323] | 858.5 [845.2, 880.6] |
| pair-vec64-disjoint | F7 | 35.89 [13.35, 37.03] | 192.9 [190.8, 256.1] |
| pair-vec64-disjoint | C1 | 16.1 [15.76, 39.24] | 211.9 [184.3, 221.1] |
| pair-vec64-disjoint | C2 | 40.3 [40.15, 41.42] | 172.4 [170.4, 176.5] |
| txchurn-vec64-uniform | F7 | 4.982 [4.468, 5.24] | 1058 [1005, 1062] |
| txchurn-vec64-uniform | C1 | 2.375 [2.071, 4.891] | 1322 [983.7, 1435] |
| txchurn-vec64-uniform | C2 | 5.729 [5.598, 5.841] | 1011 [987, 1049] |
| pair-inline4096-hot | F7 | 0.06031 [0.05902, 0.06798] | 1.959e+04 [1.803e+04, 1.965e+04] |
| pair-inline4096-hot | C1 | 0.06094 [0.0583, 0.06581] | 1.935e+04 [1.869e+04, 2.012e+04] |
| pair-inline4096-hot | C2 | 0.3957 [0.3941, 0.4073] | 8549 [8191, 8667] |
| pair-inline4096-disjoint | F7 | 8.021 [7.432, 8.067] | 816.8 [801.7, 855.8] |
| pair-inline4096-disjoint | C1 | 9.794 [9.59, 10.23] | 676.1 [675, 683.5] |
| pair-inline4096-disjoint | C2 | 10.64 [6.854, 10.81] | 636.5 [633.1, 743.4] |

## Absolute role tails

| Condition | Variant | Read P99 µs ↓ | Read P99.9 µs ↓ | Write P99 µs ↓ | Write P99.9 µs ↓ |
|---|---|---:|---:|---:|---:|
| pair-scalar-hot8 | F7 | n/a | n/a | 796.5 [740.6, 1333] | 2651 [1818, 7763] |
| pair-scalar-hot8 | C1 | n/a | n/a | 750 [711.8, 791.2] | 1995 [1947, 2980] |
| pair-scalar-hot8 | C2 | n/a | n/a | 55.39 [45.64, 61.24] | 233.1 [220.3, 312] |
| pair-vec64-hot | F7 | 768.9 [651.5, 871.2] | 2097 [1256, 3119] | 776.3 [651.6, 884.5] | 2229 [1259, 3202] |
| pair-vec64-hot | C1 | 748.3 [676.3, 873.2] | 1792 [1520, 6893] | 752.2 [682.4, 894.9] | 1884 [1597, 7543] |
| pair-vec64-hot | C2 | 64.43 [53.1, 72.34] | 209 [208.6, 212.1] | 63.93 [54.73, 72.62] | 211 [207.2, 237.2] |
| pair-vec64-shard | F7 | 778.2 [705.8, 1021] | 2336 [1771, 3329] | 785 [723, 1030] | 2385 [1654, 3265] |
| pair-vec64-shard | C1 | 775.1 [740.2, 1095] | 2439 [1760, 8385] | 783.7 [742.4, 1131] | 2264 [1762, 7930] |
| pair-vec64-shard | C2 | 84.75 [84.04, 87.06] | 284.8 [264.4, 321.9] | 84.3 [83.39, 86.35] | 293.2 [249.9, 309] |
| pair-vec64-uniform | F7 | 2.263 [1.911, 2.299] | 172.3 [136.8, 245] | 3.061 [2.765, 3.278] | 173.4 [143.6, 245.5] |
| pair-vec64-uniform | C1 | 2.299 [2.008, 2.35] | 195.6 [159.3, 211.4] | 3.167 [2.688, 3.187] | 201.3 [168.8, 219.9] |
| pair-vec64-uniform | C2 | 2.086 [1.864, 2.319] | 93.23 [77.46, 114.4] | 2.594 [2.393, 3.373] | 103 [87.66, 128.4] |
| pair-vec64-disjoint | F7 | 0.234 [0.231, 0.264] | 0.449 [0.42, 1.248] | 0.358 [0.351, 0.4] | 0.757 [0.628, 2.852] |
| pair-vec64-disjoint | C1 | 0.223 [0.213, 0.311] | 0.39 [0.368, 2.797] | 0.294 [0.278, 0.388] | 0.536 [0.506, 3.54] |
| pair-vec64-disjoint | C2 | 0.239 [0.227, 0.359] | 0.438 [0.402, 7.744] | 0.318 [0.303, 0.44] | 0.601 [0.6, 9.928] |
| txchurn-vec64-uniform | F7 | 3.236 [2.165, 10.06] | 186.7 [160.2, 252.9] | 11.4 [3.2, 20.47] | 182.2 [167.6, 282.6] |
| txchurn-vec64-uniform | C1 | 3.329 [2.334, 4.121] | 183.2 [140.1, 246.8] | 7.757 [3.374, 14.47] | 204.2 [143.8, 260] |
| txchurn-vec64-uniform | C2 | 2.443 [2.354, 2.597] | 103.3 [95.93, 118.5] | 3.49 [3.42, 3.685] | 111.1 [104.1, 128.8] |
| pair-inline4096-hot | F7 | 1259 [745.6, 1370] | 4081 [1957, 4173] | 1253 [750.8, 1351] | 4104 [2001, 4163] |
| pair-inline4096-hot | C1 | 742 [725.2, 949.7] | 1765 [1764, 3482] | 744.2 [710, 949.8] | 1770 [1663, 3301] |
| pair-inline4096-hot | C2 | 163.9 [140.7, 165.6] | 502.1 [429.6, 630.7] | 170.3 [145.5, 172.4] | 527 [429.8, 620.4] |
| pair-inline4096-disjoint | F7 | 0.327 [0.322, 0.433] | 0.484 [0.474, 23.96] | 1.835 [1.822, 4.628] | 61.54 [52.38, 74.51] |
| pair-inline4096-disjoint | C1 | 0.453 [0.446, 0.58] | 0.778 [0.777, 21.09] | 1.198 [1.195, 1.903] | 25.34 [24.56, 79.61] |
| pair-inline4096-disjoint | C2 | 0.457 [0.442, 0.597] | 1.596 [0.771, 47.12] | 1.218 [1.19, 1.893] | 48.01 [26.64, 100.5] |

## Direct paired ratios

All ratios are the named numerator divided by the named denominator. Above 1 favors throughput; below 1 favors CPU and tails.

| Condition | Ratio | Throughput ↑ | CPU/op ↓ | Read P99 ↓ | Read P99.9 ↓ | Write P99 ↓ | Write P99.9 ↓ |
|---|---|---:|---:|---:|---:|---:|---:|
| pair-scalar-hot8 | C1/F7 | 0.9762 [0.9384, 1.023] | 1.011 [1.004, 1.012] | n/a | n/a | 0.9933 [0.5338, 1.013] | 1.071 [0.2571, 1.124] |
| pair-scalar-hot8 | C2/C1 | 29.62 [28.18, 30.31] | 0.1273 [0.1268, 0.137] | n/a | n/a | 0.07001 [0.06412, 0.08166] | 0.1197 [0.07392, 0.1564] |
| pair-scalar-hot8 | C2/F7 | 27.8 [27.51, 31] | 0.1282 [0.1278, 0.1385] | n/a | n/a | 0.06954 [0.03423, 0.0827] | 0.08311 [0.0402, 0.1282] |
| pair-vec64-hot | C1/F7 | 1.008 [0.9732, 1.173] | 0.986 [0.8636, 1.008] | 1.002 [0.9732, 1.038] | 1.211 [0.8546, 2.21] | 1.012 [0.9689, 1.047] | 1.268 [0.8453, 2.356] |
| pair-vec64-hot | C2/C1 | 22.58 [20.35, 23.21] | 0.1691 [0.1559, 0.1918] | 0.07852 [0.07379, 0.09668] | 0.1164 [0.03033, 0.1395] | 0.0802 [0.07144, 0.09656] | 0.11 [0.02798, 0.1485] |
| pair-vec64-hot | C2/F7 | 22.75 [22.59, 23.87] | 0.1656 [0.1571, 0.1668] | 0.08151 [0.07395, 0.09408] | 0.09946 [0.06703, 0.1689] | 0.08399 [0.07227, 0.09355] | 0.09298 [0.06591, 0.1883] |
| pair-vec64-shard | C1/F7 | 0.9032 [0.8845, 1.11] | 1.062 [0.9514, 1.082] | 1.049 [0.9961, 1.073] | 1.044 [0.9937, 2.519] | 1.027 [0.9984, 1.099] | 1.066 [0.9492, 2.429] |
| pair-vec64-shard | C2/C1 | 15.91 [15.82, 15.99] | 0.2438 [0.238, 0.2557] | 0.1123 [0.07739, 0.1135] | 0.132 [0.03396, 0.1502] | 0.1102 [0.07453, 0.1123] | 0.1365 [0.03697, 0.1418] |
| pair-vec64-shard | C2/F7 | 14.37 [14.14, 17.56] | 0.2575 [0.232, 0.2716] | 0.1119 [0.08302, 0.1191] | 0.1378 [0.08556, 0.1493] | 0.11 [0.08188, 0.1153] | 0.1296 [0.08979, 0.1511] |
| pair-vec64-uniform | C1/F7 | 0.9338 [0.6827, 0.9856] | 0.9879 [0.938, 1.079] | 1 [0.8873, 1.23] | 0.9249 [0.8628, 1.43] | 0.9661 [0.8781, 1.153] | 0.9739 [0.8959, 1.401] |
| pair-vec64-uniform | C2/C1 | 1.55 [1.238, 2.045] | 0.8511 [0.8007, 0.963] | 0.9074 [0.7932, 1.155] | 0.5412 [0.396, 0.5851] | 0.8191 [0.7509, 1.255] | 0.584 [0.4355, 0.6102] |
| pair-vec64-uniform | C2/F7 | 1.396 [1.22, 1.447] | 0.864 [0.8408, 0.9033] | 0.9754 [0.9074, 1.025] | 0.5412 [0.4669, 0.5662] | 0.8655 [0.7913, 1.102] | 0.5943 [0.5232, 0.6103] |
| pair-vec64-disjoint | C1/F7 | 1.06 [0.4486, 1.181] | 0.9656 [0.8272, 1.146] | 0.953 [0.9221, 1.178] | 0.8762 [0.8686, 2.241] | 0.8212 [0.792, 0.97] | 0.8057 [0.7081, 1.241] |
| pair-vec64-disjoint | C2/C1 | 2.494 [1.055, 2.558] | 0.833 [0.7797, 0.9247] | 1.072 [1.066, 1.154] | 1.123 [1.092, 2.769] | 1.09 [1.082, 1.134] | 1.188 [1.119, 2.805] |
| pair-vec64-disjoint | C2/F7 | 1.119 [1.119, 3.02] | 0.8929 [0.689, 0.8936] | 1.021 [0.9827, 1.36] | 0.9755 [0.9571, 6.205] | 0.8883 [0.8632, 1.1] | 0.957 [0.7926, 3.481] |
| txchurn-vec64-uniform | C1/F7 | 0.4767 [0.3952, 1.095] | 1.315 [0.9259, 1.356] | 0.7213 [0.4096, 1.538] | 0.976 [0.7506, 1.144] | 0.7067 [0.2959, 2.424] | 0.9202 [0.7893, 1.218] |
| txchurn-vec64-uniform | C2/C1 | 2.357 [1.171, 2.82] | 0.7649 [0.6876, 1.066] | 0.7339 [0.6302, 1.009] | 0.5638 [0.4802, 0.6846] | 0.4499 [0.2547, 1.014] | 0.5443 [0.4952, 0.7235] |
| txchurn-vec64-uniform | C2/F7 | 1.124 [1.115, 1.282] | 0.9869 [0.9325, 1.006] | 0.7274 [0.2581, 1.128] | 0.5138 [0.4687, 0.6447] | 0.3 [0.18, 1.091] | 0.5711 [0.4557, 0.6631] |
| pair-inline4096-hot | C1/F7 | 0.9877 [0.9681, 1.01] | 1.028 [0.9845, 1.037] | 0.7545 [0.5416, 0.9727] | 0.8345 [0.4322, 0.9019] | 0.758 [0.5509, 0.9457] | 0.8044 [0.4252, 0.8307] |
| pair-inline4096-hot | C2/C1 | 6.467 [6.188, 6.787] | 0.4383 [0.4307, 0.4418] | 0.1941 [0.1726, 0.2232] | 0.2436 [0.1442, 0.3574] | 0.2049 [0.1815, 0.2288] | 0.2428 [0.1596, 0.3731] |
| pair-inline4096-hot | C2/F7 | 6.535 [5.991, 6.704] | 0.4425 [0.435, 0.4544] | 0.1302 [0.1209, 0.1887] | 0.1203 [0.1053, 0.3224] | 0.1376 [0.126, 0.1937] | 0.1284 [0.1032, 0.31] |
| pair-inline4096-disjoint | C1/F7 | 1.214 [1.196, 1.376] | 0.8368 [0.7888, 0.8434] | 1.364 [1.339, 1.407] | 1.607 [0.8802, 1.639] | 0.6512 [0.4112, 0.6575] | 0.4837 [0.3991, 1.068] |
| pair-inline4096-disjoint | C2/C1 | 1.041 [0.7147, 1.103] | 0.9429 [0.9263, 1.1] | 1.025 [0.9757, 1.029] | 2.051 [0.9923, 2.235] | 0.9947 [0.9933, 1.019] | 1.263 [1.051, 1.955] |
| pair-inline4096-disjoint | C2/F7 | 1.34 [0.8545, 1.432] | 0.7751 [0.7438, 0.9273] | 1.379 [1.373, 1.398] | 1.967 [1.627, 3.298] | 0.6531 [0.409, 0.6638] | 0.7802 [0.5085, 1.349] |

## Adverse and mixed repeats

Every condition/comparison appears below. Counts identify numerically worse repeats among three; they are not statistical significance. “Median worse” refers only to the median direct ratio. JSON retains all repeat operands, deltas, ratios and missing-value reasons, including auxiliary metrics.

| Condition | Comparison | Primary metrics with any worse repeat |
|---|---|---|
| pair-scalar-hot8 | C1/F7 | throughput 2/3 (mixed, median worse); CPU/op 3/3 (median worse); write P99 1/3 (mixed); write P99.9 2/3 (mixed, median worse) |
| pair-scalar-hot8 | C2/C1 | None observed |
| pair-scalar-hot8 | C2/F7 | None observed |
| pair-vec64-hot | C1/F7 | throughput 1/3 (mixed); CPU/op 1/3 (mixed); read P99 2/3 (mixed, median worse); read P99.9 2/3 (mixed, median worse); write P99 2/3 (mixed, median worse); write P99.9 2/3 (mixed, median worse) |
| pair-vec64-hot | C2/C1 | None observed |
| pair-vec64-hot | C2/F7 | None observed |
| pair-vec64-shard | C1/F7 | throughput 2/3 (mixed, median worse); CPU/op 2/3 (mixed, median worse); read P99 2/3 (mixed, median worse); read P99.9 2/3 (mixed, median worse); write P99 2/3 (mixed, median worse); write P99.9 2/3 (mixed, median worse) |
| pair-vec64-shard | C2/C1 | None observed |
| pair-vec64-shard | C2/F7 | None observed |
| pair-vec64-uniform | C1/F7 | throughput 3/3 (median worse); CPU/op 1/3 (mixed); read P99 1/3 (mixed); read P99.9 1/3 (mixed); write P99 1/3 (mixed); write P99.9 1/3 (mixed) |
| pair-vec64-uniform | C2/C1 | read P99 1/3 (mixed); write P99 1/3 (mixed) |
| pair-vec64-uniform | C2/F7 | read P99 1/3 (mixed); write P99 1/3 (mixed) |
| pair-vec64-disjoint | C1/F7 | throughput 1/3 (mixed); CPU/op 1/3 (mixed); read P99 1/3 (mixed); read P99.9 1/3 (mixed); write P99.9 1/3 (mixed) |
| pair-vec64-disjoint | C2/C1 | read P99 3/3 (median worse); read P99.9 3/3 (median worse); write P99 3/3 (median worse); write P99.9 3/3 (median worse) |
| pair-vec64-disjoint | C2/F7 | read P99 2/3 (mixed, median worse); read P99.9 1/3 (mixed); write P99 1/3 (mixed); write P99.9 1/3 (mixed) |
| txchurn-vec64-uniform | C1/F7 | throughput 2/3 (mixed, median worse); CPU/op 2/3 (mixed, median worse); read P99 1/3 (mixed); read P99.9 1/3 (mixed); write P99 1/3 (mixed); write P99.9 1/3 (mixed) |
| txchurn-vec64-uniform | C2/C1 | CPU/op 1/3 (mixed); read P99 1/3 (mixed); write P99 1/3 (mixed) |
| txchurn-vec64-uniform | C2/F7 | CPU/op 1/3 (mixed); read P99 1/3 (mixed); write P99 1/3 (mixed) |
| pair-inline4096-hot | C1/F7 | throughput 2/3 (mixed, median worse); CPU/op 2/3 (mixed, median worse) |
| pair-inline4096-hot | C2/C1 | None observed |
| pair-inline4096-hot | C2/F7 | None observed |
| pair-inline4096-disjoint | C1/F7 | read P99 3/3 (median worse); read P99.9 2/3 (mixed, median worse); write P99.9 1/3 (mixed) |
| pair-inline4096-disjoint | C2/C1 | throughput 1/3 (mixed); CPU/op 1/3 (mixed); read P99 2/3 (mixed, median worse); read P99.9 2/3 (mixed, median worse); write P99 1/3 (mixed); write P99.9 3/3 (median worse) |
| pair-inline4096-disjoint | C2/F7 | throughput 1/3 (mixed); read P99 3/3 (median worse); read P99.9 3/3 (median worse); write P99.9 1/3 (mixed) |

## Scope and evidence

Store lifecycle spans construction through Store Drop, including preload, warmup, worker lifecycle, validation and pre-Drop memory observation. It excludes pre-generated keys/expected/byte fixture buffers and post-Drop histogram aggregation/JSON output. Memory snapshots still include fixtures and latency vectors.

The common advisory flock coordinates participating processes; it does not establish physical host exclusivity. These closed-loop service-time tails do not establish an offered-load SLO. CPU and scheduling counters do not directly measure cache-coherence traffic or pure lock waiting. Fixed adjacent shard-pair transactions do not establish behavior for arbitrary partially overlapping transaction sets.

The JSON contains exact source CSV numbers, all paired repeats, auxiliary CPU/scheduling/lifecycle/memory observations, and hashes of the passed audit, campaign receipt and summary. Full exact histograms remain in the independently audited archive; this script never reads or alters them.

```json
{
  "archive_sha256": "e804f347605848be587dcf6fe5aec9036454b8fb008a9eaf9293e6e14f0bfce7",
  "binary_sha256": "be5755e312870405415326c950c9d607d2e842163403372cbb7bddfcd89dfb81",
  "build_receipt_sha256": "771dd6316ce4a45f39f553311bd577e3017829e5365a9321ea93ca13f5c9ff3c",
  "campaign_receipt_sha256": "5bdede99ebe5a4106407e0ffd6bb66c1082c687502e9f37e9a2dbcd41992ed9d",
  "complete_processes": 144,
  "formal_archive_or_histograms_read_by_summarizer": false,
  "independent_audit_sha256": "95905c291fae5172cfdeb5fadb0debd3d070023c913debde8f14321fda162ba4",
  "independent_auditor_sha256": "99c62696774976dba9ea7c92d7e5e337de0dd192b796c11e701f0b62cc60cbd2",
  "numeric_core_sha256": "d282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f",
  "plan_sha256": "027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91",
  "raw_sha256": "c3c535f58c835afdeeb6d8475b435410d5f5ada0562c420c930e814854fcc26e",
  "runner_sha256": "a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa",
  "summarizer_sha256": "083795d2b446725cf07887fc0284f34610e1f69ed6da2dff3d6405fcae4f2c7e",
  "summary_csv_sha256": "bd5c9f38852e58d5b488be24d72c6d6bab5cbc47a60cab4de4532989f3eb315f",
  "total_completed_operations": 180000000
}
```
