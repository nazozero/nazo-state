# Round82 results

Same ELF per site, Rust1.100.0, release thin LTO/codegen-units1; no per-command service clocks. Three rotated orders, fixed finite request trace. CPU is time actually consumed, not wall time spent blocked. All service threads share one guest CPU. No cache/PMU or exclusive-core inference.

## Ownership / channel / wake monolith

200,000 roundtrips per process; same CPU affinity as the service, all thread CPU counted. Actual Connection moves include its Vec metadata, not copying the 16KiB input allocation. No engine or TCP work executes within this measured loop; these are **not engine op/s or additive service cost percentages**.

| Path | Payload | Bytes | CPU ns/roundtrip median [range] | Wall ns/roundtrip median | Voluntary switches/roundtrip | Full process CPU ns/roundtrip |
|---|---|---:|---:|---:|---:|---:|
| move | token | 8 | 0.36 [0.35, 0.37] | 0.33 | 0.000 | 4.26 |
| move | connection | 168 | 14.57 [14.36, 20.31] | 14.55 | 0.000 | 18.66 |
| channel | token | 8 | 35.07 [34.95, 36.41] | 35.03 | 0.000 | 39.34 |
| channel | connection | 168 | 124.57 [123.39, 129.13] | 124.68 | 0.000 | 129.06 |
| thread | token | 8 | 2917.12 [2796.67, 3095.42] | 2917.25 | 2.000 | 2921.72 |
| thread | connection | 168 | 2902.77 [2871.21, 3107.39] | 2902.69 | 2.000 | 2909.30 |
| event | token | 8 | 3148.03 [3096.57, 3448.82] | 3148.22 | 1.857 | 3153.51 |
| event | connection | 168 | 3266.77 [3243.01, 3412.11] | 3266.95 | 1.851 | 3273.32 |

move: local ownership roundtrip. channel: same-thread bounded send/receive twice. thread: two capacity-one channels, blocking completion. event: same thread transfer plus eventfd/epoll completion. Event and thread change notification mechanisms; their difference is not an isolated fdatasync or kernel primitive measurement.

## A: read packetization, no concurrent writes

Each process offers 120,000 GETs at 5,000/s for 24s, FIFO capacity128. Burst1: one request/200us; burst64:64 requests/12.8ms. This changes arrival granularity between panels; **within** a panel all modes use the same trace. Actual replies are observed, never delayed to manufacture a win. For mixed panels only, writer:40/s, one outstanding command; late generation and refusals are reported. All replies/value/order checks pass.

| Burst / mode | Completed GET range / client-refused sum | Total op/s | Server / total CPU us/op | Cores | Server / total RSS KiB | Server / total PSS KiB | TCP P95 / P99 / P99.9 ms | Full total CPU us/op |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 inline | 120000–120000 / 0 | 4935.3 | 5.997 / 23.900 | 0.0296 | 2792 / 52368 | 1099 / 41678 | 0.010 / 0.049 / 1.228 | 23.990 |
| 1 lane | 120000–120000 / 0 | 4935.9 | 6.012 / 24.201 | 0.0297 | 2880 / 52004 | 1155 / 41425 | 0.011 / 0.055 / 0.947 | 24.289 |
| 64 inline | 120000–120000 / 0 | 4947.5 | 0.867 / 4.369 | 0.0043 | 3860 / 51452 | 2171 / 40723 | 0.244 / 0.387 / 4.529 | 4.450 |
| 64 lane | 120000–120000 / 0 | 4947.6 | 0.548 / 4.111 | 0.0027 | 4072 / 51716 | 2331 / 40883 | 0.121 / 0.342 / 3.595 | 4.193 |

| Burst / paired comparison | Server CPU ratio; wins | Total CPU ratio; wins | TCP P99.9 ratio; wins |
|---|---:|---:|---:|
| 1 lane/inline | 0.996 [0.992, 1.003]; 2/3 | 1.013 [0.996, 1.021]; 1/3 | 0.718 [0.359, 5.209]; 2/3 |
| 64 lane/inline | 0.756 [0.562, 1.212]; 2/3 | 0.941 [0.925, 0.955]; 3/3 | 0.794 [0.759, 1.482]; 2/3 |

