# Diagnostic matrix: strengthened

**Classification: shared-host diagnostics; exclusive physical resources not established.**

Source commit: `41f02c6f11450eb2f0b448865396d1c0a88389a8`. Binary SHA-256: `e6e3f654128e8ee54344f77c4c6a4291394b951c723d671732c7679cfccec682`.
Retained runs: **294**; per-case repetitions: **3**. Exact raw samples and commands: `raw.jsonl.gz`; all aggregate rows: `trials.csv`.

All medians and ranges use the complete repetitions. Separate phase medians need not sum to the median lifecycle cost. Whole-process CPU/RSS is in the CSV with its separate scope; it is not hot-path CPU cost.

## Foreground bursts and complete expiry cycles

Fixed total 262,144 operations per foreground run (the smoke suite overrides this with its recorded small cases). Partitioned cases change the per-thread working set with thread count. A cycle includes foreground, notification maintenance and terminal expiry of every slot. Construction/population is excluded. Latency percentiles are nearest-rank statistics of the retained sampled operations.

| Workload | Slots | Threads | Control | Foreground median ns/op | Cycle median ns/op | Cycle range ns/op | Sample p99 median ns | Sample p99.9 median ns | Known layout bytes |
| --- | ---: | ---: | --- | ---: | ---: | --- | ---: | ---: | ---: |
| read_hot | 16,384 | 1 | flat | 18.353 | 20.375 | 19.766–22.559 | 38 | 56 | 786,552 |
| read_hot | 16,384 | 1 | heap | 19.412 | 26.525 | 24.123–28.383 | 38 | 48 | 1,179,768 |
| read_hot | 16,384 | 1 | heap_bulk | 19.623 | 22.200 | 20.290–24.578 | 39 | 66 | 1,179,768 |
| read_hot | 16,384 | 1 | inbox | 19.510 | 26.795 | 25.795–28.371 | 39 | 53 | 1,181,816 |
| read_hot | 16,384 | 1 | inbox_bulk | 18.857 | 21.870 | 21.534–22.291 | 39 | 55 | 1,181,816 |
| read_hot | 16,384 | 1 | scan | 17.786 | 20.298 | 19.382–20.597 | 35 | 42 | 655,384 |
| read_hot | 16,384 | 1 | tree | 19.028 | 22.860 | 22.428–24.761 | 40 | 103 | 1,048,664 |
| read_hot | 16,384 | 4 | flat | 49.058 | 52.033 | 46.001–59.830 | 761 | 1031 | 786,552 |
| read_hot | 16,384 | 4 | heap | 45.464 | 54.989 | 54.756–73.019 | 769 | 1025 | 1,179,768 |
| read_hot | 16,384 | 4 | heap_bulk | 68.369 | 72.651 | 44.555–74.661 | 882 | 1032 | 1,179,768 |
| read_hot | 16,384 | 4 | inbox | 70.017 | 77.644 | 73.515–82.881 | 959 | 1322 | 1,181,816 |
| read_hot | 16,384 | 4 | inbox_bulk | 53.161 | 69.057 | 45.998–389.124 | 763 | 1172 | 1,181,816 |
| read_hot | 16,384 | 4 | scan | 64.153 | 66.936 | 63.995–69.182 | 863 | 1293 | 655,384 |
| read_hot | 16,384 | 4 | tree | 67.484 | 71.252 | 69.532–80.300 | 1009 | 3120 | 1,048,664 |
| read_hot | 16,384 | 8 | flat | 93.119 | 95.941 | 90.270–99.844 | 3380 | 6329 | 786,552 |
| read_hot | 16,384 | 8 | heap | 90.351 | 97.668 | 85.886–112.189 | 3064 | 8427 | 1,179,768 |
| read_hot | 16,384 | 8 | heap_bulk | 91.194 | 95.643 | 78.568–100.222 | 2567 | 21095 | 1,179,768 |
| read_hot | 16,384 | 8 | inbox | 98.957 | 108.580 | 96.254–109.322 | 2879 | 19993 | 1,181,816 |
| read_hot | 16,384 | 8 | inbox_bulk | 94.167 | 99.706 | 97.472–110.377 | 2871 | 23102 | 1,181,816 |
| read_hot | 16,384 | 8 | scan | 87.839 | 91.110 | 87.736–119.830 | 3260 | 18903 | 655,384 |
| read_hot | 16,384 | 8 | tree | 117.874 | 121.743 | 100.165–127.992 | 3355 | 25154 | 1,048,664 |
| reset_hot | 16,384 | 1 | flat | 45.722 | 48.095 | 45.540–57.010 | 69 | 100 | 786,552 |
| reset_hot | 16,384 | 1 | heap | 32.916 | 38.958 | 38.113–42.223 | 52 | 80 | 1,179,768 |
| reset_hot | 16,384 | 1 | heap_bulk | 36.475 | 38.770 | 36.268–43.008 | 58 | 141 | 1,179,768 |
| reset_hot | 16,384 | 1 | inbox | 26.254 | 33.310 | 32.681–79.031 | 47 | 79 | 1,181,816 |
| reset_hot | 16,384 | 1 | inbox_bulk | 25.949 | 29.213 | 27.061–30.595 | 46 | 58 | 1,181,816 |
| reset_hot | 16,384 | 1 | scan | 18.286 | 20.674 | 19.925–22.786 | 37 | 55 | 655,384 |
| reset_hot | 16,384 | 1 | tree | 348.440 | 351.975 | 348.673–362.426 | 416 | 793 | 1,048,664 |
| reset_hot | 16,384 | 4 | flat | 71.361 | 75.098 | 70.603–77.321 | 7264 | 59067 | 786,552 |
| reset_hot | 16,384 | 4 | heap | 84.080 | 93.468 | 90.743–116.154 | 7103 | 44844 | 1,179,768 |
| reset_hot | 16,384 | 4 | heap_bulk | 92.990 | 97.349 | 86.800–101.324 | 4822 | 54136 | 1,179,768 |
| reset_hot | 16,384 | 4 | inbox | 59.361 | 67.182 | 65.306–67.185 | 1989 | 49238 | 1,181,816 |
| reset_hot | 16,384 | 4 | inbox_bulk | 59.298 | 63.705 | 56.039–73.647 | 2306 | 27574 | 1,181,816 |
| reset_hot | 16,384 | 4 | scan | 57.311 | 60.323 | 52.794–60.439 | 2425 | 16321 | 655,384 |
| reset_hot | 16,384 | 4 | tree | 231.660 | 237.929 | 218.035–246.128 | 27761 | 74702 | 1,048,664 |
| reset_hot | 16,384 | 8 | flat | 125.671 | 133.809 | 110.564–138.518 | 30204 | 88373 | 786,552 |
| reset_hot | 16,384 | 8 | heap | 172.544 | 180.209 | 177.911–200.567 | 49171 | 207007 | 1,179,768 |
| reset_hot | 16,384 | 8 | heap_bulk | 188.708 | 195.678 | 176.576–199.873 | 41985 | 98813 | 1,179,768 |
| reset_hot | 16,384 | 8 | inbox | 107.289 | 118.031 | 111.654–136.048 | 19480 | 68924 | 1,181,816 |
| reset_hot | 16,384 | 8 | inbox_bulk | 99.417 | 104.357 | 100.000–119.240 | 15577 | 94842 | 1,181,816 |
| reset_hot | 16,384 | 8 | scan | 104.607 | 107.311 | 106.387–117.399 | 21589 | 149589 | 655,384 |
| reset_hot | 16,384 | 8 | tree | 226.316 | 230.338 | 190.355–253.266 | 50434 | 180659 | 1,048,664 |
| shorten_partitioned | 16,384 | 1 | flat | 44.263 | 46.193 | 45.935–48.755 | 85 | 219 | 786,552 |
| shorten_partitioned | 16,384 | 1 | heap | 94.666 | 102.278 | 100.356–103.339 | 185 | 254 | 1,179,768 |
| shorten_partitioned | 16,384 | 1 | heap_bulk | 94.544 | 96.921 | 92.578–99.973 | 185 | 325 | 1,179,768 |
| shorten_partitioned | 16,384 | 1 | inbox | 29.473 | 41.372 | 39.620–55.075 | 73 | 137 | 1,181,816 |
| shorten_partitioned | 16,384 | 1 | inbox_bulk | 27.172 | 32.765 | 31.880–40.093 | 62 | 113 | 1,181,816 |
| shorten_partitioned | 16,384 | 1 | scan | 20.540 | 23.155 | 20.802–25.327 | 50 | 167 | 655,384 |
| shorten_partitioned | 16,384 | 1 | tree | 309.407 | 313.176 | 304.446–328.727 | 405 | 626 | 1,048,664 |
| shorten_partitioned | 16,384 | 4 | flat | 95.706 | 98.003 | 93.673–112.456 | 1710 | 15797 | 786,552 |
| shorten_partitioned | 16,384 | 4 | heap | 224.144 | 236.743 | 169.650–255.269 | 27392 | 86052 | 1,179,768 |
| shorten_partitioned | 16,384 | 4 | heap_bulk | 165.439 | 169.298 | 130.915–317.545 | 31793 | 126215 | 1,179,768 |
| shorten_partitioned | 16,384 | 4 | inbox | 13.027 | 24.451 | 21.805–26.990 | 127 | 353 | 1,181,816 |
| shorten_partitioned | 16,384 | 4 | inbox_bulk | 18.714 | 25.083 | 20.945–25.813 | 169 | 499 | 1,181,816 |
| shorten_partitioned | 16,384 | 4 | scan | 9.990 | 12.995 | 9.585–15.605 | 68 | 311 | 655,384 |
| shorten_partitioned | 16,384 | 4 | tree | 353.187 | 360.871 | 338.184–362.142 | 2840 | 19310 | 1,048,664 |
| shorten_partitioned | 16,384 | 8 | flat | 167.715 | 170.639 | 159.647–174.254 | 21312 | 74327 | 786,552 |
| shorten_partitioned | 16,384 | 8 | heap | 393.500 | 404.703 | 363.323–601.576 | 73178 | 304166 | 1,179,768 |
| shorten_partitioned | 16,384 | 8 | heap_bulk | 470.841 | 475.300 | 435.032–567.378 | 83556 | 339012 | 1,179,768 |
| shorten_partitioned | 16,384 | 8 | inbox | 8.613 | 23.567 | 20.007–27.444 | 277 | 677 | 1,181,816 |
| shorten_partitioned | 16,384 | 8 | inbox_bulk | 17.854 | 27.029 | 24.418–42.590 | 255 | 774 | 1,181,816 |
| shorten_partitioned | 16,384 | 8 | scan | 9.314 | 16.305 | 12.144–18.050 | 133 | 437 | 655,384 |
| shorten_partitioned | 16,384 | 8 | tree | 533.611 | 539.188 | 512.561–540.731 | 28960 | 126114 | 1,048,664 |

