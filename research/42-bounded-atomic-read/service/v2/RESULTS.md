# Service results

Cells with two values give baseline / candidate. CPU includes time spent in the server process in user and kernel mode. Timing ratios are medians of within-round candidate/baseline ratios. Each raw record retains both wall and client CPU time.

## Memory

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 367 / 475 | 1.324 | 1237.1 / 1100.5 | 0.918 | 36.5 / 30.8 | 82.9 / 75.6 | 343.8 / 214.3 |
| exists1 | 459 / 475 | 1.057 | 1111.5 / 1015.5 | 0.933 | 34.9 / 30.8 | 69.5 / 74.6 | 248.8 / 224.1 |
| two | 560 / 642 | 1.210 | 1048.1 / 913.9 | 0.909 | 35.1 / 45.3 | 70.3 / 90.1 | 219.2 / 264.5 |
| eight | 1160 / 898 | 0.759 | 580.1 / 759.1 | 1.234 | 46.1 / 30.6 | 98.7 / 67.8 | 277.7 / 199.8 |
| sixty_three | 12665 / 9240 | 0.715 | 72.8 / 98.1 | 1.353 | 61.8 / 53.9 | 118.2 / 94.2 | 343.9 / 269.3 |
| same_x63 | 1279 / 1259 | 0.935 | 552.0 / 579.5 | 1.121 | 32.2 / 36.1 | 72.3 / 73.9 | 245.8 / 216.8 |
| eight_x63 | 2704 / 2489 | 0.941 | 299.8 / 319.5 | 1.098 | 41.3 / 34.2 | 88.4 / 72.5 | 304.7 / 208.6 |
| all_arities | 7077 / 4478 | 0.605 | 119.3 / 184.8 | 1.596 | 51.2 / 44.2 | 95.3 / 87.9 | 287.6 / 297.1 |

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
| get_only_memory | 1800.0 / 1398.0 | 1169.5 / 767.5 | 820.0 / 416.0 | 820.0 / 415.0 |
| final_memory | 2404.0 / 1430.0 | 1776.0 / 799.5 | 1332.0 / 416.0 | 1332.0 / 415.0 |

## Sync

Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.

| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| get1 | 505 / 520 | 1.113 | 1172.3 / 952.9 | 0.795 | 33.6 / 36.0 | 74.8 / 79.8 | 250.4 / 259.0 |
| exists1 | 480 / 507 | 1.057 | 1131.2 / 1049.3 | 0.929 | 37.2 / 41.3 | 80.6 / 89.2 | 248.1 / 283.1 |
| two | 475 / 678 | 1.427 | 1138.0 / 865.2 | 0.745 | 36.6 / 39.1 | 80.3 / 83.8 | 230.5 / 267.0 |
| eight | 976 / 768 | 0.775 | 661.6 / 780.6 | 1.187 | 37.8 / 39.3 | 86.3 / 89.5 | 231.7 / 379.7 |
| sixty_three | 14282 / 10868 | 0.761 | 65.0 / 83.7 | 1.288 | 54.5 / 58.2 | 90.9 / 107.7 | 258.8 / 451.3 |
| same_x63 | 1521 / 1369 | 0.887 | 435.2 / 543.7 | 1.246 | 49.3 / 33.3 | 94.1 / 80.6 | 280.5 / 239.9 |
| eight_x63 | 2755 / 2202 | 0.815 | 298.6 / 354.8 | 1.301 | 47.2 / 32.0 | 92.6 / 73.0 | 258.6 / 221.4 |
| all_arities | 7335 / 3766 | 0.513 | 119.6 / 225.5 | 1.865 | 47.9 / 41.6 | 92.3 / 93.3 | 298.2 / 231.7 |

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
| get_only_memory | 2166.0 / 1348.0 | 1537.5 / 722.5 | 1192.0 / 390.0 | 1192.0 / 390.0 |
| final_memory | 2402.0 / 1424.0 | 1773.0 / 796.0 | 1332.0 / 418.0 | 1332.0 / 417.0 |

