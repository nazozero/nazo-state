# Persistence regression: independent results and validation

Source: `835a35653b9030727714eb058f1da8a579257e26`.

**Validation: passed; 17040 checks, 0 errors, 6 warnings.**

Retained rows: 152. Dataset count: 4. All attempts and adverse observations remain in metrics.csv; no slow sample is excluded.

Normal performance, fixed-hash ablation, intrusive diagnosis and lifecycle observations are separate experiments, potentially on different guests. Never pool their samples.

The executable itself is absent from these evidence packages. ELF validation compares manifest/completion identity records, not independently rehashed executable bytes. Fixed Git input hashes and generated-source receipts are independently cross-checked.

## Complete observations

Each cell is median [minimum, maximum] across the retained repetitions. Rate is calls/s (tx2: transactions/s). Latency and CPU are μs/call; RSS/PSS are endpoint MiB, not peaks. Client CPU uses CLOCK_PROCESS_CPUTIME_ID: it includes embedded-engine threads but only the client for Redis/Valkey. Total tick CPU includes their owned server. Do not compare RESP client CPU alone with total embedded-engine CPU as a product efficiency result.

### main

| Workload/workers/bytes | Engine | N | Rate | Client CPU | Total tick CPU | P95 | P99 | P99.9 | RSS / PSS |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| mixed50/4/64 | baseline | 3 | 40,126.222 [39,717.587, 40,268.470] | 9.912 [9.823, 10.225] | 9.900 [9.800, 10.200] | 247.679 [244.863, 250.623] | 284.671 [283.647, 290.815] | 404.223 [401.919, 444.159] | 4.492 [4.453, 4.520] / 2.618 [2.579, 2.646] |
| mixed50/4/64 | candidate | 3 | 41,431.050 [41,137.825, 41,482.111] | 9.403 [9.086, 9.641] | 9.400 [9.100, 9.600] | 240.383 [238.975, 242.303] | 276.735 [276.223, 276.735] | 411.903 [399.103, 437.503] | 4.473 [4.473, 4.508] / 2.599 [2.599, 2.637] |
| mixed50/4/64 | kevy | 3 | 71,839.458 [70,209.739, 72,597.475] | 7.849 [7.784, 7.878] | 7.900 [7.700, 7.900] | 128.383 [126.207, 141.439] | 200.831 [196.351, 207.743] | 251.903 [239.999, 321.279] | 7.020 [6.992, 7.027] / 5.146 [5.118, 5.153] |
| mixed50/4/64 | prior | 3 | 41,519.774 [40,943.584, 41,590.913] | 9.425 [9.203, 9.538] | 9.500 [9.200, 9.500] | 240.383 [238.719, 245.759] | 275.455 [275.455, 280.575] | 396.543 [394.239, 427.519] | 4.473 [4.406, 4.484] / 2.599 [2.532, 2.610] |
| mixed50/4/64 | redis | 3 | 19,977.335 [19,073.666, 21,051.438] | 9.976 [9.583, 10.007] | 23.800 [22.700, 23.900] | 260.991 [259.711, 294.655] | 290.303 [287.999, 322.303] | 355.583 [349.951, 369.919] | 13.832 [13.734, 13.836] / 9.518 [9.427, 9.521] |
| mixed50/4/64 | valkey | 3 | 20,158.715 [19,734.704, 20,738.392] | 10.006 [9.970, 10.073] | 23.800 [23.200, 23.900] | 266.239 [258.943, 266.751] | 313.343 [291.583, 319.743] | 408.831 [337.151, 409.087] | 12.816 [12.770, 12.824] / 8.459 [8.420, 8.478] |
| tx2/4/64 | baseline | 3 | 19,202.465 [18,331.002, 19,354.098] | 20.654 [20.272, 20.948] | 20.600 [20.300, 21.000] | 290.559 [284.415, 326.143] | 414.719 [400.895, 440.063] | 605.183 [566.271, 619.519] | 4.480 [4.477, 4.508] / 2.606 [2.603, 2.637] |
| tx2/4/64 | candidate | 3 | 19,385.096 [18,178.500, 19,880.104] | 19.902 [19.698, 20.276] | 20.000 [19.700, 20.200] | 284.671 [276.735, 315.135] | 406.783 [392.703, 419.071] | 577.023 [565.247, 726.015] | 4.469 [4.465, 4.508] / 2.595 [2.591, 2.637] |
| tx2/4/64 | kevy | 3 | 9,339.466 [9,114.983, 9,498.536] | 25.783 [25.213, 26.335] | 25.800 [25.200, 26.300] | 139.519 [131.967, 161.919] | 169.599 [159.743, 194.431] | 234.367 [220.543, 347.647] | 5.047 [5.043, 5.051] / 3.176 [3.173, 3.181] |
| tx2/4/64 | prior | 3 | 19,467.292 [19,138.436, 19,795.345] | 19.565 [19.497, 19.974] | 19.500 [19.500, 20.000] | 285.183 [281.343, 290.047] | 400.383 [394.495, 401.407] | 571.391 [570.879, 575.999] | 4.520 [4.516, 4.520] / 2.646 [2.642, 2.646] |
| tx2/4/64 | redis | 3 | 17,242.957 [16,935.745, 17,322.959] | 10.230 [10.054, 10.336] | 25.900 [25.400, 26.300] | 281.599 [280.319, 283.391] | 303.359 [303.359, 305.151] | 372.479 [362.239, 374.271] | 13.664 [13.602, 13.734] / 9.349 [9.313, 9.424] |
| tx2/4/64 | valkey | 3 | 16,518.631 [15,997.971, 17,015.474] | 10.562 [10.243, 10.639] | 27.000 [25.900, 27.100] | 289.023 [282.879, 304.895] | 338.175 [308.479, 349.183] | 418.559 [353.023, 471.295] | 12.805 [12.734, 12.805] / 8.456 [8.447, 8.522] |
| write/1/64 | baseline | 3 | 9,939.394 [9,761.315, 10,068.862] | 14.689 [14.383, 14.748] | 14.700 [14.400, 14.800] | 120.511 [119.487, 128.063] | 145.407 [144.895, 185.599] | 189.183 [186.623, 325.119] | 3.641 [3.605, 3.652] / 1.771 [1.735, 1.778] |
| write/1/64 | candidate | 3 | 9,698.385 [9,229.754, 9,791.709] | 14.184 [13.921, 15.020] | 14.100 [13.900, 15.000] | 133.759 [125.183, 138.367] | 162.687 [148.991, 164.735] | 214.271 [202.623, 264.959] | 3.602 [3.598, 3.648] / 1.767 [1.731, 1.778] |
| write/1/64 | kevy | 3 | 9,887.675 [9,513.976, 9,967.505] | 14.601 [14.186, 15.282] | 14.500 [14.200, 15.300] | 124.223 [121.983, 134.783] | 181.119 [176.255, 183.295] | 235.391 [230.783, 251.775] | 6.180 [6.152, 6.180] / 4.306 [4.281, 4.309] |
| write/1/64 | prior | 3 | 9,956.725 [9,345.844, 10,002.900] | 14.543 [14.394, 14.629] | 14.500 [14.400, 14.600] | 118.719 [118.015, 150.143] | 149.119 [147.583, 185.727] | 189.183 [179.455, 370.943] | 3.629 [3.613, 3.637] / 1.759 [1.739, 1.770] |
| write/1/64 | redis | 3 | 7,556.402 [7,465.355, 7,807.338] | 12.194 [11.762, 13.689] | 43.200 [40.300, 45.500] | 163.967 [160.511, 164.351] | 191.487 [190.975, 204.799] | 250.367 [243.455, 287.231] | 12.965 [12.828, 12.973] / 8.615 [8.543, 8.695] |
| write/1/64 | valkey | 3 | 7,567.752 [7,558.089, 7,731.235] | 12.781 [12.381, 13.004] | 43.300 [42.200, 44.100] | 160.511 [159.743, 160.511] | 190.079 [186.495, 192.895] | 242.431 [233.343, 253.823] | 11.828 [11.785, 11.852] / 7.534 [7.473, 7.573] |
| write/4/64 | baseline | 3 | 20,925.324 [17,737.793, 21,055.950] | 18.703 [17.878, 19.238] | 18.800 [17.900, 19.200] | 275.967 [263.167, 356.863] | 343.295 [293.631, 428.799] | 499.455 [450.303, 590.335] | 4.473 [4.457, 4.504] / 2.599 [2.581, 2.630] |
| write/4/64 | candidate | 3 | 21,506.063 [21,156.923, 21,963.274] | 18.201 [17.344, 18.206] | 18.100 [17.300, 18.200] | 267.775 [256.767, 282.623] | 312.063 [286.719, 325.375] | 451.071 [440.575, 454.399] | 4.473 [4.465, 4.492] / 2.597 [2.591, 2.618] |
| write/4/64 | kevy | 3 | 26,060.835 [25,755.108, 27,479.785] | 15.270 [15.227, 16.356] | 15.200 [15.200, 16.300] | 243.967 [235.647, 244.095] | 411.391 [386.559, 424.447] | 524.799 [503.807, 582.655] | 6.918 [6.902, 6.977] / 5.044 [5.028, 5.103] |
| write/4/64 | prior | 3 | 21,248.144 [20,847.725, 22,454.199] | 17.945 [16.375, 18.070] | 17.900 [16.300, 18.100] | 272.895 [250.367, 281.343] | 321.023 [285.439, 328.703] | 457.727 [437.247, 553.983] | 4.457 [4.457, 4.461] / 2.586 [2.581, 2.587] |
| write/4/64 | redis | 3 | 17,257.349 [17,005.053, 17,342.791] | 10.266 [10.039, 10.422] | 25.600 [25.200, 25.800] | 274.943 [267.263, 307.199] | 307.711 [294.655, 340.735] | 381.951 [354.047, 383.231] | 13.609 [13.527, 13.648] / 9.264 [9.246, 9.340] |
| write/4/64 | valkey | 3 | 17,343.631 [16,673.024, 17,457.920] | 10.251 [10.157, 10.756] | 25.300 [25.200, 26.700] | 277.247 [269.823, 289.791] | 313.599 [294.911, 331.263] | 417.279 [345.855, 458.239] | 12.723 [12.711, 12.750] / 8.368 [8.339, 8.394] |
| write/4/4096 | baseline | 3 | 12,921.210 [10,790.166, 13,144.588] | 32.195 [31.061, 32.507] | 32.200 [31.100, 32.600] | 353.279 [347.647, 430.591] | 423.679 [414.463, 492.031] | 653.311 [653.311, 800.767] | 6.516 [6.512, 6.535] / 4.642 [4.638, 4.661] |
| write/4/4096 | candidate | 3 | 12,840.584 [12,694.065, 13,185.151] | 32.252 [31.207, 32.392] | 32.300 [31.200, 32.400] | 402.175 [342.015, 409.599] | 491.519 [415.231, 501.503] | 658.943 [648.703, 662.015] | 6.523 [6.406, 6.527] / 4.649 [4.571, 4.653] |
| write/4/4096 | kevy | 3 | 7,303.702 [7,091.486, 10,055.193] | 39.117 [29.104, 41.265] | 39.200 [29.100, 41.300] | 782.335 [601.087, 821.759] | 909.823 [723.455, 952.319] | 1,157.119 [923.647, 1,160.191] | 9.715 [9.699, 9.734] / 7.841 [7.825, 7.860] |
| write/4/4096 | prior | 3 | 11,202.539 [10,674.637, 13,227.497] | 32.121 [31.248, 32.932] | 32.100 [31.200, 33.000] | 432.383 [342.527, 489.471] | 518.399 [416.767, 579.071] | 808.447 [642.047, 816.639] | 6.527 [6.453, 6.543] / 4.653 [4.579, 4.669] |
| write/4/4096 | redis | 3 | 12,689.659 [12,633.959, 12,698.352] | 11.262 [11.106, 11.339] | 34.500 [34.300, 35.000] | 362.751 [359.423, 363.007] | 403.199 [395.263, 425.727] | 498.175 [482.303, 568.831] | 15.020 [14.938, 15.082] / 10.708 [10.652, 10.828] |
| write/4/4096 | valkey | 3 | 12,626.470 [12,489.808, 12,696.294] | 11.224 [10.638, 11.541] | 34.700 [33.300, 35.000] | 362.495 [354.303, 375.807] | 397.567 [386.047, 460.543] | 486.655 [447.999, 594.943] | 14.109 [14.086, 14.180] / 9.793 [9.770, 9.814] |

