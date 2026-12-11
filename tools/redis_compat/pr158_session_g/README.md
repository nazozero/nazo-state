# PR #158 · Session G finite algorithm experiments

This directory adds an independent driver and controller for TimeSeries and
TopK experiments. It does not alter production dispatch, seed visibility,
features, persistence, precision, or the previous performance tools. A script's
presence is not an executed result. Actual build and run receipts must be
published separately with each accepted production change.

The initial G reference is PR head
`3207c15d75d926846fde6d3e368d4de81a4dca3d`; checked main is
`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`. Main does not provide the same
EmbeddedCommands surface. Use the frozen PR reference for the three-surface
algorithm comparison, and retain any later integration parent as its own source
identity.

## Inherited work

The existing `docs/convergence/pr158-resume-20261211` records already establish
the TimeSeries and Probabilistic compile closures, their default/reduced API
boundaries, and four Write/Sync × RESP2/RESP3 full→reduced→full native roundtrips
per module. TimeSeries has nine independent capability configurations and 842
wire observations; Probabilistic has ten and 938. Those O0 results establish
their recorded correctness scopes. They do not measure full-build runtime
throughput, CPU or memory. Do not rerun all those matrices for a change confined
to an unchanged-format bit reader or a loop-invariant arithmetic expression.

Retain the eight-byte TimeSeries RDB `memoryUsage` cache difference and its
strictly RDB-only comparator qualification. Native raw bytes, absolute expiry,
no-evict metadata and failed-operation atomicity still have their original
strict checks. The separately described Native TimeSeries transport/old-peer
large-timestamp failures are not solved by these local algorithm changes.

The earlier 273-cell Native panel used a smaller Native feature set. The
270-cell shared-environment diagnostic still had an exact-ELF A/A mixed50
throughput difference of +6.552%. Its data remains evidence of uncertainty, not
a correction to subtract from new A/B measurements. Existing list-payload,
no-op accounting and main-relative regressions remain unaccepted or unresolved
under their original scope.

## Build identity and feature contract

`build.py` freezes source HEAD/tree/diff/untracked-file hashes, exact compiler
commands and identities, every Cargo artifact's actual features, rlib/ELF
SHA256 values and the driver source SHA256. Its research profile is **O3,
LTO off, debug 0, CGU 128** for both arms. It is distinct from the normal
ThinLTO release build. Do not compare these rows against another profile.

The primary Native driver links the same full production core feature union as
the default service: fixed-clock/persistence, key-watch, JSON, Search, Vector,
TimeSeries and Probabilistic. The server and EmbeddedCommands include all
default production capabilities. Optional experimental `research-uring` and
`sharded-bytes` are not silently added to this contract. A separately requested
all-features experiment needs its own explicit feature identity and comparison.

Each source needs its own target directory unless an existing immutable Cargo
artifact cohort has been proved equivalent. `--reuse-cargo-json` only links new
drivers; the caller must first verify that those artifacts match the nominated
source, toolchain, profile, dependency graph and actual features. The JSON path
alone is not proof of source equivalence. Never use an unrelated cached rlib
because its name happens to match.

Typical commands, executed only inside the shared build window:

```sh
python3 tools/redis_compat/pr158_session_g/build.py \
  --repo /absolute/frozen-parent --output /absolute/g-parent-build \
  --target-dir /absolute/g-parent-target
python3 tools/redis_compat/pr158_session_g/build.py \
  --repo /absolute/frozen-candidate --output /absolute/g-candidate-build \
  --target-dir /absolute/g-candidate-target
```

Use `CARGO`, `RUSTC`, and `CARGO_HOME` to select the verified Rust 1.100.0
toolchain and populated offline dependencies. The driver has no new crate
dependency. Its three compilation modes are:

| Executable | rustc cfg | Linked product libraries |
|---|---|---|
| Native | none | exact full-production `nazo_state` rlib |
| EmbeddedCommands | `embedded_commands` | exact `nazo_state` and `nazo_state_server` rlibs |
| TCP client | `wire_only` | none; the exact same client ELF serves every arm |

The controller rejects missing or unequal feature records, mixed profiles,
changed driver source, and changed binary SHA256 values. Build the parent and
each independent candidate with the same final driver. Bit I/O, streaming TWA
and TopK changes should first be measured independently; a combined gain does
not erase a component's regression.

## Workloads and exact business oracles

All inputs, argument vectors and request frames are prepared before the ready
barrier. Every timed reply is checked. The final state is checked again outside
timing. Native uses public APIs; EmbeddedCommands uses `command`; TCP uses
public RESP2 commands. Native and service timings are separate accounting
boundaries and are never divided by one another as if they were equivalent.

