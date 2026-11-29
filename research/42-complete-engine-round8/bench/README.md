# Round 8 complete-path comparison

This independent workspace keeps the original Baseline, the fixed round-seven
source, and the current engine in one executable. It also calls Kevy Embedded
7.0.0 through its public API and owns disposable Redis/Valkey server processes.
No existing server or dataset is contacted. This is a bounded shared-guest
experiment; physical reservation, PMU calibration and stable-media power-loss
qualification remain outside this executable.

## Build and commands

```sh
cargo +1.100.0 build --release --locked --manifest-path research/42-complete-engine-round8/bench/Cargo.toml
```

Use the actual target directory's `release/nazo-complete-r8-bench`. Each command
emits one JSON object and has a fresh dataset. Run commands serially, in a frozen
randomized order, with at least three retained repeats of the same configurations.
Do not replace adverse runs. The parent campaign must freeze all input sources,
Cargo locks, compiler and actual ELF/server hashes before measurement.

```sh
nazo-complete-r8-bench --engine nazo --workload mixed50 --pass throughput \
  --threads 4 --shards 256 --keys 65536 --payload 64 --seconds 2 --warmup 0.25 \
  --seed 42 --directory /absolute/workspace/round8-data
nazo-complete-r8-bench --engine nazo --workload mixed50 --pass latency \
  --threads 4 --shards 256 --keys 65536 --payload 64 --seconds 2 --warmup 0.25 \
  --seed 42 --directory /absolute/workspace/round8-data
nazo-complete-r8-bench --engine valkey --server /absolute/path/to/valkey-server \
  --workload changing_write --mode durable --pass latency --threads 4 --keys 256 \
  --seconds 2 --directory /absolute/workspace/round8-data
```

Supported engines: `baseline`, `f7`, `nazo`, `kevy`, `redis`, `valkey`, and the
separately labelled `generator` runner control. `baseline` and `f7` are memory
controls only. They compile, respectively, the retained Baseline store module and
`../audit/control_store.rs`, whose bytes come from `ac8f724`'s `src/store.rs`.
The current `nazo` comes from the root crate, including its persistence feature.
All three native stores retain their own ordinary randomized default hasher.
This executable does not exchange random hash keys between distinct engines.

The primary matrix is read/write/mixed50/churn/tx2, 1/4 workers, throughput and
latency in separate fresh processes; the safely-live `ttl_read` and `miss` cases
are additional controls. Shard counts must be recorded and tuned separately if
claiming each engine's best configuration. The harness accepts any supported
power-of-two shard count, and does not silently tune on the reported trace.
Server pipeline 32 read/write is a separate deployment scenario, not a native
algorithm comparison. All client and server processes inherit the launcher CPU
budget. `--io-threads` explicitly sets the server I/O setting.

## The operation contract

| Workload | One reported operation and oracle |
|---|---|
| read | Required hit; borrowed length/key/version fingerprint in normal passes; full bytes in `verify` |
| miss | Query a disjoint never-inserted key; any hit fails |
| write | SET a distinct per-key version-one payload, initially version zero; newly owned input copy |
| changing_write | Each worker owns key indices congruent to its index modulo worker count; every successful SET alternates full payload v0/v1; cumulative per-key write counts include warmup |
| mixed50 | Independent uniform read/write choice; same byte operations |
| ttl_read | Required hit with a safely-live TTL; concurrent maintenance runs |
| churn | GETDEL followed by TTL SET; two operations counted as one pair; no atomic-pair claim |
| tx2 | Successful isolated +1/-1 across adjacent distinct existing integer keys; full per-key net-delta oracle |

