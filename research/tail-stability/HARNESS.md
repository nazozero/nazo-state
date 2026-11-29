# Fixed-arrival tail benchmark

`bench/src/main.rs` is an independent complete-API benchmark for Issue #51.
It imports the frozen round-seven memory Baseline, the checkout's actual
`nazo-state` library, Kevy Embedded 7.0.0, and the existing RESP2 client.
It does not introduce an engine mode or alter a production read/write path.

## Build and use

Use Rust **1.100.0**, Edition 2024. The checked-in Cargo.lock fixes actual
dependency versions, including HDR Histogram 7.6.0. From the repository root:

```sh
cargo build --release --manifest-path research/tail-stability/bench/Cargo.toml -j 1
cargo test --manifest-path research/tail-stability/bench/Cargo.toml -j 1
```

The executable is
`research/tail-stability/bench/target/release/nazo-tail-bench`.
Every option takes one value. It prints one JSON object per invocation.

```sh
research/tail-stability/bench/target/release/nazo-tail-bench \
  --engine nazo-durable --work read --keys 4096 --value-bytes 1024 \
  --shards 16 --workers 4 --rate 100000 \
  --warmup-ms 1000 --duration-ms 5000 \
  --checkpoint-ms 200 --durable-dir /tmp/tail-disposable-unique-run \
  --worker-cpus 0,1,2,3 --background-cpu 4
```

Create a **fresh empty** durable directory for every run. The harness rejects
a nonempty directory. Set `--checkpoint-ms 0` for the same-trace no-checkpoint
control. Build this exact harness in separate frozen old/new checkouts to
compare the durable checkpoint change; report both source trees and ELF hashes.

| Option | Default | Meaning |
|---|---:|---|
| `--engine` | `nazo` | `noop`, `baseline`, `nazo`, `nazo-durable`, `kevy`, `kevy-durable`, `redis`, `valkey` |
| `--work` | `mixed20` | `read`, `mixed20`, `mixed50`, `write`, `ttlread`, `split` |
| `--keys` | 65536 | Preloaded distinct 16-byte keys |
| `--value-bytes` | 64 | At least 16; full key-specific payload |
| `--shards` | 256 | Explicit equal shard count for embedded stores |
| `--workers` | 4 | Equal-rate FIFO worker lanes |
| `--readers` | 0 | With `--work split`, this many lanes only read; remaining lanes only write |
| `--rate` | 100000 | Total offered arrivals/second across all lanes |
| `--warmup-ms` | 1000 | Prefix of the same absolute arrival schedule |
| `--duration-ms` | 5000 | Measured arrival window; all late completions drain |
| `--hot-percent` | 0 | Fraction targeting key zero; remainder uniformly distributed |
| `--spin-ns` | 0 | Optional final busy-wait interval; leave zero for the campaign |
| `--late-ns` | 1000000 | Queue/start-lag reporting threshold; not an exclusion rule |
| `--checkpoint-ms` | 0 | Periodic real DurableStore checkpoint, including warmup |
| `--maintenance-ms` | 0 | Periodic full Nazo sweep / Kevy tick and expired-event drain |
| `--ttl-ms` | 60000 | Only for far-from-expiry `ttlread` initialization |
| `--durable-dir` | `tail-bench-data` | Fresh empty directory for an embedded durable run |
| `--address` | `127.0.0.1:6379` | Explicit disposable Redis/Valkey instance |
| `--server-pid` | absent | External server process for CPU/RSS/PSS accounting |
| `--worker-cpus` | absent | Comma-separated explicit CPU per worker; failure is fatal |
| `--background-cpu` | absent | Explicit CPU for periodic maintenance/checkpoint |
| `--seed` | 5573589319906701683 | Key/payload/operation trace seed |

For an independent 3-reader/1-writer diagnostic use `--work split --readers 3
--workers 4`. This produces 75:25 request counts, not the random 80:20 mix.
Keep both random mixed workloads and split lanes: a write blocked by checkpoint
also delays subsequent requests assigned to its FIFO lane.

## Arrival and timing contract

For global request index `j`, the intended arrival is exactly
`t0 + floor(j * 1e9 / rate)` nanoseconds. Worker `w` executes indices
`w, w + workers, ...`. Arrival offsets are calculated from the index, never
from previous completion. `ceil(total_ms * rate / 1000)` requests are planned.
The independent expected measured count subtracts the count scheduled before
the warmup boundary and is checked against recorded calls.

Workers preallocate their histograms, complete an initial readiness barrier,
and share an epoch 20 ms ahead. Warmup and measurement use one continuous
schedule. A late worker catches up against the original schedule. There is no
reset, dropped late request, retry, or coordinated-omission correction added
afterward. This models fixed-rate arrivals into per-worker FIFO queues; it is
not a dynamically balanced shared queue or a Poisson-arrival model.

