# Independent durable-path numerical review

Validation: **PASS**. 7558 checks; 0 errors; 7 warnings.

Source `64edb1cb2b4b1203873b284272819c745368bd77`; ELF `e65e1ac7360da122f5df0dd6cf90ec7e626e407728db7c7f861ded52d157f523`.

All retained rows, including failures and adverse results, remain in the CSVs. Available finite observations are described without a slow-run exclusion. Any validation failure prevents acceptance.

## Main matrix

Median [minimum, maximum] of per-run measurements; percentiles are not pooled. Three repeats do not establish statistical significance.

| Workload | Workers | Bytes | Engine | Rate | CPU µs/op | P95 µs | P99 µs | P99.9 µs | Endpoint RSS MiB | Endpoint PSS MiB |
|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| mixed50 | 4 | 64 | baseline | 42,216.013 [41,824.948, 44,691.022] | 10.100 [9.700, 10.400] | 233.983 [224.383, 237.695] | 269.823 [257.791, 299.007] | 401.151 [395.519, 425.727] | 4.445 [4.418, 4.465] | 2.574 [2.544, 2.591] |
| tx2 | 4 | 64 | baseline | 21,477.970 [20,658.773, 21,485.075] | 19.900 [19.400, 20.000] | 264.703 [256.383, 296.703] | 369.663 [358.911, 435.711] | 538.111 [513.791, 649.215] | 4.430 [4.426, 4.461] | 2.556 [2.552, 2.587] |
| write | 1 | 64 | baseline | 10,804.353 [10,744.304, 10,844.221] | 15.000 [14.700, 15.500] | 111.615 [109.183, 112.319] | 155.647 [136.703, 166.527] | 278.527 [263.935, 303.103] | 3.551 [3.508, 3.582] | 1.681 [1.638, 1.708] |
| write | 4 | 4096 | baseline | 11,736.734 [11,547.108, 13,179.384] | 33.100 [31.000, 33.500] | 421.631 [371.967, 422.143] | 486.399 [452.607, 610.815] | 778.239 [652.799, 789.503] | 6.461 [6.359, 6.465] | 4.587 [4.488, 4.591] |
| write | 4 | 64 | baseline | 22,804.586 [22,487.504, 23,664.174] | 18.900 [17.600, 18.900] | 245.887 [236.415, 250.111] | 286.463 [268.799, 327.167] | 441.599 [403.199, 504.831] | 4.453 [4.426, 4.465] | 2.579 [2.552, 2.579] |
| mixed50 | 4 | 64 | candidate | 44,452.010 [42,924.961, 46,382.969] | 9.300 [9.200, 10.000] | 224.383 [220.415, 232.319] | 262.911 [252.415, 271.103] | 369.407 [362.751, 384.255] | 4.457 [4.418, 4.473] | 2.583 [2.544, 2.599] |
| tx2 | 4 | 64 | candidate | 21,667.676 [20,871.626, 22,147.268] | 19.700 [19.200, 19.700] | 257.663 [257.023, 300.287] | 365.823 [365.567, 417.535] | 535.039 [511.999, 625.151] | 4.418 [4.410, 4.422] | 2.544 [2.539, 2.548] |
| write | 1 | 64 | candidate | 10,854.133 [10,740.314, 10,894.898] | 14.200 [14.200, 14.600] | 113.407 [110.463, 113.727] | 174.079 [152.831, 198.527] | 316.671 [282.367, 318.463] | 3.566 [3.480, 3.574] | 1.695 [1.610, 1.703] |
| write | 4 | 4096 | candidate | 11,536.318 [11,264.057, 12,871.697] | 32.100 [31.100, 33.300] | 411.647 [400.639, 419.071] | 475.647 [469.503, 485.631] | 747.519 [681.471, 771.583] | 6.445 [6.410, 6.449] | 4.571 [4.536, 4.575] |
| write | 4 | 64 | candidate | 23,033.194 [22,926.929, 24,433.301] | 17.300 [17.300, 18.100] | 255.743 [234.495, 258.687] | 301.823 [263.935, 335.615] | 420.351 [412.415, 489.983] | 4.465 [4.453, 4.492] | 2.591 [2.583, 2.618] |
| mixed50 | 4 | 64 | kevy | 76,855.175 [68,552.804, 78,231.690] | 8.800 [8.300, 9.200] | 122.623 [120.639, 179.327] | 179.455 [176.127, 234.111] | 230.143 [216.959, 415.743] | 6.898 [6.895, 6.914] | 5.024 [5.021, 5.040] |
| tx2 | 4 | 64 | kevy | 10,736.685 [10,609.165, 10,888.077] | 22.300 [22.200, 23.000] | 124.607 [115.583, 126.015] | 172.159 [139.391, 174.847] | 285.183 [178.815, 296.191] | 4.988 [4.945, 4.996] | 3.114 [3.071, 3.122] |
| write | 1 | 64 | kevy | 10,912.878 [10,844.660, 11,045.947] | 14.000 [13.900, 14.400] | 114.175 [111.935, 117.119] | 158.975 [155.263, 169.727] | 194.047 [182.783, 297.215] | 6.027 [6.027, 6.027] | 4.153 [4.153, 4.156] |
| write | 4 | 4096 | kevy | 7,344.733 [6,640.807, 7,407.878] | 38.900 [32.900, 40.700] | 835.071 [825.855, 855.039] | 947.711 [939.519, 979.967] | 1,198.079 [1,178.623, 1,289.215] | 9.578 [9.559, 9.637] | 7.704 [7.685, 7.763] |
| write | 4 | 64 | kevy | 25,983.071 [25,829.590, 26,827.228] | 15.600 [15.200, 16.100] | 252.159 [244.991, 255.743] | 396.799 [396.031, 403.455] | 495.615 [487.679, 513.279] | 6.836 [6.805, 6.863] | 4.965 [4.931, 4.992] |
| mixed50 | 4 | 64 | redis | 22,472.544 [22,346.826, 23,022.740] | 23.300 [22.500, 23.400] | 249.727 [239.359, 250.367] | 285.695 [265.215, 299.007] | 353.535 [332.031, 488.959] | 13.746 [13.633, 13.840] | 9.433 [9.288, 9.484] |
| tx2 | 4 | 64 | redis | 18,831.605 [17,912.382, 18,964.160] | 25.400 [25.200, 25.400] | 261.887 [255.487, 304.895] | 282.879 [278.783, 383.487] | 347.647 [339.711, 564.223] | 13.723 [13.461, 13.727] | 9.437 [9.170, 9.438] |
| write | 1 | 64 | redis | 8,293.201 [8,158.186, 8,354.639] | 42.400 [41.900, 44.500] | 150.015 [148.095, 150.527] | 178.943 [176.639, 184.831] | 262.655 [231.039, 278.783] | 12.668 [12.613, 12.699] | 8.359 [8.333, 8.392] |
| write | 4 | 4096 | redis | 13,779.577 [10,689.463, 13,954.290] | 34.900 [33.900, 35.800] | 342.271 [338.431, 455.423] | 445.183 [395.519, 587.775] | 576.511 [525.823, 745.471] | 14.910 [14.777, 15.082] | 10.602 [10.486, 10.775] |
| write | 4 | 64 | redis | 18,888.438 [18,442.944, 19,699.108] | 25.000 [23.700, 25.300] | 261.247 [245.375, 271.103] | 289.791 [281.343, 374.527] | 479.487 [407.295, 536.575] | 13.516 [13.465, 13.574] | 9.209 [9.184, 9.309] |
| mixed50 | 4 | 64 | valkey | 22,441.617 [22,202.343, 23,252.469] | 23.100 [22.200, 23.600] | 249.087 [237.951, 250.879] | 279.295 [264.447, 308.991] | 338.175 [317.951, 495.615] | 12.730 [12.660, 12.758] | 8.381 [8.311, 8.402] |
| tx2 | 4 | 64 | valkey | 18,486.790 [17,800.628, 18,591.558] | 25.800 [25.400, 26.400] | 268.287 [262.143, 278.783] | 309.247 [292.607, 371.711] | 369.151 [365.823, 503.807] | 12.723 [12.621, 12.789] | 8.368 [8.355, 8.425] |
| write | 1 | 64 | valkey | 8,121.954 [8,087.327, 8,294.449] | 43.400 [41.800, 43.600] | 151.807 [148.351, 152.959] | 184.575 [184.063, 208.767] | 313.599 [255.743, 342.527] | 11.840 [11.680, 11.848] | 7.498 [7.420, 7.512] |
| write | 4 | 4096 | valkey | 12,383.396 [9,631.457, 12,643.858] | 35.500 [33.400, 36.700] | 416.255 [367.615, 566.783] | 495.615 [446.207, 682.495] | 606.207 [526.335, 867.839] | 14.016 [13.844, 14.051] | 9.661 [9.608, 9.725] |
| write | 4 | 64 | valkey | 18,604.826 [18,561.768, 19,448.898] | 25.400 [24.400, 25.700] | 260.607 [245.247, 277.247] | 315.391 [271.871, 332.031] | 462.847 [313.599, 536.063] | 12.621 [12.559, 12.781] | 8.310 [8.241, 8.432] |

