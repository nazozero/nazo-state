# Parallel persistence and natural batching: single-ELF experiment

Completed research is summarized in [REPORT.zh_CN.md](REPORT.zh_CN.md).
This directory preserves both successful protocol checks and unfavorable
performance results. The explicit parallel implementation is a research
candidate; neither S3 nor S4 is proposed as the default persistence path.

This client inherits the reviewed v2 common-stop harness from PR #65
`83c20d4ec35ec9aa86bb55a57e8fddd558936b3b`. `inheritance.json` binds the original
three source files. It compiles serial Nazo, explicit parallel Nazo and official
Kevy Embedded 7.0.0 into **one ELF** using Rust 1.100.0 / Edition 2024,
release, ThinLTO and one codegen unit. Both Nazo modes execute the same generic
adapter and worker loop; only the untimed open/reopen chooses
`open_with_shards` or `open_parallel_with_shards`.

The application-facing default remains serial. The explicit parallel API is
selected by `--engine nazo_parallel`. The official Kevy control retains
`core,persist`, manual TTL maintenance, and `AppendFsync::Always`.

## Changes to the inherited client

- Added the explicit parallel open mode without changing measured API adapters.
- Added 2 to the allowed caller counts for the later S4 admission boundary.
  The measured worker loop is unchanged. The earlier `screen-v2`/`diag-v2`
  executable and their source receipts remain separate, immutable cohorts.
- Added `mixed20`: four reads and one changing write per five requests, offset
  by worker identity. `mixed50` remains available for inherited comparisons.
- Enabled the same common-stop protocol for the independent throughput pass.
  It has no per-request clocks or histograms. Only worker start/end, one quota
  transition, common stop and sampling have clocks. The latency pass continues
  to record request and API populations separately.
- Exposed the two existing process CPU clock values in output for exact-window
  external synchronization diagnostics; no extra process clock calls were added.
- Retained full online/reopen payload and exact-version oracles, per-worker
  counts and CPU, every RSS/PSS sample, histogram buckets, and abort handling.

The workload implementations retain the same borrowed input preparation for
all engines. Nazo's ownership copy and returned-value Drop occur inside the
measured adapter. Writes alternate fully distinguishable payload templates
and carry monotone per-key versions. Direct-write keys have disjoint worker
ownership. Reads may address any key.

`mixed_tx` keeps the inherited 50% read, 25% single-key update and 25% two-key
transaction mix over shared keys. Its exact ledger counts both mutated keys
in each transaction. It compares serial/parallel Nazo only: the official
Kevy multi-shard persistence interface is not asserted to provide Nazo's
atomic crash-recovery contract. Its two keys are distinct, but this client
does not force distinct shard IDs; explicit shard-topology tests remain separate.

## Build

Set `CARGO_HOME`, `RUSTUP_HOME` and `PATH` to the available cached toolchain;
the build script checks the compiler's actual `-Vv` output for 1.100.0. It
acquires `/tmp/nazo-state-round5-timing.lock` before compiling and hashes all
production Rust source, harness inputs and the actual ELF. Existing source
must remain unchanged throughout the build. Run after the parallel API and
its journal module are available.

```sh
python3 research/parallel-batched/build.py --parallel
```

Default receipt: `target/parallel-batched/build.json`. Override with `--target`
and `--cargo` when needed. No new dependency versions are introduced.

The harness has no default Cargo features. `parallel` is guarded with `cfg`,
so the same three input files also compile against the exact af3f425 baseline
without referring to the new API. To build that independent reference ELF:

```sh
python3 research/parallel-batched/build.py --source /absolute/path/baseline
```

This copies only the harness crate into the selected checkout; its production
source remains unchanged. Its receipt records source hashes, HEAD and tracked
production changes. Run with `--build /absolute/path/baseline/target/parallel-batched/build.json
--engines nazo,kevy` to select only its compiled engines. This external baseline
reference answers whether integrating the new coordinator changed serial
behavior. Serial/parallel modes in the candidate ELF remain the same-build
intervention comparison. Comparisons between different ELF files must keep
their own receipts and matched workload, repetition, compiler and feature scope.

## Short screen: prepare first, then execute

The default plan is 3 paired repetitions, 1/4 callers, 64 B/4 KiB,
`changing_write,mixed20,mixed_tx`, an independent unclocked throughput pass,
128 resident keys and a minimum 1,000 operations per caller. It has 96
processes in 36 adjacent paired blocks. Default RandomState and 256 shards
remain enabled. Preload and full initial validation precede the measurement;
this short screen has no separate timed warmup. It does not claim identical
total work or reproduce F's timed-duration ranking client.

```sh
python3 research/parallel-batched/run.py --out /persistent/path/screen
python3 research/parallel-batched/run.py --out /persistent/path/screen --execute
```

Without `--execute`, only an immutable plan is created. It does not require
an already built ELF. Execution requires its build receipt and matching
harness hashes. Existing differing plans, partial attempts, changed binaries
and missing oracles fail visibly; the runner does not silently retry, discard
bad rounds or replace results. The whole setup, measurement, final-state
verification and cleanup of every adjacent comparison block holds the project
lock. Between blocks other cooperating studies may run.

Use `--cpus 0,1,2,3 --housekeeping 4` only when these guest CPUs are available.
Guest numbers do not establish physical-core separation. The runner records
the actual allowlist, filesystem and available guest/cgroup counters. `/tmp`
is tmpfs in the present environment and is rejected for benchmark outputs/WAL.

For short separate latency screening, add `--passes throughput,latency` and
choose a new output directory; this doubles the process count. Short
populations retain P95/P99, while P99.9 remains null until each role in its
own process reaches 100,000 real samples. Do not use clocked throughput as
the unclocked ranking result.

