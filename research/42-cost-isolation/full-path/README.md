# Full DurableStore mechanism screen

This is a new finite exploratory comparison of af3f425, lazy deadline clocks,
and the guarded durable-reader prototype. It is not a rerun of #64/#66/P2/S4/A2.
It uses exact Rust 1.100.0, safe library code, common harness source and flags.
The libc getrusage call is harness-only unsafe code.

Each fresh process opens a new journal. Thread construction, initial syncs and
histogram allocation precede timing. The measured region includes all user
operations, payload preparation, serialization, commits, publication, stop and
drain. CPU is whole-process CPU for that same window. Threads share the allowed
CPU set; this does not certify physical CPU isolation. Endpoint RSS/PSS do not
claim transient peaks or per-engine allocator attribution.

Single-shard mixed controls fix actual contention independently of RandomState.
The four-writer/256-shard control retains random routing and does not claim a
fixed collision topology. One writer owns each key. Full final bytes and clean
reopen are checked; this is not a crash or physical power-loss experiment.

Throughput does not time each request. Latency is a separate pass with per-call
HDR. Readers poll stop every 64 operations; writers poll every operation.
P99.9 is null unless that worker has at least 100,000 real measured samples.
Every role/count remains separate. Higher reader throughput does not excuse a
writer-throughput or CPU-per-durable-write regression. With mixed roles, CPU
per total completed operation is a workload-dependent statistic, not a proof
that durable writes became cheaper.

No finite sleep is used to simulate a slow disk in this performance harness.
Artificially blocked-I/O tests, when present, are semantic/cause controls only.
