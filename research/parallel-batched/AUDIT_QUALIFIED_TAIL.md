# Independent audit: qualified tail characterization

**The failed S4 uninstrumented adoption decision remains unchanged.** This separate clocked experiment characterizes tail latency and resource scope; its throughput and CPU numbers are not a replacement screen and do not authorize more threshold searches.

Reviewed 2026-12-01T02:03:06.560803+00:00. **57/57 original receipts and all 198 active role × request/API-boundary populations pass.** Every population has at least 100,002 observations within its own process; the largest has 434,548. Verified 18,474,664 actual requests and 86,672 memory samples. No performance run was added.

Quantile ranks were recomputed independently with exact integer arithmetic: ceil(95n/100), ceil(99n/100), ceil(999n/1000). Every retained histogram sums to the separately reconstructed role population. The recorded upper bucket boundary covers the exact rank. 198 populations are not 198 independent trials: request and API observations share requests, and there are three paired process repetitions per case.

## Request latency ratios

Entries are paired median [minimum, maximum]. Ratios below 1 are favorable; values are not pooled across repetitions.

| Work | Callers | B | Role | S4/base P95 | S4/base P99 | S4/base P99.9 | S4/S3 P99.9 |
|---|---:|---:|---|---|---|---|---|
| changing_write | 4 | 4096 | write | 0.860 [0.816, 0.900] | 0.981 [0.731, 1.007] | 0.830 [0.467, 0.847] | 1.030 [0.803, 1.100] |
| mixed20 | 4 | 4096 | read | 1.096 [0.928, 1.157] | 1.104 [0.764, 1.281] | 0.950 [0.906, 1.017] | 0.976 [0.963, 1.160] |
| mixed20 | 4 | 4096 | write | 0.939 [0.936, 0.974] | 1.053 [0.870, 2.315] | 1.075 [0.630, 4.291] | 0.992 [0.847, 1.309] |
| mixed_tx | 4 | 4096 | read | 0.912 [0.885, 1.005] | 0.620 [0.489, 0.640] | 0.735 [0.668, 0.968] | 0.950 [0.871, 1.098] |
| mixed_tx | 4 | 4096 | write | 0.683 [0.666, 0.854] | 0.713 [0.552, 0.811] | 0.559 [0.548, 1.126] | 0.928 [0.896, 0.955] |
| mixed_tx | 4 | 4096 | transaction | 0.686 [0.676, 0.851] | 0.748 [0.564, 0.833] | 0.540 [0.539, 1.180] | 0.840 [0.809, 1.032] |
| changing_write | 2 | 4096 | write | 1.025 [0.939, 1.130] | 1.167 [0.870, 1.192] | 1.133 [0.838, 1.136] | 1.040 [0.817, 1.500] |
| mixed20 | 2 | 4096 | read | 0.956 [0.906, 1.038] | 0.937 [0.829, 1.278] | 1.064 [0.996, 1.193] | 1.446 [1.373, 1.741] |
| mixed20 | 2 | 4096 | write | 1.009 [0.926, 1.062] | 0.803 [0.734, 1.017] | 0.943 [0.541, 0.999] | 1.215 [0.784, 1.573] |

## API latency ratios