## Maintenance cycles

Values are medians across runs of the average per-cycle cost, divided by the completed cycle count recorded in each run (five for the initial/strengthened suites). Foreground includes all mutations/preparation for that cycle; cleanup is the measured final sweep. The separately recorded reset is excluded. Record checks count fixed slots, including empty ones. Index probes have implementation-specific meanings and are not comparable hardware events.

| Workload | Slots | Control | Preparation median µs | Cleanup median µs | Complete cycle median µs | Cycle range µs | Examined slots/cycle | Index probes/cycle |
| --- | ---: | --- | ---: | ---: | ---: | --- | ---: | ---: |
| dense | 65,536 | flat | 2551.397 | 1872.674 | 4424.071 | 4181.131–4724.348 | 65536.0 | 131073.0 |
| dense | 65,536 | heap | 2220.289 | 7076.333 | 9296.622 | 9038.202–9453.260 | 65536.0 | 2097187.0 |
| dense | 65,536 | heap_bulk | 2077.737 | 2077.878 | 4155.614 | 4107.498–4483.895 | 69392.0 | 287318.0 |
| dense | 65,536 | inbox | 1904.318 | 4032.730 | 5937.048 | 5398.498–6122.903 | 65536.0 | 556991.4 |
| dense | 65,536 | inbox_bulk | 1816.020 | 2684.510 | 4500.530 | 4349.728–5580.127 | 69392.0 | 218270.0 |
| dense | 65,536 | scan | 1107.036 | 1220.628 | 2327.664 | 2159.689–2512.409 | 65536.0 | 0.0 |
| dense | 65,536 | tree | 17094.809 | 3436.281 | 20531.090 | 20045.530–22500.755 | 65536.0 | 262141.0 |
| dirty | 65,536 | flat | 2531.209 | 0.050 | 2531.259 | 2514.428–2573.217 | 0.0 | 1.0 |
| dirty | 65,536 | heap | 2609.524 | 0.058 | 2609.582 | 2430.905–2839.565 | 0.0 | 1.0 |
| dirty | 65,536 | heap_bulk | 2598.146 | 0.067 | 2598.202 | 2493.681–2675.058 | 0.0 | 1.0 |
| dirty | 65,536 | inbox | 1972.830 | 2344.181 | 4291.005 | 4207.359–4798.648 | 65536.0 | 237176.4 |
| dirty | 65,536 | inbox_bulk | 2019.883 | 2077.071 | 4096.954 | 3908.359–4262.115 | 69392.0 | 176471.0 |
| dirty | 65,536 | scan | 1180.766 | 1099.814 | 2296.505 | 2124.647–2477.285 | 65536.0 | 0.0 |
| dirty | 65,536 | tree | 17547.276 | 0.066 | 17547.343 | 17494.824–27125.697 | 0.0 | 1.0 |
| quiet | 65,536 | flat | 0.049 | 0.033 | 0.082 | 0.080–0.082 | 0.0 | 1.0 |
| quiet | 65,536 | heap | 0.034 | 0.045 | 0.078 | 0.072–0.122 | 0.0 | 1.0 |
| quiet | 65,536 | heap_bulk | 0.036 | 0.051 | 0.088 | 0.074–0.108 | 0.0 | 1.0 |
| quiet | 65,536 | inbox | 0.033 | 1.833 | 1.865 | 1.579–1.941 | 0.0 | 1025.0 |
| quiet | 65,536 | inbox_bulk | 0.038 | 1.840 | 1.874 | 1.599–2.095 | 0.0 | 1025.0 |
| quiet | 65,536 | scan | 0.145 | 989.074 | 989.197 | 977.979–1126.418 | 65536.0 | 0.0 |
| quiet | 65,536 | tree | 0.053 | 0.030 | 0.083 | 0.079–0.603 | 0.0 | 1.0 |
| sparse | 65,536 | flat | 0.239 | 178.944 | 179.080 | 176.407–232.722 | 1.0 | 131073.0 |
| sparse | 65,536 | heap | 0.355 | 1.521 | 2.023 | 1.765–2.699 | 1.0 | 35.0 |
| sparse | 65,536 | heap_bulk | 0.331 | 1.817 | 2.148 | 1.802–2.406 | 1.0 | 35.0 |
| sparse | 65,536 | inbox | 0.132 | 2.821 | 2.987 | 2.938–3.454 | 1.0 | 1056.4 |
| sparse | 65,536 | inbox_bulk | 0.119 | 2.919 | 3.023 | 2.883–3.404 | 1.0 | 1056.4 |
| sparse | 65,536 | scan | 0.321 | 980.951 | 981.977 | 917.007–1034.391 | 65536.0 | 0.0 |
| sparse | 65,536 | tree | 0.715 | 1.538 | 2.253 | 2.031–13.361 | 1.0 | 65.0 |
| stale | 65,536 | flat | 3778.696 | 1507.272 | 5302.117 | 4979.518–5323.583 | 65536.0 | 131074.0 |
| stale | 65,536 | heap | 6019.221 | 0.132 | 6019.292 | 5948.584–6888.209 | 0.0 | 2.0 |
| stale | 65,536 | heap_bulk | 6088.304 | 0.094 | 6088.384 | 5972.677–8953.910 | 0.0 | 2.0 |
| stale | 65,536 | inbox | 5486.733 | 7383.630 | 13017.975 | 12791.812–13432.268 | 131072.0 | 2335387.4 |
| stale | 65,536 | inbox_bulk | 5202.499 | 2438.722 | 7730.036 | 7641.221–7790.457 | 138784.0 | 464813.0 |
| stale | 65,536 | scan | 3153.224 | 971.436 | 4124.659 | 3865.258–5367.137 | 131072.0 | 0.0 |
| stale | 65,536 | tree | 18656.108 | 2944.591 | 21780.184 | 21118.262–22093.369 | 65536.0 | 262142.0 |

## Limits

These are fixed-slot, explicit-time, non-durable component experiments. They do not compare complete Nazo-State/Valkey/Kevy semantics. They do not establish novelty, hardware-isolated performance, steady-state tails, writer/cleaner overlap, reclamation under arbitrary reader holds, or a replacement architecture. Raw evidence is retained to guide and falsify the next experiment.
