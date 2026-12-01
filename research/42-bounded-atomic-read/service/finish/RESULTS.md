# Service results

Cells with two values give baseline / candidate. CPU includes time spent in the server process in user and kernel mode. Timing ratios are medians of within-round candidate/baseline ratios. Each raw record retains both wall and client CPU time.

## Memory

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 442 / 504 | 1.395 | 1133.4 / 1045.8 | 0.865 | 36.1 / 42.6 | 77.7 / 81.4 | 286.2 / 230.0 |
| exists1 | 534 / 557 | 1.045 | 973.9 / 972.3 | 0.986 | 40.1 / 40.6 | 83.3 / 76.9 | 251.3 / 256.1 |
| two | 550 / 540 | 1.001 | 971.4 / 980.0 | 1.000 | 38.2 / 37.7 | 88.5 / 74.6 | 273.2 / 321.7 |
| eight | 1419 / 1111 | 0.813 | 527.4 / 617.6 | 1.227 | 40.3 / 39.2 | 82.4 / 90.4 | 241.6 / 269.1 |
| sixty_three | 13444 / 10141 | 0.738 | 65.7 / 88.7 | 1.417 | 59.5 / 56.9 | 115.3 / 93.4 | 321.5 / 250.1 |
| same_x63 | 1548 / 1429 | 0.897 | 465.3 / 491.9 | 1.063 | 37.2 / 36.2 | 71.7 / 67.2 | 225.4 / 189.4 |
| eight_x63 | 2974 / 3114 | 1.035 | 271.7 / 262.1 | 1.002 | 48.2 / 34.5 | 112.5 / 67.2 | 434.9 / 213.6 |
| all_arities | 7684 / 4534 | 0.579 | 110.2 / 195.6 | 1.823 | 49.0 / 45.3 | 86.3 / 84.5 | 254.8 / 251.0 |

Allocator counts come from separate runs with the glibc interposer. Reallocation counts add one call and the full requested new size. Free counts omit null pointers. Byte totals measure requested bytes and can include multiple requests for the same block.

| Request | Alloc/realloc calls per command | Requested bytes per command | Non-null free calls per command |
|---|---:|---:|---:|
| get1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| exists1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| two | 5.00 / 0.00 | 88.00 / 0.00 | 5.00 / 0.00 |
| eight | 11.00 / 0.00 | 352.00 / 0.00 | 11.00 / 0.00 |
| sixty_three | 66.00 / 0.00 | 2772.00 / 0.00 | 66.00 / 0.00 |
| same_x63 | 2.00 / 0.00 | 1512.00 / 0.00 | 2.00 / 0.00 |
| eight_x63 | 11.00 / 0.00 | 1672.00 / 0.00 | 11.00 / 0.00 |
| all_arities | 35.50 / 0.00 | 1430.00 / 0.00 | 35.50 / 0.00 |

| Server sample | RSS KiB | PSS KiB | Executable mapping RSS KiB | Executable mapping PSS KiB |
|---|---:|---:|---:|---:|
| get_only_memory | 1812.0 / 1346.0 | 1180.5 / 718.0 | 818.0 / 386.0 | 818.0 / 386.0 |
| final_memory | 2420.0 / 1414.0 | 1788.0 / 783.0 | 1332.0 / 416.0 | 1332.0 / 416.0 |

## Sync

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 474 / 476 | 1.010 | 1128.4 / 1106.6 | 0.966 | 31.0 / 35.3 | 60.0 / 79.7 | 161.6 / 239.7 |
| exists1 | 513 / 542 | 1.058 | 1070.4 / 997.5 | 0.946 | 34.6 / 30.1 | 69.6 / 66.7 | 204.5 / 199.9 |
| two | 678 / 610 | 0.918 | 874.8 / 984.5 | 1.151 | 41.4 / 31.2 | 82.2 / 55.1 | 287.4 / 140.6 |
| eight | 1145 / 902 | 0.889 | 609.3 / 717.2 | 1.103 | 38.1 / 37.7 | 84.0 / 87.9 | 229.3 / 259.8 |
| sixty_three | 14074 / 10537 | 0.777 | 66.3 / 84.3 | 1.245 | 59.8 / 52.2 | 112.5 / 79.0 | 316.9 / 235.9 |
| same_x63 | 1607 / 1258 | 0.846 | 458.5 / 533.8 | 1.047 | 35.7 / 33.2 | 70.0 / 61.1 | 230.1 / 172.0 |
| eight_x63 | 3195 / 3027 | 0.918 | 265.8 / 270.0 | 1.016 | 37.3 / 42.9 | 76.9 / 79.8 | 256.6 / 225.0 |
| all_arities | 6334 / 4319 | 0.675 | 135.5 / 198.4 | 1.521 | 45.7 / 46.1 | 81.7 / 82.2 | 250.7 / 259.7 |

Allocator counts come from separate runs with the glibc interposer. Reallocation counts add one call and the full requested new size. Free counts omit null pointers. Byte totals measure requested bytes and can include multiple requests for the same block.

| Request | Alloc/realloc calls per command | Requested bytes per command | Non-null free calls per command |
|---|---:|---:|---:|
| get1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| exists1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| two | 5.00 / 0.00 | 88.00 / 0.00 | 5.00 / 0.00 |
| eight | 11.00 / 0.00 | 352.00 / 0.00 | 11.00 / 0.00 |
| sixty_three | 66.00 / 0.00 | 2772.00 / 0.00 | 66.00 / 0.00 |
| same_x63 | 2.00 / 0.00 | 1512.00 / 0.00 | 2.00 / 0.00 |
| eight_x63 | 11.00 / 0.00 | 1672.00 / 0.00 | 11.00 / 0.00 |
| all_arities | 35.50 / 0.00 | 1430.00 / 0.00 | 35.50 / 0.00 |

| Server sample | RSS KiB | PSS KiB | Executable mapping RSS KiB | Executable mapping PSS KiB |
|---|---:|---:|---:|---:|
| get_only_memory | 2052.0 / 1374.0 | 1422.0 / 742.0 | 1080.0 / 404.0 | 1080.0 / 403.0 |
| final_memory | 2286.0 / 1410.0 | 1655.5 / 781.0 | 1204.0 / 404.0 | 1204.0 / 403.0 |