## Qualified tails only for a concrete remaining question

Once a short screen identifies the cells that need confirmation, explicitly
select those cells and request a sufficient per-role population. This prepares
a plan and executes only with the final flag.

```sh
python3 research/parallel-batched/run.py \
  --out /persistent/path/tail-write4k \
  --works changing_write --threads 4 --payloads 4096 \
  --passes latency --minimum-samples 100000 --repetitions 3
```

The quotas are rounded to a multiple of 20, so every complete period of all
workloads is covered before the threshold. For 100,000 samples per role:

| Workload | 1 caller operations/caller | 4 callers operations/caller |
|---|---:|---:|
| changing_write | 100,000 | 25,000 |
| mixed20 | 500,000 | 125,000 |
| mixed50 | 200,000 | 50,000 |
| mixed_tx | 400,000 | 100,000 |

All callers continue real requests until every caller reaches its quota.
Every successful request after an individual quota and every final in-flight
completion is retained. Faster callers contribute more samples. Per-worker
counts and threshold/stop times expose imbalance; aggregate P95 alone can
miss starvation. No observation is pooled across repetitions, roles, engines
or request/API boundaries to qualify P99.9.

## Measurement and output

- `ops_s`: all actual successful operations / last worker completion from
  common barrier release. It includes the final common-stop drain.
- `cpu_ns_op`: process CPU from release through worker joins and final memory
  sample / actual operations. It includes request generation, checking,
  resource sampling and, only in the latency pass, histogram bookkeeping.
- `worker_cpu_ns_op`: sum of worker thread CPU / actual operations. The output
  preserves both CPU and service wall windows; they are not interchangeable.
- `memory_before`, `memory_after`, `sampled_peak`: pre-go, final joined-worker
  and measured-window peak RSS/PSS. `memory_samples` preserves every raw value
  and its start/end. The requested 20 ms sampling interval is not a guarantee;
  actual maximum gaps remain visible.
- Request latency starts before key/request-buffer preparation; API latency
  starts before the public adapter including its copy, callback and Drop.
- `oracle`: every full value/version checked live and after a clean reopen.
  This is not a crash, syscall fault or physical power-loss test.

Each process has its exact command, executable hash, UTC window, stdout,
stderr and environment counters in a receipt. `rows.jsonl` preserves all raw
observations. `verification.json` reconstructs counts, common-stop ordering,
CPU arithmetic, RSS/PSS maxima and exact HDR ranks. `pairs.json` takes ratios
within each repetition, then records their median/range and favorable/missing
rounds. Read-only recomputation:

```sh
python3 research/parallel-batched/verify.py /persistent/path/screen
```

Actual sync/op, duration, overlap and completion waits require a separate
instrumented pass using the same ELF. Keep those results out of rankings.
PR65/#66 external syscall probes can use the retained CPU endpoints, but
frame parsing and DWARF stack classification must match the new lane files
and coordinator. The 20-byte WAL frame header and two-write frame path remain
recognizable when the payload ends in the new 8-byte LSN.

## Original baseline and two candidates in adjacent processes

`adjacent.py` accepts explicitly named builds so S3 and S4 cannot be merged
under the same `nazo_parallel` engine name. For example:

```sh
python3 research/parallel-batched/adjacent.py \
  --variant base:nazo:/absolute/build/base/build.json \
  --variant s3:nazo_parallel:/absolute/build/s3/build.json \
  --variant s4:nazo_parallel:/absolute/build/s4/build.json \
  --variant kevy:kevy:/absolute/build/base/build.json \
  --cases changing_write:4:4096,mixed20:4:4096,changing_write:2:4096 \
  --operations 2000 --keys 1024 --out /persistent/path/adjacent
```

The default only prepares a plan. Add `--execute` once to run it; an exclusive
attempt marker prevents even a first-process failure from being overwritten.
The same Rust compiler, harness source and build flags are checked across
variants. A case/repetition holds the shared lock for all adjacent variants.
Order rotates by repetition; three rounds of four variants are not completely
position-balanced. Official Kevy is omitted from `mixed_tx` because its
unacknowledged cross-shard crash recovery does not match Nazo's contract.

The command below only recomputes retained data and never runs a benchmark:

```sh
python3 research/parallel-batched/adjacent.py --audit /persistent/path/adjacent
```

The 57-process qualified latency characterization is separately preregistered
in [LATENCY_PLAN.zh_CN.md](LATENCY_PLAN.zh_CN.md). Each active role/boundary in
each process must have at least 100,000 observations. Clocked throughput and
CPU from those processes do not replace the unclocked acceptance comparison.

## Ordinary Store and lifecycle costs

`memory_guard.py` builds the unchanged `acceptance-closed` client against the
fixed baseline and S3. It requires byte-identical ordinary `src/store.rs` and
client inputs, then runs five fixed ordinary-memory guard cases with separate
throughput/latency passes. Build receipts pin the actual compiler passed to
Cargo. All unfavorable rounds remain. The F `tx2/64` case updates two scalar
integers; 64 is a configuration field, not a pair of 64-byte transaction values.

Open/recovery and checkpoint are measured by the separate
[`parallel-cold`](../parallel-cold/README.md) probe. It uses equal acknowledged
histories, fresh processes, full-value checks, warm file cache, and separate
timing/memory passes. It explicitly distinguishes a sampled PSS maximum from
an exact peak and preserves the pre-open RSS high-water history.

The checkpoint control encoding retains a second complete snapshot buffer.
Its targeted memory follow-up is fixed in
[CHECKPOINT_MEMORY_PLAN.md](../parallel-cold/CHECKPOINT_MEMORY_PLAN.md); the
bounded-memory replay result cannot be used to hide that different phase.