| Work | Callers | B | Role | S4/base P95 | S4/base P99 | S4/base P99.9 | S4/S3 P99.9 |
|---|---:|---:|---|---|---|---|---|
| changing_write | 4 | 4096 | write | 0.862 [0.814, 0.897] | 0.978 [0.733, 1.010] | 0.826 [0.462, 0.844] | 1.007 [0.799, 1.079] |
| mixed20 | 4 | 4096 | read | 1.066 [0.923, 1.147] | 1.108 [0.765, 1.285] | 0.950 [0.906, 1.018] | 0.976 [0.963, 1.160] |
| mixed20 | 4 | 4096 | write | 0.939 [0.935, 0.974] | 1.043 [0.876, 2.304] | 1.060 [0.626, 4.436] | 0.998 [0.837, 1.292] |
| mixed_tx | 4 | 4096 | read | 0.909 [0.879, 0.990] | 0.620 [0.489, 0.640] | 0.735 [0.668, 0.967] | 0.950 [0.875, 1.097] |
| mixed_tx | 4 | 4096 | write | 0.684 [0.666, 0.855] | 0.713 [0.552, 0.811] | 0.559 [0.548, 1.126] | 0.928 [0.896, 0.955] |
| mixed_tx | 4 | 4096 | transaction | 0.686 [0.676, 0.851] | 0.748 [0.564, 0.833] | 0.540 [0.539, 1.180] | 0.840 [0.809, 1.032] |
| changing_write | 2 | 4096 | write | 1.025 [0.941, 1.131] | 1.176 [0.873, 1.200] | 1.143 [0.834, 1.149] | 1.035 [0.815, 1.535] |
| mixed20 | 2 | 4096 | read | 0.954 [0.911, 1.034] | 0.941 [0.827, 1.281] | 1.066 [0.996, 1.200] | 1.447 [1.373, 1.741] |
| mixed20 | 2 | 4096 | write | 1.008 [0.925, 1.063] | 0.801 [0.733, 1.014] | 0.949 [0.543, 0.999] | 1.213 [0.789, 1.591] |

## Observed three-round tail guards

A listed guard has S4/original-baseline >1.10 in every one of the three qualified process repetitions. This is the recorded guard condition, not an independent multiple-testing significance claim.

| Work | Callers | B | Role | Boundary | Quantile | S4/base, repetitions 0/1/2 |
|---|---:|---:|---|---|---|---|
| — | — | — | — | — | — | No three-round crossing in this cohort |

## Complete request comparisons against baseline and Kevy

All entries are the median [minimum, maximum] of the three within-repetition ratios. The original baseline is af3f425; unavailable equivalent Kevy cross-shard transaction comparisons are omitted.

