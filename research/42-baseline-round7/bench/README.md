# Round 7: complete Baseline paths, one executable

This crate compares the exact `306d40af3cbf2fa591ddc7735064078ce2000903`
`store.rs`, the separately frozen transaction-only source, and the current
candidate library in the same optimized executable. Kevy Embedded 7.0.0 uses
its shortest public byte callback and overwrite APIs, with manual TTL reaping.
The crate adds no runtime policy or container to the library.

The published 450-process campaign binds source commit `0c3f24eae79a6b86b495834d4e7562ad46414f57`.
Later HEAD also contains the separately validated P rejected-candidate Drop
follow-on. Building later HEAD measures that new source; it must not be relabeled
as the old measured candidate. The existing results remain complete and are not
queued for rerun. See `../POST_MEASUREMENT.md` for the source boundary.

## Build and run

```sh
CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo /home/agent/.cargo/bin/cargo +1.100.0 build --release --locked --offline --manifest-path research/42-baseline-round7/bench/Cargo.toml
python3 research/42-baseline-round7/bench/runner.py --output /tmp/nazo-round7-campaign --plan-only
```

A real run omits `--plan-only` and uses a **new** output directory. The runner
refuses overwrite and takes the shared `/tmp/nazo-state-round5-timing.lock`.
It first builds with exact Rust 1.100.0 under that lock, verifies the measured
source map before/after build, and records a build receipt. It then checks all
measured source bytes and the actual ELF before every child,
preserves every observation, and stops on the first failure. It never retries a
slow or failed run. `--smoke` labels intentionally low-count diagnostic runs.
Use `--suite native`, `bytes`, or `life` to divide the fixed plan; all three
suites together default to 450 fresh processes and three deterministic shuffled
repetitions. No completed earlier campaign is replayed.

Direct child syntax:

```text
nazo-round7-bench MODE ENGINE WORKLOAD KEYS SHARDS THREADS OPS throughput|latency
```

Engines: `baseline`, `tx`, `candidate`; `kevy` is available for `bytes` only.
Native workload selection occurs before the loop via a const generic, so no
per-operation string dispatch is charged. All engines consume the same prepared
index trace. Native controls use identical `BuildHasherDefault<DefaultHasher>`;
byte controls keep each public implementation's normal random/default hasher.

## Charged operations and verification

| Scope | Complete operation | Exact verification |
| --- | --- | --- |
| Native read / miss / live TTL read | Ordinary unprepared key read | Per-run checksum and every key's final value |
| Overwrite / churn | Owned old value completion; delete + reinsert is one churn operation | Full final values and resident count |
| `tx2` | Two already resident keys, +1/-1, one declared-key transaction | Independently replayed exact value per key |
| `tx-churn` | Delete occupied pair member and insert absent member, one transaction | Exact final occupancy and identity per pair |
| `renew` | Scalar-copy deadline replacement with a new deadline each time | Values remain exact and live; not a non-Clone TTL-only API comparison |
| `sparse-expire` | All residents have far-future finite TTL; set one past deadline, sweep all shards, reinsert | Exactly one reclaim per cycle, every final key live |
| `no-due-sweep` | Full sweep of every configured shard, all TTLs future | Zero removal and exact final state |
| `dense-expire` | Set all deadlines past, sweep all shards, reinsert all | Exact batch removal count and final state |
| Bytes | 16B keys, 64B callback read / absent query / copied write / exactly 50% write / live TTL read | Every worker's trace count and checksum; every byte of every final payload |
| Lifecycle | Zero-capacity creation, N inserts, growth to 2N, owned removal + Drop of all values, Store drop | Non-Clone identity, every payload byte checked outside timing, exact creation/destruction counts |

Byte payloads contain the full key identity plus a changed byte whose initial
value differs. Concurrent writes for a given key have the same unique final
payload, allowing a complete deterministic final-state oracle without imposing
an extra synchronization protocol. Timed borrowed reads consume only length and
endpoints; full payload validation is separate and covers every final value.
Warmup is read-only in byte mode, and is included in the independent native
model. Native `tx-churn` begins with N/2 residents across N declared keys.

## Metrics and limits

Throughput loops do not read a clock per operation. A separate child records
nearest-rank P95/P99/P99.9, with at least 100,000 observations per worker for
formal latency runs. No clock overhead is subtracted. Byte output includes
per-worker distributions and the actual pooled samples within that single run;
repetitions are summarized independently, never by merging percentiles.

Dense expiry is a separately sized full batch (default 4,096 keys, 64 cycles).
Lifecycle reports full stage wall/CPU time. These small batch populations do
**not** claim P99.9. Native typical throughput uses 1,000,000 operations; sparse
throughput uses 20,000 complete cycles; latency uses 100,000. The default primary
native shard count is the existing production 256; only the four expiry paths
also run at 16 to isolate the read-lock admission floor. Byte and lifecycle
controls use the unchanged 256-shard setting.

`Store::new` is outside the lifecycle stage timers and has only a constructed
memory endpoint. Timed stages are value construction/insertion, growth to 2N,
owned removal plus actual Drop, and empty Store Drop. Sum stages within each
run before summarizing; do not call that sum a total including Store creation.
Ordinary phases exclude setup, population, trace preparation, warmup, final
validation and Store destruction. See the independent numeric review for the
full charging boundaries and retained adverse observations.

CPU is measured with `CLOCK_PROCESS_CPUTIME_ID` around the timed phase, including
all worker threads. RSS/PSS are Linux process endpoints; `VmHWM` is a lifetime
RSS high-water mark including setup. Trace and latency buffers belong to the
harness and are identical per configuration; values are not allocator-byte
measurements. Lifecycle Drop counts use identical relaxed atomic counters for
all engines and are not interchangeable with plain u64 kernel timings.

The completed campaign retained 42 processes with decreasing reported VmHWM
endpoints. The cause was not investigated; preserve those readings and do not
use that field as a validated monotonic lifetime peak. RSS/PSS remain the
reported process endpoints, not allocator-byte or net-engine measurements.

These are exploratory measurements on the available shared guest. They do not
establish physical CPU exclusivity, topology, NUMA placement, hardware PMU
counts, fixed-arrival SLOs, or cross-engine synchronous persistence equivalence.
Kevy byte operations do not substitute for native arbitrary-Value extraction,
exact native TTL maintenance, or full declared-key transaction guarantees.
The broader Redis/Valkey/persistence acceptance belongs to a separate matched
contract campaign. Raw per-operation latency vectors are discarded after exact
quantiles; only small complete per-process observations are retained.

Kevy 7.0.0 manual mode suppresses its reaper (`reaper.rs::spawn_reaper` returns
`(None,None)`), but its Store destructor detaches entries to a background
`kevy-embedded-free` thread (`store_inner.rs::free_entries_off_thread`). The byte
`memory_after_store_drop` endpoint is consequently diagnostic, not evidence of
synchronously completed equivalent cleanup or net engine release. No Kevy
lifecycle/Drop comparison is claimed. The original dependency source is pinned
by Cargo.lock; `config_builders.rs::with_shards` preserves 256 exactly.
