# Redis and Valkey deployed request measurements

Each fresh standalone server accepted only a loopback TCP connection. Server 8.12.0 and 9.2.1 version strings, ELF hashes and exact launch arguments are in every receipt. The Python 3.12 producer, FIFO worker and memory sampler used guest CPU 7; the server used guest CPU 8. No pipeline was used in measured traffic. Preparation and post-test full validation use pipelining. Save/AOF are disabled for the in-memory measurements. Server active expiration, MAXMEMORY settings, allocator, lazy free and default event-loop settings were left at each binary's defaults. Replica, persistence and cross-key transaction measurements appear separately in #64/#71. These measurements cover one client connection per deployment, including Python, kernel and server.

## Expiry waves under a mixed workload

Every 15 s measurement offers precisely 120,000 absolute arrivals. A prebuilt seeded operation stream allocates 20% of requests to a TTL cohort, 65% to live-key reads and 15% to overwriting live values. Of the live-key operations 90% choose among eight hot keys, the rest among 128. All initial values and every write are 64 B. Each 5 s phase uses a fresh set of 8,192 TTL keys. Synchronized keys have one common PEXPIREAT deadline per phase; staggered keys span 1,000 ms about the same center. No-expiry is the complete live-control shape. The two seeds preserve matching access patterns across cases. For seed A Redis ran synchronized then staggered, Valkey the reverse. Seed B reverses those orders. Runs within each invocation share the server process; all phases start from FLUSHALL SYNC followed by full prefill. The second seed gets a new private process. Clusters, tenants, multi-connection contention and network path differences are outside this one-connection label.

For cold GETs, client wall-clock bounds classify replies strictly before or after the absolute deadline. Calls whose interval intersects its 1 ms bucket accept either adjacent legal outcome and count separately. Every hot GET checks the complete latest value in FIFO order. Full end-state verification checks every one of 24,704 keys. For each expiring run the server's counter increased by exactly 24,576 and its pre-audit DBSIZE was 128. This establishes logical expiry and pre-audit server dictionary occupancy for these cases. It does not divide deletion into active/passive counts or establish allocator page release.

| Deployment | Profile | RTT P99.9 at seed A/B (ms) | Scheduled-completion P99.9 at seed A/B (ms) | Server elapsed expiry-cycle counter at seed A/B (ms) |
|---|---|---:|---:|---:|
| Redis 8.12.0 | synchronized | 1.364 / 4.135 | 191.267 / 405.399 | 106 / 47 |
| Redis 8.12.0 | staggered | 1.018 / 3.957 | 121.181 / 232.044 | 111 / 63 |
| Redis 8.12.0 | no expiry | 0.772 / — | 61.664 / — | 0 / — |
| Valkey 9.2.1 | synchronized | 0.835 / 3.404 | 19.723 / 218.910 | 25 / 23 |
| Valkey 9.2.1 | staggered | 0.654 / 3.793 | 33.965 / 124.974 | 46 / 24 |
| Valkey 9.2.1 | no expiry | 0.706 / — | 52.209 / — | 0 / — |

Valkey's RTT P99.9 ordering reverses between the two seeds, which also ran at different times. Redis saw larger synchronized RTT P99.9 on both runs. Per-deployment timing variation, queueing, loader CPU and process scheduling remain in the measurements. INFO's expire_cycle_cpu_milliseconds is accumulated elapsed cycle time in the reviewed versions. Its change cannot identify contiguous service pauses or attribute a given RTT to an expiration cycle. Delays in no-expiry controls and per-second debt demonstrate scope for variation without expiry. There are eight timed TTL cases with three expiry waves per case (24 actual expiration waves), two permanent controls with three phases per case, and 247,040 full post-run key checks. Long-run deployment stability stays open.

## Open-load measurements

