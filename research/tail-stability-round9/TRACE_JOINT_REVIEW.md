# Independent U9 joint trace audit

All 15 complete diagnostic traces passed schedule, identity, count, previous-finish linkage and exact per-request decomposition checks. The audit covers **2,475,000 rows: 2,250,000 measured calls and 225,000 warmup calls**. No failed or unfavorable performance row was dropped.

The nine CPU-trace runs and six timestamp-only controls have matching workload conditions and the same frozen parent ELF as their untraced native/noop counterparts. These are separate temporal cohorts, not simultaneous paired measurements.

## All mode results

Response values below are receipt HDR values. Exact trace ranks are separately preserved. CPU is the calling-thread cohort measure; raw-process qualification flags and warmup backlog remain in runs.csv.

| Engine | Mode | Repeat | Response P99 (ms) | P99.9 (ms) | API P99 (us) | Cohort CPU (us/call) |
| --- | --- | --- | --- | --- | --- | --- |
| noop | untraced | 0 | 0.307711 | 3.887103 | 1.032 | 13.907 |
| nazo | untraced | 0 | 0.328191 | 3.883007 | 44.767 | 15.408 |
| kevy | untraced | 0 | 0.163839 | 7.688191 | 2.535 | 12.975 |
| nazo | untraced | 1 | 0.146431 | 10.125311 | 1.702 | 12.152 |
| kevy | untraced | 1 | 0.221695 | 6.901759 | 13.111 | 13.059 |
| noop | untraced | 1 | 0.118399 | 2.957311 | 0.711 | 11.393 |
| kevy | untraced | 2 | 0.131967 | 8.056831 | 2.253 | 12.406 |
| noop | untraced | 2 | 0.113471 | 2.392063 | 0.711 | 10.877 |
| nazo | untraced | 2 | 0.129087 | 4.616191 | 1.723 | 11.831 |
| noop | CPU trace | 0 | 0.131199 | 8.273919 | 0.781 | 12.579 |
| nazo | CPU trace | 0 | 0.130367 | 3.991551 | 1.933 | 13.386 |
| kevy | CPU trace | 0 | 0.129343 | 5.894143 | 1.913 | 12.605 |
| nazo | CPU trace | 1 | 0.151807 | 3.385343 | 1.643 | 13.166 |
| kevy | CPU trace | 1 | 0.164223 | 4.874239 | 26.687 | 13.737 |
| noop | CPU trace | 1 | 0.141183 | 6.148095 | 0.771 | 12.587 |
| kevy | CPU trace | 2 | 0.133247 | 5.238783 | 2.123 | 12.780 |
| noop | CPU trace | 2 | 0.121535 | 3.942399 | 0.761 | 12.407 |
| nazo | CPU trace | 2 | 0.137215 | 2.830335 | 1.982 | 13.774 |
| noop | timestamp trace | 0 | 0.124159 | 4.403199 | 0.801 | 12.079 |
| nazo | timestamp trace | 0 | 0.162559 | 5.070847 | 1.993 | 13.017 |
| nazo | timestamp trace | 1 | 0.133631 | 2.865151 | 1.712 | 12.312 |
| noop | timestamp trace | 1 | 0.107775 | 3.467263 | 0.741 | 11.288 |
| noop | timestamp trace | 2 | 0.107455 | 3.981311 | 0.731 | 11.222 |
| nazo | timestamp trace | 2 | 0.239231 | 4.788223 | 2.133 | 13.601 |

The original U8 0.372–44.204 ms P99 range did not recur in the new untraced Nazo cohort. This is a new F8/time/environment cohort and cannot establish the cause of those old outliers. Current untraced P99.9 still varies and does not establish stable dominance over Kevy.

## Joint contributions within each run's P99 response tail

Each percentage is the sum of that component divided by the sum of response times over the SAME requests whose response is at least the exact P99, including ties. The five columns sum to 100%. These are neither differences of percentiles nor mutually independent causal effects. Inherited backlog is a propagated consequence.

| Run | Inherited FIFO | Before wait | Wait return | Admission | API service |
| --- | --- | --- | --- | --- | --- |
| u9-trace-noop-r0 | 89.337% | 0.380% | 9.874% | 0.154% | 0.255% |
| u9-trace-nazo-r0 | 84.218% | 0.616% | 12.751% | 0.167% | 2.248% |
| u9-trace-kevy-r0 | 86.862% | 0.314% | 12.244% | 0.269% | 0.311% |
| u9-trace-nazo-r1 | 79.739% | 0.776% | 18.564% | 0.166% | 0.755% |
| u9-trace-kevy-r1 | 83.768% | 1.258% | 10.928% | 0.224% | 3.822% |
| u9-trace-noop-r1 | 86.940% | 1.101% | 10.991% | 0.192% | 0.777% |
| u9-trace-kevy-r2 | 85.064% | 0.407% | 12.289% | 0.155% | 2.085% |
| u9-trace-noop-r2 | 83.096% | 1.462% | 14.357% | 0.474% | 0.612% |
| u9-trace-nazo-r2 | 78.294% | 0.979% | 18.880% | 0.408% | 1.439% |
| u9-trace-control-noop-r0 | 84.251% | 0.246% | 15.136% | 0.066% | 0.300% |
| u9-trace-control-nazo-r0 | 83.803% | 0.908% | 13.540% | 0.006% | 1.743% |
| u9-trace-control-nazo-r1 | 82.647% | 0.645% | 15.486% | 0.002% | 1.221% |
| u9-trace-control-noop-r1 | 83.970% | 0.225% | 15.408% | 0.010% | 0.387% |
| u9-trace-control-noop-r2 | 85.125% | 0.256% | 14.289% | 0.010% | 0.320% |
| u9-trace-control-nazo-r2 | 83.593% | 0.761% | 14.928% | 0.010% | 0.708% |

