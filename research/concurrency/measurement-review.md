# Independent measurement review

Review target: the fixed-cell experiment, not an engine performance claim.
No benchmarks were run and no implementation files were changed by this review.
The reviewer had previously frozen the baseline/source studies. The Acquire/Release
variant is rejected on independent memory-model reasoning and is **not** eligible
for accepted performance results, regardless of native stress outcomes.

Inspected source snapshots:

- `kernel/src/bin/measure.rs` SHA256 `740d897ce9b37f819fcf57f706a34b6eb71a7eb6560a164828e605602a4ec550`
- `kernel/src/lib.rs` SHA256 `1049de74b51076517b2e9e967951cf8c2cff10bbd1eb211546e55138f5bfef04`
- `kernel/README.md` SHA256 `2cedbb57d915ef3e63c0b104b854bfd7c69f148c351e907f83e9b8b27ab94770`

At inspection, the root `src`, `Cargo.toml`, and `Cargo.lock` had no differences
from baseline `306d40af3cbf2fa591ddc7735064078ce2000903`. The Store dependency
is a path dependency, so a future run must recheck that fact and record its actual
source revision. Subsequent fixes should be recorded as addressing this review;
these hashes identify the reviewed pre-fix version.

## Decision

**Post-fix disposition: accepted for the declared screening experiment, with the
interpretation limits below.** The two required harness corrections and AR
exclusion were independently re-read before any measurement. They resolve R1,
R2 and R3; the original findings are retained below as the review record.

The experiment is suitable for deciding whether a **restricted, fixed-scalar
read mechanism** deserves follow-on research. Do not interpret mixed-operation
latency quantiles as write or read quantiles.

The equal-cell lock control is an appropriate mechanism comparison. The full
Store row can provide context, but it cannot isolate synchronization or establish
an engine-level speedup. There is no evidence here yet about generic zero-copy
borrows, dynamically allocated values, owned-value removal, TTL, persistence,
reclamation, or long-running stability.

### Verified pre-run corrections

The re-read `measure.rs` has SHA256
`3f13fa5d97a5ebb0f7241813171a067c81a2c0c94c6690125816423ccb495c03`;
the re-read kernel README has SHA256
`38fc753d680bfb462d3212afd608657b89b57a9dbec47f2f2947de127a3f4dd2`.
The kernel implementation hash is unchanged from the snapshot above.

- Measured RNG state is reset from the recorded run seed and worker index after
  warmup, so all backends consume the same deterministic measured prefixes.
- Separate ready/start barriers surround publication of one `OnceLock<Instant>`.
  Each measured workload uses that origin for the stop condition and elapsed
  result. The reported maximum elapsed now includes barrier wakeup/start skew
  and yields the common-origin last-completion denominator.
- The CLI accepts only `packed-sc`, `rwlock`, and `store`. The README records AR
  rejection and distinguishes its retained falsification code from accepted data.
- Sample vectors reserve capacity in advance of the loop, reducing reallocations.
  The reservation occurs after the common origin, so that allocation is included
  in measured throughput but not per-operation samples; this is small fixed
  per-worker setup and remains a disclosed scope difference.

`run_matrix.py` was also inspected at SHA256
`f84dedaeec9ad7047a7fd3bc27af013d312a4efae9a4323ade165a617acf139b`.
Its accepted matrix has 216 cases (3 backends × 8 scenarios × 3 thread counts ×
3 repetitions), with deterministic shuffled order and a recorded per-repetition
seed. It records compiler/OS/CPU information, process affinity, source and binary
digests, and per-child wait4 user/system CPU and peak RSS. The latter are explicitly
whole-process quantities including startup, warmup, validation and sorting, not
resources of only the measured 750 ms interval. The process wall field also
includes polling/reaping overhead. Per-worker CPU pinning is not claimed.

Remaining nonblocking report requirements: label `max_ns` as a sampled maximum;
label pooled mixed-workload percentiles as mixed; do not use whole-process CPU
time divided by timed operations as a precise per-operation CPU cost; retain the
cell footprint and full Store context distinctions. Adding Cargo.lock/manifest
digests and the contents of a CPU quota file when present would improve future
reproduction, but the current recorded environment should not be represented as
bare-metal topology or guaranteed exclusive CPU ownership. If writer-specific
latency is a conclusion sought from the results, add kind-separated samples or
the fixed-writer case before making that conclusion.

## R1 — Measured request prefixes currently depend on backend speed

**Finding:** `run` passes the same mutable RNG state through the 200 ms warmup
and measured `workload`. The number of random advances during a time-based warmup
is backend- and schedule-dependent. Identical CLI seeds therefore do not produce
identical measured operation/key prefixes. The stationary workload distribution
can still be comparable, but the README's identical-workload intent is stronger
than what the current harness delivers.

**Minimum fix:** derive a deterministic per-worker measured seed afresh from the
recorded run seed after warmup. Use a separate warmup seed or discard its final
state. The duration-based measured runs will still execute different-length
prefixes, which is appropriate for saturation throughput; their prefixes should
at least be generated by the same deterministic stream.