The producer's schedule is independent of completion. Plans are precomputed to remove key and command generation from the deadline path. Producer admission time is read immediately before SimpleQueue.put. FIFO dispatch includes publication and the consumer's scheduling delay. RTT brackets sendall/read of the complete reply, including Python response decoding. Scheduled completion runs from absolute due to validated RESP frame receipt; the subsequent model comparison is performed before the next dequeue and counted in whole-process CPU. The producer, API and completion clocks share CLOCK_MONOTONIC. Each receipt persists the individual run's exact stage quantiles, one-second summaries, CPU counters, sampled process memory, phase-onset counts and selected event timestamps. Full per-request traces are transient and are not available for post-hoc arbitrary regrouping. The samples supply actual boundary backlog and final drain. Every memory sample combines both processes' smaps_rollup; process memory includes the Python operation plan and timestamp array. Different offered loads change the size of this measurement client. Report server memory separately. Absolute terminal key validation, prefill, summary sorting and process teardown are outside the request window.

Total CPU covers all admitted requests through drain, measured via client process CPU time and server clock ticks. Snapshot made after warmup PING and prefill drained, before releasing measured work. We also require no more than 1 ms lateness at the planned start to qualify CPU under #73. Three of ten expiry-panel snapshots missed that second condition; counters remain visible with the qualification flag in resp_results.csv. A delayed first admission is retained in the latency and backlog records. Quantiles use nearest rank from individual observations; only aggregate populations of at least 100,000 report P99.9. One-second windows retain count, P95/P99 and worst value. First crossings of 50 µs identify a phase in local FIFO order. No scheduler tracing or direct server pause probes were enabled.

The curve uses the identical operation mix, 24,704 permanently live keys, 9 s of arrivals per point and the same seed. Each point is a fresh process. Scope the curve to this specific Linux sandbox, Python caller, TCP path, single caller, observed rates and CPU affinity. A single passing point cannot certify a sustainable SLO; an overloaded point includes post-cutoff drain. Both CPU and PSS/RSS cover client and server, with server-only values available to separate workload-driver memory. Rate, deadline completion, debt, effective throughput, post-cutoff drain, resource counts and stage P95/P99/P99.9 appear as individual columns in resp_curve.csv.

| Server | Offered/s | Completed at cutoff (%) | Cutoff debt | Drain ms | RTT P99 ms | FIFO P99 ms | Scheduled P99 ms | Joint CPU µs/op | Joint peak RSS/PSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Redis | 2000 | 100.0 | 0 | 0 | 0.4425 | 7.0881 | 12.9169 | 99.34 | 32.02 / 28.63 |
| Redis | 8000 | 99.9986 | 1 | 0.002 | 0.1678 | 3.7668 | 4.2979 | 52.77 | 53.67 / 50.26 |
| Redis | 16000 | 99.9993 | 1 | 0.928 | 0.1556 | 118.6459 | 121.6802 | unqualified | 82.37 / 80.42 |
| Redis | 32000 | 67.6503 | 93167 | 3769.868 | 0.1881 | 3725.2419 | 3725.3356 | 40.362 | 140.47 / 136.05 |
| Valkey | 2000 | 99.9944 | 1 | 0.444 | 0.4191 | 31.3529 | 31.9207 | unqualified | 30.85 / 28.88 |
| Valkey | 8000 | 99.9986 | 1 | 0.019 | 0.358 | 1087.4915 | 1089.1062 | 69.921 | 52.68 / 49.23 |
| Valkey | 16000 | 99.9986 | 2 | 0.194 | 0.1365 | 106.5301 | 108.4366 | unqualified | 80.88 / 77.48 |
| Valkey | 32000 | 73.9566 | 75005 | 2399.195 | 0.1289 | 2415.0969 | 2415.1884 | 39.406 | 138.2 / 134.81 |

Each curve point fully drained and passed all 24,704 end-state key checks. The 32k/s points delivered 67.65% Redis and 73.96% Valkey by cutoff while API RTT P99 remained below 0.2 ms. For both, FIFO delay grew to seconds. Intermediate points vary enough that a stable single queueing knee is not identified by this one pass.

## Reproduction

Use the source revisions named in ENGINE_PATHS.md and the binary release string/ELF hash included in each JSON. From this directory, set REDIS_BIN and VALKEY_BIN to the complete executable paths and run `sh run_resp.sh`. Set CLIENT_CORE and SERVER_CORE to available isolated guest CPU IDs as needed. To audit the preserved results independently, run `python3 summarize_resp.py`. No Python extension modules are required.
