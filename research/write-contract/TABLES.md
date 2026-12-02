# Recorded performance

Four paired rounds; medians of independent processes. Throughput/CPU/RSS/PSS use untimed passes; percentiles use separate timed passes. No cross-host ranking. Raw observations remain in results/.

## baseline

| Work / callers / B | Source / mode | ops/s | CPU ns/op | RSS KiB | PSS KiB | P95 us | P99 us | P99.9 us |
|---|---|---|---|---|---|---|---|---|
| read / 1 / 64 | candidate / memory | 56,884,218.817 | 17.616 | 2,762.000 | 897.500 | 0.060 | 0.060 | 0.145 |
| read / 1 / 64 | main / memory | 55,644,527.858 | 18.010 | 2,790.000 | 880.000 | 0.060 | 0.060 | 0.145 |
| read / 4 / 64 | candidate / memory | 74,430,253.864 | 40.753 | 2,800.000 | 942.000 | 0.210 | 0.345 | 0.560 |
| read / 4 / 64 | main / memory | 64,853,305.898 | 47.010 | 2,748.000 | 907.000 | 0.145 | 0.220 | 0.350 |
| write / 1 / 64 | candidate / sync | 752.738 | 32,361.640 | 2,730.000 | 878.500 | 2,414.185 | 3,782.279 | 8,338.489 |
| write / 1 / 64 | main / sync | 757.346 | 31,101.996 | 2,680.000 | 863.500 | 2,432.133 | 3,710.411 | 7,925.020 |
| write / 1 / 4096 | candidate / sync | 716.502 | 37,374.578 | 11,036.000 | 9,191.500 | 2,373.604 | 3,795.993 | 8,066.015 |
| write / 1 / 4096 | main / sync | 707.993 | 37,999.838 | 11,030.000 | 9,168.000 | 2,497.597 | 3,852.658 | 8,223.220 |
| write / 4 / 64 | candidate / sync | 1,725.477 | 23,367.217 | 2,872.000 | 962.000 | 4,310.269 | 6,487.706 | 12,021.113 |
| write / 4 / 64 | main / sync | 1,797.717 | 24,355.815 | 2,754.000 | 919.000 | 4,240.895 | 6,058.892 | 10,030.488 |
| write / 4 / 4096 | candidate / memory | 3,103,368.261 | 960.376 | 11,854.000 | 10,001.500 | 5.010 | 8.149 | 23.938 |
| write / 4 / 4096 | candidate / sync | 1,412.088 | 34,294.086 | 11,620.000 | 9,774.000 | 4,528.847 | 6,705.541 | 11,963.809 |
| write / 4 / 4096 | main / memory | 3,716,359.307 | 782.855 | 13,912.000 | 12,020.000 | 4.780 | 8.095 | 23.068 |
| write / 4 / 4096 | main / sync | 1,396.788 | 35,271.583 | 11,558.000 | 9,670.000 | 4,534.122 | 6,771.644 | 12,211.965 |

Paired candidate/reference ratios: throughput >1 is faster; CPU and tail <1 are lower. These are contract-specific comparisons, not a common reliability ranking.

| Work / callers / B | Metric | Median | Range | Favorable pairs |
|---|---|---:|---|---:|
| read memory / 1 / 64 | ops/s | 1.005 | 0.997–1.313 | 3/4 |
| read memory / 1 / 64 | CPU ns/op | 0.995 | 0.762–1.002 | 3/4 |
| read memory / 1 / 64 | P99.9 us | 0.997 | 0.250–1.355 | 2/4 |
| read memory / 4 / 64 | ops/s | 1.046 | 1.017–1.297 | 4/4 |
| read memory / 4 / 64 | CPU ns/op | 0.981 | 0.739–1.048 | 3/4 |
| read memory / 4 / 64 | P99.9 us | 1.021 | 0.935–3.857 | 2/4 |
| write sync / 1 / 64 | ops/s | 1.009 | 0.937–1.034 | 2/4 |
| write sync / 1 / 64 | CPU ns/op | 1.009 | 0.966–1.100 | 1/4 |
| write sync / 1 / 64 | P99.9 us | 1.067 | 0.891–1.296 | 1/4 |
| write sync / 1 / 4096 | ops/s | 1.025 | 0.998–1.071 | 3/4 |
| write sync / 1 / 4096 | CPU ns/op | 0.991 | 0.966–1.033 | 3/4 |
| write sync / 1 / 4096 | P99.9 us | 0.975 | 0.889–1.147 | 3/4 |
| write sync / 4 / 64 | ops/s | 0.991 | 0.938–1.288 | 1/4 |
| write sync / 4 / 64 | CPU ns/op | 0.960 | 0.850–1.014 | 3/4 |
| write sync / 4 / 64 | P99.9 us | 1.162 | 0.749–1.334 | 1/4 |
| write memory / 4 / 4096 | ops/s | 0.897 | 0.589–0.970 | 0/4 |
| write memory / 4 / 4096 | CPU ns/op | 1.246 | 1.010–1.826 | 0/4 |
| write memory / 4 / 4096 | P99.9 us | 1.460 | 0.259–2.347 | 2/4 |
| write sync / 4 / 4096 | ops/s | 1.006 | 0.982–1.016 | 3/4 |
| write sync / 4 / 4096 | CPU ns/op | 0.997 | 0.937–1.008 | 3/4 |
| write sync / 4 / 4096 | P99.9 us | 1.033 | 0.727–1.126 | 2/4 |

