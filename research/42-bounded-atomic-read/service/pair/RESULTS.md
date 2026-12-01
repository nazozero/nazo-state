# Service results

Cells with two values give baseline / candidate. CPU includes time spent in the server process in user and kernel mode. Timing ratios are medians of within-round candidate/baseline ratios. Each raw record retains both wall and client CPU time.

## Memory

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 427 / 413 | 1.047 | 1185.7 / 1141.4 | 0.947 | 54.2 / 36.0 | 94.6 / 81.5 | 380.7 / 609.4 |
| exists1 | 485 / 510 | 1.049 | 1064.5 / 1052.9 | 0.996 | 48.2 / 37.0 | 103.9 / 82.5 | 367.3 / 261.6 |
| two | 624 / 561 | 0.924 | 973.3 / 996.2 | 1.025 | 39.9 / 34.2 | 94.1 / 78.7 | 293.4 / 335.6 |
| eight | 1268 / 1031 | 0.868 | 578.4 / 699.8 | 1.132 | 38.9 / 38.0 | 73.0 / 64.4 | 220.4 / 208.4 |
| sixty_three | 13889 / 10655 | 0.788 | 65.4 / 77.4 | 1.223 | 57.1 / 58.8 | 107.5 / 107.5 | 267.9 / 300.6 |
| same_x63 | 1514 / 1495 | 1.030 | 474.5 / 497.0 | 1.044 | 43.7 / 39.2 | 104.0 / 85.2 | 321.1 / 308.9 |
| eight_x63 | 3188 / 2183 | 0.707 | 264.4 / 355.9 | 1.338 | 36.7 / 34.3 | 65.8 / 67.8 | 211.4 / 200.2 |
| all_arities | 7031 / 4516 | 0.592 | 122.7 / 183.4 | 1.589 | 55.0 / 41.1 | 104.3 / 74.4 | 365.7 / 210.7 |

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
| get_only_memory | 1780.0 / 1376.0 | 1152.0 / 749.0 | 814.0 / 404.0 | 814.0 / 403.0 |
| final_memory | 2300.0 / 1424.0 | 1672.0 / 793.5 | 1248.0 / 416.0 | 1248.0 / 416.0 |

## Sync

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 501 / 478 | 1.010 | 1033.4 / 1056.4 | 0.961 | 39.6 / 39.8 | 92.2 / 77.6 | 324.6 / 256.8 |
| exists1 | 517 / 554 | 1.105 | 1057.1 / 991.7 | 0.860 | 40.3 / 38.5 | 82.4 / 77.8 | 310.5 / 262.9 |
| two | 730 / 591 | 0.855 | 819.1 / 906.0 | 1.039 | 44.3 / 48.2 | 81.1 / 94.4 | 306.5 / 669.3 |
| eight | 1370 / 1151 | 0.853 | 526.5 / 622.2 | 1.157 | 41.9 / 38.9 | 74.9 / 72.1 | 189.8 / 292.2 |
| sixty_three | 14370 / 10482 | 0.730 | 65.1 / 87.3 | 1.333 | 57.7 / 52.5 | 98.8 / 96.7 | 744.3 / 265.8 |
| same_x63 | 1482 / 1841 | 1.322 | 452.8 / 414.3 | 0.833 | 40.0 / 44.2 | 80.1 / 96.4 | 274.0 / 293.3 |
| eight_x63 | 2957 / 2803 | 0.986 | 278.0 / 291.9 | 1.028 | 45.5 / 48.3 | 97.6 / 108.6 | 264.7 / 402.3 |
| all_arities | 7814 / 4633 | 0.615 | 112.2 / 185.7 | 1.599 | 58.1 / 52.7 | 116.1 / 104.1 | 304.0 / 293.9 |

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
| get_only_memory | 2070.0 / 1348.0 | 1442.0 / 717.5 | 1088.0 / 386.0 | 1088.0 / 386.0 |
| final_memory | 2304.0 / 1410.0 | 1680.5 / 778.5 | 1204.0 / 406.0 | 1204.0 / 406.0 |