| Work | Callers | B | Role | Comparison | P95 ratio | P99 ratio | P99.9 ratio |
|---|---:|---:|---|---|---|---|---|
| changing_write | 4 | 4096 | write | s3/base | 1.012 [0.954, 1.076] | 0.909 [0.898, 1.037] | 0.771 [0.453, 1.034] |
| changing_write | 4 | 4096 | write | s4/base | 0.860 [0.816, 0.900] | 0.981 [0.731, 1.007] | 0.830 [0.467, 0.847] |
| changing_write | 4 | 4096 | write | s3/kevy | 1.218 [1.179, 1.287] | 1.319 [0.917, 1.484] | 1.038 [0.968, 1.563] |
| changing_write | 4 | 4096 | write | s4/kevy | 0.987 [0.983, 1.159] | 1.075 [0.990, 1.441] | 1.070 [1.064, 1.255] |
| mixed20 | 4 | 4096 | read | s3/base | 1.094 [1.028, 1.243] | 1.285 [0.871, 1.513] | 0.941 [0.876, 0.974] |
| mixed20 | 4 | 4096 | read | s4/base | 1.096 [0.928, 1.157] | 1.104 [0.764, 1.281] | 0.950 [0.906, 1.017] |
| mixed20 | 4 | 4096 | read | s3/kevy | 0.797 [0.721, 0.837] | 1.102 [1.073, 1.106] | 1.166 [1.138, 1.223] |
| mixed20 | 4 | 4096 | read | s4/kevy | 0.769 [0.676, 0.779] | 0.942 [0.933, 0.950] | 1.193 [1.122, 1.321] |
| mixed20 | 4 | 4096 | write | s3/base | 1.050 [1.001, 1.099] | 1.052 [0.917, 1.340] | 0.822 [0.744, 4.327] |
| mixed20 | 4 | 4096 | write | s4/base | 0.939 [0.936, 0.974] | 1.053 [0.870, 2.315] | 1.075 [0.630, 4.291] |
| mixed20 | 4 | 4096 | write | s3/kevy | 1.187 [1.173, 1.225] | 0.912 [0.911, 0.939] | 1.107 [0.947, 1.368] |
| mixed20 | 4 | 4096 | write | s4/kevy | 1.085 [1.061, 1.096] | 1.048 [0.753, 1.624] | 1.239 [0.937, 1.357] |
| mixed_tx | 4 | 4096 | read | s3/base | 0.978 [0.836, 1.109] | 0.788 [0.671, 0.951] | 0.773 [0.768, 0.882] |
| mixed_tx | 4 | 4096 | read | s4/base | 0.912 [0.885, 1.005] | 0.620 [0.489, 0.640] | 0.735 [0.668, 0.968] |
| mixed_tx | 4 | 4096 | write | s3/base | 0.822 [0.801, 0.920] | 0.754 [0.614, 0.973] | 0.611 [0.602, 1.180] |
| mixed_tx | 4 | 4096 | write | s4/base | 0.683 [0.666, 0.854] | 0.713 [0.552, 0.811] | 0.559 [0.548, 1.126] |
| mixed_tx | 4 | 4096 | transaction | s3/base | 0.828 [0.801, 0.920] | 0.790 [0.632, 0.984] | 0.668 [0.642, 1.143] |
| mixed_tx | 4 | 4096 | transaction | s4/base | 0.686 [0.676, 0.851] | 0.748 [0.564, 0.833] | 0.540 [0.539, 1.180] |
| changing_write | 2 | 4096 | write | s3/base | 0.891 [0.826, 1.046] | 1.079 [0.769, 1.091] | 1.092 [0.558, 1.388] |
| changing_write | 2 | 4096 | write | s4/base | 1.025 [0.939, 1.130] | 1.167 [0.870, 1.192] | 1.133 [0.838, 1.136] |
| changing_write | 2 | 4096 | write | s3/kevy | 1.122 [1.021, 1.177] | 1.110 [0.920, 1.127] | 1.058 [0.867, 1.383] |
| changing_write | 2 | 4096 | write | s4/kevy | 1.267 [1.183, 1.271] | 1.213 [1.041, 1.219] | 1.129 [1.100, 1.301] |
| mixed20 | 2 | 4096 | read | s3/base | 0.984 [0.942, 1.124] | 1.428 [1.115, 1.596] | 0.689 [0.685, 0.775] |
| mixed20 | 2 | 4096 | read | s4/base | 0.956 [0.906, 1.038] | 0.937 [0.829, 1.278] | 1.064 [0.996, 1.193] |
| mixed20 | 2 | 4096 | read | s3/kevy | 0.804 [0.741, 0.830] | 0.863 [0.792, 1.075] | 1.006 [0.940, 1.028] |
| mixed20 | 2 | 4096 | read | s4/kevy | 0.743 [0.721, 0.798] | 0.691 [0.588, 0.706] | 1.381 [1.359, 1.790] |
| mixed20 | 2 | 4096 | write | s3/base | 0.756 [0.659, 0.882] | 0.781 [0.634, 0.831] | 0.690 [0.635, 0.776] |
| mixed20 | 2 | 4096 | write | s4/base | 1.009 [0.926, 1.062] | 0.803 [0.734, 1.017] | 0.943 [0.541, 0.999] |
| mixed20 | 2 | 4096 | write | s3/kevy | 1.048 [0.938, 1.160] | 1.094 [0.856, 1.218] | 1.158 [0.801, 1.343] |
| mixed20 | 2 | 4096 | write | s4/kevy | 1.262 [1.251, 1.630] | 1.114 [0.966, 1.544] | 0.973 [0.909, 2.113] |

## Complete api comparisons against baseline and Kevy

All entries are the median [minimum, maximum] of the three within-repetition ratios. The original baseline is af3f425; unavailable equivalent Kevy cross-shard transaction comparisons are omitted.