### ablation

| Workload/workers/bytes | Engine | N | Rate | Client CPU | Total tick CPU | P95 | P99 | P99.9 | RSS / PSS |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| write/1/64 | baseline | 4 | 5,285.726 [5,207.012, 5,298.887] | 32.906 [32.819, 33.655] | 32.900 [32.800, 33.600] | 233.791 [232.959, 243.199] | 325.119 [315.903, 330.239] | 961.023 [827.903, 1,113.087] | 3.609 [3.543, 3.625] / 1.734 [1.668, 1.750] |
| write/1/64 | candidate | 4 | 5,372.000 [5,339.257, 5,415.903] | 30.847 [30.365, 31.429] | 30.850 [30.300, 31.400] | 232.127 [225.023, 239.231] | 313.215 [312.063, 322.047] | 954.367 [735.743, 1,032.703] | 3.605 [3.602, 3.617] / 1.736 [1.730, 1.746] |
| write/1/64 | lazy | 4 | 5,320.704 [5,241.155, 5,350.219] | 32.671 [32.281, 33.011] | 32.600 [32.300, 33.000] | 233.919 [228.351, 239.743] | 318.463 [306.687, 323.071] | 1,061.375 [983.039, 1,087.487] | 3.604 [3.598, 3.617] / 1.729 [1.727, 1.742] |
| write/1/64 | prior | 4 | 5,377.702 [5,308.947, 5,418.197] | 30.898 [30.338, 31.488] | 30.850 [30.400, 31.500] | 227.135 [224.639, 234.751] | 316.031 [310.271, 322.559] | 941.311 [768.511, 1,167.359] | 3.604 [3.539, 3.613] / 1.732 [1.664, 1.738] |
| write/1/64 | writev | 4 | 5,343.766 [5,294.669, 5,363.721] | 30.967 [30.728, 31.372] | 30.950 [30.700, 31.400] | 232.383 [231.039, 236.543] | 325.119 [315.903, 333.823] | 963.327 [827.391, 1,088.511] | 3.594 [3.527, 3.609] / 1.734 [1.652, 1.734] |
| write/4/4096 | baseline | 4 | 6,482.333 [6,145.853, 7,346.635] | 59.663 [59.254, 60.599] | 59.700 [59.200, 60.500] | 780.543 [647.167, 804.351] | 1,053.695 [880.639, 1,097.727] | 1,937.919 [1,783.807, 2,123.775] | 6.500 [6.445, 6.512] / 4.625 [4.616, 4.637] |
| write/4/4096 | candidate | 4 | 7,369.761 [6,343.833, 7,565.132] | 57.959 [56.899, 58.632] | 57.950 [56.900, 58.700] | 675.327 [641.535, 798.719] | 908.799 [867.839, 1,110.015] | 1,716.735 [1,630.207, 2,059.263] | 6.438 [6.406, 6.484] / 4.562 [4.531, 4.613] |
| write/4/4096 | lazy | 4 | 6,309.556 [6,156.109, 7,424.064] | 59.636 [59.077, 59.915] | 59.600 [59.000, 59.900] | 782.847 [658.943, 798.719] | 1,080.319 [905.727, 1,130.495] | 2,172.927 [1,869.823, 2,242.559] | 6.523 [6.496, 6.527] / 4.648 [4.620, 4.656] |
| write/4/4096 | prior | 4 | 6,999.067 [6,299.368, 7,610.459] | 57.947 [57.384, 58.174] | 58.000 [57.400, 58.200] | 713.983 [639.487, 788.479] | 958.975 [861.183, 1,141.759] | 1,878.527 [1,700.863, 2,041.855] | 6.480 [6.477, 6.535] / 4.605 [4.605, 4.660] |
| write/4/4096 | writev | 4 | 7,113.134 [6,341.724, 7,523.439] | 58.214 [57.187, 58.321] | 58.200 [57.200, 58.300] | 708.863 [650.239, 764.927] | 941.823 [879.103, 1,052.671] | 1,865.727 [1,716.223, 1,997.823] | 6.502 [6.492, 6.523] / 4.627 [4.617, 4.648] |

## Direct within-repeat ratios

Each ratio divides the two observations from the same declared repetition before summarizing. Higher rate is better; lower CPU, latency and memory are better. Adverse counts retain ties as ties and use no arbitrary tolerance. These are descriptive samples, not significance or an SLO proof.