Rate is transactions/s for tx2; other rates are operations/s. tx2 is blind atomic double-write. Mixed50 percentiles combine equal reads and writes. CPU covers the complete client and known server; RSS/PSS are endpoints.

## Paired candidate / baseline ratios

Median same-repeat ratios; parentheses count raw regressions among three repeat pairs. Higher throughput is favorable; lower other metrics is favorable. This is descriptive, without a winner or significance label.

| Workload | Workers | Bytes | Throughput ratio | CPU ratio | P95 ratio | P99 ratio | P99.9 ratio | RSS ratio | PSS ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| write | 1 | 64 | 1.005 (1/3) | 0.947 (0/3) | 1.013 (3/3) | 1.118 (3/3) | 1.070 (3/3) | 1.007 (2/3) | 1.013 (2/3) |
| write | 4 | 64 | 1.024 (0/3) | 0.958 (0/3) | 1.023 (2/3) | 0.982 (1/3) | 1.023 (2/3) | 1.000 (1/3) | 1.005 (3/3) |
| write | 4 | 4096 | 0.977 (3/3) | 0.994 (1/3) | 0.993 (1/3) | 0.998 (1/3) | 0.991 (1/3) | 0.998 (1/3) | 0.997 (1/3) |
| tx2 | 4 | 64 | 1.010 (0/3) | 0.985 (1/3) | 1.002 (2/3) | 0.990 (1/3) | 0.994 (0/3) | 0.996 (0/3) | 0.994 (0/3) |
| mixed50 | 4 | 64 | 1.038 (0/3) | 0.959 (0/3) | 0.977 (0/3) | 0.974 (0/3) | 0.917 (0/3) | 1.002 (2/3) | 1.003 (2/3) |