Ratios above include only pairs where **both** completed every offered request; excluded processes remain in the median/range/raw tables and do not disappear. Wins are against baseline direction. These three small rounds are a bounded acceptance screen, not statistical universal dominance.

| Burst / mode | Generator P95/P99/P99.9 ms | Schedule-to-response P95/P99/P99.9 ms | Client send / receive calls | Peak pending | Sampled peak server TCP queued rx / tx bytes |
|---|---:|---:|---:|---:|---:|
| 1 inline | 0.064 / 1.368 / 6.025 | 0.075 / 1.567 / 6.195 | 120000 / 117281 | 72 | 0 / 71 |
| 1 lane | 0.064 / 1.059 / 6.386 | 0.074 / 1.355 / 6.570 | 120000 / 117522 | 96 | 0 / 71 |
| 64 inline | 0.080 / 0.917 / 4.097 | 0.331 / 1.607 / 5.325 | 1875 / 1875 | 128 | 0 / 4544 |
| 64 lane | 0.075 / 0.098 / 2.475 | 0.190 / 0.394 / 3.680 | 1875 / 1874 | 128 | 0 / 4544 |

Full lifecycle CPU includes directory/process creation, setup, validation, teardown and all child CPU plus parent CPU, excluding subsequent JSON serialization/hashing; TIME_WAIT duration is not counted as CPU. RSS/PSS includes generator/writer and sampler; kernel queued payload is separate, not complete socket memory. End-to-end includes generator delay; no quantile subtraction is used to infer engine time. Writer latency has 960 samples/run: P99.9 is unqualified and explicitly null in raw results.

## B: fixed GET arrival trace + 960 scheduled real Sync INCR

Each process offers 120,000 GETs at 5,000/s for 24s, FIFO capacity128. Burst1: one request/200us; burst64:64 requests/12.8ms. This changes arrival granularity between panels; **within** a panel all modes use the same trace. Actual replies are observed, never delayed to manufacture a win. For mixed panels only, writer:40/s, one outstanding command; late generation and refusals are reported. All replies/value/order checks pass.

| Burst / mode | Completed GET range / client-refused sum | Total op/s | Server / total CPU us/op | Cores | Server / total RSS KiB | Server / total PSS KiB | TCP P95 / P99 / P99.9 ms | Full total CPU us/op |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 inline | 120000–120000 / 0 | 4974.8 | 5.784 / 24.334 | 0.0288 | 2908 / 97028 | 1146 / 65048 | 0.358 / 1.702 / 7.473 | 24.407 |
| 1 lane | 120000–120000 / 0 | 4974.3 | 5.364 / 24.198 | 0.0267 | 2900 / 97044 | 1170 / 65324 | 0.013 / 0.151 / 4.631 | 24.267 |
| 1 quiet | 119986–120000 / 14 | 4974.7 | 5.335 / 24.495 | 0.0265 | 2900 / 96992 | 1190 / 65419 | 0.014 / 0.150 / 4.074 | 24.569 |
| 64 inline | 118528–120000 / 1472 | 4986.1 | 0.801 / 6.010 | 0.0040 | 4020 / 94980 | 2330 / 51929 | 0.510 / 2.851 / 12.834 | 6.076 |
| 64 lane | 120000–120000 / 0 | 4986.4 | 0.819 / 5.738 | 0.0041 | 4024 / 94984 | 2278 / 51957 | 0.061 / 0.223 / 8.828 | 5.817 |
| 64 quiet | 120000–120000 / 0 | 4986.4 | 0.870 / 6.129 | 0.0043 | 3980 / 94940 | 2286 / 51957 | 0.059 / 0.214 / 8.980 | 6.196 |