| Plan | Workload/workers/bytes | Ratio | Metric | Median [min,max] | Adverse / observed |
|---|---|---|---|---:|---:|
| main | write/1/64 | prior/baseline | operations_per_second | 1.006389 [0.928193, 1.020019] | 1/3 |
| main | write/1/64 | prior/baseline | client_cpu_us_per_operation | 0.995908 [0.976008, 1.011088] | 1/3 |
| main | write/1/64 | prior/baseline | total_tick_cpu_us_per_operation | 0.986486 [0.979592, 1.006944] | 1/3 |
| main | write/1/64 | prior/baseline | p95_us | 0.979288 [0.927036, 1.256563] | 1/3 |
| main | write/1/64 | prior/baseline | p99_us | 1.025528 [0.795171, 1.281804] | 2/3 |
| main | write/1/64 | prior/baseline | p999_us | 1.013717 [0.551967, 1.960763] | 2/3 |
| main | write/1/64 | prior/baseline | rss_after_mib | 0.995722 [0.992489, 1.006501] | 1/3 |
| main | write/1/64 | prior/baseline | pss_after_mib | 0.995058 [0.982350, 1.013506] | 1/3 |
| main | write/1/64 | candidate/baseline | operations_per_second | 0.975752 [0.916663, 1.003114] | 2/3 |
| main | write/1/64 | candidate/baseline | client_cpu_us_per_operation | 0.965589 [0.943894, 1.044297] | 1/3 |
| main | write/1/64 | candidate/baseline | total_tick_cpu_us_per_operation | 0.952703 [0.945578, 1.041667] | 1/3 |
| main | write/1/64 | candidate/baseline | p95_us | 1.119444 [0.977511, 1.148169] | 2/3 |
| main | write/1/64 | candidate/baseline | p99_us | 1.122792 [0.802758, 1.132923] | 2/3 |
| main | write/1/64 | candidate/baseline | p999_us | 1.132612 [0.623227, 1.419755] | 2/3 |
| main | write/1/64 | candidate/baseline | rss_after_mib | 0.998917 [0.988197, 0.998930] | 0/3 |
| main | write/1/64 | candidate/baseline | pss_after_mib | 0.997794 [0.997749, 1.000000] | 0/3 |
| main | write/1/64 | candidate/prior | operations_per_second | 0.983427 [0.969557, 0.987578] | 3/3 |
| main | write/1/64 | candidate/prior | client_cpu_us_per_operation | 0.969557 [0.967097, 1.032845] | 1/3 |
| main | write/1/64 | candidate/prior | total_tick_cpu_us_per_operation | 0.965753 [0.965278, 1.034483] | 1/3 |
| main | write/1/64 | candidate/prior | p95_us | 1.054448 [0.890877, 1.172453] | 2/3 |
| main | write/1/64 | candidate/prior | p99_us | 1.009540 [0.875947, 1.104722] | 2/3 |
| main | write/1/64 | candidate/prior | p999_us | 1.129102 [0.577639, 1.400543] | 2/3 |
| main | write/1/64 | candidate/prior | rss_after_mib | 0.995676 [0.992465, 1.003222] | 1/3 |
| main | write/1/64 | candidate/prior | pss_after_mib | 1.004967 [0.984453, 1.015722] | 2/3 |
| main | write/1/64 | candidate/kevy | operations_per_second | 0.980856 [0.970126, 0.982363] | 3/3 |
| main | write/1/64 | candidate/kevy | client_cpu_us_per_operation | 0.982888 [0.953390, 0.999858] | 0/3 |
| main | write/1/64 | candidate/kevy | total_tick_cpu_us_per_operation | 0.980392 [0.958621, 0.992958] | 0/3 |
| main | write/1/64 | candidate/kevy | p95_us | 1.026233 [0.992403, 1.113860] | 2/3 |
| main | write/1/64 | candidate/kevy | p99_us | 0.887569 [0.845315, 0.909540] | 0/3 |
| main | write/1/64 | candidate/kevy | p999_us | 0.860793 [0.851042, 1.148087] | 1/3 |
| main | write/1/64 | candidate/kevy | rss_after_mib | 0.584762 [0.582807, 0.590392] | 0/3 |
| main | write/1/64 | candidate/kevy | pss_after_mib | 0.412637 [0.401859, 0.413019] | 0/3 |
| main | write/1/64 | candidate/redis | operations_per_second | 1.254167 [1.236345, 1.283466] | 0/3 |
| main | write/1/64 | candidate/redis | client_cpu_us_per_operation | 1.141642 [1.097286, 1.205858] | 3/3 |
| main | write/1/64 | candidate/redis | total_tick_cpu_us_per_operation | 0.329670 [0.321759, 0.349876] | 0/3 |
| main | write/1/64 | candidate/redis | p95_us | 0.833332 [0.763465, 0.841899] | 0/3 |
| main | write/1/64 | candidate/redis | p99_us | 0.849598 [0.727499, 0.862600] | 0/3 |
| main | write/1/64 | candidate/redis | p999_us | 0.880126 [0.705436, 1.058282] | 1/3 |
| main | write/1/64 | candidate/redis | rss_after_mib | 0.280755 [0.277493, 0.281241] | 0/3 |
| main | write/1/64 | candidate/redis | pss_after_mib | 0.204515 [0.202675, 0.205056] | 0/3 |
| main | write/1/64 | candidate/valkey | operations_per_second | 1.254442 [1.219616, 1.295527] | 0/3 |
| main | write/1/64 | candidate/valkey | client_cpu_us_per_operation | 1.124361 [1.090674, 1.175201] | 3/3 |
| main | write/1/64 | candidate/valkey | total_tick_cpu_us_per_operation | 0.329384 [0.325635, 0.340136] | 0/3 |
| main | write/1/64 | candidate/valkey | p95_us | 0.833332 [0.779903, 0.866185] | 0/3 |
| main | write/1/64 | candidate/valkey | p99_us | 0.843397 [0.783837, 0.883321] | 0/3 |
| main | write/1/64 | candidate/valkey | p999_us | 0.918266 [0.798285, 1.092925] | 1/3 |
| main | write/1/64 | candidate/valkey | rss_after_mib | 0.305602 [0.304161, 0.307844] | 0/3 |
| main | write/1/64 | candidate/valkey | pss_after_mib | 0.233269 [0.231704, 0.236034] | 0/3 |
| main | write/4/64 | prior/baseline | operations_per_second | 1.066406 [1.015427, 1.175328] | 0/3 |
| main | write/4/64 | prior/baseline | client_cpu_us_per_operation | 0.939254 [0.875545, 1.003746] | 1/3 |
| main | write/4/64 | prior/baseline | total_tick_cpu_us_per_operation | 0.942708 [0.867021, 1.000000] | 0/3 |
| main | write/4/64 | prior/baseline | p95_us | 0.951362 [0.764705, 1.019481] | 1/3 |
| main | write/4/64 | prior/baseline | p99_us | 0.957494 [0.748656, 0.972101] | 0/3 |
| main | write/4/64 | prior/baseline | p999_us | 0.971006 [0.775368, 1.109175] | 1/3 |
| main | write/4/64 | prior/baseline | rss_after_mib | 0.996507 [0.990460, 1.000000] | 0/3 |
| main | write/4/64 | prior/baseline | pss_after_mib | 0.995115 [0.983661, 1.000000] | 0/3 |
| main | write/4/64 | candidate/baseline | operations_per_second | 1.043091 [1.027753, 1.192760] | 0/3 |
| main | write/4/64 | candidate/baseline | client_cpu_us_per_operation | 0.946073 [0.927315, 1.018376] | 1/3 |
| main | write/4/64 | candidate/baseline | total_tick_cpu_us_per_operation | 0.947917 [0.920213, 1.011173] | 1/3 |
| main | write/4/64 | candidate/baseline | p95_us | 0.975681 [0.750358, 1.024119] | 1/3 |
| main | write/4/64 | candidate/baseline | p99_us | 0.947800 [0.727761, 0.976460] | 0/3 |
| main | write/4/64 | candidate/baseline | p999_us | 0.903126 [0.769731, 0.978397] | 0/3 |
| main | write/4/64 | candidate/baseline | rss_after_mib | 0.998253 [0.997398, 1.003506] | 1/3 |
| main | write/4/64 | candidate/baseline | pss_after_mib | 0.996994 [0.995544, 1.006054] | 1/3 |
| main | write/4/64 | candidate/prior | operations_per_second | 1.012138 [0.978137, 1.014831] | 1/3 |
| main | write/4/64 | candidate/prior | client_cpu_us_per_operation | 1.014576 [1.007260, 1.059129] | 3/3 |
| main | write/4/64 | candidate/prior | total_tick_cpu_us_per_operation | 1.011173 [1.005525, 1.061350] | 3/3 |
| main | write/4/64 | candidate/prior | p95_us | 1.004550 [0.981238, 1.025562] | 2/3 |
| main | write/4/64 | candidate/prior | p99_us | 0.989875 [0.972089, 1.004484] | 1/3 |
| main | write/4/64 | candidate/prior | p999_us | 0.992729 [0.814233, 1.007611] | 1/3 |
| main | write/4/64 | candidate/prior | rss_after_mib | 1.003506 [1.001753, 1.007005] | 3/3 |
| main | write/4/64 | candidate/prior | pss_after_mib | 1.006054 [1.001888, 1.012080] | 3/3 |
| main | write/4/64 | candidate/kevy | operations_per_second | 0.835021 [0.769909, 0.842769] | 3/3 |
| main | write/4/64 | candidate/kevy | client_cpu_us_per_operation | 1.135761 [1.112802, 1.195675] | 3/3 |
| main | write/4/64 | candidate/kevy | total_tick_cpu_us_per_operation | 1.138158 [1.116564, 1.190789] | 3/3 |
| main | write/4/64 | candidate/kevy | p95_us | 1.136340 [1.052466, 1.157840] | 3/3 |
| main | write/4/64 | candidate/kevy | p99_us | 0.766586 [0.696950, 0.807284] | 0/3 |
| main | write/4/64 | candidate/kevy | p999_us | 0.839512 [0.774165, 0.901931] | 0/3 |
| main | write/4/64 | candidate/kevy | rss_after_mib | 0.646527 [0.643897, 0.646859] | 0/3 |
| main | write/4/64 | candidate/kevy | pss_after_mib | 0.514811 [0.513110, 0.515246] | 0/3 |
| main | write/4/64 | candidate/redis | operations_per_second | 1.264687 [1.225966, 1.266421] | 0/3 |
| main | write/4/64 | candidate/redis | client_cpu_us_per_operation | 1.746330 [1.727647, 1.773494] | 3/3 |
| main | write/4/64 | candidate/redis | total_tick_cpu_us_per_operation | 0.705426 [0.686508, 0.707031] | 0/3 |
| main | write/4/64 | candidate/redis | p95_us | 0.960728 [0.920000, 0.973929] | 0/3 |
| main | write/4/64 | candidate/redis | p99_us | 0.973067 [0.954921, 1.014143] | 1/3 |
| main | write/4/64 | candidate/redis | p999_us | 1.185705 [1.180966, 1.244397] | 3/3 |
| main | write/4/64 | candidate/redis | rss_after_mib | 0.329136 [0.328071, 0.330638] | 0/3 |
| main | write/4/64 | candidate/redis | pss_after_mib | 0.280322 [0.279675, 0.280841] | 0/3 |
| main | write/4/64 | candidate/valkey | operations_per_second | 1.258069 [1.239998, 1.268931] | 0/3 |
| main | write/4/64 | candidate/valkey | client_cpu_us_per_operation | 1.692193 [1.691838, 1.792406] | 3/3 |
| main | write/4/64 | candidate/valkey | total_tick_cpu_us_per_operation | 0.686508 [0.681648, 0.715415] | 0/3 |
| main | write/4/64 | candidate/valkey | p95_us | 0.951613 [0.924028, 1.019391] | 1/3 |
| main | write/4/64 | candidate/valkey | p99_us | 0.972222 [0.942040, 1.037551] | 1/3 |
| main | write/4/64 | candidate/valkey | p999_us | 1.080982 [0.991620, 1.273872] | 2/3 |
| main | write/4/64 | candidate/valkey | rss_after_mib | 0.351551 [0.351260, 0.352328] | 0/3 |
| main | write/4/64 | candidate/valkey | pss_after_mib | 0.311395 [0.308668, 0.312872] | 0/3 |
| main | write/4/4096 | prior/baseline | operations_per_second | 0.989293 [0.852255, 1.023704] | 2/3 |
| main | write/4/4096 | prior/baseline | client_cpu_us_per_operation | 1.006035 [0.997701, 1.013070] | 2/3 |
| main | write/4/4096 | prior/baseline | total_tick_cpu_us_per_operation | 1.003215 [0.996894, 1.012270] | 2/3 |
| main | write/4/4096 | prior/baseline | p95_us | 1.004162 [0.969565, 1.407954] | 2/3 |
| main | write/4/4096 | prior/baseline | p99_us | 1.053590 [0.983686, 1.397160] | 2/3 |
| main | write/4/4096 | prior/baseline | p999_us | 1.009591 [0.982759, 1.250000] | 2/3 |
| main | write/4/4096 | prior/baseline | rss_after_mib | 1.001799 [0.987448, 1.004799] | 2/3 |
| main | write/4/4096 | prior/baseline | pss_after_mib | 1.002525 [0.982401, 1.006738] | 2/3 |
| main | write/4/4096 | candidate/baseline | operations_per_second | 0.982421 [0.976872, 1.221960] | 2/3 |
| main | write/4/4096 | candidate/baseline | client_cpu_us_per_operation | 1.001789 [0.959993, 1.042860] | 2/3 |
| main | write/4/4096 | candidate/baseline | total_tick_cpu_us_per_operation | 1.003106 [0.957055, 1.041801] | 2/3 |
| main | write/4/4096 | candidate/baseline | p95_us | 1.156849 [0.794292, 1.159421] | 2/3 |
| main | write/4/4096 | candidate/baseline | p99_us | 1.160121 [0.843912, 1.210007] | 2/3 |
| main | write/4/4096 | candidate/baseline | p999_us | 1.008621 [0.810102, 1.013323] | 2/3 |
| main | write/4/4096 | candidate/baseline | rss_after_mib | 0.998805 [0.983213, 1.001800] | 1/3 |
| main | write/4/4096 | candidate/baseline | pss_after_mib | 0.998324 [0.984852, 1.002527] | 1/3 |
| main | write/4/4096 | candidate/prior | operations_per_second | 1.146221 [0.959672, 1.235185] | 1/3 |
| main | write/4/4096 | candidate/prior | client_cpu_us_per_operation | 1.004097 [0.947607, 1.036604] | 2/3 |
| main | write/4/4096 | candidate/prior | total_tick_cpu_us_per_operation | 1.006231 [0.945455, 1.038462] | 2/3 |
| main | write/4/4096 | candidate/prior | p95_us | 0.821652 [0.791000, 1.195815] | 1/3 |
| main | write/4/4096 | candidate/prior | p99_us | 0.866048 [0.800987, 1.179362] | 1/3 |
| main | write/4/4096 | candidate/prior | p999_us | 0.806896 [0.802406, 1.031101] | 1/3 |
| main | write/4/4096 | candidate/prior | rss_after_mib | 0.997015 [0.981448, 1.011501] | 1/3 |
| main | write/4/4096 | candidate/prior | pss_after_mib | 0.995817 [0.982371, 1.016208] | 1/3 |
| main | write/4/4096 | candidate/kevy | operations_per_second | 1.738032 [1.311278, 1.810704] | 0/3 |
| main | write/4/4096 | candidate/kevy | client_cpu_us_per_operation | 0.824505 [0.756256, 1.112955] | 1/3 |
| main | write/4/4096 | candidate/kevy | total_tick_cpu_us_per_operation | 0.823980 [0.755448, 1.113402] | 1/3 |
| main | write/4/4096 | candidate/kevy | p95_us | 0.523560 [0.489407, 0.568994] | 0/3 |
| main | write/4/4096 | candidate/kevy | p99_us | 0.540236 [0.526612, 0.573956] | 0/3 |
| main | write/4/4096 | candidate/kevy | p999_us | 0.570609 [0.569469, 0.702328] | 0/3 |
| main | write/4/4096 | candidate/kevy | rss_after_mib | 0.670546 [0.660491, 0.671492] | 0/3 |
| main | write/4/4096 | candidate/kevy | pss_after_mib | 0.591999 [0.584176, 0.592975] | 0/3 |
| main | write/4/4096 | candidate/redis | operations_per_second | 1.016355 [1.000347, 1.038336] | 0/3 |
| main | write/4/4096 | candidate/redis | client_cpu_us_per_operation | 2.863934 [2.752176, 2.916567] | 3/3 |
| main | write/4/4096 | candidate/redis | total_tick_cpu_us_per_operation | 0.936232 [0.891429, 0.944606] | 0/3 |
| main | write/4/4096 | candidate/redis | p95_us | 1.108681 [0.942172, 1.139602] | 2/3 |
| main | write/4/4096 | candidate/redis | p99_us | 1.219048 [0.975346, 1.268783] | 2/3 |
| main | write/4/4096 | candidate/redis | p999_us | 1.302159 [1.163817, 1.366243] | 3/3 |
| main | write/4/4096 | candidate/redis | rss_after_mib | 0.432530 [0.428870, 0.434590] | 0/3 |
| main | write/4/4096 | candidate/redis | pss_after_mib | 0.429383 [0.429135, 0.434565] | 0/3 |
| main | write/4/4096 | candidate/valkey | operations_per_second | 1.016958 [0.999824, 1.055673] | 1/3 |
| main | write/4/4096 | candidate/valkey | client_cpu_us_per_operation | 2.806702 [2.780291, 3.031898] | 3/3 |
| main | write/4/4096 | candidate/valkey | total_tick_cpu_us_per_operation | 0.925714 [0.899135, 0.969970] | 0/3 |
| main | write/4/4096 | candidate/valkey | p95_us | 1.109464 [0.910082, 1.156070] | 2/3 |
| main | write/4/4096 | candidate/valkey | p99_us | 1.261430 [0.901612, 1.273210] | 2/3 |
| main | write/4/4096 | candidate/valkey | p999_us | 1.354025 [1.090362, 1.477715] | 3/3 |
| main | write/4/4096 | candidate/valkey | rss_after_mib | 0.460331 [0.454042, 0.463117] | 0/3 |
| main | write/4/4096 | candidate/valkey | pss_after_mib | 0.474129 [0.466793, 0.475910] | 0/3 |
| main | tx2/4/64 | prior/baseline | operations_per_second | 1.013791 [0.988857, 1.079883] | 1/3 |
| main | tx2/4/64 | prior/baseline | client_cpu_us_per_operation | 0.961764 [0.933987, 0.967062] | 0/3 |
| main | tx2/4/64 | prior/baseline | total_tick_cpu_us_per_operation | 0.960591 [0.928571, 0.970874] | 0/3 |
| main | tx2/4/64 | prior/baseline | p95_us | 0.998238 [0.862637, 1.002700] | 1/3 |
| main | tx2/4/64 | prior/baseline | p99_us | 0.951234 [0.909831, 1.001277] | 1/3 |
| main | tx2/4/64 | prior/baseline | p999_us | 0.944162 [0.921487, 1.017179] | 1/3 |
| main | tx2/4/64 | prior/baseline | rss_after_mib | 1.007847 [1.002600, 1.009599] | 3/3 |
| main | tx2/4/64 | prior/baseline | pss_after_mib | 1.013488 [1.003333, 1.016510] | 3/3 |
| main | tx2/4/64 | candidate/baseline | operations_per_second | 1.009511 [0.939258, 1.084507] | 1/3 |
| main | tx2/4/64 | candidate/baseline | client_cpu_us_per_operation | 0.971712 [0.950034, 0.981685] | 0/3 |
| main | tx2/4/64 | candidate/baseline | total_tick_cpu_us_per_operation | 0.970443 [0.952381, 0.980583] | 0/3 |
| main | tx2/4/64 | candidate/baseline | p95_us | 1.000900 [0.848508, 1.084582] | 2/3 |
| main | tx2/4/64 | candidate/baseline | p99_us | 1.010494 [0.892379, 1.014687] | 2/3 |
| main | tx2/4/64 | candidate/baseline | p999_us | 1.018987 [0.912397, 1.199662] | 2/3 |
| main | tx2/4/64 | candidate/baseline | rss_after_mib | 0.998255 [0.990468, 1.006103] | 1/3 |
| main | tx2/4/64 | candidate/baseline | pss_after_mib | 0.996998 [0.982593, 1.011615] | 1/3 |
| main | tx2/4/64 | candidate/prior | operations_per_second | 0.995778 [0.949843, 1.004282] | 2/3 |
| main | tx2/4/64 | candidate/prior | client_cpu_us_per_operation | 1.015122 [1.010343, 1.017181] | 3/3 |
| main | tx2/4/64 | candidate/prior | total_tick_cpu_us_per_operation | 1.010256 [1.010000, 1.025641] | 3/3 |
| main | tx2/4/64 | candidate/prior | p95_us | 0.998205 [0.983621, 1.086496] | 1/3 |
| main | tx2/4/64 | candidate/prior | p99_us | 1.013393 [0.980818, 1.062297] | 2/3 |
| main | tx2/4/64 | candidate/prior | p999_us | 1.001778 [0.990135, 1.270610] | 2/3 |
| main | tx2/4/64 | candidate/prior | rss_after_mib | 0.988764 [0.987900, 0.998270] | 0/3 |
| main | tx2/4/64 | candidate/prior | pss_after_mib | 0.980805 [0.979328, 0.998152] | 0/3 |
| main | tx2/4/64 | candidate/kevy | operations_per_second | 2.040851 [1.994354, 2.128613] | 0/3 |
| main | tx2/4/64 | candidate/kevy | client_cpu_us_per_operation | 0.786413 [0.747998, 0.789337] | 0/3 |
| main | tx2/4/64 | candidate/kevy | total_tick_cpu_us_per_operation | 0.782946 [0.749049, 0.793651] | 0/3 |
| main | tx2/4/64 | candidate/kevy | p95_us | 2.157138 [1.709095, 2.258725] | 3/3 |
| main | tx2/4/64 | candidate/kevy | p99_us | 2.470952 [2.019755, 2.546484] | 3/3 |
| main | tx2/4/64 | candidate/kevy | p999_us | 2.411803 [2.088368, 2.616374] | 3/3 |
| main | tx2/4/64 | candidate/kevy | rss_after_mib | 0.886135 [0.883991, 0.893189] | 0/3 |
| main | tx2/4/64 | candidate/kevy | pss_after_mib | 0.817790 [0.814553, 0.830258] | 0/3 |
| main | tx2/4/64 | candidate/redis | operations_per_second | 1.144626 [1.049388, 1.152941] | 0/3 |
| main | tx2/4/64 | candidate/redis | client_cpu_us_per_operation | 1.959262 [1.945374, 1.961687] | 3/3 |
| main | tx2/4/64 | candidate/redis | total_tick_cpu_us_per_operation | 0.772201 [0.768061, 0.775591] | 0/3 |
| main | tx2/4/64 | candidate/redis | p95_us | 1.010909 [0.976513, 1.124201] | 2/3 |
| main | tx2/4/64 | candidate/redis | p99_us | 1.333055 [1.294516, 1.381436] | 3/3 |
| main | tx2/4/64 | candidate/redis | p999_us | 1.560426 [1.541725, 1.949143] | 3/3 |
| main | tx2/4/64 | candidate/redis | rss_after_mib | 0.326758 [0.325370, 0.331419] | 0/3 |
| main | tx2/4/64 | candidate/redis | pss_after_mib | 0.277134 [0.275337, 0.283108] | 0/3 |
| main | tx2/4/64 | candidate/valkey | operations_per_second | 1.168354 [1.100485, 1.211722] | 0/3 |
| main | tx2/4/64 | candidate/valkey | client_cpu_us_per_operation | 1.905870 [1.865063, 1.942858] | 3/3 |
| main | tx2/4/64 | candidate/valkey | total_tick_cpu_us_per_operation | 0.745387 [0.729630, 0.772201] | 0/3 |
| main | tx2/4/64 | candidate/valkey | p95_us | 0.978280 [0.933669, 1.090346] | 1/3 |
| main | tx2/4/64 | candidate/valkey | p99_us | 1.239213 [1.164956, 1.273030] | 3/3 |
| main | tx2/4/64 | candidate/valkey | p999_us | 1.601162 [1.224335, 1.734558] | 3/3 |
| main | tx2/4/64 | candidate/valkey | rss_after_mib | 0.348993 [0.348688, 0.353988] | 0/3 |
| main | tx2/4/64 | candidate/valkey | pss_after_mib | 0.306705 [0.304457, 0.311814] | 0/3 |
| main | mixed50/4/64 | prior/baseline | operations_per_second | 1.032841 [1.020370, 1.045375] | 0/3 |
| main | mixed50/4/64 | prior/baseline | client_cpu_us_per_operation | 0.959482 [0.900017, 0.962279] | 0/3 |
| main | mixed50/4/64 | prior/baseline | total_tick_cpu_us_per_operation | 0.959596 [0.901961, 0.969388] | 0/3 |
| main | mixed50/4/64 | prior/baseline | p95_us | 0.980592 [0.963824, 0.981704] | 0/3 |
| main | mixed50/4/64 | prior/baseline | p99_us | 0.967626 [0.964789, 0.971119] | 0/3 |
| main | mixed50/4/64 | prior/baseline | p999_us | 0.986624 [0.887608, 1.057632] | 1/3 |
| main | mixed50/4/64 | prior/baseline | rss_after_mib | 0.995652 [0.974935, 1.007018] | 1/3 |
| main | mixed50/4/64 | prior/baseline | pss_after_mib | 0.992540 [0.957180, 1.012117] | 1/3 |
| main | mixed50/4/64 | candidate/baseline | operations_per_second | 1.032518 [1.021589, 1.044427] | 0/3 |
| main | mixed50/4/64 | candidate/baseline | client_cpu_us_per_operation | 0.919611 [0.916705, 0.981507] | 0/3 |
| main | mixed50/4/64 | candidate/baseline | total_tick_cpu_us_per_operation | 0.921569 [0.919192, 0.979592] | 0/3 |
| main | mixed50/4/64 | candidate/baseline | p95_us | 0.970543 [0.953524, 0.989545] | 0/3 |
| main | mixed50/4/64 | candidate/baseline | p99_us | 0.972122 [0.949824, 0.975632] | 0/3 |
| main | mixed50/4/64 | candidate/baseline | p999_us | 0.992994 [0.927377, 1.082331] | 1/3 |
| main | mixed50/4/64 | candidate/baseline | rss_after_mib | 0.995652 [0.989628, 1.012281] | 1/3 |
| main | mixed50/4/64 | candidate/baseline | pss_after_mib | 0.992540 [0.982281, 1.022340] | 1/3 |
| main | mixed50/4/64 | candidate/prior | operations_per_second | 0.999093 [0.989106, 1.011906] | 2/3 |
| main | mixed50/4/64 | candidate/prior | client_cpu_us_per_operation | 1.021770 [0.952640, 1.022955] | 2/3 |
| main | mixed50/4/64 | candidate/prior | total_tick_cpu_us_per_operation | 1.010526 [0.957895, 1.021739] | 2/3 |
| main | mixed50/4/64 | candidate/prior | p95_us | 1.006971 [0.972396, 1.007987] | 2/3 |
| main | mixed50/4/64 | candidate/prior | p99_us | 1.004647 [0.984489, 1.004647] | 2/3 |
| main | mixed50/4/64 | candidate/prior | p999_us | 1.023353 [1.006456, 1.044805] | 3/3 |
| main | mixed50/4/64 | candidate/prior | rss_after_mib | 1.005226 [1.000000, 1.015071] | 2/3 |
| main | mixed50/4/64 | candidate/prior | pss_after_mib | 1.010101 [1.000000, 1.026224] | 2/3 |
| main | mixed50/4/64 | candidate/kevy | operations_per_second | 0.576717 [0.571399, 0.585928] | 3/3 |
| main | mixed50/4/64 | candidate/kevy | client_cpu_us_per_operation | 1.193666 [1.157529, 1.238541] | 3/3 |
| main | mixed50/4/64 | candidate/kevy | total_tick_cpu_us_per_operation | 1.189873 [1.151899, 1.246753] | 3/3 |
| main | mixed50/4/64 | candidate/kevy | p95_us | 1.861422 [1.713127, 1.904672] | 3/3 |
| main | mixed50/4/64 | candidate/kevy | p99_us | 1.375400 [1.332103, 1.409389] | 3/3 |
| main | mixed50/4/64 | candidate/kevy | p999_us | 1.584352 [1.361754, 1.716270] | 3/3 |
| main | mixed50/4/64 | candidate/kevy | rss_after_mib | 0.637173 [0.636465, 0.644693] | 0/3 |
| main | mixed50/4/64 | candidate/kevy | pss_after_mib | 0.505029 [0.504264, 0.515169] | 0/3 |
| main | mixed50/4/64 | candidate/redis | operations_per_second | 2.076459 [1.954157, 2.172160] | 0/3 |
| main | mixed50/4/64 | candidate/redis | client_cpu_us_per_operation | 0.942618 [0.907988, 1.006013] | 1/3 |
| main | mixed50/4/64 | candidate/redis | total_tick_cpu_us_per_operation | 0.393305 [0.382353, 0.422907] | 0/3 |
| main | mixed50/4/64 | candidate/redis | p95_us | 0.921039 [0.811033, 0.932972] | 0/3 |
| main | mixed50/4/64 | candidate/redis | p99_us | 0.953263 [0.857029, 0.960889] | 0/3 |
| main | mixed50/4/64 | candidate/redis | p999_us | 1.177030 [1.078893, 1.230382] | 3/3 |
| main | mixed50/4/64 | candidate/redis | rss_after_mib | 0.323355 [0.323264, 0.328214] | 0/3 |
| main | mixed50/4/64 | candidate/redis | pss_after_mib | 0.273035 [0.272951, 0.279706] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | operations_per_second | 2.040697 [2.000257, 2.099401] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | client_cpu_us_per_operation | 0.943126 [0.908067, 0.957143] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | total_tick_cpu_us_per_operation | 0.403361 [0.380753, 0.405172] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | p95_us | 0.908349 [0.897596, 0.928324] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | p99_us | 0.881536 [0.865492, 0.949078] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | p999_us | 1.069462 [0.976205, 1.221717] | 2/3 |
| main | mixed50/4/64 | candidate/valkey | rss_after_mib | 0.350260 [0.348766, 0.351722] | 0/3 |
| main | mixed50/4/64 | candidate/valkey | pss_after_mib | 0.308629 [0.306532, 0.311706] | 0/3 |
| ablation | write/1/64 | lazy/baseline | operations_per_second | 1.011998 [0.989442, 1.016238] | 1/4 |
| ablation | write/1/64 | lazy/baseline | client_cpu_us_per_operation | 0.982261 [0.979898, 1.005857] | 1/4 |
| ablation | write/1/64 | lazy/baseline | total_tick_cpu_us_per_operation | 0.981763 [0.979167, 1.006098] | 1/4 |
| ablation | write/1/64 | lazy/baseline | p95_us | 0.980899 [0.978142, 1.027427] | 1/4 |
| ablation | write/1/64 | lazy/baseline | p99_us | 0.972815 [0.968992, 0.993701] | 0/4 |
| ablation | write/1/64 | lazy/baseline | p999_us | 1.103379 [0.963201, 1.219989] | 3/4 |
| ablation | write/1/64 | lazy/baseline | rss_after_mib | 0.998381 [0.997835, 1.015436] | 1/4 |
| ablation | write/1/64 | lazy/baseline | pss_after_mib | 0.996642 [0.995495, 1.035129] | 1/4 |
| ablation | write/1/64 | writev/baseline | operations_per_second | 1.014708 [1.004748, 1.016896] | 0/4 |
| ablation | write/1/64 | writev/baseline | client_cpu_us_per_operation | 0.936645 [0.924398, 0.953053] | 0/4 |
| ablation | write/1/64 | writev/baseline | total_tick_cpu_us_per_operation | 0.936073 [0.925595, 0.954407] | 0/4 |
| ablation | write/1/64 | writev/baseline | p95_us | 0.988779 [0.960000, 1.015385] | 1/4 |
| ablation | write/1/64 | writev/baseline | p99_us | 1.006022 [0.971653, 1.028363] | 2/4 |
| ablation | write/1/64 | writev/baseline | p999_us | 0.998789 [0.928202, 1.056135] | 2/4 |
| ablation | write/1/64 | writev/baseline | rss_after_mib | 0.993518 [0.977273, 1.018743] | 1/4 |
| ablation | write/1/64 | writev/baseline | pss_after_mib | 0.995254 [0.952703, 1.039813] | 1/4 |
| ablation | write/1/64 | prior/baseline | operations_per_second | 1.021232 [1.001898, 1.032807] | 0/4 |
| ablation | write/1/64 | prior/baseline | client_cpu_us_per_operation | 0.938979 [0.901446, 0.959454] | 0/4 |
| ablation | write/1/64 | prior/baseline | total_tick_cpu_us_per_operation | 0.937690 [0.904762, 0.960366] | 0/4 |
| ablation | write/1/64 | prior/baseline | p95_us | 0.965520 [0.935263, 1.007692] | 1/4 |
| ablation | write/1/64 | prior/baseline | p99_us | 0.972047 [0.939535, 1.021070] | 1/4 |
| ablation | write/1/64 | prior/baseline | p999_us | 0.959071 [0.875933, 1.132638] | 1/4 |
| ablation | write/1/64 | prior/baseline | rss_after_mib | 0.998384 [0.980519, 1.015436] | 1/4 |
| ablation | write/1/64 | prior/baseline | pss_after_mib | 0.997778 [0.959459, 1.035129] | 2/4 |
| ablation | write/1/64 | candidate/baseline | operations_per_second | 1.022930 [1.007619, 1.026703] | 0/4 |
| ablation | write/1/64 | candidate/baseline | client_cpu_us_per_operation | 0.931768 [0.925215, 0.945156] | 0/4 |
| ablation | write/1/64 | candidate/baseline | total_tick_cpu_us_per_operation | 0.932307 [0.923780, 0.945289] | 0/4 |
| ablation | write/1/64 | candidate/baseline | p95_us | 0.974025 [0.960656, 1.026923] | 1/4 |
| ablation | write/1/64 | candidate/baseline | p99_us | 0.976378 [0.944961, 0.992707] | 0/4 |
| ablation | write/1/64 | candidate/baseline | p999_us | 0.926137 [0.888683, 1.072372] | 1/4 |
| ablation | write/1/64 | candidate/baseline | rss_after_mib | 0.998381 [0.997835, 1.017641] | 1/4 |
| ablation | write/1/64 | candidate/baseline | pss_after_mib | 0.998884 [0.997748, 1.042155] | 1/4 |
| ablation | write/1/64 | candidate/prior | operations_per_second | 1.000986 [0.994090, 1.007129] | 2/4 |
| ablation | write/1/64 | candidate/prior | client_cpu_us_per_operation | 0.998520 [0.964315, 1.035944] | 2/4 |
| ablation | write/1/64 | candidate/prior | total_tick_cpu_us_per_operation | 1.000221 [0.961905, 1.032895] | 2/4 |
| ablation | write/1/64 | candidate/prior | p95_us | 1.010397 [0.992664, 1.051210] | 3/4 |
| ablation | write/1/64 | candidate/prior | p99_us | 1.002479 [0.972222, 1.009631] | 2/4 |
| ablation | write/1/64 | candidate/prior | p999_us | 0.947315 [0.816228, 1.224263] | 1/4 |
| ablation | write/1/64 | candidate/prior | rss_after_mib | 1.001626 [0.997835, 1.018764] | 3/4 |
| ablation | write/1/64 | candidate/prior | pss_after_mib | 1.005641 [0.995506, 1.042254] | 3/4 |
| ablation | write/4/4096 | lazy/baseline | operations_per_second | 1.006104 [0.930901, 1.017835] | 1/4 |
| ablation | write/4/4096 | lazy/baseline | client_cpu_us_per_operation | 0.993961 [0.986347, 1.010685] | 1/4 |
| ablation | write/4/4096 | lazy/baseline | total_tick_cpu_us_per_operation | 0.991685 [0.988353, 1.011824] | 1/4 |
| ablation | write/4/4096 | lazy/baseline | p95_us | 1.005597 [0.982547, 1.023968] | 2/4 |
| ablation | write/4/4096 | lazy/baseline | p99_us | 1.029170 [0.981991, 1.070788] | 3/4 |
| ablation | write/4/4096 | lazy/baseline | p999_us | 1.059402 [1.048220, 1.186974] | 4/4 |
| ablation | write/4/4096 | lazy/baseline | rss_after_mib | 1.003004 [0.998799, 1.012727] | 3/4 |
| ablation | write/4/4096 | lazy/baseline | pss_after_mib | 1.004222 [0.998101, 1.008674] | 3/4 |
| ablation | write/4/4096 | writev/baseline | operations_per_second | 1.025522 [1.015686, 1.188544] | 0/4 |
| ablation | write/4/4096 | writev/baseline | client_cpu_us_per_operation | 0.966447 [0.962367, 0.983798] | 0/4 |
| ablation | write/4/4096 | writev/baseline | total_tick_cpu_us_per_operation | 0.965654 [0.963636, 0.984797] | 0/4 |
| ablation | write/4/4096 | writev/baseline | p95_us | 0.967101 [0.835811, 1.004747] | 1/4 |
| ablation | write/4/4096 | writev/baseline | p99_us | 0.967264 [0.813744, 1.001163] | 1/4 |
| ablation | write/4/4096 | writev/baseline | p999_us | 0.967833 [0.863549, 1.040427] | 1/4 |
| ablation | write/4/4096 | writev/baseline | rss_after_mib | 1.002405 [0.997600, 1.007273] | 3/4 |
| ablation | write/4/4096 | writev/baseline | pss_after_mib | 1.000528 [0.996630, 1.005917] | 3/4 |
| ablation | write/4/4096 | prior/baseline | operations_per_second | 1.081215 [0.878154, 1.202291] | 1/4 |
| ablation | write/4/4096 | prior/baseline | client_cpu_us_per_operation | 0.968641 [0.953261, 0.980530] | 0/4 |
| ablation | write/4/4096 | prior/baseline | total_tick_cpu_us_per_operation | 0.968173 [0.955372, 0.983108] | 0/4 |
| ablation | write/4/4096 | prior/baseline | p95_us | 0.910240 [0.807369, 1.208070] | 1/4 |
| ablation | write/4/4096 | prior/baseline | p99_us | 0.939298 [0.797156, 1.200000] | 2/4 |
| ablation | write/4/4096 | prior/baseline | p999_us | 0.963816 [0.813404, 1.137773] | 1/4 |
| ablation | write/4/4096 | prior/baseline | rss_after_mib | 1.000925 [0.994601, 1.006013] | 2/4 |
| ablation | write/4/4096 | prior/baseline | pss_after_mib | 0.996305 [0.993260, 1.008453] | 1/4 |
| ablation | write/4/4096 | candidate/baseline | operations_per_second | 1.152064 [0.863502, 1.201078] | 1/4 |
| ablation | write/4/4096 | candidate/baseline | client_cpu_us_per_operation | 0.967257 [0.947599, 0.989053] | 0/4 |
| ablation | write/4/4096 | candidate/baseline | total_tick_cpu_us_per_operation | 0.967518 [0.946755, 0.991554] | 0/4 |
| ablation | write/4/4096 | candidate/baseline | p95_us | 0.858673 [0.809955, 1.234178] | 1/4 |
| ablation | write/4/4096 | candidate/baseline | p99_us | 0.855775 [0.803317, 1.260465] | 1/4 |
| ablation | write/4/4096 | candidate/baseline | p999_us | 0.880074 [0.779653, 1.154420] | 1/4 |
| ablation | write/4/4096 | candidate/baseline | rss_after_mib | 0.994865 [0.983803, 0.996997] | 0/4 |
| ablation | write/4/4096 | candidate/baseline | pss_after_mib | 0.987839 [0.977254, 0.996624] | 0/4 |
| ablation | write/4/4096 | candidate/prior | operations_per_second | 0.988679 [0.974985, 1.171808] | 3/4 |
| ablation | write/4/4096 | candidate/prior | client_cpu_us_per_operation | 1.006660 [0.978077, 1.008693] | 3/4 |
| ablation | write/4/4096 | candidate/prior | total_tick_cpu_us_per_operation | 1.006079 [0.977663, 1.008591] | 3/4 |
| ablation | write/4/4096 | candidate/prior | p95_us | 1.012407 [0.865584, 1.034073] | 3/4 |
| ablation | write/4/4096 | candidate/prior | p99_us | 1.020511 [0.812556, 1.050388] | 3/4 |
| ablation | write/4/4096 | candidate/prior | p999_us | 0.958482 [0.870612, 1.014632] | 1/4 |
| ablation | write/4/4096 | candidate/prior | rss_after_mib | 0.989491 [0.988547, 1.000603] | 1/4 |
| ablation | write/4/4096 | candidate/prior | pss_after_mib | 0.984817 [0.983885, 1.001696] | 1/4 |
| lifecycle | write/4/64 | prior/baseline | operations_per_second | 1.036020 [1.002755, 1.069286] | 0/2 |
| lifecycle | write/4/64 | prior/baseline | client_cpu_us_per_operation | 0.912238 [0.847890, 0.976587] | 0/2 |
| lifecycle | write/4/64 | prior/baseline | total_tick_cpu_us_per_operation | 0.923769 [0.878788, 0.968750] | 0/2 |
| lifecycle | write/4/64 | prior/baseline | p95_us | 0.978173 [0.960185, 0.996161] | 0/2 |
| lifecycle | write/4/64 | prior/baseline | p99_us | 0.962283 [0.931457, 0.993109] | 0/2 |
| lifecycle | write/4/64 | prior/baseline | p999_us | 0.966366 [0.926503, 1.006229] | 1/2 |
| lifecycle | write/4/64 | prior/baseline | rss_after_mib | 1.005457 [1.004479, 1.006435] | 2/2 |
| lifecycle | write/4/64 | prior/baseline | pss_after_mib | 1.007885 [1.006462, 1.009309] | 2/2 |
| lifecycle | write/4/64 | candidate/baseline | operations_per_second | 1.060674 [1.048166, 1.073181] | 0/2 |
| lifecycle | write/4/64 | candidate/baseline | client_cpu_us_per_operation | 0.887978 [0.860634, 0.915322] | 0/2 |
| lifecycle | write/4/64 | candidate/baseline | total_tick_cpu_us_per_operation | 0.908144 [0.878788, 0.937500] | 0/2 |
| lifecycle | write/4/64 | candidate/baseline | p95_us | 0.963004 [0.950000, 0.976008] | 0/2 |
| lifecycle | write/4/64 | candidate/baseline | p99_us | 0.958570 [0.938672, 0.978467] | 0/2 |
| lifecycle | write/4/64 | candidate/baseline | p999_us | 0.997448 [0.967149, 1.027746] | 1/2 |
| lifecycle | write/4/64 | candidate/baseline | rss_after_mib | 0.994578 [0.983365, 1.005792] | 1/2 |
| lifecycle | write/4/64 | candidate/baseline | pss_after_mib | 0.994496 [0.980614, 1.008378] | 1/2 |
| lifecycle | write/4/64 | candidate/prior | operations_per_second | 1.024464 [1.003643, 1.045286] | 0/2 |
| lifecycle | write/4/64 | candidate/prior | client_cpu_us_per_operation | 0.976148 [0.937265, 1.015030] | 1/2 |
| lifecycle | write/4/64 | candidate/prior | total_tick_cpu_us_per_operation | 0.983871 [0.967742, 1.000000] | 0/2 |
| lifecycle | write/4/64 | candidate/prior | p95_us | 0.984581 [0.979769, 0.989392] | 0/2 |
| lifecycle | write/4/64 | candidate/prior | p99_us | 0.996501 [0.985256, 1.007746] | 1/2 |
| lifecycle | write/4/64 | candidate/prior | p999_us | 1.032627 [1.021384, 1.043870] | 2/2 |
| lifecycle | write/4/64 | candidate/prior | rss_after_mib | 0.989171 [0.978981, 0.999361] | 0/2 |
| lifecycle | write/4/64 | candidate/prior | pss_after_mib | 0.986698 [0.974318, 0.999078] | 0/2 |
| lifecycle | write/4/4096 | prior/baseline | operations_per_second | 1.001677 [0.999456, 1.003899] | 1/2 |
| lifecycle | write/4/4096 | prior/baseline | client_cpu_us_per_operation | 0.998468 [0.991398, 1.005538] | 1/2 |
| lifecycle | write/4/4096 | prior/baseline | total_tick_cpu_us_per_operation | 0.990909 [0.981818, 1.000000] | 0/2 |
| lifecycle | write/4/4096 | prior/baseline | p95_us | 1.004387 [1.000746, 1.008029] | 2/2 |
| lifecycle | write/4/4096 | prior/baseline | p99_us | 1.109535 [1.075585, 1.143484] | 2/2 |
| lifecycle | write/4/4096 | prior/baseline | p999_us | 0.993935 [0.979876, 1.007994] | 1/2 |
| lifecycle | write/4/4096 | prior/baseline | rss_after_mib | 0.999646 [0.999350, 0.999941] | 0/2 |
| lifecycle | write/4/4096 | prior/baseline | pss_after_mib | 0.999681 [0.999377, 0.999985] | 0/2 |
| lifecycle | write/4/4096 | candidate/baseline | operations_per_second | 1.012114 [0.998122, 1.026107] | 1/2 |
| lifecycle | write/4/4096 | candidate/baseline | client_cpu_us_per_operation | 1.000963 [0.962403, 1.039522] | 1/2 |
| lifecycle | write/4/4096 | candidate/baseline | total_tick_cpu_us_per_operation | 0.991866 [0.947368, 1.036364] | 1/2 |
| lifecycle | write/4/4096 | candidate/baseline | p95_us | 0.995644 [0.989051, 1.002237] | 1/2 |
| lifecycle | write/4/4096 | candidate/baseline | p99_us | 1.083989 [1.048246, 1.119733] | 2/2 |
| lifecycle | write/4/4096 | candidate/baseline | p999_us | 1.000952 [0.990712, 1.011191] | 1/2 |
| lifecycle | write/4/4096 | candidate/baseline | rss_after_mib | 1.000148 [0.999705, 1.000590] | 1/2 |
| lifecycle | write/4/4096 | candidate/baseline | pss_after_mib | 1.000152 [0.999696, 1.000608] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | operations_per_second | 1.010394 [0.998665, 1.022123] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | client_cpu_us_per_operation | 1.002275 [0.970754, 1.033797] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | total_tick_cpu_us_per_operation | 1.001462 [0.947368, 1.055556] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | p95_us | 0.991332 [0.981173, 1.001490] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | p99_us | 0.978879 [0.916712, 1.041045] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | p999_us | 1.007115 [1.003172, 1.011058] | 2/2 |
| lifecycle | write/4/4096 | candidate/prior | rss_after_mib | 1.000502 [0.999764, 1.001241] | 1/2 |
| lifecycle | write/4/4096 | candidate/prior | pss_after_mib | 1.000471 [0.999712, 1.001231] | 1/2 |