Warmup also leaves different counter values because different numbers of updates
complete. For this particular kernel, no TTL, allocation, branch or value-dependent
logic depends on the counter except equality/overflow checks, so these differing
starting magnitudes are not a material confound at the short specified duration.
Record this rather than claiming identical initial measured contents. A reset is
only necessary if future workloads become value-dependent.

## R2 — No shared measurement origin or deadline

**Finding:** the barrier aligns readiness, but each worker calls `Instant::now`
inside its own measured workload after it returns from the barrier. The reported
denominator is the maximum of those private durations. It does not include
release-to-start skew. A delayed worker can start late and continue after other
workers stop; summing all work and dividing by the longest private interval can
overstate aggregate throughput over the actual run makespan and change the
contention exposure of the late worker.

The current design becomes particularly sensitive under oversubscription or
scheduler pauses. This is not fixed merely by printing the largest private elapsed
time: the missing quantity is a common origin.

**Minimum fix:** after all warmups complete, publish one common `Instant` (for
example through a shared `OnceLock`), derive one common deadline, and have every
worker use it. Record each worker's start offset and completion relative to that
origin; use last completion minus common start for throughput. A two-barrier
implementation is also valid. Do not place a shared atomic timestamp increment
inside each timed operation.

The 256-operation stop check is disclosed and can remain, provided measured
elapsed rather than nominal duration is used. A blocked operation may overshoot
substantially, and no stop check can cancel it safely. Record overshoot and retain
that fact as a liveness observation. If overshoot is a sizeable fraction of the
750 ms run, investigate that concrete configuration rather than silently clipping
the result to the intended duration.

## R3 — Exclude rejected AR measurements by construction or manifest

The inspected CLI and README still list `packed-ar` as an experimental member of
the matrix. Native assertion success cannot rehabilitate a rejected memory-model
variant. Keep it only as a clearly named negative/diagnostic implementation, or
remove its measurement selection. At minimum, the accepted-run manifest and
summary must enumerate only `packed-sc`, `rwlock`, and contextual `store`.

An explicit rejection in the README and result parser is sufficient; there is
no need to erase the failed idea from the research record.

## R4 — Latency sampling has a narrow interpretation

The harness samples every 1,024 operations with worker offsets. Timing begins
after RNG/key selection and before the backend operation. It includes backend
work and the assertion/black_box branch for that operation, but excludes most
harness loop work. The code obtains the elapsed value before pushing the sample
into its vector. Its measured latency and throughput therefore describe different
scopes, intentionally but currently only partly documented.

Several qualifications are necessary:

- The samples pool reads and writes. A 95%-read scenario's p95/p99/p99.9 is a mixed
  distribution, not a writer latency or a reader latency. If the question includes
  write regressions or starvation, record the sampled operation class and report
  read and write counts/quantiles separately. A fast read path must not hide a
  delayed writer behind many cheap reads.
- Periodic operation sampling is not random time sampling. Worker offsets reduce
  synchronized instrumentation but do not remove possible alignment with batching
  and scheduler patterns. Do not describe these quantiles as unbiased population
  estimates. The random operation stream makes catastrophic aliasing less likely
  in this small kernel, but does not prove its absence.
- The statistic printed as `max_ns` is the **maximum sampled** latency. Rename it
  `sample_max_ns` or label it explicitly in all result tables. It is not the
  maximum latency of every operation executed.
- p99.9 requires enough samples to mean more than one extreme observation. Print
  sample counts and show the raw per-run quantiles; suppress interpretation of
  thinly sampled tails. Three short repetitions are screening evidence, not a
  stable production-tail estimate.
- This is a closed-loop saturation experiment. A waiting worker stops generating
  new requests; none of its percentiles measures latency under a fixed independent
  arrival stream. The README already states this correctly.

There is no need to replace the harness with a complex latency framework. A
second local sample vector or a sampled kind tag suffices for operation-specific
results. Reserving sample storage before the measured interval removes vector
growth from timed throughput, but the same per-operation sampling frequency
already taxes both kernels; allocation is a precision issue rather than an
obvious source of a false packed-kernel win.

## Workload and correctness checks

### What is comparable

Packed and locked kernels use the same 4,096 fixed scalar identities, index pairs,
64-byte cell padding, callback arithmetic, pair equality checks, and transaction
key ordering. Both callbacks execute once after acquiring their complete declared
footprint and return staged scalar replacements. The measured inputs use valid,
distinct, ordered index pairs, so differing out-of-bounds/duplicate error APIs do
not affect these runs.

The point-hot-read comparison is the cleanest initial read-side coordination
experiment: one scalar load/retry path versus the read-lock pair, with no generic
hash table or dynamic lifetime problem. Pair snapshots add double collection on
one side and ordered shared guards on the other. Those are legitimate competing
ways to implement the same restricted snapshot, not an attempt to hold the
instruction sequence constant.

