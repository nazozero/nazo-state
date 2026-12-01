# Service results

Cells with two values give baseline / candidate. CPU includes time spent in the server process in user and kernel mode. Timing ratios are medians of within-round candidate/baseline ratios. Each raw record retains both wall and client CPU time.

## Memory

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 440 / 508 | 1.269 | 1256.9 / 951.5 | 0.713 | 35.8 / 41.4 | 75.9 / 83.7 | 271.6 / 284.0 |
| exists1 | 407 / 488 | 1.142 | 1122.9 / 1056.1 | 0.971 | 42.0 / 39.2 | 86.8 / 77.2 | 445.6 / 249.6 |
| two | 570 / 718 | 1.146 | 986.9 / 809.9 | 0.884 | 37.5 / 38.6 | 73.4 / 67.9 | 274.6 / 229.1 |
| eight | 1156 / 1093 | 0.946 | 615.3 / 620.9 | 1.031 | 39.5 / 38.7 | 81.7 / 73.8 | 315.2 / 283.3 |
| sixty_three | 13427 / 10152 | 0.814 | 63.6 / 88.0 | 1.248 | 57.6 / 53.5 | 90.8 / 84.8 | 244.0 / 258.7 |
| same_x63 | 1236 / 1503 | 1.068 | 482.2 / 464.1 | 0.964 | 44.3 / 44.1 | 81.4 / 108.5 | 553.3 / 338.2 |
| eight_x63 | 2751 / 2884 | 1.075 | 279.3 / 273.9 | 0.968 | 49.1 / 39.7 | 85.2 / 78.9 | 246.2 / 335.5 |
| all_arities | 5976 / 4187 | 0.634 | 144.6 / 183.5 | 1.482 | 49.8 / 46.7 | 79.9 / 82.0 | 291.7 / 330.9 |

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
| get_only_memory | 1766.0 / 1394.0 | 1138.0 / 757.0 | 820.0 / 408.0 | 820.0 / 407.0 |
| final_memory | 2284.0 / 1430.0 | 1649.0 / 795.0 | 1246.0 / 412.0 | 1246.0 / 412.0 |

## Sync

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 482 / 444 | 1.014 | 1131.2 / 1076.6 | 0.948 | 36.1 / 38.9 | 76.6 / 88.9 | 276.0 / 303.0 |
| exists1 | 478 / 484 | 1.000 | 1226.6 / 1129.4 | 0.943 | 39.9 / 41.2 | 85.5 / 90.6 | 319.6 / 360.5 |
| two | 669 / 676 | 0.960 | 875.8 / 861.1 | 0.972 | 41.6 / 47.1 | 82.4 / 95.4 | 391.7 / 319.2 |
| eight | 1416 / 821 | 0.586 | 514.1 / 793.7 | 1.532 | 38.8 / 38.4 | 76.7 / 82.6 | 296.8 / 318.3 |
| sixty_three | 14331 / 9697 | 0.689 | 65.2 / 93.6 | 1.388 | 63.2 / 55.8 | 108.1 / 104.7 | 513.6 / 547.2 |
| same_x63 | 1646 / 1509 | 0.900 | 448.7 / 483.3 | 1.083 | 35.6 / 35.9 | 76.1 / 79.9 | 256.5 / 432.4 |
| eight_x63 | 3061 / 2850 | 0.887 | 271.5 / 286.7 | 1.092 | 38.7 / 38.1 | 76.5 / 74.2 | 237.0 / 330.5 |
| all_arities | 7281 / 4381 | 0.602 | 118.1 / 195.0 | 1.675 | 51.4 / 43.2 | 96.0 / 76.3 | 324.8 / 302.4 |

Allocator counts come from separate runs with the glibc interposer. Reallocation counts add one call and the full requested new size. Free counts omit null pointers. Byte totals measure requested bytes and can include multiple requests for the same block.

| Request | Alloc/realloc calls per command | Requested bytes per command | Non-null free calls per command |
|---|---:|---:|---:|
| get1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| exists1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| two | 5.00 / 0.00 | 88.00 / 0.00 | 5.00 / 0.00 |
| eight | 11.00 / 0.00 | 352.00 / 0.00 | 11.00 / 0.00 |
| sixty_three | 66.00 / 0.00 | 2772.00 / 16.52 | 66.00 / 0.00 |
| same_x63 | 2.00 / 0.00 | 1512.00 / 0.00 | 2.00 / 0.00 |
| eight_x63 | 11.00 / 0.00 | 1672.00 / 0.00 | 11.00 / 0.00 |
| all_arities | 35.50 / 0.00 | 1430.00 / 0.00 | 35.50 / 0.00 |

Nonzero counts in candidate diagnostic windows (exact totals before per-command rounding):

- Round 1 sixty_three, 3968 commands: realloc=1, requested_bytes=65536.
- Round 2 sixty_three, 3968 commands: realloc=1, requested_bytes=65536.

| Server sample | RSS KiB | PSS KiB | Executable mapping RSS KiB | Executable mapping PSS KiB |
|---|---:|---:|---:|---:|
| get_only_memory | 2154.0 / 1342.0 | 1525.5 / 712.0 | 1172.0 / 390.0 | 1172.0 / 390.0 |
| final_memory | 2294.0 / 1392.0 | 1663.0 / 763.5 | 1204.0 / 392.0 | 1204.0 / 392.0 |

