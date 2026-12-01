# Public API panel

Both drivers use the production acceptance harness, compiled from the same absolute source directory into the same target directory, sequentially, with Rust 1.100.0 and the locked release profile (thin LTO, one codegen unit). The two binaries differ in the local engine, its manifest, and resulting lockfiles. Their final link layouts may differ. `public-build.json` pins source and ELFs. For a fresh rebuild, enable the pinned toolchain, populate Cargo’s cache for offline builds, then run

```sh
bash research/42-guard-storage/build-public.sh /src/af3f425 /src/candidate /new/work
python3 research/42-guard-storage/run-public.py --base /new/work/elf/base \
  --candidate /new/work/elf/candidate --redis /bin/redis-server --valkey /bin/valkey-server \
  --out /new/compact-results --raw /new/raw-results
python3 research/42-guard-storage/summarize-public.py /new/compact-results
```

The runner executes 80 independent processes including prepopulation, warm-up and final-value checks. Each of five rounds uses a common seed within matching cases. Serial comparison blocks take the shared timing lock. Four workers share CPUs 0–3. Hardware exclusivity and CPU quota are unknown. Each process has a fresh hasher and address space. Hash topology, relative symbol layout, background scheduling, and process start can still change timings. Raw HDR/logs live in scratch, with one SHA-256 per raw JSON; the small retained JSONL contains exact per-process measurements.

The target transaction adds 1 to one integer and subtracts 1 from its neighbour among 65,536 keys. The 64-byte payload setting applies to the ordinary byte workloads. All 65,536 final counters must satisfy the net-delta oracle. The in-process comparison with official Kevy Embedded 7.0.0 uses its public `atomic_all_shards` at 256 shards. Redis 8.12.0 and Valkey 9.2.1 use an atomic Lua script via `EVALSHA` over loopback TCP with pipeline one. Transactions are successful/prevalidated, all engines in memory mode. This panel cannot establish arbitrary failure or durability equivalence, or storage-only costs of a server transport. The official one-shard Kevy fast path is outside this fixed 256-shard panel.

The ordinary read borrows the stored value. Changing writes alternate payload versions; mixed50 repeatedly writes version one. These controls exercise public entry points without running the modified transaction path. Their changes are a sensitivity check for binary-wide timing variation. No direct allocator effect can be attributed to them from this panel alone.

Throughput passes (2 s) do not time individual requests. Latency passes (5 s) use aggregate closed-loop client wall latency and check the minimum 100,000 samples in each process separately. Peak RSS and PSS are sampled (client plus managed server when applicable). CPU/op includes both client and managed server, and charges server CPU at /proc tick resolution. The summary reports per-metric medians across five processes and takes candidate/other ratios within round before aggregating those ratios.

## Interference correction

A component build and short allocator diagnostics overlapped early processes in the original schedule. Their timestamps and the prespecified conservative cutoff are in `public-interference.json`. The rerun retains the common seeds, order, durations and all arms within each covered block. `public/rows.jsonl` keeps all 80 first executions. `replacement/rows.jsonl` records the 34 replacements. The final panel uses 46 original executions after the cutoff and 34 re-executions. Recompute those aggregates with

```sh
python3 research/42-guard-storage/summarize-public.py research/42-guard-storage/public \
  --replacement research/42-guard-storage/replacement
```

To reproduce the correction pass itself, supply each complete block named in `public-interference.json` via a separate `--only` argument to `run-public.py`, using a new output and raw directory. A fresh cold-to-hot schedule on another host can repeat the original fixed matrix directly. The correction concerns this host’s known external activity only.
## Five-round results

The table gives per-engine medians. The first four metrics use the untimed pass. The three latency columns use the separately timed pass. Each latency process qualified its own tail.

| Engine | M tx/s | CPU ns/tx | Peak RSS MiB | Peak PSS MiB | P95 µs | P99 µs | P99.9 µs | Min samples per latency run |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| af3f425 | 13.051 | 286.209 | 26.609 | 25.931 | 0.491 | 0.661 | 2.695 | 43,962,368 |
| Inline guard candidate | 12.189 | 291.127 | 26.664 | 25.985 | 0.520 | 0.701 | 11.823 | 40,906,880 |
| Kevy Embedded 7.0.0 | 0.174 | 7231.660 | 29.723 | 29.044 | 57.087 | 103.295 | 547.327 | 817,472 |
| Redis 8.12.0 | 0.071 | 20626.484 | 32.371 | 30.752 | 81.663 | 137.343 | 604.671 | 362,048 |
| Valkey 9.2.1 | 0.067 | 21725.512 | 30.797 | 29.200 | 87.551 | 141.055 | 509.439 | 336,704 |

Ratios below are candidate / baseline within each paired round. The range spans all five ratios, and each median is taken after pairing.

| Workload and pass | Metric | Median ratio | Range | Candidate higher / 5 |
|---|---|---:|---:|---:|
| tx2 throughput | ops_s | 0.930 | 0.730–1.293 | 2 |
| tx2 throughput | cpu_ns_op | 1.017 | 0.775–1.376 | 3 |
| tx2 latency | p95_ns | 1.059 | 1.000–1.083 | 4 |
| tx2 latency | p99_ns | 1.077 | 1.013–1.111 | 5 |
| tx2 latency | p999_ns | 2.240 | 0.792–4.387 | 4 |
| read throughput | ops_s | 1.151 | 1.008–1.280 | 5 |
| read throughput | cpu_ns_op | 0.869 | 0.779–0.992 | 0 |
| changing_write throughput | ops_s | 0.939 | 0.856–1.110 | 2 |
| changing_write throughput | cpu_ns_op | 1.046 | 0.908–1.164 | 3 |
| mixed50 throughput | ops_s | 0.883 | 0.857–1.050 | 2 |
| mixed50 throughput | cpu_ns_op | 1.136 | 0.962–1.175 | 3 |

The final 80 eligible executions completed with 0 measured errors and passed every post-run oracle. Each tx2 execution checked all 65,536 final counters. Individual worker histograms are outside these aggregate comparisons.