| Work | Callers | B | Role | Comparison | P95 ratio | P99 ratio | P99.9 ratio |
|---|---:|---:|---|---|---|---|---|
| changing_write | 4 | 4096 | write | s3/base | 1.011 [0.956, 1.074] | 0.906 [0.893, 1.040] | 0.766 [0.458, 1.056] |
| changing_write | 4 | 4096 | write | s4/base | 0.862 [0.814, 0.897] | 0.978 [0.733, 1.010] | 0.826 [0.462, 0.844] |
| changing_write | 4 | 4096 | write | s3/kevy | 1.219 [1.178, 1.286] | 1.314 [0.917, 1.489] | 1.039 [0.964, 1.581] |
| changing_write | 4 | 4096 | write | s4/kevy | 0.984 [0.982, 1.159] | 1.080 [0.991, 1.446] | 1.046 [1.040, 1.263] |
| mixed20 | 4 | 4096 | read | s3/base | 1.100 [1.018, 1.245] | 1.289 [0.872, 1.516] | 0.941 [0.878, 0.974] |
| mixed20 | 4 | 4096 | read | s4/base | 1.066 [0.923, 1.147] | 1.108 [0.765, 1.285] | 0.950 [0.906, 1.018] |
| mixed20 | 4 | 4096 | read | s3/kevy | 0.788 [0.708, 0.831] | 1.101 [1.073, 1.106] | 1.165 [1.138, 1.222] |
| mixed20 | 4 | 4096 | read | s4/kevy | 0.742 [0.661, 0.766] | 0.941 [0.933, 0.951] | 1.193 [1.122, 1.321] |
| mixed20 | 4 | 4096 | write | s3/base | 1.050 [1.004, 1.100] | 1.058 [0.920, 1.342] | 0.820 [0.747, 4.446] |
| mixed20 | 4 | 4096 | write | s4/base | 0.939 [0.935, 0.974] | 1.043 [0.876, 2.304] | 1.060 [0.626, 4.436] |
| mixed20 | 4 | 4096 | write | s3/kevy | 1.188 [1.173, 1.226] | 0.912 [0.908, 0.947] | 1.113 [0.935, 1.357] |
| mixed20 | 4 | 4096 | write | s4/kevy | 1.085 [1.057, 1.098] | 1.034 [0.752, 1.626] | 1.208 [0.931, 1.354] |
| mixed_tx | 4 | 4096 | read | s3/base | 0.965 [0.828, 1.089] | 0.788 [0.670, 0.951] | 0.773 [0.764, 0.882] |
| mixed_tx | 4 | 4096 | read | s4/base | 0.909 [0.879, 0.990] | 0.620 [0.489, 0.640] | 0.735 [0.668, 0.967] |
| mixed_tx | 4 | 4096 | write | s3/base | 0.822 [0.801, 0.920] | 0.754 [0.614, 0.973] | 0.611 [0.602, 1.180] |
| mixed_tx | 4 | 4096 | write | s4/base | 0.684 [0.666, 0.855] | 0.713 [0.552, 0.811] | 0.559 [0.548, 1.126] |
| mixed_tx | 4 | 4096 | transaction | s3/base | 0.828 [0.801, 0.920] | 0.790 [0.632, 0.984] | 0.668 [0.642, 1.143] |
| mixed_tx | 4 | 4096 | transaction | s4/base | 0.686 [0.676, 0.851] | 0.748 [0.564, 0.833] | 0.540 [0.539, 1.180] |
| changing_write | 2 | 4096 | write | s3/base | 0.892 [0.822, 1.050] | 1.089 [0.771, 1.101] | 1.110 [0.543, 1.402] |
| changing_write | 2 | 4096 | write | s4/base | 1.025 [0.941, 1.131] | 1.176 [0.873, 1.200] | 1.143 [0.834, 1.149] |
| changing_write | 2 | 4096 | write | s3/kevy | 1.123 [1.021, 1.177] | 1.114 [0.916, 1.146] | 1.058 [0.837, 1.388] |
| changing_write | 2 | 4096 | write | s4/kevy | 1.269 [1.183, 1.273] | 1.214 [1.038, 1.237] | 1.132 [1.095, 1.286] |
| mixed20 | 2 | 4096 | read | s3/base | 0.977 [0.929, 1.119] | 1.436 [1.118, 1.599] | 0.689 [0.688, 0.777] |
| mixed20 | 2 | 4096 | read | s4/base | 0.954 [0.911, 1.034] | 0.941 [0.827, 1.281] | 1.066 [0.996, 1.200] |
| mixed20 | 2 | 4096 | read | s3/kevy | 0.795 [0.730, 0.817] | 0.861 [0.790, 1.076] | 1.006 [0.939, 1.030] |
| mixed20 | 2 | 4096 | read | s4/kevy | 0.735 [0.713, 0.800] | 0.690 [0.584, 0.705] | 1.381 [1.359, 1.793] |
| mixed20 | 2 | 4096 | write | s3/base | 0.752 [0.657, 0.881] | 0.778 [0.633, 0.830] | 0.688 [0.628, 0.783] |
| mixed20 | 2 | 4096 | write | s4/base | 1.008 [0.925, 1.063] | 0.801 [0.733, 1.014] | 0.949 [0.543, 0.999] |
| mixed20 | 2 | 4096 | write | s3/kevy | 1.049 [0.934, 1.161] | 1.093 [0.855, 1.224] | 1.153 [0.807, 1.329] |
| mixed20 | 2 | 4096 | write | s4/kevy | 1.265 [1.252, 1.634] | 1.114 [0.965, 1.549] | 0.979 [0.909, 2.114] |