Every key has different payload bytes; the initial and written versions are also
different. Normal read paths consume length plus the first and last eight bytes,
and reject an invalid identity/version fingerprint. A middle-byte corruption may
escape this timed fingerprint; the `verify` pass checks every returned byte, and
**every run** independently reads and checks every final key's complete payload.
Per-worker touched-key sets are combined with warmup observations; a no-op write
that leaves version zero fails. Tx2 keeps independent per-key signed net deltas;
it checks every counter, so total conservation alone cannot hide wrong routing.
Negative tests exercise both weaknesses and the limited fingerprint boundary.
Repeated version-one overwrites in `write`, `mixed50` and `churn` are an idempotent
SET workload, not monotonically numbered per-key updates. The separate
`changing_write` tier makes every accepted write change the value: one worker
owns each key, alternation continues across warmup and measurement, and the full
terminal payload must match the cumulative count parity. This removes same-key
writer contention from that tier, but independently hashed keys still contend
on shared shard locks. It is not a hot-key workload. All engines use the same
ownership and version rules; no shared oracle lock is added. Actual read/write/
churn/transaction counts and stable worker IDs are emitted in every row. The oracle is a workload state oracle, not a general
concurrent-history linearizability checker.

Reads can use borrowed callbacks in both native stores and Kevy (`get_with`).
Kevy's `get_shared_owned` is not used: its Arc return has a different lifetime
contract. The pinned Kevy embedded `set` calls `value.to_vec()` inside its shard
write lock. The Nazo adapter calls `to_vec()` before `insert`, then drops the old
owned value on return. Both accept the same input slice, allocate and copy a new
payload per overwrite, and count their entire public operation. This difference
in allocation placement is an implementation difference, not an adapter that
hands one engine a reused Arc. A generic non-Clone native V cannot be equated to
Redis/Valkey's byte protocol and is covered by separate native tests.

TTL is deliberately the common safely-live subset: `--ttl-ms` must exceed warmup
plus observation by at least 30 seconds. It is not a test of equal monotonic versus
wall-clock boundary semantics, prompt reclamation, or expired populations. For
churn the initial and replacement values have that same TTL duration. The native
sweep and Kevy tick plus expired-event draining run every `--maintenance-ms`; their
process CPU, allocations and locking are charged. Each phase starts maintenance
on its worker barrier, then stops and joins it before ending CPU/wall accounting;
an in-flight sweep tail is therefore included. Warmup and measured phases have
separate maintenance threads, with no continuity claim between them. Servers run their own expiry
cycle at the configured corresponding `hz`. Clock jumps and very slow setup can
still invalidate safely-live assumptions; an unexpected missing final value
fails the command rather than receiving a timing-tolerance exemption.

Tx2 uses Nazo's declared affected-key transaction, Kevy's `atomic` only at one
shard and `atomic_all_shards` otherwise, and a preloaded server Lua script. All
inputs are existing small integers with no overflow in the finite experiment.
This is successful-path isolation; generic callback panic rollback, cross-shard
crash atomicity, arbitrary failures and once-only external effects are not shared
contracts. The exact per-key terminal state adds a useful check, but does not by
itself prove atomic visibility at every intermediate observation.

## Durability and effective settings

Only successful byte writes (`write` or `changing_write`) are accepted in the
durable tier. The primary mutable-state comparison uses `changing_write`. Nazo uses
`DurableStore`; Kevy uses `AppendFsync::Always`; servers use AOF/always and
`no-appendfsync-on-rewrite no` and `auto-aof-rewrite-percentage 0`. The RESP
adapter reads back `CONFIG GET` for appendonly, appendfsync,
no-appendfsync-on-rewrite, auto-aof-rewrite-percentage, maxmemory,
maxmemory-policy, io-threads and hz;
wrong values stop the run. It also records server INFO identity and requires process_id to match its owned
child before issuing any initialization mutation. There is no
unsynced fallback. Generic durable tx2 is explicitly rejected.

This is the common **append-only Sync tier with no automatic compaction**.
Nazo's checkpoint is an explicit API and is not invoked. Kevy 7.0.0 defaults to
an automatic rewrite policy, but evaluates it only in its background reaper or
`Store::tick`. This adapter uses `with_ttl_reaper_manual()`, and the permitted
durable write workloads do not call `tick`, so that policy is inactive for these
runs. This does not claim that the Kevy product lacks automatic compaction.
Redis and Valkey explicitly disable automatic AOF rewriting; otherwise a long
pass could spawn a child whose CPU and memory the direct-server-PID accounting
does not include. This tier makes no long-term log-size or compaction-cost claim.

