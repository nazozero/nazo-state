# Complete durable-path benchmark

This crate links the frozen `306d40af` baseline and the candidate into the same
optimized executable. Kevy Embedded is pinned to 7.0.0. A Redis or Valkey binary
can be supplied explicitly; the harness creates its own disposable server and
data directory. Before any writes, `INFO server` must report the exact PID of
the child it spawned; a port race therefore fails closed. Identity is followed
by PING: an AOF-loading server can answer INFO while it still rejects ordinary
commands. Only PONG admits the server; LOADING is retried only in this untimed
startup phase and counted in `recovery.loading_polls`. Other command errors
remain fatal and measured operations have no retry.

```sh
cargo +1.100.0 build --release --locked --manifest-path research/persistence-minimum-cost/bench/Cargo.toml
nazo-persistence-bench --engine candidate --workload write --workers 4 --keys 256 --payload 64 --ops 100000 --warmup-ops 1000 --shards 256 --directory /workspace/scratch/durable-runs
```

Use `--engine baseline`, `kevy`, `redis` or `valkey` for controls. RESP engines
require `--server /absolute/path/to/server`. `--ops` and `--warmup-ops` are totals
and must divide evenly by worker count. `--operations` and `--warmup` are
alternative per-worker counts. No repetitions or long campaigns run implicitly.

## Work and measurement

- `write` replaces one byte value and waits for success.
- `tx2` blindly replaces two keys atomically. Nazo uses one transaction frame,
  Kevy uses `atomic` and **requires one shard**, and RESP uses one `MSET`. This
  exercises the common blind-write subset, not arbitrary FnOnce transactions.
- `mixed50` alternates a write and a borrowed read, with deterministic pseudorandom
  keys within a worker's exclusive partition. Reads compare every payload byte.
  An even operation count per worker gives exactly 50% reads and 50% writes.

Every worker owns an equal partition. Different workers have disjoint keys but
may still share shards, journal coordination, or server execution. There is no
hot-key experiment or hidden retry. The 16-byte key contains an integer index
and a fixed tag. Payloads have a key/sequence header and a fixed pseudorandom
suffix generated before measurement; each successful write is independently
identifiable without generating 4 KiB of random data per operation.

Every successful service latency is recorded in a three-significant-digit HDR
histogram. JSON preserves nonempty histogram buckets as `[upper_ns,count]`,
sample counts, P95/P99/P99.9, worker start skew and finish times. P99.9 admission
requires at least 100,000 aggregate samples; this is a sample-size gate, not a
confidence guarantee. Fixed-count workers may finish at different times, so the
end of a closed-loop run can contain fewer active workers. Do not interpret it
as a fixed-arrival SLO or sustained fixed-concurrency capacity.

Latency brackets the engine call, including the owned input copy required by
Nazo's API and the engine's synchronous persistence work. Throughput and process
CPU also include key/header generation, histogram recording and the worker loop.
Histogram/payload allocation and connection setup happen before measurement.
The process CPU delta includes worker teardown. The initial dataset, warmup,
final verification, optional checkpoint, reopening and recovery verification
are separately reported. Memory values are **endpoints, not sampled peaks**.
RESP CPU/RSS/PSS totals include the client process and its known server PID.

## Durability and oracle

All engines use their synchronous setting. RESP runs `appendonly yes`,
`appendfsync always`, `no-appendfsync-on-rewrite no`, no periodic snapshots and
automatic AOF rewrite disabled. `aof-load-truncated no` prevents the clean-reopen
oracle from silently accepting a truncated AOF. Kevy uses `AppendFsync::Always`.
After initialization, the harness syncs every existing file and directory in
its own data tree and every ancestor directory to establish a durable initial
namespace. This does not fix
any later engine error/publication semantics and is excluded from measurement.

After all operations, every key and every payload byte is compared against the
worker's successful-write sequence map, and the store's exact key count is
checked to exclude unexpected entries. The engine is dropped, reopened and
the full state and cardinality are compared again. RESP is killed after all acknowledgements and
final verification, then restarted from its own AOF directory. Embedded engines
are cleanly closed. This is not a power-cut test, a mid-transaction crash matrix
or proof against all storage faults. The independent fault-injection suite owns
those additional checks.

Kevy's successful-path numbers are conditional controls: its audited sync-error
visibility differs from Nazo, and its multi-shard durable atomic path has a
confirmed partial-recovery counterexample. The latter is refused by this
harness. Redis/Valkey are synchronous-response service controls with a different
transport and execution path. Their speed is not a local-table algorithm result.

`--checkpoint` is a separate Nazo-only experiment after measurement. It reports
pause time, file sizes and full state verification, then reopens that checkpoint.
`checkpoint.resources` records immediate pre/post-call CPU and memory snapshots;
file-size traversal and state verification follow these observations and are
excluded. CPU is the process user+system tick delta. RSS/PSS are interval
endpoints. The per-PID `lifetime_rss_peak_kib` fields come from Linux `VmHWM` and
cover the process's entire lifetime, including setup and the main measurement;
they are **not checkpoint peaks** and must not be summed as simultaneous peaks.

`recovery.open_resources` records snapshots after the old backend is dropped,
immediately before opening and immediately after opening, before verification.
Embedded CPU is the parent process delta. RESP CPU is that parent delta plus
the newly spawned server's cumulative CPU since startup. Startup wall time also
includes polling and the `--version` probe, but the short version-probe
subprocess's CPU is not included. RSS/PSS remain endpoints and `VmHWM` remains a
process-lifetime reading, not a transient recovery peak. These CPU intervals
include resource-observation overhead and retain the reported `CLK_TCK`
granularity. The existing `recovery.resources` snapshot remains the later,
post-verification observation; it is not the open interval's endpoint.

Without `--checkpoint`, recovery replays the full accumulated WAL. Disk bytes are logical
file lengths, not physical device writes, allocated blocks or write amplification.
The harness does not drop the operating system's page cache; recovery timings
therefore describe a warm-cache reopen, not a cold-device restart. Checkpoint is
called after the worker phase has ended, so its measured wall time does not
include contention from concurrent application writers. Endpoint process RSS/PSS
also does not measure the kernel's file-cache footprint.

The run deletes only its own PID-named child directory, on both success and
failure. Use a real disk-backed directory for durable measurements. Record the
source manifest, executable hash, exact toolchain, filesystem and machine state
outside this single-run harness. Formal timing campaigns must serialize with
other researchers' hardware runs.