## write

| Work / callers / B | Source / mode | ops/s | CPU ns/op | RSS KiB | PSS KiB | P95 us | P99 us | P99.9 us |
|---|---|---|---|---|---|---|---|---|
| mixed20 / 4 / 4096 | a2 / a2 | 480,180.257 | 5,658.853 | 12,686.000 | 10,869.500 | 33.969 | 39.599 | 53.504 |
| mixed20 / 4 / 4096 | candidate / write | 899,046.985 | 2,122.493 | 11,932.000 | 10,024.000 | 16.444 | 24.230 | 36.104 |
| write / 1 / 64 | a2 / a2 | 209,575.525 | 5,813.767 | 2,738.000 | 939.500 | 5.185 | 6.345 | 14.365 |
| write / 1 / 64 | candidate / write | 696,029.613 | 1,316.893 | 2,732.000 | 899.000 | 1.325 | 2.285 | 9.755 |
| write / 1 / 4096 | a2 / a2 | 46,242.528 | 22,385.533 | 11,188.000 | 9,287.500 | 25.849 | 33.614 | 51.169 |
| write / 1 / 4096 | candidate / write | 176,365.883 | 5,125.644 | 10,982.000 | 9,175.000 | 5.835 | 15.139 | 21.220 |
| write / 4 / 64 | a2 / a2 | 385,963.883 | 6,443.079 | 2,820.000 | 971.000 | 12.510 | 17.264 | 24.319 |
| write / 4 / 64 | candidate / write | 475,371.481 | 4,218.954 | 2,824.000 | 961.000 | 12.220 | 16.579 | 24.734 |
| write / 4 / 4096 | a2 / a2 | 102,981.270 | 28,303.786 | 14,436.000 | 12,603.500 | 41.809 | 50.449 | 72.399 |
| write / 4 / 4096 | candidate / write | 193,029.856 | 10,185.220 | 12,344.000 | 10,448.000 | 27.209 | 32.544 | 51.874 |

Paired candidate/reference ratios: throughput >1 is faster; CPU and tail <1 are lower. These are contract-specific comparisons, not a common reliability ranking.

| Work / callers / B | Metric | Median | Range | Favorable pairs |
|---|---|---:|---|---:|
| mixed20 compare / 4 / 4096 | ops/s | 1.915 | 1.694–1.960 | 4/4 |
| mixed20 compare / 4 / 4096 | CPU ns/op | 0.369 | 0.330–0.413 | 4/4 |
| mixed20 compare / 4 / 4096 | P99.9 us | 0.705 | 0.585–0.735 | 4/4 |
| write compare / 1 / 64 | ops/s | 3.308 | 3.198–3.533 | 4/4 |
| write compare / 1 / 64 | CPU ns/op | 0.227 | 0.217–0.238 | 4/4 |
| write compare / 1 / 64 | P99.9 us | 0.682 | 0.648–0.732 | 4/4 |
| write compare / 1 / 4096 | ops/s | 3.840 | 3.794–3.901 | 4/4 |
| write compare / 1 / 4096 | CPU ns/op | 0.229 | 0.219–0.231 | 4/4 |
| write compare / 1 / 4096 | P99.9 us | 0.432 | 0.264–0.525 | 4/4 |
| write compare / 4 / 64 | ops/s | 1.242 | 1.199–1.255 | 4/4 |
| write compare / 4 / 64 | CPU ns/op | 0.646 | 0.639–0.801 | 4/4 |
| write compare / 4 / 64 | P99.9 us | 0.998 | 0.965–1.071 | 2/4 |
| write compare / 4 / 4096 | ops/s | 1.815 | 1.516–2.205 | 4/4 |
| write compare / 4 / 4096 | CPU ns/op | 0.344 | 0.343–0.388 | 4/4 |
| write compare / 4 / 4096 | P99.9 us | 0.740 | 0.621–0.816 | 4/4 |