After measurement and final state checking, each durable engine is closed and
reopened without reinitializing its directory; every byte is checked again. Kevy
has an explicit final sync before close; servers use `SHUTDOWN NOSAVE` and wait
for clean exit. This is **clean reopen validation**, not evidence that each
successful response survived a crash, nor an independent test of successful-
return fsync ordering. Those guarantees require the pinned source contract and
separate fault histories. No statement here equates all engines' I/O-error
publication or rollback contracts. The parent must use a recorded workspace
filesystem for data; a clean reopen on tmpfs does not certify stable storage.

## Timing and resource accounting

Throughput has no per-operation latency clock or histogram recording; a clock
check every 64 loop iterations bounds each worker's observation interval. The
actual denominator extends to the last worker's finish, so a slow batch tail is
included. The generator case exercises RNG, choice, checksum, touched-set work,
and the same loop/clock checks without an engine; it is a diagnostic lower bound,
never subtracted from an engine result. Construction, prefill, warmup, worker
creation, final state verification and engine destruction are outside timed
operations. New overwrite payload allocation/copy/destruction remain inside.

Latency is a separate pass, measuring every operation. Its throughput is
instrumented and must not replace the throughput-pass number. A run's pooled
P99.9 is eligible only at 100,000 observations; raw and per-worker counts and
quantiles remain in JSON. Pooled populated HDR buckets are retained as
`[inclusive_upper_ns, count]` at three significant digits; independent cumulative
rank calculation can reproduce P95/P99/P99.9. Per-worker rows retain counts and
quantiles without duplicating the bucket vectors. At lower counts normalized P99.9 is null. These are
closed-loop service times, not fixed-arrival SLOs. Pipeline latency is whole-batch
completion, never divided by depth or relabelled individual request latency.

Client CPU uses `CLOCK_PROCESS_CPUTIME_ID` around the timed phase, including
maintenance, sampling, result delivery and the harness. The interval ends before
histogram merging and final oracle; individual load-worker CPU times are also
retained. Server CPU uses `/proc/PID/stat` tick differences and is added to client
CPU. Missing server CPU or endpoint RSS/PSS is an error rather than a zero.
CPU/op uses completed logical operations; mean cores must be interpreted beside
achieved throughput. It does not establish lower CPU at a common offered rate.

RSS/PSS capture process start, data-only, populated endpoints, per-phase endpoints
and 100 ms sampled peaks. Peaks include client and direct server PID with all of
their threads; arbitrary descendants and physical page-cache costs are not
recursively attributed. Dataset buffers, per-worker delta vectors, runtime and
allocator retention are included; these are not net per-record allocation bytes.
A server AOF rewrite/fork therefore needs an additional process-tree observation
before claiming a complete peak. High-water fields from `/proc` are retained
without inventing monotonicity guarantees. The current fixed-duration safely-live
matrix is not a long-running expire/reinsert stability study.

## Qualification

`qualification-final.json` binds the final source and ELF to bounded interface/
oracle checks; `build-final.json` records the build and gates. The earlier
`semantic-smoke.json` is an unfrozen preliminary check, not final admission or
performance evidence. The first source-bound qualification failure is retained
in `qualification-loading-failure.json.gz`; see `QUALIFICATION_FIX.md`.
Use `cargo test ... oracle_tests` for negative checks. All six engines' eight
memory operations, all four engines' ordinary and changing durable writes plus
clean reopen, and server read/write pipelines must pass before timing. Four
additional short latency checks independently reconstruct all pooled tail
quantiles from the retained HDR buckets (64 checks total). The compiler, inputs and final ELF are
bound by the parent campaign receipt; this directory does not self-certify a
physical host or authorize a result to be called a universal engine win.
