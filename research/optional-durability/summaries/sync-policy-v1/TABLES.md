# Explicit synchronization-policy follow-up

Planned 60; valid 60; base checks 1980; policy checks 37663; failures 0.

OnBarrier has no automatic sync in ordinary accepted/Write windows. Its owned queue bounds A−W; durable lag A−D is separately reported and can grow without bound absent an explicit fence. Final explicit drain is included in drained rates and CPU. These are the same confirmation level within each cell, with a deliberately different later retention policy; they do not replace strict Sync.

## Throughput pass

All cells retain prescribed rounds. Values below are medians; aggregates.json and paired-summary.json preserve minima/maxima and qualification counts.

| Confirmation / callers / B | Policy | n | Accepted/s | Drained/s | CPU ns/accepted | Drained CPU ns | Drain ms | Reject % | RSS/PSS MiB | End A−D | Max A−W | CPU qualified |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| async / 4 / 64 | each-batch | 3 | 651,369.9 | 650,446.8 | 4,857.0 | 4,858.6 | 2.302 | 79.77 | 6.63/5.97 | 3,973 | 4,096 | 3/3 |
| async / 4 / 64 | on-barrier | 3 | 987,652.5 | 954,487.8 | 3,450.5 | 3,459.0 | 69.883 | 65.46 | 6.71/6.06 | 1,986,414 | 4,096 | 3/3 |
| write / 1 / 64 | each-batch | 3 | 2,297.0 | 2,296.8 | 52,629.3 | 52,631.9 | 0.740 | 0.00 | 2.88/2.22 | 1 | 1 | 3/3 |
| write / 1 / 64 | on-barrier | 3 | 56,113.0 | 55,956.8 | 14,470.5 | 14,487.6 | 6.538 | 0.00 | 2.87/2.21 | 112,320 | 1 | 3/3 |
| write / 1 / 4096 | each-batch | 3 | 2,132.7 | 2,132.4 | 85,056.5 | 85,059.4 | 0.335 | 0.00 | 3.23/2.57 | 1 | 1 | 3/3 |
| write / 1 / 4096 | on-barrier | 3 | 31,857.3 | 30,574.7 | 29,984.4 | 30,323.4 | 84.357 | 0.00 | 3.17/2.51 | 64,064 | 1 | 3/3 |
| write / 4 / 64 | each-batch | 3 | 7,969.3 | 7,967.2 | 28,971.6 | 28,975.0 | 0.519 | 0.00 | 5.51/4.85 | 1 | 4 | 3/3 |
| write / 4 / 64 | on-barrier | 3 | 148,275.9 | 147,273.9 | 9,774.0 | 9,791.8 | 16.636 | 0.00 | 5.52/4.86 | 298,560 | 4 | 3/3 |
| write / 4 / 4096 | each-batch | 3 | 6,993.7 | 6,992.1 | 51,531.5 | 51,534.5 | 0.450 | 0.00 | 5.70/5.04 | 1 | 4 | 3/3 |
| write / 4 / 4096 | on-barrier | 3 | 58,030.9 | 53,996.3 | 33,094.8 | 33,418.3 | 150.270 | 0.00 | 5.73/5.07 | 116,416 | 4 | 3/3 |

## Independent full API latency pass

Microseconds. P99.9 is null below 100,000 accepted writes per observation; qualified rounds / available rounds are shown. Async still has fail-fast accepted-only population.

| Confirmation / callers / B | Policy | n | P95 | P99 | P99.9 |
|---|---|---:|---:|---:|---:|
| async / 4 / 64 | each-batch | 3 | 1.642 | 12.695 | 59.455 (3/3) |
| async / 4 / 64 | on-barrier | 3 | 2.935 | 21.167 | 104.383 (3/3) |
| write / 1 / 64 | each-batch | 3 | 642.047 | 1,027.583 | — (0/3) |
| write / 1 / 64 | on-barrier | 3 | 26.863 | 60.319 | 190.463 (2/3) |
| write / 1 / 4096 | each-batch | 3 | 670.207 | 1,065.983 | — (0/3) |
| write / 1 / 4096 | on-barrier | 3 | 51.775 | 97.791 | — (0/3) |
| write / 4 / 64 | each-batch | 3 | 717.823 | 1,166.335 | — (0/3) |
| write / 4 / 64 | on-barrier | 3 | 47.455 | 87.039 | 238.591 (3/3) |
| write / 4 / 4096 | each-batch | 3 | 873.983 | 1,573.887 | — (0/3) |
| write / 4 / 4096 | on-barrier | 3 | 109.759 | 173.951 | 432.895 (3/3) |

Status sampling never requested a barrier inside a performance window. A flat reported D means no durable acknowledgement was established by the engine; it does not reveal whether the OS happened to flush bytes. The reported unsynchronized window is not an individual ACK-to-sync latency or a physical power-loss bound.
