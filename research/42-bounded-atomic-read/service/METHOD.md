# Loopback service experiment

The two inputs are separately compiled default release binaries. The JSON environment record fixes their SHA-256 digests. The service harness is the repository's unchanged `research/75-service/server_harness.py`. Build inputs, flags and toolchain are in the parent report.

From the project root, with `P` set to this report's service measurement directory, `B` and `C` set to absolute executable paths, and `OUT` set to a new writable directory, run the following commands.

```sh
mkdir -p "$OUT"
gcc -Wall -Wextra -Werror -O2 -fPIC -shared "$P/alloc.c" -o "$OUT/alloc.so"
python3 "$P/service.py" --base "$B" --candidate "$C" --harness research/75-service --server-core 5 --client-core 6 --rounds 4 --out "$OUT/timed.jsonl"
python3 "$P/service.py" --base "$B" --candidate "$C" --harness research/75-service --server-core 5 --client-core 6 --rounds 2 --alloc "$OUT/alloc.so" --out "$OUT/alloc.jsonl"
python3 "$P/summarize.py" "$OUT/timed.jsonl" "$OUT/alloc.jsonl" > "$OUT/RESULTS.md"
python3 "$P/pmu.py" > "$OUT/pmu.jsonl"
```

Each round starts one new process per backend and arm. Baseline/candidate order reverses every round and across Memory/Sync. Each service processes the same seeded 128-key address space (64 present), 62 pre-encoded templates per request shape, and no timed writes. Sync seeds a new temporary directory before the measured reads. Four-byte keys include both hits and misses. The usual randomized store hashing stays enabled and can change real shard occupancy across processes. Different-arity tests rotate across rounds, with the full 2..63 arity panel last for the resident-code observation. The first process sample follows the startup PING, seeding and individual GETs, before any EXISTS. The last sample follows all arities. Each arm uses a distinct executable inode.

Per case and per process, depth 32 warms the parser and allocator using at least 62 commands. It then measures 12,288 individually timed closed-loop requests and a separate fixed-work batch of 32,768 commands at depth 32. Every reply is checked byte-for-byte. Raw rows contain process CPU time for both endpoints, elapsed time, counts, per-run RTT quantiles and /proc/smaps observations. Quantiles use nearest rank; the P99.9 estimate has approximately 12 observations in the upper tail of each serial run. End-to-end serial RTT includes send, loopback transport, server work, reply reception, and client verification. At depth 32, completion of the previous batch controls release of the next, and throughput includes the cost of draining all replies. The timing panel contains 5,767,168 verified measured requests, excluding warmup, setup and allocator diagnostics.

Each allocation panel repeats in a separate service process with a Linux/glibc interposer. The workload and warmup precede the measurement boundary and no outside code shares the process. Exact totals subtract the counters before the first send from those after verification of the final reply. Counts cover exposed malloc, calloc, realloc, aligned allocation and non-null free symbols, including unrelated service allocation during that interval. The separate process avoids charging instrumentation to CPU or RTT. RSS/PSS use smaps_rollup and a separate sum of file mappings with execute permission whose pathname equals /proc/PID/exe. File mapping residency can reflect kernel fault-around and page layout, and it cannot identify retired instructions. Linux perf_event_open for hardware cycles, instructions and L1 instruction-cache read misses returned ENOENT in this guest. Physical CPU exclusivity is unverified. No instruction-cache hit-rate or device behavior can be inferred from these panels.

For the final input pair the low-arity replication increases the timed depth-32 work from 32,768 to 262,144 requests per case. Six fresh process pairs per backend rotate GET(1), EXISTS(1), EXISTS(2) and EXISTS(8). The table reports the median of paired per-round ratios; the raw results retain every numerator and denominator.

```sh
python3 "$P/small_panel.py" --base "$B" --candidate "$C" --harness research/75-service --server-core 5 --client-core 6 --rounds 6 --ops 262144 --out "$OUT/long-small.jsonl"
```

```sh
python3 "$P/summarize_small.py" "$OUT/long-small.jsonl" > "$OUT/LONG-SMALL.md"
```

The independent Sync diagnostic records the callers of 65,536-byte glibc reallocations. It captures Linux return addresses and resolves each executable offset with addr2line. Timing and counting panels remain separate. In the v3 diagnostic a matching reallocation was captured during warmup; the two earlier counter-only events contain no program counters.

```sh
gcc -Wall -Wextra -Werror -O2 -fPIC -shared "$P/alloc_trace.c" -ldl -o "$OUT/alloc_trace.so"
python3 "$P/trace_case.py" --binary "$C" --harness research/75-service --trace-so "$OUT/alloc_trace.so" --out "$OUT/alloc-trace.txt"
```

The service with the restored single-logical-key path also has fresh six-pair depth-32 processes for 63 repeated copies of a key. The controls use the same 50% hit/miss templates, both backends and 262,144 verified commands per case. To reproduce it, add `--same-only` to the long-panel command and use `"$OUT/long-same.jsonl"` for the output. Pass this file to summarize_small.py to regenerate LONG-SAME.md.