For both Nazo trace modes, most slow-request latency is inherited FIFO delay, followed by new wait-return lateness. The timestamp-only control preserves this pattern without thread-CPU probes. Noop also exhibits long wait-return events, so engine work is unnecessary for those observed events. This does not make every non-executing interval a scheduler-only event or prove an explanation for U8.

## Concrete timestamp-only timeline

Nazo timestamp-only r1, one lane; all values in microseconds. The predecessor is retained even if it is outside the selected tail. The first late call has no inherited backlog: it becomes late while in the pacer. Subsequent requests inherit its completion delay. Ordinary mixed20 invokes no transaction, checkpoint, maintenance or WAL.

| Job | Worker | Arrival | Before wait | Wait return | API start | API finish | Inherited | New wait delay | Service |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 21187 | 3 | 1412466.666 | 1412315.638 | 1412539.603 | 1412539.623 | 1412586.954 | 0.000 | 72.937 | 47.331 |
| 21191 | 3 | 1412733.333 | 1412587.305 | 1428293.166 | 1428293.186 | 1428310.121 | 0.000 | 15559.833 | 16.935 |
| 21195 | 3 | 1413000.000 | 1428311.023 | 1428311.103 | 1428311.123 | 1428312.215 | 15310.121 | 0.080 | 1.092 |
| 21199 | 3 | 1413266.666 | 1428312.555 | 1428312.625 | 1428312.645 | 1428313.517 | 15045.549 | 0.070 | 0.872 |

## CPU probes and non-executing API bounds

| Run | Max API wall (us) | Max lower bound on non-executing API time (us) |
| --- | --- | --- |
| u9-trace-noop-r0 | 215.754 | 0.000 |
| u9-trace-nazo-r0 | 1530.926 | 218.470 |
| u9-trace-kevy-r0 | 571.560 | 0.000 |
| u9-trace-nazo-r1 | 2054.296 | 0.000 |
| u9-trace-kevy-r1 | 2206.037 | 1717.134 |
| u9-trace-noop-r1 | 4075.385 | 4012.705 |
| u9-trace-kevy-r2 | 1965.654 | 43.002 |
| u9-trace-noop-r2 | 1001.412 | 25.959 |
| u9-trace-nazo-r2 | 1901.153 | 0.000 |

The maximum API wall time and maximum lower bound may come from different requests. The bound subtracts the enclosing CPU-clock delta conservatively and includes bracket-width and resolution uncertainty; individual source rows retain the joint values. A zero lower bound does not establish zero descheduling. Non-executing time can include locks, I/O or scheduling and is not a cache-coherence measurement.

| Engine | Repeat | CPU trace / timestamp CPU | CPU trace / timestamp response P99 |
| --- | --- | --- | --- |
| noop | 0 | 1.0414 | 1.0567 |
| noop | 1 | 1.1151 | 1.3100 |
| noop | 2 | 1.1056 | 1.1310 |
| nazo | 0 | 1.0283 | 0.8020 |
| nazo | 1 | 1.0693 | 1.1360 |
| nazo | 2 | 1.0127 | 0.5736 |

CPU tracing adds real work and the observed CPU ratios are greater than one in these six comparisons. Response-tail ratios move in both directions. Time-varying host conditions remain a confounder; no isolated probe-cost estimate or engine speedup follows. Neither traced mode qualifies a performance improvement.

## Compact reproducible evidence

Every exact P99-tail request is retained: **22,515 selected records**, **33,841 with immediate predecessors**, 1,626,526 compressed bytes across 15 deterministic gzip files. Manifests bind each original full CSV SHA, exact threshold, omitted count/max, retained hashes and whole-run population.

`analyze_trace.py --verify-tail <run-directory>` independently recomputes tail attribution and response P99/P99.9 from compact evidence. Full-population P95 and component distributions require the original full CSV; excluded-count/max completeness is a full-audit assertion and cannot be proved from the retained subset. Retained evidence does not convert a diagnostic run into performance evidence.

No production change is justified by these memory-only traces. Checkpoint I/O exclusion and transaction coordination remain separately controlled questions.