## Absolute request latency (µs)

Each entry is the median [minimum, maximum] of the three process quantiles; every process qualifies separately.

| Work | Callers | B | Variant | Role | P95 | P99 | P99.9 |
|---|---:|---:|---|---|---|---|---|
| changing_write | 4 | 4096 | base | write | 1444.863 [1216.511, 1647.615] | 2850.815 [2338.815, 3076.095] | 7974.911 [7516.159, 10108.927] |
| changing_write | 4 | 4096 | s3 | write | 1554.431 [1230.847, 1571.839] | 2590.719 [2099.199, 3188.735] | 5791.743 [4583.423, 8245.247] |
| changing_write | 4 | 4096 | s4 | write | 1300.479 [993.279, 1416.191] | 2795.519 [1710.079, 3096.575] | 6369.279 [4722.687, 6619.135] |
| changing_write | 4 | 4096 | kevy | write | 1221.631 [1010.687, 1317.887] | 2148.351 [1591.295, 2824.191] | 5275.647 [4415.487, 5984.255] |
| mixed20 | 4 | 4096 | base | read | 1.763 [1.523, 1.803] | 217.471 [182.911, 309.247] | 943.615 [909.311, 976.895] |
| mixed20 | 4 | 4096 | base | write | 1338.367 [1209.343, 1389.567] | 2183.167 [1755.135, 2338.815] | 5861.375 [5066.751, 8232.959] |
| mixed20 | 4 | 4096 | s3 | read | 1.893 [1.813, 1.973] | 276.735 [269.311, 279.551] | 885.247 [856.063, 888.319] |
| mixed20 | 4 | 4096 | s3 | write | 1391.615 [1329.151, 1404.927] | 2351.103 [2001.919, 2459.647] | 6127.615 [4816.895, 21921.791] |
| mixed20 | 4 | 4096 | s4 | read | 1.762 [1.673, 1.933] | 236.415 [234.367, 240.127] | 863.743 [855.039, 993.279] |
| mixed20 | 4 | 4096 | s4 | write | 1256.447 [1177.599, 1300.479] | 2299.903 [2033.663, 4063.231] | 6303.743 [5189.631, 21741.567] |
| mixed20 | 4 | 4096 | kevy | read | 2.475 [2.263, 2.513] | 251.135 [251.007, 252.671] | 752.127 [723.967, 761.855] |
| mixed20 | 4 | 4096 | kevy | write | 1183.743 [1085.439, 1186.815] | 2502.655 [2195.455, 2701.311] | 5537.791 [5087.231, 16023.551] |
| mixed_tx | 4 | 4096 | base | read | 2.305 [2.133, 2.433] | 519.679 [502.783, 631.807] | 1325.055 [1256.447, 1383.423] |
| mixed_tx | 4 | 4096 | base | write | 1658.879 [1609.727, 1662.975] | 3158.015 [2492.415, 3211.263] | 7663.615 [5132.287, 9568.255] |
| mixed_tx | 4 | 4096 | base | transaction | 1766.399 [1720.319, 1774.591] | 3272.703 [2619.391, 3344.383] | 8159.231 [5681.151, 10035.199] |
| mixed_tx | 4 | 4096 | s3 | read | 2.255 [2.033, 2.365] | 424.191 [409.343, 478.207] | 1061.887 [1023.999, 1107.967] |
| mixed_tx | 4 | 4096 | s3 | write | 1367.039 [1328.127, 1480.703] | 2381.823 [1970.175, 2424.831] | 5844.991 [4612.095, 6053.887] |
| mixed_tx | 4 | 4096 | s3 | transaction | 1469.439 [1415.167, 1582.079] | 2576.383 [2113.535, 2584.575] | 6496.255 [5234.687, 6701.055] |
| mixed_tx | 4 | 4096 | s4 | read | 2.143 [2.103, 2.153] | 321.535 [308.991, 322.303] | 973.311 [924.671, 1216.511] |
| mixed_tx | 4 | 4096 | s4 | write | 1133.567 [1106.943, 1375.231] | 2022.399 [1771.519, 2250.751] | 5238.783 [4280.319, 5779.455] |
| mixed_tx | 4 | 4096 | s4 | transaction | 1212.415 [1199.103, 1463.295] | 2181.119 [1887.231, 2449.407] | 5419.007 [4399.103, 6701.055] |
| changing_write | 2 | 4096 | base | write | 1107.967 [1059.839, 1198.079] | 1703.935 [1570.815, 2211.839] | 4796.415 [4194.303, 8273.919] |
| changing_write | 2 | 4096 | s3 | write | 1067.007 [914.943, 1108.991] | 1699.839 [1694.719, 1858.559] | 4620.287 [4579.327, 6655.999] |
| changing_write | 2 | 4096 | s4 | write | 1135.615 [1125.375, 1198.079] | 1924.095 [1832.959, 2030.591] | 5435.391 [4763.647, 6930.431] |
| changing_write | 2 | 4096 | kevy | write | 942.591 [896.511, 951.295] | 1674.239 [1503.231, 1848.319] | 4812.799 [4329.471, 5328.895] |
| mixed20 | 2 | 4096 | base | read | 1.862 [1.833, 2.223] | 53.663 [52.735, 69.311] | 507.903 [498.175, 560.639] |
| mixed20 | 2 | 4096 | base | write | 1153.023 [1075.199, 1653.759] | 2437.119 [1599.487, 3700.735] | 8122.367 [4567.039, 12001.279] |
| mixed20 | 2 | 4096 | s3 | read | 2.093 [1.803, 2.093] | 77.311 [76.607, 84.159] | 383.999 [343.039, 393.471] |
| mixed20 | 2 | 4096 | s3 | write | 1017.343 [813.055, 1090.559] | 2025.471 [1249.279, 2344.959] | 5603.327 [3545.087, 7626.751] |
| mixed20 | 2 | 4096 | s4 | read | 1.933 [1.753, 2.013] | 57.471 [50.303, 67.391] | 540.159 [496.127, 668.671] |
| mixed20 | 2 | 4096 | s4 | write | 1224.703 [1084.415, 1531.903] | 1788.927 [1627.135, 2971.647] | 4395.007 [4308.991, 11993.087] |
| mixed20 | 2 | 4096 | kevy | read | 2.523 [2.433, 2.603] | 97.535 [71.295, 97.663] | 373.503 [365.055, 391.167] |
| mixed20 | 2 | 4096 | kevy | write | 940.031 [866.815, 970.751] | 1851.391 [1460.223, 1925.119] | 4837.375 [4427.775, 5677.055] |

