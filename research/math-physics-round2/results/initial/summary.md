# Diagnostic matrix: initial

**Classification: shared-host diagnostics; exclusive physical resources not established.**

Source commit: `1f3b90266c7b64b01c5d6f0790b087c7f4e1381a`. Binary SHA-256: `872f657621e2aabdfc1928ff9b627e756a0ea4fffdd5bd3490279e69d36b46f1`.
Retained runs: **285**; per-case repetitions: **3**. Exact raw samples and commands: `raw.jsonl.gz`; all aggregate rows: `trials.csv`.

All medians and ranges use the complete repetitions. Separate phase medians need not sum to the median lifecycle cost. Whole-process CPU/RSS is in the CSV with its separate scope; it is not hot-path CPU cost.

## Foreground bursts and complete expiry cycles

Fixed total 262,144 operations per run. Partitioned cases change the per-thread working set with thread count. A cycle includes foreground, notification maintenance and terminal expiry of every slot. Construction/population is excluded. Latency percentiles are nearest-rank statistics of the retained sampled operations.

| Workload | Slots | Threads | Control | Foreground median ns/op | Cycle median ns/op | Cycle range ns/op | Sample p99 median ns | Sample p99.9 median ns | Known layout bytes |
| --- | ---: | ---: | --- | ---: | ---: | --- | ---: | ---: | ---: |
| extend_partitioned | 16,384 | 1 | flat | 26.358 | 29.091 | 22.540–31.172 | 93 | 202 | 786,552 |
| extend_partitioned | 16,384 | 1 | heap | 68.457 | 81.915 | 73.769–89.259 | 216 | 412 | 1,179,760 |
| extend_partitioned | 16,384 | 1 | inbox | 20.024 | 26.552 | 26.186–28.146 | 62 | 200 | 1,181,808 |
| extend_partitioned | 16,384 | 1 | scan | 25.226 | 28.842 | 20.522–31.345 | 96 | 191 | 655,384 |
| extend_partitioned | 16,384 | 1 | tree | 21.831 | 25.338 | 24.645–51.387 | 71 | 189 | 1,048,664 |
| extend_partitioned | 16,384 | 4 | flat | 12.571 | 15.211 | 14.379–16.187 | 112 | 274 | 786,552 |
| extend_partitioned | 16,384 | 4 | heap | 199.503 | 209.286 | 140.058–280.073 | 12402 | 82614 | 1,179,760 |
| extend_partitioned | 16,384 | 4 | inbox | 12.677 | 20.012 | 14.283–21.552 | 120 | 322 | 1,181,808 |
| extend_partitioned | 16,384 | 4 | scan | 11.716 | 14.544 | 9.533–15.218 | 102 | 285 | 655,384 |
| extend_partitioned | 16,384 | 4 | tree | 11.631 | 15.358 | 13.790–15.683 | 85 | 297 | 1,048,664 |
| extend_partitioned | 16,384 | 8 | flat | 7.326 | 10.890 | 10.736–11.739 | 181 | 546 | 786,552 |
| extend_partitioned | 16,384 | 8 | heap | 306.156 | 317.823 | 251.177–439.042 | 80903 | 177394 | 1,179,760 |
| extend_partitioned | 16,384 | 8 | inbox | 8.058 | 16.645 | 15.921–24.668 | 145 | 577 | 1,181,808 |
| extend_partitioned | 16,384 | 8 | scan | 6.883 | 11.446 | 9.961–12.770 | 191 | 550 | 655,384 |
| extend_partitioned | 16,384 | 8 | tree | 9.021 | 13.822 | 13.446–18.882 | 195 | 525 | 1,048,664 |
| read_partitioned | 16,384 | 1 | flat | 23.131 | 25.550 | 18.892–28.698 | 89 | 138 | 786,552 |
| read_partitioned | 16,384 | 1 | heap | 17.472 | 24.741 | 24.212–25.135 | 59 | 179 | 1,179,760 |
| read_partitioned | 16,384 | 1 | inbox | 19.326 | 26.827 | 24.740–32.745 | 67 | 164 | 1,181,808 |
| read_partitioned | 16,384 | 1 | scan | 22.188 | 25.059 | 20.678–25.971 | 87 | 210 | 655,384 |
| read_partitioned | 16,384 | 1 | tree | 22.190 | 26.609 | 20.157–28.363 | 92 | 111 | 1,048,664 |
| read_partitioned | 16,384 | 4 | flat | 10.156 | 12.650 | 9.604–13.321 | 67 | 262 | 786,552 |
| read_partitioned | 16,384 | 4 | heap | 9.154 | 18.288 | 15.093–21.490 | 94 | 307 | 1,179,760 |
| read_partitioned | 16,384 | 4 | inbox | 11.332 | 19.008 | 13.475–20.619 | 127 | 278 | 1,181,808 |
| read_partitioned | 16,384 | 4 | scan | 9.916 | 14.790 | 9.574–16.919 | 109 | 296 | 655,384 |
| read_partitioned | 16,384 | 4 | tree | 11.431 | 15.259 | 12.129–15.341 | 69 | 330 | 1,048,664 |
| read_partitioned | 16,384 | 8 | flat | 6.694 | 10.714 | 8.650–10.828 | 186 | 543 | 786,552 |
| read_partitioned | 16,384 | 8 | heap | 7.730 | 17.848 | 14.979–22.342 | 160 | 533 | 1,179,760 |
| read_partitioned | 16,384 | 8 | inbox | 7.064 | 14.787 | 13.883–21.277 | 158 | 438 | 1,181,808 |
| read_partitioned | 16,384 | 8 | scan | 7.730 | 13.184 | 11.420–14.696 | 175 | 585 | 655,384 |
| read_partitioned | 16,384 | 8 | tree | 6.590 | 12.065 | 10.550–12.149 | 172 | 522 | 1,048,664 |
| shorten_partitioned | 16,384 | 1 | flat | 51.187 | 53.402 | 50.105–65.986 | 109 | 267 | 786,552 |
| shorten_partitioned | 16,384 | 1 | heap | 131.918 | 144.947 | 101.522–150.954 | 232 | 316 | 1,179,760 |
| shorten_partitioned | 16,384 | 1 | inbox | 34.783 | 52.454 | 43.284–57.505 | 108 | 179 | 1,181,808 |
| shorten_partitioned | 16,384 | 1 | scan | 26.274 | 29.553 | 29.495–38.619 | 98 | 201 | 655,384 |
| shorten_partitioned | 16,384 | 1 | tree | 303.170 | 306.548 | 297.335–403.746 | 462 | 616 | 1,048,664 |
| shorten_partitioned | 16,384 | 4 | flat | 81.320 | 83.626 | 66.640–97.232 | 1440 | 28327 | 786,552 |
| shorten_partitioned | 16,384 | 4 | heap | 292.183 | 302.589 | 297.068–328.883 | 33730 | 90072 | 1,179,760 |
| shorten_partitioned | 16,384 | 4 | inbox | 17.973 | 38.685 | 37.993–39.078 | 136 | 354 | 1,181,808 |
| shorten_partitioned | 16,384 | 4 | scan | 11.766 | 14.894 | 9.686–16.960 | 82 | 351 | 655,384 |
| shorten_partitioned | 16,384 | 4 | tree | 341.333 | 345.623 | 324.226–367.072 | 2582 | 49153 | 1,048,664 |
| shorten_partitioned | 16,384 | 8 | flat | 165.492 | 167.868 | 159.099–171.465 | 22126 | 106456 | 786,552 |
| shorten_partitioned | 16,384 | 8 | heap | 277.730 | 291.762 | 277.378–444.274 | 65937 | 172483 | 1,179,760 |
| shorten_partitioned | 16,384 | 8 | inbox | 9.350 | 30.718 | 23.172–39.116 | 248 | 590 | 1,181,808 |
| shorten_partitioned | 16,384 | 8 | scan | 7.409 | 10.392 | 10.208–13.236 | 175 | 588 | 655,384 |
| shorten_partitioned | 16,384 | 8 | tree | 508.836 | 512.747 | 490.960–525.165 | 26403 | 454566 | 1,048,664 |