## Lifecycle matrix

Two repeats, separately measured. Recovery opens the just-written checkpoint. CPU and endpoint memory are not throughput or transient peaks. Per-run VmHWM is preserved as a process-lifetime OS reading.

| Engine | Bytes | Checkpoint s | Checkpoint CPU s | Checkpoint RSS before→after MiB | Checkpoint PSS before→after MiB | Reopen s | Reopen CPU s | Reopen RSS before→after MiB | Reopen PSS before→after MiB |
|---|---:|---:|---:|---|---|---:|---:|---|---|
| baseline | 4096 | 0.128 [0.118, 0.137] | 0.115 [0.110, 0.120] | 126.041 [126.004, 126.078] → 126.166 [126.129, 126.203] | 124.168 [124.133, 124.204] → 124.293 [124.258, 124.329] | 0.100 [0.099, 0.101] | 0.100 [0.100, 0.100] | 70.941 [70.902, 70.980] → 71.434 [71.395, 71.473] | 69.069 [69.031, 69.106] → 69.561 [69.523, 69.599] |
| baseline | 64 | 0.004 [0.004, 0.004] | 0.005 [0.000, 0.010] | 8.158 [8.133, 8.184] → 8.162 [8.137, 8.188] | 6.284 [6.259, 6.310] → 6.288 [6.263, 6.313] | 0.003 [0.003, 0.004] | 0.000 [0.000, 0.000] | 8.166 [8.141, 8.191] → 9.332 [9.305, 9.359] | 6.292 [6.267, 6.317] → 7.458 [7.431, 7.485] |
| candidate | 4096 | 0.118 [0.118, 0.119] | 0.110 [0.110, 0.110] | 126.061 [126.035, 126.086] → 126.186 [126.160, 126.211] | 124.187 [124.161, 124.212] → 124.312 [124.286, 124.337] | 0.102 [0.102, 0.102] | 0.100 [0.100, 0.100] | 70.967 [70.945, 70.988] → 71.459 [71.430, 71.488] | 69.093 [69.071, 69.114] → 69.585 [69.556, 69.614] |
| candidate | 64 | 0.004 [0.004, 0.004] | 0.005 [0.000, 0.010] | 8.111 [8.086, 8.137] → 8.117 [8.090, 8.145] | 6.237 [6.212, 6.263] → 6.243 [6.216, 6.271] | 0.003 [0.003, 0.003] | 0.010 [0.010, 0.010] | 8.121 [8.094, 8.148] → 9.250 [9.195, 9.305] | 6.247 [6.220, 6.274] → 7.376 [7.321, 7.431] |

