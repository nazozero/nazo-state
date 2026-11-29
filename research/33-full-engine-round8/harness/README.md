# Full Store path harness — round eight

This harness compares the complete public `Store` path from F's fixed
`ac8f724` against the current root crate. `src/baseline.rs` is a byte-for-byte
copy of that commit's `src/store.rs`, including the accepted rejected-candidate
Drop fix. Both are linked into one executable. No alternative lock or reader
protocol is introduced. The separate byte contract includes Kevy Embedded
7.0.0's public `get_with` / `set` API.

## Build and invoke

Use actual Rust 1.100.0. The workspace is independent from the repository root.

```sh
cargo build --release --manifest-path research/33-full-engine-round8/harness/Cargo.toml
research/33-full-engine-round8/harness/target/release/bench-full-engine \
  native candidate pair hot 4 250000 50 64 latency 1024 16 vec
```

The positional arguments are:

```
native|bytes baseline|candidate|kevy point|pair|txchurn uniform|hot|disjoint|shard \
THREADS OPS_PER_THREAD READ_PERCENT BYTES throughput|latency KEYS SHARDS \
vec|inline|scalar
```

`OPS_PER_THREAD` must be a positive multiple of 100. Every thread completes
exactly that count and the selected read percentage. The whole phase includes
startup and the last completion; no reader or writer disappears from the count
because it was slow. Each thread warms up with 1,000 read-only operations before
the common start. No warmup mutation is mixed into the expected state.

Native cases:

- `point`: ordinary read or single-key atomic update.
- `pair`: atomic read or replacement of two values. Readers and writers both
  require equal versions; final versions are independently calculated.
- `txchurn`: exactly one of two keys is resident. A write atomically deletes it,
  inserts its partner with the next version, and destroys the old value before
  returning. Reads use the transaction path and require exactly one resident.
- `vec` uses a non-Clone native owner of a 64 B or 4 KiB heap payload. `inline`
  uses a non-Clone 4,096-byte array directly in the value. `scalar` uses a
  non-Clone `u64` wrapper and is normally invoked with `BYTES=8`.
- Native keys are selected with the same deterministic `DefaultHasher` and
  placed in equally populated exact shard groups. `disjoint` assigns one shard
  per point worker or two shards per pair worker. Pair keys always span two
  shards. `hot` is one key or one pair; `uniform` traverses all key groups.
  `shard` sends all workers to different keys in the same shard (point) or the
  same two shards (pair/churn), separating shared-lock admission from a single
  shared payload. It is admitted only for native mode.

Byte cases admit `point` with `uniform` or `hot`, `vec`, and at least 16 bytes.
All backends receive the same 16-byte keys, initial data and target data. Each
SET receives `&[u8]`; the allocation/copy and displaced-value destruction are
inside the timed operation on both sides. Nazo constructs its owned vector
before taking the shard lock, as allowed by its public API. GET is a protected
borrow through Nazo `read` or Kevy `get_with`; Kevy's copying `get` is not used.
Kevy has its normal internal hasher, so different-key sets cannot be asserted
to be shard-disjoint across engines; the byte/disjoint combination is rejected.

Writes repeatedly install a key-specific target value. The initial value
contains a different marker. Reads check the key identity and a varying payload
position, and final validation checks every byte against independently computed
whether-written state. This is an exact final-state oracle for this idempotent
SET workload, not an independent linearizability proof or a versioned SET
workload. Native updates have the stronger exact per-key version oracle.

## Measurements and limits

The independent `phases` build also retains the 64 slowest sampled operations
per role with their paired pre/callback/post/wall/thread-CPU values. These
witnesses preserve within-operation association; adding separate marginal P99
values would not identify the components of the same slow operation.

Throughput and latency passes are separate. Latency records every operation in
thread-local preallocated vectors and emits complete nanosecond histograms for
reads and writes. Quantiles use nearest rank without clock subtraction. Below
100,000 samples for a role, `p999_ns` is null; `empirical_p999_ns` remains a
reproducible descriptive rank, not evidence of a stable service tail. Timing is
closed-loop service duration, not fixed-arrival response latency.

The report contains process CPU, per-thread CPU, voluntary/involuntary context
switch deltas, CPU affinity, start and finish lag, RSS/PSS, and construction,
validation, drain and Drop durations. Context switches do not identify the lock
responsible for a wait. CPU minus wall time does not measure cache-coherence
traffic. The source/ELF and any PMU or sampling evidence must be bound separately
by the campaign runner.

The full lifecycle clock covers engine construction/population, thread
preparation, completed work, validation, explicit drain where applicable, and
Store destruction. It excludes initial creation and later destruction of the
borrowed key and expected-payload fixtures. It includes resource-observation
and worker-management overhead, so it is not a sum of library-only instructions.
Memory snapshots also include the harness, threads, allocator and (in latency
mode) sample vectors. Cross-contract native/byte lifecycle numbers are not a
head-to-head engine ranking.

Byte teardown first removes each resident key synchronously and checks size
zero. This ensures Kevy's payload destruction is observed. Kevy retains empty
table capacities and its final Store Drop uses an unjoined free thread; those
last container allocations and other background teardown may outlive the
returned Drop. The JSON `cleanup_scope` makes this boundary explicit. No
complete allocator-reclamation parity with Nazo is claimed.

## Admission and census

`smoke.json` records 84 small debug semantic admissions, not performance
measurements. Their receipt hashes describe source snapshots and the debug ELF;
the campaign must independently freeze and bind actual compilation inputs before
formal timing. Do not use a development admission as the final source freeze.

The `census` feature adds constructor/destructor counters only to native
payloads. Its independent debug run checks the number of births implied by the
operation trace and that all births have been destroyed after final Store Drop.
It changes layout/drop instrumentation and adds shared atomic operations; its
reported times are explicitly inadmissible for performance. The normal binary
contains no such lifetime counters. Aggregate conservation is not a proof of
per-object exact-once destruction; the root lifetime tests provide the targeted
object-level checks. Allocation census is a separate artifact.

## Diagnostic callback-boundary feature

Build a separate executable with `--features phases`; never use its throughput
or latency as a winner ratio. The ordinary build compiles out the module and all
callback hooks. In the feature build, every 1,024th operation per worker is
sampled. Other operations check a thread-local enable flag at callback entry
but perform no additional clock reads. This is a systematic sample, not a
random sample; operation-mix sampling frequencies can differ slightly from the
whole trace.

The worker records operation wall duration and thread CPU. RAII callback entry
and exit stamps split visible callbacks into `pre_callback_ns`, `callback_ns`,
and `post_callback_ns`. The three intervals sum exactly to that sampled
operation's wall interval. Prefix includes hashing, lock admission and lookup;
it cannot identify pure lock wait or cache-coherence traffic. Callback includes
user observation and any replacement construction. Suffix includes publication,
unlock, synchronous native destruction and return. Stamp and thread-clock
measurement costs remain present and are not subtracted.

Native read/update/pair callbacks and public byte read callbacks are visible.
Byte SET has no public callback, so it has operation wall/CPU samples but empty
phase distributions and an explicit `missing_callback_samples` count. The
harness does not bypass Kevy's public API to expose its internals.

`phases-smoke.json` checks the sampling counts, exact sum of visible phase
histograms to operation wall totals, and absent byte-SET callback stages. These
are semantic admissions, not hardware findings. `census-smoke.json` separately
checks native constructor/destructor conservation under its instrumented build.