## Rare long calls outside a percentile-only view

Every run's maximum HDR bucket and strict >100 ms / >1 s counts are in metrics.csv. A histogram bucket intersecting a threshold is separately labeled ambiguous; no exact raw maximum is invented. The following table lists any normal-panel run with a bucket reaching 100 ms; an empty table means no such observation, not a bound on future tails.

| Plan/run | Workload/workers/bytes | Engine | Max bucket upper ms | Definitely >100 ms | Definitely >1 s | Threshold-ambiguous calls |
|---|---|---|---:|---:|---:|---:|
| main/10 | tx2/4/64 | kevy | 2,816.475 | 32 | 8 | 0 |
| main/46 | tx2/4/64 | kevy | 5,637.145 | 22 | 8 | 0 |
| main/62 | tx2/4/64 | kevy | 3,019.899 | 32 | 12 | 0 |

## Lazy clock × four-frame writev interaction

Factorial identities: baseline B, lazy-only L, writev-only W, old combined prior P. W means the inherited four-frame writev implementation, not a single-frame-only test. The dimensionless multiplicative interaction is P×B/(L×W); 1 means multiplicative separability for that metric. No causal mechanism follows from its sign alone. Per-repeat arithmetic, additive interactions and conditional effects are in validation.json.

| Workload/workers/bytes | Metric | Multiplicative interaction: median [min,max] |
|---|---|---:|
| write/1/64 | operations_per_second | 0.997714 [0.987597, 1.013279] |
| write/1/64 | client_cpu_us_per_operation | 1.011533 [0.995175, 1.018785] |
| write/1/64 | total_tick_cpu_us_per_operation | 1.010371 [0.998290, 1.019840] |
| write/1/64 | p95_us | 0.992721 [0.955510, 1.012451] |
| write/1/64 | p99_us | 0.990731 [0.980220, 1.022745] |
| write/1/64 | p999_us | 0.912788 [0.751113, 1.074142] |
| write/1/64 | rss_after_mib | 1.004370 [0.981602, 1.009819] |
| write/1/64 | pss_after_mib | 1.007051 [0.961712, 1.009366] |
| write/4/4096 | operations_per_second | 0.992754 [0.852647, 1.203012] |
| write/4/4096 | client_cpu_us_per_operation | 1.005358 [0.986141, 1.010268] |
| write/4/4096 | total_tick_cpu_us_per_operation | 1.005814 [0.986619, 1.013526] |
| write/4/4096 | p95_us | 1.016923 [0.824940, 1.180875] |
| write/4/4096 | p99_us | 1.025387 [0.802660, 1.165406] |
| write/4/4096 | p999_us | 0.926810 [0.755185, 1.128176] |
| write/4/4096 | rss_after_mib | 0.996099 [0.985650, 0.997597] |
| write/4/4096 | pss_after_mib | 0.995048 [0.988885, 0.996624] |