| Workload | Timed work and oracle |
|---|---|
| `kv-get` | One GET of a 32-byte value, exact bytes; ordinary full-build unused-capability control. |
| `kv-set` | Two SETs alternating different 32-byte values, exact success replies and final bytes. |
| `hll-cached-dense` | One cached PFCOUNT over a normal dense HLL created with 4,096 public PFADD inputs. Exact frozen-parent estimate and complete HYLL bytes are checked. |
| `hll-cached-sparse` | One cached PFCOUNT over a normal sparse HLL created with 128 public PFADD inputs. Same independent estimate/encoding oracle. |
| `hll-refresh` | Bounded DEL, PFADD of one element, PFCOUNT cache refresh. All three commands are timed; the primary numerator counts one PFCOUNT, and P99 covers the complete three-command batch. |
| `hll-pfadd-existing` | One PFADD of an existing element in the same 4,096-input dense HLL; exact zero-change reply and unchanged cached encoding. Shared decoder control outside the cached-PFCOUNT branch. |
| `hll-missing` | PFCOUNT on an absent key; count zero and final GET nil, including reopen. |
| `ts-range-regular` | One full range over binary-exact repeating values and regular timestamps; every timestamp and value bit checked. |
| `ts-range-irregular` | One full range over deterministic irregular timestamp deltas and signed finite floats with varying mantissas/exponents; every timestamp and value bit checked. |
| `ts-upsert-regular`, `ts-upsert-irregular` | Up to eight existing positions, alternate-value update then restoration, with no same-value write; complete final range equals the initial data. |
| `ts-append-regular`, `ts-append-irregular` | A bounded append lifecycle: DEL, TS.CREATE, then POINTS monotonic TS.ADD calls. Reset/creation time is included. Both all-command and append-only numerator rates are reported. |
| `ts-twa-regular`, `ts-twa-irregular` | Full-range TWA queries over multiple buckets. Expected results are computed before timing by the frozen materializing implementation; actual Native calls the current library's `weighted_average`. |
| `ts-twa-trailing-nan` | One large bucket with a long NaN suffix and no following valid neighbor. This explicitly exposes any extra reverse scan in the streaming candidate. |
| `topk-collision-high` | Legal width=1, depth=4, k=1 collision stress. Resident count=100,000, decay=0.9. Each public INCRBY uses INCREMENT, default 1,024. Its established probability expression underflows to exact zero, so replies and visible final counts have an exact oracle. |
| `topk-collision-small` | The same collision state with amount=1, checking overhead where repeated exponentiation does not dominate. |
| `topk-matched` | Width=256, depth=4, decay=0.9; existing resident item increments by one, no collision. Final count includes warmup and timed commands. |
| `topk-decay-one` | Decay=1 and deterministic counter transitions, with a restoration step in every batch. At INCREMENT=1 the exact eviction replies are checked; at larger amounts the temporary count remains below the heap floor. |

`POINTS` defaults to 1,024 for queries/upserts, 128 for the bounded append
lifecycle. These are declared cases, not product special cases. Change points,
input distributions and increment size only as separate predeclared cohorts.
The high-collision speedup is a worst-case repeated-arithmetic result; it cannot
represent average TopK workloads or all probabilistic families.

HLL cohorts use fixed input sizes recorded in `hll_elements`, along with
`hll_expected_count` and `hll_encoding`; `POINTS` does not change HLL inputs.
The expected count is the frozen parent estimator's exact output, not the
input cardinality. The driver embeds the original 3207 add/hash, estimator
and encoder implementations, so its source SHA covers the complete oracle.
PFADD setup uses at most 14 elements per command on all surfaces. Setup checks
the dirty encoding before the first PFCOUNT, then checks the refreshed encoding;
final and reopen checks compare complete GET bytes as well as count. No special
internal protocol, PFDEBUG, preloaded synthetic object or alternate store is used.
The refresh lifecycle is an end-to-end cache-miss control with reset costs included;
its P99 must not be presented as isolated PFCOUNT latency. Dense/sparse cached,
missing and existing-element controls each time one command per batch.

The seed-only internal TopK protocol commands are intentionally unavailable to
public clients. This driver does not make them accessible or invoke replay mode.
Native supplies a fixed seed once at creation through its existing public
`set_seed` API, then naturally advances and persists the random state on every
collision command. Repeating the same seed at each command would repeatedly
encode the same bytes in the zero-probability case and could test an unrelated
same-value path. Service commands retain their ordinary random seed ownership. Exact old/new state and
RNG progression across nonzero probabilities require the separate fixed-seed
algorithm differential tests. The deterministic public collision cases do not
replace those tests.

For TimeSeries, NaN inputs use the canonical NaN and the ordinary parser. The
regular and irregular range cases contain no NaNs or infinities. The production
bit-exact differential tests should independently cover signed zero, special
float bit patterns, width/word boundaries, timestamp extremes and malformed
input behavior.

## Finite paired runs

Coordinate the build and performance windows through PR #158 before execution.
No compilation or independent benchmark may overlap these runs. Pass the
agreed cooperative lock with `--lock`; a lock inside one namespace is not proof
that physical host CPUs are exclusive. Retain visible scheduler/steal/resource
uncertainty and an A/A control where needed. The controller never kills another
session's process.

Example targeted full-build panel:

```sh
python3 tools/redis_compat/pr158_session_g/run.py \
  --role parent=/absolute/g-parent-build/manifest.json \
  --role candidate=/absolute/g-candidate-build/manifest.json \
  --output /absolute/g-results/topk-memory \
  --storage /absolute/ext4-g-data \
  --server-cpus 0-3 --client-cpus 8 \
  --surfaces native commands tcp --modes memory \
  --workloads topk-collision-high topk-collision-small topk-matched kv-get \
  --increment 1024 --blocks 3 --ms 1500 --min-samples 1000 \
  --lock /absolute/agreed-heavy.lock
```

The maximum public increment is a separate finite cohort:

```sh
python3 tools/redis_compat/pr158_session_g/run.py \
  --role parent=/absolute/g-parent-build/manifest.json \
  --role candidate=/absolute/g-candidate-build/manifest.json \
  --output /absolute/g-results/topk-maximum-increment \
  --storage /absolute/ext4-g-data \
  --server-cpus 0-3 --client-cpus 8 \
  --surfaces native commands tcp --modes memory \
  --workloads topk-collision-high --increment 100000 \
  --blocks 3 --ms 1500 --min-samples 100 --max-samples 100 \
  --lock /absolute/agreed-heavy.lock
```

The latter deliberately reports insufficient P99 samples and may not reach the
duration target. It is an extreme-work diagnostic, not a tail-latency pass.
The default campaign requires both the requested duration and minimum sample
count, subject to a hard time/sample/WAL cap. Insufficient runs are retained and
marked, not silently dropped or rerun until favorable.

For persistence, choose the changed write workloads and `--modes write sync`
with the same input contract on both arms. Logical WAL bounds are conservative
and based on whole values rather than a candidate's possible savings. Default
WAL budget is 512 MiB per run. A large sample/point request can hit that budget;
the receipt preserves its sample and duration limitations. Existing general
crash/publication/fault-injection tests remain the source of those guarantees.

### Independent untimed acknowledged-state control

The cyclic performance batches restore their initial visible values. Reopening
those final values alone cannot prove that every intermediate acknowledged write
was persisted. The zero-probability TopK workload also has unchanged visible
counters; its public DUMP representation must not be assumed to expose its RNG.

`durability.py` is a separate finite correctness control and contributes no
performance numbers. It writes 17 monotonically increasing timestamps above
2^53 with distinct finite values, ends KV writes with a unique final value, and
checks TopK matched increments totaling 39. Interleaved certain-failure
collisions advance Native RNG state. After all operations have returned, it
reopens and checks every sample, the final KV bytes and the full matched count.
Native snapshots use complete `Sketch::encode` bytes, including RNG; the
controller compares their bytes exactly before and after reopen. TCP and
EmbeddedCommands use DUMP bytes and make no claim that those bytes include RNG.

```sh
python3 tools/redis_compat/pr158_session_g/durability.py \
  --manifest /absolute/g-candidate-build/manifest.json \
  --output /absolute/g-results/untimed-durability \
  --storage /absolute/ext4-g-data --server-cpus 0-3 --client-cpus 8 \
  --lock /absolute/agreed-heavy.lock --budget-seconds 30
```

The default is six controls: Native/EmbeddedCommands/TCP × Write/Sync. The lock
is nonblocking and noninheritable. Every owned server exits before the lease is
released; a time-limit exception preserves the incomplete evidence. Omit
`--lock` only if the controller's parent already holds that same lease. This
still establishes process-reopen behavior, not fault-injection or power-loss
guarantees, and must be read with the established full-core/service WAL tests.

## Metrics and evidence boundaries

The controller records the exact plan/order, all build manifests, actual
features, source/ELF/helper identities, each raw run, raw histogram bins, raw
before/after process-clock and RSS/PSS observations, checksums, original failure
logs, and acknowledged-final-state/reopen results. Failed runs preserve their
database files and original errors. Summaries contain every paired ratio and
the median of those ratios; adverse observations are never removed.

P99 is nearest-rank **whole-batch closed-loop** latency including API execution,
response parsing and verification. A batch is one query or collision increment,
two KV SETs or decay-one increments, up to sixteen upserts, or an entire bounded
append lifecycle. `batch_commands` records the actual count. This is not an
open-loop arrival-to-completion latency result. Fewer than 1,000 batches makes
`p99_reportable=false`; even 1,000 samples are not a confidence guarantee.
Histogram quantization is below 0.1% above its exact small-value range.

Process CPU uses Linux process clocks at the ready/measured barriers. Native
and EmbeddedCommands CPU/RSS/PSS include the driver, input frames, returned
results and the touched 512 KiB histogram. TCP CPU/RSS/PSS cover the server;
client wall time still includes its real parsing and verification. RSS/PSS are
endpoint observations; peak RSS includes setup and must not be treated as a
measured-interval allocation peak. No allocation cost is subtracted.

TCP persistent runs kill their own server after replies and final checks,
restart the same data path, then verify the same final checksum. Native and
EmbeddedCommands close normally before the separate reopen. This is process
recovery evidence, not physical power-loss evidence. `wal_file_bytes` is logical
file length, not device bytes written. Long-term stability, all probabilistic
families, all feature combinations, cross-platform performance and global
Pareto optimality require their own evidence.