| Burst / paired comparison | Server CPU ratio; wins | Total CPU ratio; wins | TCP P99.9 ratio; wins |
|---|---:|---:|---:|
| 1 lane/inline | 0.915 [0.904, 0.976]; 3/3 | 1.005 [0.982, 1.024]; 1/3 | 0.620 [0.414, 1.007]; 2/3 |
| 1 quiet/lane | 1.014 [0.995, 1.034]; 1/2 | 1.019 [1.012, 1.026]; 0/2 | 1.169 [0.837, 1.501]; 1/2 |
| 64 lane/inline | 1.025 [1.022, 1.029]; 0/2 | 0.973 [0.928, 1.017]; 1/2 | 0.735 [0.688, 0.782]; 2/2 |
| 64 quiet/lane | 1.073 [1.004, 1.111]; 0/3 | 1.044 [1.026, 1.101]; 0/3 | 1.150 [0.211, 1.251]; 1/3 |

Ratios above include only pairs where **both** completed every offered request; excluded processes remain in the median/range/raw tables and do not disappear. Wins are against baseline direction. These three small rounds are a bounded acceptance screen, not statistical universal dominance.

| Burst / mode | Generator P95/P99/P99.9 ms | Schedule-to-response P95/P99/P99.9 ms | Client send / receive calls | Peak pending | Sampled peak server TCP queued rx / tx bytes |
|---|---:|---:|---:|---:|---:|
| 1 inline | 0.087 / 6.354 / 12.556 | 1.129 / 6.848 / 12.771 | 120000 / 108536 | 106 | 0 / 1355 |
| 1 lane | 0.095 / 6.299 / 12.089 | 0.192 / 6.624 / 12.571 | 120000 / 114369 | 107 | 0 / 77 |
| 1 quiet | 0.115 / 6.291 / 12.794 | 0.214 / 6.543 / 12.976 | 120000 / 114265 | 128 | 0 / 1355 |
| 64 inline | 0.093 / 3.054 / 12.429 | 0.936 / 7.395 / 19.906 | 1875 / 1875 | 128 | 0 / 4550 |
| 64 lane | 0.090 / 3.022 / 10.598 | 0.167 / 3.745 / 13.233 | 1875 / 1875 | 128 | 0 / 4550 |
| 64 quiet | 0.094 / 1.945 / 12.259 | 0.182 / 2.860 / 14.762 | 1875 / 1874 | 128 | 0 / 4550 |

Full lifecycle CPU includes directory/process creation, setup, validation, teardown and all child CPU plus parent CPU, excluding subsequent JSON serialization/hashing; TIME_WAIT duration is not counted as CPU. RSS/PSS includes generator/writer and sampler; kernel queued payload is separate, not complete socket memory. End-to-end includes generator delay; no quantile subtraction is used to infer engine time. Writer latency has 960 samples/run: P99.9 is unqualified and explicitly null in raw results.

## Separate software-count controls

25,024 GETs +200 Sync INCR per process; same rotated modes/arrival bursts, three rounds. Interposer performs real syscalls, no mocked synchronization. Counter window excludes initial setup and final verification. Counts are not normal performance results.

| Burst / mode | Sync calls | eventfd read / write | epoll_wait | recv / send | Voluntary switches | Refused sum |
|---|---:|---:|---:|---:|---:|
| 1 inline | 200 | 0 / 0 | 23729 | 23718 / 23716 | 23967 | 0 |
| 1 lane | 200 | 305 / 305 | 25436 | 25126 / 25124 | 26185 | 0 |
| 1 quiet | 200 | 218 / 218 | 25303 | 25081 / 25079 | 26083 | 0 |
| 64 inline | 200 | 0 / 0 | 784 | 593 / 591 | 1399 | 0 |
| 64 lane | 200 | 304 / 304 | 1077 | 593 / 591 | 2003 | 0 |
| 64 quiet | 200 | 304 / 304 | 1083 | 593 / 591 | 2026 | 0 |

quiet uses the same one-command lane and capacity-one mailboxes. Its only change is arming sleep/rechecking completion and suppressing an unnecessary eventfd write when reactor already runs. It never delays an ACK or pre-admits a suffix. It does not remove the mpsc work wake or the need to regain Connection ownership.

