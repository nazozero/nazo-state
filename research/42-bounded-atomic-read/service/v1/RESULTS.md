# Service results

Cells with two values give baseline / candidate. CPU includes time spent in the server process in user and kernel mode. Timing ratios are medians of within-round candidate/baseline ratios. Each raw record retains both wall and client CPU time.

## Memory

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 453 / 416 | 0.884 | 1121.5 / 1244.4 | 1.159 | 33.7 / 32.8 | 77.2 / 78.9 | 222.8 / 221.0 |
| exists1 | 409 / 368 | 1.031 | 1166.6 / 1365.2 | 1.092 | 36.5 / 35.4 | 79.0 / 88.0 | 213.2 / 226.8 |
| two | 580 / 642 | 1.277 | 981.8 / 971.2 | 0.875 | 41.0 / 35.8 | 94.3 / 84.4 | 264.7 / 281.9 |
| eight | 1012 / 977 | 0.838 | 688.1 / 684.2 | 1.088 | 36.3 / 38.4 | 81.9 / 83.3 | 239.7 / 225.7 |
| sixty_three | 12601 / 4518 | 0.360 | 71.0 / 171.5 | 2.667 | 54.9 / 46.6 | 111.5 / 89.9 | 350.3 / 230.4 |
| same_x63 | 1518 / 1047 | 0.691 | 442.1 / 643.6 | 1.438 | 41.9 / 31.7 | 75.6 / 72.1 | 1258.1 / 226.8 |
| eight_x63 | 2708 / 3104 | 1.219 | 305.3 / 268.1 | 0.843 | 38.8 / 33.6 | 86.9 / 72.1 | 254.7 / 214.0 |
| all_arities | 6598 / 2493 | 0.394 | 131.2 / 314.6 | 2.302 | 47.1 / 49.5 | 93.3 / 103.5 | 387.9 / 392.7 |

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
| get_only_memory | 1772.0 / 1370.0 | 1144.0 / 745.5 | 808.0 / 404.0 | 808.0 / 404.0 |
| final_memory | 2392.0 / 1418.0 | 1765.5 / 791.0 | 1332.0 / 420.0 | 1332.0 / 420.0 |

## Sync

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 391 / 480 | 1.240 | 1222.8 / 1007.4 | 0.801 | 39.7 / 40.2 | 98.8 / 96.8 | 278.9 / 372.9 |
| exists1 | 507 / 408 | 0.844 | 1050.0 / 1169.5 | 1.105 | 35.9 / 49.6 | 78.9 / 108.7 | 213.6 / 764.7 |
| two | 574 / 596 | 1.030 | 1055.7 / 943.5 | 0.931 | 42.0 / 37.9 | 100.2 / 77.4 | 333.8 / 268.0 |
| eight | 1093 / 1020 | 1.031 | 672.1 / 677.9 | 0.871 | 35.5 / 35.7 | 74.8 / 77.1 | 254.9 / 454.4 |
| sixty_three | 13872 / 4233 | 0.301 | 67.0 / 202.5 | 2.937 | 54.3 / 52.5 | 75.3 / 109.3 | 205.3 / 889.1 |
| same_x63 | 1724 / 1514 | 0.850 | 426.2 / 455.1 | 1.076 | 34.5 / 57.0 | 74.5 / 121.2 | 263.7 / 394.1 |
| eight_x63 | 2822 / 3479 | 1.309 | 295.6 / 225.6 | 0.828 | 42.3 / 43.0 | 95.4 / 85.3 | 237.6 / 310.6 |
| all_arities | 5970 / 2695 | 0.448 | 142.2 / 311.6 | 2.191 | 49.6 / 45.8 | 101.8 / 92.7 | 329.0 / 386.9 |

Allocator counts come from separate runs with the glibc interposer. Reallocation counts add one call and the full requested new size. Free counts omit null pointers. Byte totals measure requested bytes and can include multiple requests for the same block.

| Request | Alloc/realloc calls per command | Requested bytes per command | Non-null free calls per command |
|---|---:|---:|---:|
| get1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| exists1 | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |
| two | 5.00 / 0.00 | 88.00 / 0.00 | 5.00 / 0.00 |
| eight | 11.00 / 0.00 | 352.00 / 0.00 | 11.00 / 0.00 |
| sixty_three | 66.00 / 0.00 | 2780.26 / 0.00 | 66.00 / 0.00 |
| same_x63 | 2.00 / 0.00 | 1512.00 / 0.00 | 2.00 / 0.00 |
| eight_x63 | 11.00 / 0.00 | 1672.00 / 0.00 | 11.00 / 0.00 |
| all_arities | 35.50 / 0.00 | 1430.00 / 0.00 | 35.50 / 0.00 |

| Server sample | RSS KiB | PSS KiB | Executable mapping RSS KiB | Executable mapping PSS KiB |
|---|---:|---:|---:|---:|
| get_only_memory | 2056.0 / 1346.0 | 1433.0 / 722.0 | 1066.0 / 386.0 | 1066.0 / 386.0 |
| final_memory | 2306.0 / 1440.0 | 1683.0 / 817.0 | 1204.0 / 420.0 | 1204.0 / 420.0 |

