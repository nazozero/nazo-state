# Session G: finite Native TimeSeries protocol comparison

This is an independent TCP experiment for the already published Native TS shard
protocol. Its presence is not an executed result. It does not edit the earlier
G algorithm harness, production code, storage, persistence, or feature flags.
The files are prepared for an isolated hosted job; no service build or local
performance run was performed when this scaffold was written.

## Inherited components

- `tools/redis_compat/pr158_performance/run.py`: service startup/cleanup conventions,
  allowed CPU-mask parsing, process CPU/RSS/PSS sampling, and client barriers.
- `tools/redis_compat/pr158_performance/driver.rs`: fixed latency-histogram
  geometry and ready/measured barrier convention.
- `tools/redis_compat/wire.py`: binary-safe RESP observations, preserving bulk
  bytes, errors, array order and numeric types.
- `tools/redis_compat/timeseries_cluster.py`: the existing canonical comparator.
  For the selected queries it sorts only unordered outer keyed/set results.
  It does not round timestamps, normalize float payloads, omit labels, or accept
  a different number of samples.
- The Native TS real-socket tests supply the explicit two-shard topology and
  the retained-source/open-compaction-bucket correctness fixture. This panel
  does not rerun the earlier Redis/mixed-cluster compatibility matrix.

The controller records the exact SHA-256 of these inherited source files.
This also inherits the prior A/A warning: an observed old mixed50 difference of
6.552% is uncertainty evidence, not an adjustment to subtract from new rows.

The Native controller uses a local Memory-service launcher with an explicit
`CONNECTION_LIMIT=32`, independent of the unchanged CPU affinity. It preserves
the inherited startup readiness, timeout and cleanup behavior, records every
actual argv and CPU mask in `server-command.json`, and retains the oracle/control
sockets while opening fanout and timing-client connections. The limit is the
same for every baseline, candidate and TimeSeries-off service; it is not a worker
count or a change to the measured client concurrency.

