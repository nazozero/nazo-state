# Service binary value serialization. Fixed workload

All 50 immutable plan rows are recorded with exact responses and identities. Sync compares the same ELF across two startup modes. Memory compares the original ELF with the study ELF, with Store<Vec<u8>, Vec<u8>> in both. No sync count is borrowed from instrumented performance rows. Sync P99.9 is unavailable with 1,536 samples per process; the read control uses 131,072. Combined memory is sampled peak client plus service, not an engine allocation estimate.

| Cell | Arm | ops/s | Server/client/total CPU ns/op | Server RSS/PSS KiB | Combined RSS/PSS KiB | P95/P99/P99.9 µs | Lifecycle total CPU ns/op |
|---|---|---:|---:|---:|---:|---:|---:|
| sync 4×4096B replace throughput | vec | 749.6 | 45305/27785/73634 | 10820/9063 | 33996/22824 | —/—/— | 114184 |
| sync 4×4096B replace throughput | bytes | 738.1 | 42982/29204/72150 | 10832/9142 | 34268/23233 | —/—/— | 112673 |
| sync 4×4096B replace latency | vec | 748.8 | 44904/29265/74490 | 10696/8966 | 34188/23039 | 9337.156/11954.945/— | 116465 |
| sync 4×4096B replace latency | bytes | 749.8 | 41390/27953/70589 | 10592/8811 | 33868/22684 | 9053.753/11211.556/— | 112328 |
| sync 4×64B replace latency | vec | 777.0 | 38247/25573/63934 | 2996/1299 | 23440/12315 | 8640.453/11799.640/— | 91262 |
| sync 4×64B replace latency | bytes | 824.3 | 38051/24548/62051 | 2968/1298 | 23424/12327 | 8318.393/10174.266/— | 89837 |
| memory 4×64B get latency | frozen-memory | 92327.4 | 5453/25367/30768 | 4524/2854 | 32276/21227 | 78.083/101.900/139.467 | 33053 |
| memory 4×64B get latency | study-memory | 92277.6 | 5512/25336/30831 | 4616/2962 | 32276/21167 | 77.323/100.190/141.046 | 33048 |
| memory 4×64B replace throughput | frozen-memory | 73263.5 | 5602/28400/33975 | 2680/1006 | 27176/16099 | —/—/— | 34543 |
| memory 4×64B replace throughput | study-memory | 73680.9 | 5586/28387/33910 | 2728/1062 | 27224/16155 | —/—/— | 34471 |

| Cell | Throughput | Server CPU | Total CPU | TCP P95 | TCP P99 | TCP P99.9 | Lifecycle total CPU |
|---|---:|---:|---:|---:|---:|---:|---:|
| sync 4×4096B replace throughput | 0.987 [0.915,0.995] 0/5 | 0.948 [0.935,1.029] 4/5 | 0.974 [0.956,1.076] 3/5 | — | — | — | 0.984 [0.967,1.063] 3/5 |
| sync 4×4096B replace latency | 1.010 [0.928,1.051] 3/5 | 0.925 [0.880,0.986] 5/5 | 0.959 [0.823,1.032] 4/5 | 0.959 [0.899,1.079] 3/5 | 0.916 [0.853,1.087] 3/5 | — | 0.971 [0.882,1.023] 4/5 |
| sync 4×64B replace latency | 1.075 [0.858,1.229] 4/5 | 0.995 [0.957,1.082] 4/5 | 0.966 [0.955,1.066] 4/5 | 0.954 [0.709,1.171] 4/5 | 0.819 [0.462,1.225] 3/5 | — | 0.981 [0.949,1.047] 4/5 |
| memory 4×64B get latency | 0.996 [0.983,1.003] 2/5 | 1.029 [0.996,1.043] 2/5 | 1.002 [0.993,1.019] 2/5 | 1.003 [0.982,1.017] 1/5 | 1.008 [0.976,1.030] 1/5 | 0.998 [0.974,1.229] 3/5 | 1.000 [0.998,1.022] 3/5 |
| memory 4×64B replace throughput | 1.001 [0.920,1.054] 3/5 | 0.991 [0.975,1.042] 3/5 | 1.007 [0.958,1.040] 2/5 | — | — | — | 1.006 [0.958,1.039] 2/5 |

Paired ratios are new/control. Lower is favorable except throughput. Initialization, complete oracle, cross-reopen verification, and process shutdown are all charged in lifecycle CPU. The common old seed creation is outside each process’s lifecycle, and its individual copy and reload are included. A separate control verifies identical frame bytes and actual successful sync/write counts.