## Absolute api latency (µs)

Each entry is the median [minimum, maximum] of the three process quantiles; every process qualifies separately.

| Work | Callers | B | Variant | Role | P95 | P99 | P99.9 |
|---|---:|---:|---|---|---|---|---|
| changing_write | 4 | 4096 | base | write | 1438.719 [1210.367, 1634.303] | 2842.623 [2324.479, 3057.663] | 7802.879 [7512.063, 10002.431] |
| changing_write | 4 | 4096 | s3 | write | 1545.215 [1223.679, 1561.599] | 2574.335 [2074.623, 3180.543] | 5750.783 [4583.423, 8241.151] |
| changing_write | 4 | 4096 | s4 | write | 1290.239 [985.599, 1407.999] | 2781.183 [1704.959, 3088.383] | 6205.439 [4616.191, 6586.367] |
| changing_write | 4 | 4096 | kevy | write | 1214.463 [1004.031, 1311.743] | 2136.063 [1579.007, 2807.807] | 5214.207 [4411.391, 5967.871] |
| mixed20 | 4 | 4096 | base | read | 1.672 [1.432, 1.693] | 216.703 [182.399, 308.735] | 943.615 [908.799, 975.359] |
| mixed20 | 4 | 4096 | base | write | 1334.271 [1205.247, 1381.375] | 2166.783 [1744.895, 2312.191] | 5791.743 [4890.623, 8175.615] |
| mixed20 | 4 | 4096 | s3 | read | 1.783 [1.702, 1.863] | 276.479 [269.311, 279.295] | 884.735 [856.063, 887.807] |
| mixed20 | 4 | 4096 | s3 | write | 1386.495 [1326.079, 1400.831] | 2340.863 [1993.727, 2445.311] | 6111.231 [4751.359, 21741.567] |
| mixed20 | 4 | 4096 | s4 | read | 1.643 [1.563, 1.783] | 236.159 [234.367, 239.999] | 863.743 [855.039, 993.279] |
| mixed20 | 4 | 4096 | s4 | write | 1247.231 [1173.503, 1297.407] | 2258.943 [2025.471, 4020.223] | 6139.903 [5115.903, 21692.415] |
| mixed20 | 4 | 4096 | kevy | read | 2.363 [2.145, 2.403] | 251.135 [250.879, 252.415] | 752.127 [723.967, 761.855] |
| mixed20 | 4 | 4096 | kevy | write | 1179.647 [1081.343, 1181.695] | 2471.935 [2185.215, 2693.119] | 5492.735 [5083.135, 16023.551] |
| mixed_tx | 4 | 4096 | base | read | 2.203 [2.033, 2.323] | 519.167 [502.783, 631.295] | 1325.055 [1256.447, 1383.423] |
| mixed_tx | 4 | 4096 | base | write | 1657.855 [1608.703, 1662.975] | 3158.015 [2492.415, 3209.215] | 7659.519 [5132.287, 9568.255] |
| mixed_tx | 4 | 4096 | base | transaction | 1766.399 [1720.319, 1773.567] | 3272.703 [2619.391, 3344.383] | 8159.231 [5681.151, 10035.199] |
| mixed_tx | 4 | 4096 | s3 | read | 2.125 [1.923, 2.213] | 422.911 [409.343, 478.207] | 1056.767 [1023.999, 1107.967] |
| mixed_tx | 4 | 4096 | s3 | write | 1367.039 [1328.127, 1480.703] | 2381.823 [1970.175, 2424.831] | 5844.991 [4612.095, 6053.887] |
| mixed_tx | 4 | 4096 | s3 | transaction | 1468.415 [1415.167, 1582.079] | 2576.383 [2113.535, 2584.575] | 6496.255 [5234.687, 6701.055] |
| mixed_tx | 4 | 4096 | s4 | read | 2.013 [2.003, 2.043] | 321.535 [308.991, 322.047] | 973.311 [924.671, 1215.487] |
| mixed_tx | 4 | 4096 | s4 | write | 1133.567 [1106.943, 1375.231] | 2021.375 [1771.519, 2250.751] | 5238.783 [4280.319, 5779.455] |
| mixed_tx | 4 | 4096 | s4 | transaction | 1212.415 [1199.103, 1463.295] | 2181.119 [1887.231, 2449.407] | 5419.007 [4399.103, 6701.055] |
| changing_write | 2 | 4096 | base | write | 1100.799 [1051.647, 1187.839] | 1681.407 [1545.215, 2187.263] | 4743.167 [4114.431, 8200.191] |
| changing_write | 2 | 4096 | s3 | write | 1059.839 [904.703, 1103.871] | 1685.503 [1683.455, 1851.391] | 4567.039 [4452.351, 6651.903] |
| changing_write | 2 | 4096 | s4 | write | 1128.447 [1117.183, 1189.887] | 1909.759 [1817.599, 2018.303] | 5423.103 [4726.783, 6836.223] |
| changing_write | 2 | 4096 | kevy | write | 937.983 [886.271, 944.127] | 1661.951 [1469.439, 1839.103] | 4792.319 [4317.183, 5316.607] |
| mixed20 | 2 | 4096 | base | read | 1.772 [1.743, 2.123] | 53.247 [52.447, 68.991] | 506.623 [497.919, 557.055] |
| mixed20 | 2 | 4096 | base | write | 1148.927 [1073.151, 1651.711] | 2426.879 [1593.343, 3696.639] | 8093.695 [4530.175, 12001.279] |
| mixed20 | 2 | 4096 | s3 | read | 1.973 [1.703, 1.983] | 77.119 [76.479, 83.839] | 383.999 [342.783, 393.471] |
| mixed20 | 2 | 4096 | s3 | write | 1012.735 [806.911, 1085.439] | 2015.231 [1240.063, 2340.863] | 5566.463 [3545.087, 7536.639] |
| mixed20 | 2 | 4096 | s4 | read | 1.833 [1.663, 1.933] | 57.023 [50.111, 67.199] | 540.159 [496.127, 668.671] |
| mixed20 | 2 | 4096 | s4 | write | 1221.631 [1081.343, 1527.807] | 1778.687 [1615.871, 2961.407] | 4390.911 [4300.799, 11993.087] |
| mixed20 | 2 | 4096 | kevy | read | 2.415 [2.333, 2.495] | 97.407 [71.103, 97.599] | 372.991 [365.055, 391.167] |
| mixed20 | 2 | 4096 | kevy | write | 934.911 [863.743, 965.631] | 1843.199 [1451.007, 1911.807] | 4829.183 [4395.007, 5672.959] |