## Interpretation boundaries

- Only this independent CI artifact is included; local pilots, profiles and syscall-fault probes are not pooled into timing rows.
- Each main run has 100,000 samples: about 100 upper-tail samples for P99.9. This gate does not establish an SLO confidence bound.
- Closed-loop fixed-count workers finish at different times. This is not a fixed-arrival workload or constant-concurrency saturation proof.
- Candidate/baseline share the Nazo durability contract. Kevy is a conditional successful-path comparator; its audited sync-error visibility differs and multi-shard durable atomic writes are excluded.
- Redis/Valkey include client, RESP, TCP and server work; those comparisons do not identify a local-table algorithm advantage.
- AOF automatic rewrite is disabled during bounded append-only runs. Separate Nazo lifecycle observations do not establish equal competitor maintenance costs.
- Full payload and cardinality are checked before and after reopen. Embedded engines close cleanly; RESP is killed after acknowledgements. No power-loss proof is claimed.
- CPU includes the full client/server process scope and observation overhead. Reopen adds new server cumulative CPU but excludes the --version probe subprocess CPU.
- RSS/PSS are endpoints. VmHWM is a process-lifetime OS reading, not a checkpoint/recovery peak; separate process high-water marks cannot be added as a simultaneous peak.
- Three main or two lifecycle repeats support descriptive medians/ranges only; there is no winning classification or significance claim.
- Receipt/manifest/COMPLETE consistency only; actual CI executable bytes were not supplied

## Validation warnings

- `provenance`: Receipt/manifest/COMPLETE consistency only; actual CI executable bytes were not supplied
- `main/run-24/measurement`: Reported server VmHWM decreased; retained without reinterpretation
- `main/run-25/measurement`: Reported server VmHWM decreased; retained without reinterpretation
- `main/run-26/measurement`: Reported server VmHWM decreased; retained without reinterpretation
- `main/run-28/measurement`: Reported server VmHWM decreased; retained without reinterpretation
- `main/run-53/measurement`: Reported server VmHWM decreased; retained without reinterpretation
- `main/run-55/measurement`: Reported server VmHWM decreased; retained without reinterpretation
