# External deployment and synchronous-ack diagnostics

This finite plan reuses the existing `nazo-state-bench` unchanged. It measures
Nazo, Kevy Embedded 7.0.0, Valkey 9.2.1 and Redis 8.12.0. Redis uses the existing
RESP adapter's `--engine valkey --valkey-server REDIS_PATH`; wrapper `reference`
fields identify it as Redis. The unmodified raw report still names the adapter
`valkey`; that field must not be used as the product identity.

The default plan has 108 serial fresh processes: memory read/write/mixed50,
1/4 workers, four engines, three rounds (72); memory pipeline 32 read/write,
4 workers, two servers, three rounds (12); synchronous durable write,
1/4 workers, four engines, three rounds (24). Memory measures 2 seconds after
0.25 second warmup, durable 1 second after 0.1 second warmup. Memory uses 65,536
keys; durable uses 256 to avoid benchmarking a large serial fsync setup.
All use 16-byte keys and 64-byte values. The existing maintenance setting is
100ms, which maps server `hz` to its ordinary 10Hz; these non-TTL workloads
start no embedded maintenance loop. Each repetition gets a distinct fixed
seed, shared across implementations, and a deterministic shuffled configuration
order. Every run has a new dedicated directory. Completed slow/failed runs are
never automatically repeated or replaced. A failure stops this campaign and
preserves all earlier rows and the failing child's stdout/stderr.

## What this actually measures

Every measured operation is latency-sampled (`--sample-every 1`). Throughput
therefore includes per-operation timing and histogram work; it is not an
uninstrumented throughput pass. Latency is closed-loop service duration, not a
fixed-arrival SLO. Pipeline samples cover an entire 32-request batch, while its
throughput denominator is completed requests. Batch percentiles are never
renamed as request percentiles or divided by 32. P99.9 is published only when
that run has at least 100,000 latency observations. Below that threshold the
normalized result is null; the original histogram value remains untouched in
the raw observation for provenance. A cross-repeat percentile summary requires
all repetitions to meet the threshold.

The original runner records the benchmark client process plus its directly
managed server PID, including each process's threads. It does not recursively
sample arbitrary descendants. CPU comes from `/proc` CPU tick differences, not
hardware PMU cycles. Reported CPU/op uses client-plus-server CPU divided by
completed operations. Memory includes the workload generator/client, server
when present, and runtime overhead. RSS/PSS are 100ms samples/endpoints; peaks
are sampled peaks, not exact maximum live allocation. Embedded engines have no
separate server PID. The pipeline scenario is reported separately to expose the
server transport/dispatch tradeoff. Sequential scenarios retain one server
I/O thread. Pipeline scenarios request four client workers and `--io-threads 4`.
Client and server, including any helper threads, inherit the same configured
cpuset (default 0-8). This is neither a strict live-thread count nor evidence
of CPU topology, exclusive physical reservation, or a separate server budget.

## Synchronous acknowledgement boundary

The frozen adapter uses `DurableStore` for Nazo, `AppendFsync::Always` for Kevy,
and `appendonly yes`, `appendfsync always`, `no-appendfsync-on-rewrite no` for
both servers. Memory mode is explicitly separate. Operation errors, rejected
commands, startup rejections, a mismatch with the requested harness mode/config,
or missing required observed CPU/RSS/PSS stop the campaign. The wrapper offers
no unsynced fallback. These policies are established by the frozen adapter
source and launch arguments; the wrapper does not issue CONFIG GET readback or
trace synchronization syscalls. It times successful acknowledgements under the
configured synchronous policies, without proving every server-side fsync order.
It does not inject I/O failures, power loss, or crash/recovery histories, and
does not establish cross-engine durable transaction equivalence.

All durable directories are under the explicitly recorded workspace data root,
not `/tmp`. The enclosing mount is captured from `/proc/self/mountinfo`; an
ext4/overlay/tmpfs label does not prove physical media or power-loss durability.
The shared guest and underlying virtualized storage make these integration
observations, not a validated storage-device benchmark.

## Correctness and provenance limits

The inherited harness writes the same `x` payload to every key and consumes
read length/endpoints in a checksum, without checking that checksum against an
expected value or payload. For these byte workloads its final invariant is
absence of operation errors. An incorrect nonempty payload can therefore pass.
It does not verify each key's distinct final payload, replay an independent
exact-state oracle, or prove concurrent linearizability. Its correctness claim
is deliberately weaker than the separate round-7 same-ELF byte harness. Native
arbitrary values, exact-TTL reclamation, owned non-Clone extraction and full
transactions are outside this external diagnostic. Do not call these numbers
proof of a universal win under fully equivalent semantics.

The script requires a fresh build receipt binding the exact mainbench source
map before/after a Rust 1.100.0 build to the measured ELF. Source bytes and the executables used by the current
child are rechecked before each child; server version output and binary
hashes are recorded. The three-round plan, all successful raw reports, all
stderr, failures, normalized metrics, and a completion receipt are retained.
The local timing lock excludes other cooperating campaigns but does not prove
physical host exclusivity, NUMA placement or PMU availability.