## Scope and interpretation

The same frozen baseline/S3/S4/Kevy ELFs and common harness were used. Kevy mixed_tx remains omitted because equivalent durable cross-shard crash atomicity is not asserted. Original stdout, role counts, CPU denominators, memory maxima, build identities and all 27 paired cells were checked.

Request latency includes request selection/generation plus the public API adapter. API latency excludes shared request-buffer generation while retaining required ownership clones, callbacks and Drop. Histogram boundaries are quantized retained bucket upper values. A 100k minimum qualifies the empirical P99.9 under the declared sample rule; it does not establish a universal tail distribution or a confidence interval under correlated closed-loop requests.

Every caller reaches its derived minimum quota and keeps issuing actual work until the common stop; each aggregate active role in each process has at least 100k samples. Faster callers contribute more samples. The JSON keeps actual worker counts and weights; no equal-caller reweighting or cross-repetition pooling was used. RandomState shard routing and guest device/scheduling variation remain limits on causal attribution.

Process CPU/op here includes per-request clocks, histogram work and resource sampling. RSS/PSS are KiB and their peaks are sampled during the measured CPU window; preload and clean recovery are outside that window. Endpoint values and original samples remain available. These clocked metrics describe this pass and cannot reverse the separately failed uninstrumented screen.

The two-caller S4 gate has admission waiting even without a timer. A queued singleton can retain shard locks while waiting for an active unrelated sync. These observations characterize the corresponding tail risk; they do not assign a measured fraction of any percentile specifically to that causal path.

Evidence: `results/qualified-tail/independent-audit.json` records all 198 exact rank proofs, the 57 original receipt hashes, per-process weights/resources and all per-round latency ratios. The independent uninstrumented decision remains recorded in `results/adjacent-screen/independent-audit.json`.
