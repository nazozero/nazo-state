# Scalar pair public panel

The 50 fresh four-worker processes used the prior public configuration and exact final-counter oracle. Every workload and pass has five baseline/candidate pairs. The baseline was rebuilt in the same absolute source and target directory and reproduced its complete previous ELF byte-for-byte. Each pair shares a seed and runs adjacently under the common timing lock. The order reverses in odd rounds. Official references were measured in the preceding 256-shard panel; they share this identical baseline executable. Their results appear in the parent PUBLIC.md.

| Engine | M tx/s | CPU ns/tx | Peak RSS MiB | Peak PSS MiB | P95 µs | P99 µs | P99.9 µs | Min samples/run |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| af3f425 | 12.121 | 299.858 | 26.660 | 25.976 | 0.531 | 0.711 | 4.959 | 47,511,808 |
| Scalar pair | 14.839 | 243.554 | 26.660 | 25.976 | 0.541 | 0.731 | 10.727 | 41,422,528 |

Ratios use same-round candidate / baseline. The cross-panel rerun column separately compares the same unmodified baseline ELF from two different times at matching seeds (scalar-panel baseline / first-panel baseline). Each entry shows the median and full range across five ratios. This describes host, process, and workload realization variability; there was no counter attribution for its mechanism.

| Workload and pass | Metric | Candidate / baseline, median [range] | Candidate higher / 5 | Same ELF across panels, median [range] |
|---|---|---:|---:|---:|
| tx2 throughput | ops_s | 1.236 [1.025–1.269] | 5 | 0.929 [0.716–1.318] |
| tx2 throughput | cpu_ns_op | 0.812 [0.784–0.978] | 0 | 1.073 [0.759–1.398] |
| tx2 latency | p95_ns | 1.038 [0.927–1.200] | 4 | 1.000 [0.834–1.170] |
| tx2 latency | p99_ns | 1.042 [0.933–1.196] | 4 | 1.015 [0.846–1.174] |
| tx2 latency | p999_ns | 1.105 [0.454–4.438] | 3 | 1.247 [0.436–5.758] |
| read throughput | ops_s | 0.959 [0.679–1.167] | 2 | 0.976 [0.777–1.381] |
| read throughput | cpu_ns_op | 1.045 [0.857–1.469] | 3 | 1.025 [0.724–1.284] |
| changing_write throughput | ops_s | 0.951 [0.874–1.295] | 2 | 0.877 [0.751–1.075] |
| changing_write throughput | cpu_ns_op | 1.069 [0.788–1.137] | 3 | 1.132 [0.927–1.319] |
| mixed50 throughput | ops_s | 1.175 [1.021–1.225] | 5 | 0.771 [0.592–0.975] |
| mixed50 throughput | cpu_ns_op | 0.856 [0.822–0.990] | 0 | 1.287 [1.021–1.659] |

In the fully timed tx2 pass, candidate / baseline throughput was 0.997× (range 0.861–1.063; two of five higher) and CPU/op was 0.999× (0.942–1.174). The independently executed passes include instrumentation and distinct process conditions. Their difference cannot identify the isolated cost of clock reads.

All 50 post-run oracles passed with 0 measured errors. All ten latency populations had at least 100,000 observations. Throughput, CPU and memory in the first table use the untimed pass; latency percentiles use the fully timed pass. Memory is a sampled peak for the whole process.

To repeat the 50 independent process runs, use the parent build-public.sh with the baseline and scalar checkouts, then pass --paired-only to run-public.py. No Redis or Valkey process is launched in this mode. The executables supplied via --redis/--valkey are hashed and queried for version to identify the common external references. Run summarize-public.py on the result directory.