## Joint stage diagnosis

The diagnostic executable instruments each complete call, uses a different ELF and perturbs CPU/scheduling/group formation. It does not establish acceptance P99.9. The slow cohort is the largest ceil(N/100) raw service observations, with all their own joint stage values retained.

Precommit, serialize and committer_total are disjoint intervals within service; the residual contains uninstrumented entry/return/staging/publication work and instrumentation gaps. Queue lock, frame/write, sync, finish and condition wait are components inside committer_total; do not add them to that total. Wait includes condition-variable lock reacquisition. A follower's own sync_ns is zero: its wait cannot be equated to device service time.

Precommit includes hashing, shard acquisition and callback execution; it is not pure lock wait. TTL clock translation and Operation construction occur after precommit ends and before serialization starts, so they remain in the residual. Every stage measures wall time, including preemption. One leader prepares/writes frames for other callers as well as its own; a single leader row is not an equal one-transaction CPU unit across implementations.

Candidate serialization includes CRC, historical serialization does not. Compare encode+frame/write when discussing work moved across this boundary. Leader_count is source-instrumented batch leadership, not an independently observed syscall count. Candidate CRC is still a separate scan after encoding; the shared span does not mean the scan was fused with serialization.

| Workload/workers/bytes | Engine | N | Leaders | Frames/leader | Sync mean μs | Slow 1% service mean μs | Slow precommit / encode / commit / residual |
|---|---|---:|---:|---:|---:|---:|---|
| write/4/4096 | baseline | 12000 | 5563 | 2.157 | 259.306 | 1,334.514 | 11.71% / 0.67% / 87.50% / 0.11% |
| write/4/4096 | lazy | 12000 | 5631 | 2.131 | 285.511 | 1,853.927 | 7.34% / 0.50% / 92.10% / 0.06% |
| write/4/4096 | writev | 12000 | 5931 | 2.023 | 264.874 | 1,353.683 | 11.68% / 0.62% / 87.62% / 0.09% |
| write/4/4096 | prior | 12000 | 5607 | 2.140 | 259.259 | 1,255.889 | 16.32% / 0.70% / 82.87% / 0.11% |
| write/4/4096 | candidate | 12000 | 5565 | 2.156 | 256.447 | 1,337.530 | 10.57% / 0.74% / 88.60% / 0.09% |
| write/1/64 | baseline | 12000 | 12000 | 1.000 | 184.073 | 579.352 | 0.03% / 0.15% / 99.71% / 0.11% |
| write/1/64 | lazy | 12000 | 12000 | 1.000 | 178.732 | 505.563 | 0.04% / 0.15% / 99.70% / 0.11% |
| write/1/64 | writev | 12000 | 12000 | 1.000 | 179.901 | 504.633 | 0.04% / 0.14% / 99.69% / 0.12% |
| write/1/64 | prior | 12000 | 12000 | 1.000 | 177.513 | 520.277 | 0.03% / 0.15% / 99.72% / 0.10% |
| write/1/64 | candidate | 12000 | 12000 | 1.000 | 177.852 | 492.291 | 0.04% / 0.22% / 99.62% / 0.12% |

