# Matrix 2: generation budget and competent pair controls

Validated 120 runs at `087b3227e839d79943a42fedcbf7c4706c5dc147`.

Throughput: Mops/s, median [minimum, maximum]; ranges are not confidence intervals.

## 1 workers

| Scenario | packed-sc | split-sc | rwlock | pair-rwlock | pair-mutex |
|---|---:|---:|---:|---:|---:|
| pair-hot-read | 127.623 [73.954, 144.497] | 169.818 [109.538, 192.443] | 26.711 [4.225, 27.333] | 43.354 [39.991, 46.762] | 45.501 [41.695, 50.586] |
| pair-hot-95r | 100.714 [80.269, 157.574] | 125.595 [72.264, 130.677] | 24.887 [22.350, 29.735] | 45.864 [41.311, 49.308] | 44.571 [25.086, 48.044] |
| pair-hot-write | 25.688 [23.773, 28.564] | 19.806 [17.212, 21.737] | 26.751 [26.734, 26.964] | 41.795 [39.561, 45.892] | 44.999 [44.281, 45.493] |
| pair-disjoint-write | 27.165 [24.701, 29.590] | 19.815 [17.054, 20.889] | 26.807 [25.901, 27.600] | 44.462 [40.333, 49.258] | 44.986 [39.928, 46.073] |

## 8 workers

| Scenario | packed-sc | split-sc | rwlock | pair-rwlock | pair-mutex |
|---|---:|---:|---:|---:|---:|
| pair-hot-read | 654.132 [602.419, 714.377] | 559.019 [529.973, 584.708] | 3.178 [2.827, 3.750] | 9.322 [9.234, 9.510] | 9.588 [9.282, 9.647] |
| pair-hot-95r | 19.180 [17.353, 19.407] | 12.046 [11.946, 12.233] | 0.268 [0.231, 0.473] | 7.329 [6.890, 7.651] | 9.448 [9.290, 10.729] |
| pair-hot-write | 2.084 [1.957, 2.116] | 1.922 [1.799, 2.338] | 0.411 [0.261, 1.238] | 9.152 [8.265, 12.594] | 8.627 [8.017, 12.557] |
| pair-disjoint-write | 100.260 [99.836, 102.887] | 70.585 [70.513, 75.825] | 110.918 [108.277, 111.799] | 190.823 [188.473, 196.730] | 197.431 [150.086, 209.901] |

## Whole-process occupancy and sampled-write support

CPU includes warmup/startup/sorting; sample counts must qualify write p99.

| Workers | Scenario | Backend | CPU occupancy median | Worker max/min median | Write samples min–max | Sampled write p99 median (ns) |
|---:|---|---|---:|---:|---:|---:|
| 1 | pair-disjoint-write | packed-sc | 1.00 | 1.00 | 48245–57793 | 59 |
| 1 | pair-disjoint-write | pair-mutex | 1.00 | 1.00 | 77984–89987 | 61 |
| 1 | pair-disjoint-write | pair-rwlock | 1.00 | 1.00 | 78775–96208 | 64 |
| 1 | pair-disjoint-write | rwlock | 0.99 | 1.00 | 50589–53908 | 57 |
| 1 | pair-disjoint-write | split-sc | 0.99 | 1.00 | 33310–40799 | 84 |
| 1 | pair-hot-95r | packed-sc | 1.00 | 1.00 | 7926–15145 | 88 |
| 1 | pair-hot-95r | pair-mutex | 1.00 | 1.00 | 2394–4742 | 89 |
| 1 | pair-hot-95r | pair-rwlock | 1.00 | 1.00 | 3994–4722 | 55 |
| 1 | pair-hot-95r | rwlock | 0.99 | 1.00 | 2206–2859 | 110 |
| 1 | pair-hot-95r | split-sc | 1.00 | 1.00 | 7164–12626 | 78 |
| 1 | pair-hot-read | packed-sc | 1.00 | 1.00 | 0–0 | — |
| 1 | pair-hot-read | pair-mutex | 1.00 | 1.00 | 0–0 | — |
| 1 | pair-hot-read | pair-rwlock | 1.00 | 1.00 | 0–0 | — |
| 1 | pair-hot-read | rwlock | 1.00 | 1.00 | 0–0 | — |
| 1 | pair-hot-read | split-sc | 1.00 | 1.00 | 0–0 | — |
| 1 | pair-hot-write | packed-sc | 1.00 | 1.00 | 46432–55790 | 81 |
| 1 | pair-hot-write | pair-mutex | 1.00 | 1.00 | 86487–88854 | 48 |
| 1 | pair-hot-write | pair-rwlock | 1.00 | 1.00 | 77270–89634 | 128 |
| 1 | pair-hot-write | rwlock | 1.00 | 1.00 | 52215–52665 | 64 |
| 1 | pair-hot-write | split-sc | 1.00 | 1.00 | 33618–42456 | 78 |
| 8 | pair-disjoint-write | packed-sc | 6.29 | 2.84 | 195278–201328 | 98 |
| 8 | pair-disjoint-write | pair-mutex | 6.18 | 2.27 | 294284–409969 | 66 |
| 8 | pair-disjoint-write | pair-rwlock | 6.17 | 2.78 | 368384–384952 | 69 |
| 8 | pair-disjoint-write | rwlock | 7.00 | 2.71 | 211502–221261 | 96 |
| 8 | pair-disjoint-write | split-sc | 6.23 | 3.36 | 137875–148097 | 132 |
| 8 | pair-hot-95r | packed-sc | 6.05 | 3.98 | 1639–1928 | 6152 |
| 8 | pair-hot-95r | pair-mutex | 4.48 | 2.09 | 881–1051 | 38428 |
| 8 | pair-hot-95r | pair-rwlock | 4.64 | 4.01 | 677–742 | 36880 |
| 8 | pair-hot-95r | rwlock | 1.26 | 2.57 | 26–48 | 828297 |
| 8 | pair-hot-95r | split-sc | 6.02 | 3.53 | 1141–1223 | 76040 |
| 8 | pair-hot-read | packed-sc | 6.35 | 1.82 | 0–0 | — |
| 8 | pair-hot-read | pair-mutex | 4.59 | 1.86 | 0–0 | — |
| 8 | pair-hot-read | pair-rwlock | 6.30 | 3.15 | 0–0 | — |
| 8 | pair-hot-read | rwlock | 6.16 | 2.66 | 0–0 | — |
| 8 | pair-hot-read | split-sc | 6.12 | 2.33 | 0–0 | — |
| 8 | pair-hot-write | packed-sc | 5.79 | 5.47 | 3827–4135 | 60839 |
| 8 | pair-hot-write | pair-mutex | 4.72 | 1.60 | 15658–24572 | 29401 |
| 8 | pair-hot-write | pair-rwlock | 4.54 | 2.23 | 16142–24667 | 30644 |
| 8 | pair-hot-write | rwlock | 1.23 | 5.06 | 508–2417 | 339130 |
| 8 | pair-hot-write | split-sc | 5.94 | 13.25 | 3519–4569 | 47211 |