## Maintenance cycles

Each run contains five measured cycles. Values are medians across runs of the average per-cycle cost. Foreground includes all mutations/preparation for that cycle; cleanup is the measured final sweep. The separately recorded reset is excluded. Record checks count fixed slots, including empty ones. Index probes have implementation-specific meanings and are not comparable hardware events.

| Workload | Slots | Control | Preparation median µs | Cleanup median µs | Complete cycle median µs | Cycle range µs | Examined slots/cycle | Index probes/cycle |
| --- | ---: | --- | ---: | ---: | ---: | --- | ---: | ---: |
| dense | 4,096 | flat | 158.995 | 104.053 | 261.325 | 260.833–378.041 | 4096.0 | 8193.0 |
| dense | 4,096 | heap | 149.827 | 486.837 | 636.664 | 571.691–673.677 | 4096.0 | 98331.0 |
| dense | 4,096 | inbox | 121.766 | 207.379 | 329.145 | 301.982–440.566 | 4096.0 | 31479.4 |
| dense | 4,096 | scan | 74.779 | 79.400 | 162.496 | 125.570–177.109 | 4096.0 | 0.0 |
| dense | 4,096 | tree | 934.235 | 201.514 | 1164.645 | 1016.927–1215.850 | 4096.0 | 16381.0 |
| dense | 65,536 | flat | 2950.178 | 2309.676 | 5259.854 | 4689.727–5439.694 | 65536.0 | 131073.0 |
| dense | 65,536 | heap | 2514.807 | 7474.514 | 11747.365 | 9340.666–13726.443 | 65536.0 | 2097187.0 |
| dense | 65,536 | inbox | 2118.755 | 5132.517 | 7376.280 | 5734.650–7498.783 | 65536.0 | 556991.4 |
| dense | 65,536 | scan | 1071.942 | 1295.240 | 2349.682 | 2324.075–3744.785 | 65536.0 | 0.0 |
| dense | 65,536 | tree | 17666.565 | 3395.381 | 21061.946 | 20281.906–28458.623 | 65536.0 | 262141.0 |
| dirty | 4,096 | flat | 170.717 | 0.040 | 170.750 | 164.617–259.723 | 0.0 | 1.0 |
| dirty | 4,096 | heap | 174.791 | 0.049 | 174.840 | 144.030–184.898 | 0.0 | 1.0 |
| dirty | 4,096 | inbox | 127.989 | 152.981 | 275.914 | 271.556–303.877 | 4096.0 | 15359.4 |
| dirty | 4,096 | scan | 64.696 | 55.420 | 120.103 | 118.896–143.056 | 4096.0 | 0.0 |
| dirty | 4,096 | tree | 866.928 | 0.079 | 867.014 | 802.818–998.500 | 0.0 | 1.0 |
| dirty | 65,536 | flat | 2508.742 | 0.059 | 2508.801 | 2497.115–2881.615 | 0.0 | 1.0 |
| dirty | 65,536 | heap | 3301.373 | 0.074 | 3301.457 | 3271.236–3345.915 | 0.0 | 1.0 |
| dirty | 65,536 | inbox | 1911.217 | 2372.826 | 4284.043 | 4181.237–5981.509 | 65536.0 | 237176.4 |
| dirty | 65,536 | scan | 1029.632 | 944.475 | 1974.107 | 1971.744–2027.602 | 65536.0 | 0.0 |
| dirty | 65,536 | tree | 17588.769 | 0.087 | 17588.826 | 17185.876–20244.566 | 0.0 | 1.0 |
| quiet | 4,096 | flat | 0.044 | 0.030 | 0.076 | 0.071–0.082 | 0.0 | 1.0 |
| quiet | 4,096 | heap | 0.040 | 0.053 | 0.100 | 0.092–0.130 | 0.0 | 1.0 |
| quiet | 4,096 | inbox | 0.046 | 0.203 | 0.249 | 0.235–0.258 | 0.0 | 65.0 |
| quiet | 4,096 | scan | 0.070 | 55.423 | 55.492 | 53.987–64.769 | 4096.0 | 0.0 |
| quiet | 4,096 | tree | 0.038 | 0.039 | 0.079 | 0.070–0.079 | 0.0 | 1.0 |
| quiet | 65,536 | flat | 0.034 | 0.032 | 0.065 | 0.065–0.091 | 0.0 | 1.0 |
| quiet | 65,536 | heap | 0.041 | 0.077 | 0.118 | 0.082–0.126 | 0.0 | 1.0 |
| quiet | 65,536 | inbox | 0.041 | 2.072 | 2.120 | 1.513–5.507 | 0.0 | 1025.0 |
| quiet | 65,536 | scan | 0.097 | 1087.930 | 1088.027 | 1000.662–1162.058 | 65536.0 | 0.0 |
| quiet | 65,536 | tree | 0.030 | 0.044 | 0.073 | 0.067–0.077 | 0.0 | 1.0 |
| sparse | 4,096 | flat | 0.123 | 21.693 | 21.832 | 15.877–23.083 | 1.0 | 8193.0 |
| sparse | 4,096 | heap | 0.106 | 0.236 | 0.341 | 0.315–0.384 | 1.0 | 27.0 |
| sparse | 4,096 | inbox | 0.074 | 0.330 | 0.404 | 0.352–0.638 | 1.0 | 88.4 |
| sparse | 4,096 | scan | 0.113 | 68.548 | 68.669 | 65.739–69.499 | 4096.0 | 0.0 |
| sparse | 4,096 | tree | 0.297 | 0.562 | 0.851 | 0.810–1.277 | 1.0 | 49.0 |
| sparse | 65,536 | flat | 0.275 | 177.862 | 178.033 | 177.064–218.273 | 1.0 | 131073.0 |
| sparse | 65,536 | heap | 0.491 | 2.372 | 2.932 | 2.498–2.938 | 1.0 | 35.0 |
| sparse | 65,536 | inbox | 0.141 | 3.876 | 4.017 | 3.250–4.292 | 1.0 | 1056.4 |
| sparse | 65,536 | scan | 0.304 | 1040.255 | 1041.448 | 981.687–1064.978 | 65536.0 | 0.0 |
| sparse | 65,536 | tree | 0.701 | 1.675 | 2.376 | 2.271–2.823 | 1.0 | 65.0 |
| stale | 4,096 | flat | 246.933 | 100.611 | 348.488 | 336.133–357.057 | 4096.0 | 8194.0 |
| stale | 4,096 | heap | 406.352 | 0.045 | 406.397 | 338.565–421.087 | 0.0 | 2.0 |
| stale | 4,096 | inbox | 484.078 | 533.563 | 1028.669 | 873.989–1075.351 | 8192.0 | 113754.4 |
| stale | 4,096 | scan | 192.882 | 64.231 | 257.113 | 230.777–284.284 | 8192.0 | 0.0 |
| stale | 4,096 | tree | 984.369 | 230.624 | 1200.572 | 1193.139–1259.637 | 4096.0 | 16382.0 |
| stale | 65,536 | flat | 4033.975 | 1769.245 | 6042.535 | 5717.557–6056.790 | 65536.0 | 131074.0 |
| stale | 65,536 | heap | 6305.097 | 0.112 | 6305.209 | 6248.906–7360.683 | 0.0 | 2.0 |
| stale | 65,536 | inbox | 6762.947 | 9772.931 | 16718.676 | 15727.839–16938.396 | 131072.0 | 2335387.4 |
| stale | 65,536 | scan | 3796.277 | 1184.533 | 4982.833 | 4980.811–5037.001 | 131072.0 | 0.0 |
| stale | 65,536 | tree | 18497.786 | 3069.342 | 21482.793 | 21114.938–25207.872 | 65536.0 | 262142.0 |

## Limits

These are fixed-slot, explicit-time, non-durable component experiments. They do not compare complete Nazo-State/Valkey/Kevy semantics. They do not establish novelty, hardware-isolated performance, steady-state tails, writer/cleaner overlap, reclamation under arbitrary reader holds, or a replacement architecture. Raw evidence is retained to guide and falsify the next experiment.