## Lifecycle

Checkpoint follows quiescent workload completion. Recovery is warm-cache reopening, not a cold device or power-loss test. Tick CPU can quantize short phases to zero. Memory is immediate before/after RSS/PSS, not transient peaks.

| Workload/workers/bytes | Engine | N | Checkpoint ms | CP tick CPU ms | CP bytes before → after | Recovery ms | Recovery tick CPU ms | CP after RSS / PSS MiB | Recovery after RSS / PSS MiB |
|---|---|---:|---:|---:|---|---:|---:|---|---|
| write/4/64 | baseline | 2 | 1.617 [1.544, 1.690] | 5.000 [0.000, 10.000] | 2,659,912 [2,659,912, 2,659,912] → 679,966 [679,966, 679,966] | 1.697 [1.550, 1.845] | 5.000 [0.000, 10.000] | 6.555 [6.543, 6.566] / 4.681 [4.669, 4.692] | 6.555 [6.543, 6.566] / 4.681 [4.669, 4.692] |
| write/4/64 | candidate | 2 | 1.548 [1.525, 1.571] | 0.000 [0.000, 0.000] | 2,659,912 [2,659,912, 2,659,912] → 679,966 [679,966, 679,966] | 1.660 [1.568, 1.753] | 0.000 [0.000, 0.000] | 6.525 [6.465, 6.586] / 4.661 [4.610, 4.712] | 6.525 [6.465, 6.586] / 4.661 [4.610, 4.712] |
| write/4/64 | prior | 2 | 1.634 [1.572, 1.695] | 0.000 [0.000, 0.000] | 2,659,912 [2,659,912, 2,659,912] → 679,966 [679,966, 679,966] | 1.518 [1.518, 1.519] | 0.000 [0.000, 0.000] | 6.588 [6.586, 6.590] / 4.714 [4.712, 4.716] | 6.588 [6.586, 6.590] / 4.714 [4.712, 4.716] |
| write/4/4096 | baseline | 2 | 57.123 [57.117, 57.130] | 55.000 [50.000, 60.000] | 105,807,920 [105,807,920, 105,807,920] → 33,718,302 [33,718,302, 33,718,302] | 47.577 [47.436, 47.718] | 50.000 [50.000, 50.000] | 65.271 [65.250, 65.293] / 63.397 [63.376, 63.419] | 37.723 [37.684, 37.762] / 35.849 [35.810, 35.888] |
| write/4/4096 | candidate | 2 | 57.065 [55.980, 58.149] | 50.000 [50.000, 50.000] | 105,807,920 [105,807,920, 105,807,920] → 33,718,302 [33,718,302, 33,718,302] | 47.683 [47.122, 48.243] | 45.000 [40.000, 50.000] | 65.281 [65.273, 65.289] / 63.407 [63.399, 63.415] | 37.775 [37.773, 37.777] / 35.901 [35.899, 35.903] |
| write/4/4096 | prior | 2 | 57.249 [57.105, 57.392] | 65.000 [60.000, 70.000] | 105,807,920 [105,807,920, 105,807,920] → 33,718,302 [33,718,302, 33,718,302] | 48.350 [48.280, 48.420] | 50.000 [50.000, 50.000] | 65.248 [65.207, 65.289] / 63.377 [63.336, 63.418] | 37.734 [37.727, 37.742] / 35.863 [35.855, 35.871] |

## Scope and unresolved attribution

- Full-contract equivalent comparison is Nazo baseline/prior/candidate. Kevy/Redis/Valkey are the inherited successful synchronous-ack controls with explicitly different failure/integrity/transport contracts.
- Fixed hashing controls Nazo shard topology in the ablation and diagnostic plans. Default main/lifecycle instances retain independently randomized production maps. Their maps are recorded, not silently equated.
- User-space wall timestamps cannot separate device work, kernel execution, runnable delay, host steal or blocked waiting. Stage correlation locates observed time; it is not a unique physical root cause.
- Throughput uses fixed-count closed-loop workers. The panel is not an open-arrival overload/SLO experiment.
- These filesystem/guest measurements and existing fault tests are not physical power-cut evidence.
- Invalid observations remain in metrics.csv and validation.json. Any validation error prevents a complete acceptance claim.