Every measured call, including failures, records:

- intended arrival to API completion, including queueing and scheduler delay;
- intended arrival to actual API start;
- actual API start to completion.

Read, write, and combined distributions remain separate. One-second windows
group requests by intended arrival; a late completion stays in its original
window. Throughput is reported both before the measurement deadline and over
the complete drain. A third denominator includes draining background tasks.
The difference between these numbers is not omitted as measurement noise.

Background schedules begin one period after `t0` and have intended starts
strictly before the complete warmup-plus-measurement endpoint. Their complete
finite schedule also drains. Events contain intended, actual-start and end
nanoseconds relative to the measurement epoch; negative values are warmup.
Checkpoint errors remain recorded. This explicit periodic policy can itself
queue maintenance under overload and is not claimed to represent every host's
maintenance policy.

## Pacing and CPU accounting

Default pacing sleeps until the next intended arrival. It can produce bursty
actual starts and a scheduler floor. **Always retain an otherwise identical
`noop` run.** The floor is never subtracted from latency. Optional spinning is
explicit, counted in CPU, and is not used to claim a lower-cost tail win.

The process snapshot starts at the wall-clock measurement boundary and ends
after all workers/background tasks finish, before histogram aggregation or
final payload verification. Process CPU includes load generation, histogram
recording, pacing, all embedded engine threads, and maintenance. Per-worker
CPU/context-switch/fault deltas and complete-process deltas are also reported.
Worker CPU starts with its first measured call; the process aggregate is the
primary CPU cost because it also includes background work and cross-boundary
work. The snapshots have finite resolution and may wake late.

`warmup_backlog_ns` is the latest warmup completion past the measurement epoch.
`cpu_snapshot_late_ns` reports delayed CPU sampling. The mechanical
`cpu_accounting_qualified` gate requires zero foreground warmup backlog and a
snapshot no more than 1 ms late. A false gate keeps the entire observation but
forbids treating its CPU/op as a clean comparison. A true gate is necessary,
not sufficient: rate stability, all drain, scheduling, hardware control, and
repeated-range checks still matter. Per-worker first measured starts are saved.

With RESP, the process metric is the client; `--server-pid` adds separately
sampled server CPU and memory. Total CPU is null if the external server was not
measured. `/proc` server CPU has scheduler-tick resolution. Memory includes
generator keys/payloads and histograms, so this is not an engine-only allocation
census. Whole-store final destruction is outside timing; replacement old-value
destruction occurs within the full operation.

## Semantic and statistical limits

Nazo reads use `Store::read` / `DurableStore::read`; Kevy uses borrowed
`get_with`; RESP uses a reusable buffer on one connection per worker. All
reads compare the entire key-specific byte payload. Nazo writes create the
owned Vec inside the operation; Kevy/RESP perform their normal required copy.
Writes replace the same key-specific bytes. Final full-state verification
detects wrong keys/payloads but does **not** prove every write effect or
linearizability. The production correctness and checkpoint concurrency tests
remain separate required evidence.

Kevy is configured with explicit shards, unlimited memory, manual reaper, and
no automatic AOF rewrite for durable runs. `kevy-durable` uses `AppendFsync::Always`;
`nazo-durable` uses the normal synchronous DurableStore. RESP server mode is
configured by the owning runner, not this harness. In-memory direct calls and
RESP transport are different deployment paths and must not be labeled the
same bare algorithm benchmark. No filesystem/power-loss equivalence follows
from successful fsync calls alone.

`ttlread` is only a far-from-expiry clock/read-path control: Nazo initialization
uses a common absolute deadline whereas Kevy/RESP use per-insert relative TTL.
It is **not** a concentrated-expiry comparison. Actual expiration research
belongs to Issue #50's matched deadline/reclamation experiments.

Histograms use three significant digits and record all calls without timer
subtraction. `p999_ns` is null below 100,000 observations in each individual
distribution. `p999_observed_ns` always preserves the descriptive order
statistic, with an explicit insufficient-sample flag. Even 100,000 samples is
not proof of stationarity, a confidence interval, or a stable P99.9 guarantee.
Independent repeats and window distributions are required. All errors and
adverse runs remain in the evidence; `semantic_checks_pass` checks offered
count, warmup errors, operation errors, final values, and background errors.

The two unit tests check nonintegral-rate schedule coverage and retention of
queued failed calls in arrival latency. The imported RESP integration test
requires an explicit disposable server and is ignored by normal `cargo test`.
No formal campaign is run by those tests.