### What assertions establish

Every observed pair read checks equal values. Each update checks equality of its
input pair and increments both elements. After workers join, the final sum is
checked against twice the warmup plus measured update count. This catches many
fractured reads and lost updates for this workload. Joining workers makes the
untimed final single-cell sum safe from concurrent changes.

These assertions do not prove linearizability, exhaust weak-memory executions,
or detect every combination of compensating errors. They cannot justify the AR
variant. Independent model/proof evidence is still required. As a cheap untimed
improvement, check final equality for every pair as well as the sum, especially
for the write-only scenarios that have no measured snapshots. Keep the stronger
model checking separate from throughput instrumentation.

The 31-bit generation must not wrap. This is explicitly rejected by the kernel
before the callback. Result acceptance should verify that no run failed with
exhaustion; the representation is unsuitable for an indefinite hot-cell service.
The README's approximately 35.8-minute bound at one million successful updates
per second is the correct scale and materially limits applicability.

### Missing but useful discriminating case

The mixed hot scenarios distribute writes probabilistically among all workers.
They can show overall contention, but they do not isolate a continuously
competing writer from several pure readers. If the initial result would justify
further generic-ownership work, add **one fixed writer plus remaining pure
readers on the same pair**, with separately counted throughput and sampled
latency per role. This directly exposes writer progress under reader-dominated
access. It is a concrete next experiment, not a prerequisite for every read-only
screening result.

## Memory layout and resource charge

`Line<T>` has 64-byte alignment. `AtomicU64` and `RwLock<u32>` both fit within a
single such line, giving the advertised 262,144-byte cell array for each backend
on the inspected target assumptions. `storage_bytes` exists but the measurement
output does not call it. Emit/assert the observed value rather than treating
alignment as a measured RSS value. Total process memory also includes code,
thread stacks, counters and sampled latency vectors.

Equal padding controls neighboring-cell false sharing; it intentionally grants
both implementations a large per-scalar footprint. It does not establish a
compact production layout advantage. Adjacent cells may still interact through
cache prefetch/topology effects. The active working set varies materially:
point-hot touches one cell, pair-hot two, disjoint at most two cells per worker,
and uniform reads the full array. Present those scenarios separately.

RNG generation, modulo, branches, assertions and loop bookkeeping are shared
harness costs. They can dominate a very short atomic read and compress observed
speedup. A throughput number is therefore for this checked operation loop, not
the latency of a lone atomic instruction. A harness-floor control or generated
assembly inspection is only needed if interpreting an unexpectedly small
single-thread difference; it need not become another mandatory test suite.

## Full Store is contextual evidence only

The full baseline Store includes RandomState hashing, routing through 256 shards,
hash-table lookup, native records, general callbacks and transaction allocations.
Its existing read-only transaction acquires write locks. Those costs and stronger
general capabilities are deliberately absent from the fixed-cell controls.
Comparing packed versus Store alone cannot attribute a gain to reader RMW removal.
Use packed versus equal-cell RwLock as the primary synchronization evidence.

Store also creates a fresh randomized hash state for each process. The CLI seed
does not pin its shard mapping, so logically disjoint worker pairs can collide in
shards and the hot pair may occupy one or two shards in different runs. This is
acceptable in a clearly contextual row with repeated measurements, but not an
identical physical-workload claim. A future focused Store experiment should fix
or record its hash mapping separately.

## Resource and reproducibility requirements for accepted evidence

The binary itself does not record compiler build, commit, CPU topology, affinity,
CPU time, or runnable competitors. The external run manifest must record those,
with actual start/end wall times and repetition order. Thread counts above the
available CPU allowance are oversubscribed experiments and must be identified.
Record whether another researcher or benchmark was using the same host; otherwise
host interference can masquerade as a tail or fairness regression.

The packed kernel spins/yields whereas parking_lot can park. Throughput and
latency alone therefore do not establish lower CPU or energy cost. Per-process
user/system CPU time is a useful low-cost addition, particularly for write-heavy
and reader/writer contention. Per-worker operation extrema expose some imbalance
but do not prove starvation freedom.

Three shuffled 750 ms repetitions are reasonable screening runs after warmup.
Retain each small aggregate row, the seed, and the actual elapsed interval;
report medians plus spread. Do not silently discard noisy runs. Additional runs
are justified only when a particular unresolved crossover or unstable effect
would change the research decision.

## Acceptance wording

A defensible positive conclusion would be:

> On the recorded host and workload, the SC fixed-scalar protocol reduced the
> measured cost relative to an equally padded per-cell RwLock control. This
> supports investigating whether a related read path can survive the separate
> ownership, reclamation and publication obligations of generic state storage.

A negative or mixed outcome is equally useful. The data cannot establish a new
algorithm, a universal coordination lower bound, a full nazo-state speedup, or an
advantage over another state engine with equivalent complete functionality.
