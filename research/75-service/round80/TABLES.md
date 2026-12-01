# Round 80 results

All performance rows are corrected/old single-executor service deployments. The invalid grouped-journal control is excluded from performance ranking. Pipeline64 response latency starts at the common send of each batch and ends when that response is decoded; it includes ordering, storage, queueing, TCP and the client. CPU includes user and system execution. Client CPU includes per-response clocks and 20 ms RSS/PSS sampling; no engine latency or lock-wait attribution is inferred. Peak RSS/PSS values are sampled separately and cannot be added as simultaneous peaks.

| Site / operation / arm | kops/s median [range] | server/client/total CPU µs/op | server cores | server RSS/PSS MiB | client RSS/PSS MiB | TCP P95/P99/P99.9 ms | errors |
|---|---:|---:|---:|---:|---:|---:|---:|
| a/same/baseline | 0.64 [0.64–0.66] | 38.24/21.68/59.43 | 0.025 | 3.41/1.71 | 24.64/15.90 | 101.145/120.614/176.328 | 0 |
| a/same/fixed | 0.65 [0.63–0.67] | 37.93/21.83/59.76 | 0.025 | 3.48/1.89 | 24.64/15.90 | 100.756/123.705/169.627 | 0 |
| b/independent/baseline | 0.75 [0.75–0.78] | 32.52/24.17/56.72 | 0.024 | 3.45/1.82 | 24.95/15.93 | 85.412/120.033/209.367 | 0 |
| b/independent/fixed | 0.77 [0.76–0.79] | 32.84/23.87/56.71 | 0.025 | 3.61/1.91 | 24.55/15.66 | 83.266/112.209/141.588 | 0 |

Paired ratios are fixed/baseline, paired by repetition before aggregation. Three rounds give a bounded regression check, not a claim of general superiority. Each site has a different operation, so do not pool sites or claim cross-environment performance replication. CPU and latency costs do not subtract into components.

| Site / metric | fixed/baseline median [range] | lower in rounds |
|---|---:|---:|
| a/throughput | 0.992 [0.978–1.054] | 2/3 |
| a/server_cpu_ns_op | 0.989 [0.857–1.005] | 2/3 |
| a/total_cpu_ns_op | 1.006 [0.885–1.011] | 1/3 |
| a/p999 | 0.968 [0.896–1.022] | 2/3 |
| b/throughput | 1.010 [0.987–1.056] | 1/3 |
| b/server_cpu_ns_op | 1.015 [0.992–1.017] | 1/3 |
| b/total_cpu_ns_op | 1.016 [0.964–1.029] | 1/3 |
| b/p999 | 0.655 [0.562–0.990] | 3/3 |

Both arms and both cases performed 1024 actual fdatasync calls for 1024 commands in their diagnostic counting runs. No sync-count claim is inferred from throughput. P99.9 uses 100,352 responses per measured process. Per-response timing has not been independently ablated here; performance comparisons apply to this same instrumented client. No uninstrumented peak is claimed.

## Physical correctness controls

- Site a: 24 original-frame controls, 6 real-service EIO+SIGKILL/reopen checks, 3 TTL-crossing checks. All expected counterexamples and baseline assertions reproduced.
- Site b: 24 original-frame controls, 6 real-service EIO+SIGKILL/reopen checks, 3 TTL-crossing checks. All expected counterexamples and baseline assertions reproduced.
- Corrected baseline, 3 controls held before the real fdatasync with 4 write connections and 32 cold reads: 0/32 cold reads completed before release in every round. This confirms the synchronous reactor boundary; it does not claim scheduler or cache causation. All requests complete correctly after release. The inherited round78 pool saturation counterexample remains valid.

Backpressure, limits, connection order, failure closure and recovery were retained. No new buffering, worker pool or default batching interface was introduced. Bounded-input/output and 10-second slow-client behavior inherit round77/78 and U evidence; no new long-duration/whole-matrix qualification is claimed.