The first hosted run, [48772482798](https://github.com/nazozero/nazo-state/actions/runs/48772482798),
used the inherited helper's `len(cores)` as the service's positional connection
limit. With one pinned CPU, the retained oracle socket occupied the only slot.
The first legacy probe received `ERR max number of clients reached` in response
to `SELECT 7`, before sending `TS._LOCAL`. That interop check did not complete;
no performance samples were collected. The complete original artifact is
`session-g-native-ts-48772482798-1`, artifact ID `16518022340`, ZIP SHA-256
`a6a42948bd2beadf948b4d6b375f092034f134fe2ba08c27813d4924bd358946`.
This launcher repair resumes the unfinished study with the same product pins,
profiles, workload oracles, affinity and fixed A/A and A/B schedule.

## Exact arms and control patch

The baseline is `fd4f648f7c6a4225071186e6448045717e7799e8` plus the **single
Coordinator::distributed function hunk** in `baseline-distributed.patch`.
This inherits A's no-allocation predicate on both sides so its gain cannot be
attributed to the Native protocol. The baseline retains the old Lua transport.
`baseline-control.json` records the source-file before/after hashes, the patch
hash and the exact candidate predicate hash. The patch has not been applied to
any shared product worktree by this experiment's author.

The candidate pin is
`c7b15a78da72346f3a70eeaec6bd81065baa7faa`. Relative to the initial
`f0ba1b4a44818959d818ba3cc8b9eb84a098b494` checkpoint, it changes two test inputs
to include ENCODING and retains the original CI failure evidence; product code
is identical. The subsequent checked-topology
validation and its normal-path cost remain part of the protocol's necessary
correctness boundary. Do not silently remove them from only one arm. A later
tests-only CI repair can be selected with `--candidate-commit FULL_40_CHAR_SHA`
after verifying that its production source is identical. The chosen SHA is
recorded and checked against the clean source/build receipt; the matched A
predicate is checked again. Do not pass or silently build a moving branch name.

Prepare a separate clean worktree at the baseline pin, apply this patch, and
use the existing build-manifest machinery. Preserve `source.patch` and the
original HEAD; this controller expects the baseline's uncommitted production
diff to be only the named file. An optional source-manifest refresh is allowed.
The candidate worktree must be clean at its explicit pin. Build both arms at
the same absolute source path, then use `git worktree move` to preserve each
completed source at a distinct frozen path. Pass these paths with
`--baseline-validation-source` and `--candidate-validation-source`; do not edit
the original build manifests. The controller records the original build path
and explicit validation path, then checks HEAD, tracked diff and all untracked
file hashes against the immutable receipt. It also checks the entire baseline
control file and the candidate's matched predicate against their expected
SHA-256 values. Without relocation options it validates the recorded build path.

Both service binaries must be compiled on the same runner with the same exact
compiler/profile/override contract and complete default production features.
The controller accepts the existing G or PR158 build-manifest formats, verifies
the server ELF hash, actual Cargo artifact feature sets, the core full-service
feature union, compiler identity and recorded profile settings. It refuses a
reduced-feature service, `research-uring`, a changed ELF, a mixed profile, or a
different client source. Build the services serially before measurement; no
compile or unrelated benchmark should overlap the panel. A custom hosted build
adapter must retain the same source/profile/artifact fields; a binary path by
itself is not an identity receipt.

The shared client is pure Rust/std and has no product dependency. Build it once:

```sh
python3 /absolute/native-ts-perf/build_driver.py --output /absolute/wire-build
```

`RUSTC` may select the same pinned compiler used for both services. The helper
records the full command, compiler identity, source and ELF hashes, and preserves
the original compiler log on failure. Its O3/LTO-off client profile is constant
across arms and separate from the service profile.

## Finite panel

Each service uses the complete default build. A fresh process is seeded through
public commands before each arm. The first two controls run with **one service
and no TS distributed topology**. A second service then receives the odd-index
series, which are deleted from the coordinating node. The coordinating node
retains the even-index series and declares an explicit two-shard topology.
It therefore executes both the local and remote query path. There is no third,
empty coordinator process and no external Redis dependency.

The default data set has four series per raw-data cohort, each with 1,024
compressed points. Regular timestamps start at 1,700,000,000,000 with a 1,000
step. The compression-cost cohort uses plausible nanosecond timestamps starting
at 1,700,000,000,000,000,001 with a 1,000,000 step, all below `i64::MAX`.
Constant, exactly representable values make this an explicitly favorable
compression cohort; it does not represent every floating-point distribution.

Each regular index also has a source and a SUM compaction destination. Eight
points fill an open bucket, while retention and small uncompressed chunks
remove early source samples. The correct open sum is 36. This exercises the
real persisted aggregation context with ordinary exactly representable
millisecond timestamps.

| Workload | Execution path | Purpose |
|---|---|---|
| `kv-get` | Single service, GET | Unused TS/probabilistic capability control |
| `ts-range-local` | Single service, TS.RANGE | Ordinary compressed TS path control |
| `queryindex` | Two shards, TS.QUERYINDEX | Label scan and key-only fanout |
| `mget` | Two shards, TS.MGET WITHLABELS | Last samples and labels |
| `mrange-regular` | Two shards, raw TS.MRANGE | Regular millisecond range |
| `mrange-aggregate` | Two shards, SUM/64,000 buckets | Query aggregation |
| `mrange-latest` | Two shards, TS.MRANGE LATEST | Retained source/open bucket context |
| `mrange-large-regular` | Two shards, raw TS.MRANGE | Equivalent compressed DUMP versus 16-byte native sample transport |

Every raw timestamp and float is first checked against the deterministic input
(`u64`/Python integer timestamp and exact f64 bit pattern). The standalone
service's complete public response is frozen before the data is split. Both
arms must match the same canonical standalone result, and each sharded result
must match it before timing. Every measured reply is compared byte-for-byte
with that arm's complete decoded/captured public oracle. Errors, shorter
responses, extra/missing points, label changes and numerical differences cannot
be counted as successful faster operations. Final public replies are checked
again after timing.

The large-nanosecond raw-range cohort is timed **only after equivalence succeeds**.
The old implementation chooses a compressed DUMP in this case; the candidate
transmits 16 bytes per point before envelope overhead. Its extra network bytes
or a performance regression remain an explicit result. Ordinary smaller
timestamps take the old Lua sample path and are a separate cohort.

After each suite, a separate large-nanosecond **LATEST** fixture repeats the
known old-peer/context counterexample. The remote standalone public query is
the oracle; the candidate must match it. The baseline's result or explicit
error is retained as a correctness observation. Neither its latency nor an
error-response throughput is part of this panel's performance comparison.

## Timing and accounting boundaries

An untimed preflight checks both service arms, including all oracles, byte
routes and the correctness-only counterexample. It creates no timing/CPU
ratios; `--preflight-only` stops after these checks and marks the result as
non-performance evidence.

There are four exact-ELF A/A pairs at 1 second per cell, followed by four balanced
A/B blocks. Both use the fixed order AB, BA, BA, AB; A/B windows last 1.5 seconds.
Each window tries
to collect at least 1,000 responses, has a 15-second hard sampling ceiling, and
records any unmet time/sample condition. Workloads are deterministically
shuffled within each arm's local/sharded phases. All raw negative results remain.
The overall controller budget is declared at 900 seconds before execution. It refuses to start a
window that cannot fit; partial pairs and an incomplete run remain explicitly
marked, and no timed-out panel is reported as a complete comparison. There is
no runtime budget extension or automatic retry.

Each cell has its own A/A gate, computed only after retaining all four pairs.
Every pair must meet its sample/time requirements, have at least 1,000 samples
per arm and have finite positive metrics. Median paired ratios must be within
0.95–1.05 for throughput, server CPU/op, client CPU/op, combined service RSS and
combined service PSS, and within 0.85–1.15 for P99. The server/memory/latency
tolerances inherit the already declared G experiment; the same CPU tolerance
also covers this client's explicitly measured CPU. Zero or nonfinite CPU is
retained and invalidates the gate; no division by zero or sample deletion can
make it pass. An invalid/noisy cell skips only its own A/B timing, and is
inconclusive. Other predeclared cells continue. A/A is never subtracted as a
bias correction. Completing the finite schedule does not imply all cells were
eligible, and no automatic adoption follows from a passing gate.

The client uses one persistent public socket, pipeline one and a closed loop.
This measures completed-query throughput and response latency at that load; it
does not establish peak concurrency or an open-loop P99. The product's own
per-query remote connection setup is inside the measured path. All request
frames, expected replies and histogram pages are prepared before the ready
barrier. The timed interval includes write, complete read and exact comparison.
Histogram insertion and loop overhead remain in wall throughput. P99 is a
nearest-rank upper histogram bound (bin error below 0.1%); 1,000 samples is a
reporting minimum and does not imply a tight tail-confidence interval.

At the ready barrier, the controller samples the coordinator, peer when active,
and client process CPU clocks and memory, then releases the client. It samples
them again when the measured barrier arrives, before the final oracle and
histogram serialization. Per-process timestamps expose the small sequential
sampling boundary differences. Server CPU is the sum of both active service
processes; client CPU is reported separately. RSS/PSS are barrier snapshots.
VmHWM is the process-lifetime high-water mark, including setup and previous
cohorts, and is not mislabelled as a query allocation peak.

Public request/reply bytes are counted exactly by the client. Inter-shard bytes
are observed in **three separate untimed requests** through a transparent local
proxy, including actual AUTH/SELECT/MULTI/ACL/protocol frames when present. The
raw application bytes and parsed command names are retained. This verifies that
the baseline uses EVAL_RO and the candidate uses TS._LOCAL. TCP/IP headers,
retransmissions and kernel framing are outside this application-byte count.
The proxy terminates and the coordinator is reconfigured to the direct peer
address before any measured window; proxy latency/CPU is not hidden in or
subtracted from the results. Inter-shard costs are calibrated observations,
not invented per-PID network counters or exact timed byte totals.

## Execute on the isolated runner

```sh
python3 /absolute/native-ts-perf/run.py \
  --repo /absolute/harness-repo \
  --baseline-manifest /absolute/baseline-build/manifest.json \
  --candidate-manifest /absolute/candidate-build/manifest.json \
  --baseline-validation-source /absolute/frozen-source-baseline \
  --candidate-validation-source /absolute/frozen-source-candidate \
  --driver-manifest /absolute/wire-build/manifest.json \
  --coordinator-cpus 0 --peer-cpus 1 --client-cpus 2 \
  --output /absolute/native-ts-results
```

Use allowed CPU IDs from that runner; the client mask must be disjoint from
both service masks. Explicitly overlapping service masks are recorded, rather
than pretending they are independent cores. The default selects three allowed
logical CPUs. The provided source and ELF manifests, CPU masks, host identity,
source hashes, planned order, all histograms, process samples, paired ratios,
raw byte audits, public oracles, correctness counterexamples and original
failure text are retained. Summaries do not delete regressions or use A/A as a
correction factor. Every service and client is closed in `finally`/context
cleanup; no shared lock or external process is acquired or killed by this
controller.

This panel measures Memory TCP query execution only. The protocol does not
alter the storage format or WAL contract; the product's actual CI persistence,
failure-fencing and feature-boundary tests remain separate required evidence.
Do not infer Write/Sync throughput, power-loss guarantees, EmbeddedCommands
fanout, other platforms or production concurrency from these short rows.

## Pre-execution review receipts

`python3 preflight_checks.py` exercises zero/negative/nonfinite CPU, incomplete
or duplicate A/A pairs, duration/sample failure, fixed median thresholds,
complete feature unions and public seed syntax. It starts no product process
and does not compile or perform a performance load. `rustfmt --check` and
Python AST/CLI checks are additional static gates, not substitutes for a real
client build or a full-service run.

The first independent static read found that TS.CREATE needs
`ENCODING COMPRESSED` / `ENCODING UNCOMPRESSED`. The three fixture sites were
corrected using the Native TS agent's real CI failure evidence. No product
behavior or expected result was relaxed. Real Rust compilation and full-service
smoke/timing remain pending until the hosted job executes.