## maintenance

| Work / callers / B | Source / mode | ops/s | CPU ns/op | RSS KiB | PSS KiB | P95 us | P99 us | P99.9 us |
|---|---|---|---|---|---|---|---|---|
| write / 4 / 4096 | candidate / sync | 1,318.456 | 36,165.377 | 15,804.000 | 13,947.500 | 5,652.030 | 9,000.721 | 16,686.165 |
| write / 4 / 4096 | candidate / write | 109,353.090 | 11,442.326 | 15,836.000 | 13,983.500 | 23.004 | 30.735 | 49.339 |

Paired candidate/reference ratios: throughput >1 is faster; CPU and tail <1 are lower. These are contract-specific comparisons, not a common reliability ranking.

| Work / callers / B | Metric | Median | Range | Favorable pairs |
|---|---|---:|---|---:|
| write compare / 4 / 4096 | ops/s | 83.881 | 81.290–95.854 | 4/4 |
| write compare / 4 / 4096 | CPU ns/op | 0.314 | 0.301–0.327 | 4/4 |
| write compare / 4 / 4096 | P99.9 us | 0.003 | 0.003–0.004 | 4/4 |

Maintenance costs, untimed-pass medians. Eight cycles per process; these costs are included in the execution window except Drop/reopen. Disk allocation is not encoded-byte efficiency.

| Mode | barrier ms | checkpoint ms | max checkpoint ms | logical WAL B | cycle high WAL B | allocated disk B | Drop ms | reopen + verify ms |
|---|---|---|---|---|---|---|---|---|
| sync | 0.001 | 88.851 | 13.404 | 4,208,156.500 | 21,148,226.000 | 12,582,912.000 | 0.132 | 5.680 |
| write | 70.979 | 87.308 | 14.136 | 4,208,156.500 | 21,148,226.000 | 12,582,912.000 | 0.106 | 6.036 |

## Allocation counting

Separate instrumented passes, including driver allocations; these are counts, not uninstrumented performance.

| Source / mode | Callers | Allocations/op | Allocated bytes/op |
|---|---:|---:|---:|
| candidate / sync | 1 | 13.0017 | 20568.076 |
| candidate / write | 1 | 13.0017 | 20568.076 |
| a2 / a2 | 1 | 10.0017 | 20512.076 |
| candidate / sync | 4 | 12.4924 | 20519.326 |
| candidate / write | 4 | 12.5835 | 20528.068 |
| a2 / a2 | 4 | 9.8308 | 20496.060 |

## Memory follow-up control

Six balanced orders, 1,048,576 operations, same retained ELF and public API; an additional build omits Write adapter monomorphizations. Diagnostic only: it does not discard or replace the original short-panel regression. Untimed passes provide no latency samples.

| Source | ops/s | CPU ns/op | RSS KiB | PSS KiB |
|---|---:|---:|---:|---:|
| candidate_all | 3,244,106.664 | 998.909 | 12,240.000 | 10,346.000 |
| candidate_no_write_adapter | 3,027,163.838 | 1,114.942 | 12,506.000 | 10,626.000 |
| main | 3,198,546.727 | 983.737 | 11,630.000 | 9,783.500 |

| Candidate / main | Metric | Paired median | Range | Favorable pairs |
|---|---|---:|---|---:|
| candidate_all | ops/s | 1.099 | 0.739–1.972 | 4/6 |
| candidate_all | CPU ns/op | 0.914 | 0.541–1.466 | 3/6 |
| candidate_no_write_adapter | ops/s | 1.103 | 0.704–1.985 | 5/6 |
| candidate_no_write_adapter | CPU ns/op | 0.894 | 0.553–1.567 | 4/6 |
