# P9: first unavailable shard, bounded relinquishment

## Fixed inheritance and question

The receiver is F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`. P8
`59527a8b240287a2d679ae6d805c5463b75e9806` and U
`d97179f6e91dece403cab8a4dd0498abdec0f0fb` are inherited evidence, not measurements
of this source. See [recovery](RECOVERY_F_U.md) and the independent
[coordination review](audit/COORDINATION_SOURCE_REVIEW.md).

Before the transaction has observed any table state or invoked its callback,
holding a lower shard while waiting for a later shard excludes unrelated ordinary
reads. The candidate relinquishes that prefix on the **first** unavailable later
shard, waits for that shard with no other guard, then completes the original
ordered blocking acquisition. There is no retry loop, pivot, new lock, global
counter, deferred owner destruction, or change to commit/publication.

This removes one specific waiting interval. The fallback may encounter another
conflict and retain a prefix again. It is not a general nonblocking transaction
algorithm and is not starvation-free. `try_write` can also fail on queued-only
PARKED state. The added CAS/reacquisition can lose on short conflicts; measurement
must decide whether there is any net benefit.

An unbounded pivot candidate was rejected before measurement because two writers
can livelock under fair scheduling. A full upgradable acquisition merely moves
reader-drain blocking into the upgrade phase. Neither is admitted to the panel.

## Admission

- Exact Rust 1.100.0 / Edition 2024; source and actual ELF hashes are frozen.
- Full inherited correctness, persistence/recovery and crash-parent tests,
  fmt and strict Clippy, plus native cyclic partial-overlap/whole-state ownership.
- A separate Linux diagnostic first observes a transaction sleeping in a kernel
  futex before probing an earlier shard. Candidate must allow the ordinary read;
  unmodified F8 and F8 with P8 reverse release are expected negative controls.
- All callback/TTL observation/commit/publication occurs only after a complete
  lock set. All successful native retirement remains synchronous after unlock.
- No existing main/F/U/S source is modified. Delivery is a patch against F8.

## Normal complete-path panel

Three implementations are linked into one normal ELF: F8, F8 with P8 normal
reverse release, and F8 with this admission candidate. The baseline snapshots
preserve all production source files; package names alone distinguish Cargo IDs.

The 15 cases are: ordinary bytes 1-worker mixed50, 8-worker mixed20 (80% reads),
8-worker mixed50, 8-worker pure read; native Vec64 original Keep-transaction hot
pair; Vec64 pair-write/ordinary-point-read hot, shared shard pair, uniform and
disjoint; partially overlapping Vec64 pairs; inline4096 hot and disjoint pairs;
scalar all-256-shard transactions with ordinary reads; Vec64 transaction churn;
and scalar hot pair pure writes. The four byte cases also include Kevy Embedded
7.0.0 through its borrowed-read byte contract. Original pair Keep reads remain
explicitly distinct from ordinary `Store::read`.

Every condition uses three repetitions and separate throughput/latency passes.
The exact call counts, deterministic shuffled order and CLI are in PLAN.json,
generated before the first formal run. Each write is one complete public call;
1/2/256-key calls are never conflated. Native version changes and all final keys
are checked. Complete native Store Drop is reported separately; per-operation
retirement stays inside each call. Kevy payload drain and delayed empty-table
cleanup remain explicit contract differences.

Each role keeps exact nearest-rank nanosecond distributions. P99.9 is qualified
only at >=100,000 samples. Latency and throughput outputs cannot substitute for
one another. Match repetitions directly; do not multiply median ratios or select
faster reruns. The new partial-overlap/full-shard controls are not old experiments.

## Persistence and diagnostics

A separate small bin uses the same three complete DurableStore implementations,
unchanged WAL/Committer, newly created directories on the workspace filesystem,
sync acknowledgment and clean reopen verification. The formal durable control
compares F8 and the candidate at 1/4/8 workers, with exact commands fixed in
PLAN.json. It does not claim a power-cut experiment or merge S's WAL candidates.
Low-sample single-worker P99.9 remains unavailable.

Raw process/thread CPU clock snapshots, context switches, per-thread finish
span and available schedstat texts are retained. CPU windows differ; they are
not forced to reconcile by rescaling. Obvious nonmonotonic/impossible CPU or
missing outputs fail qualification. Schedstat sums are overlapping worker time,
not individual-tail attribution or exact blocked time. No hardware coherence
traffic is inferred from these observations. Software profiling is attempted
separately; unavailable PMU events are reported, never fabricated.

CPU qualification is fixed **before formal execution**, without fitted tolerance:
all clock values/deltas must be present and monotone; every worker's CPU delta
must be no greater than its enclosing wall interval; summed worker CPU must not
exceed the enclosing process CPU; process CPU must not exceed phase wall times
the nine available guest CPUs. Worker wall brackets enclose both CPU probes.
Any raw violation is retained and marks that process's CPU metric unqualified;
there is no rescaling, subtraction, exclusion from the raw inventory, or rerun.
The runner's `complete` means exit/oracle/call-count success only. It is distinct
from CPU qualification and from the role-specific 100,000-sample P99.9 gate.

## Isolation, evidence and decision

Every build and complete child lifecycle, including setup/verification/Drop and
archive work, holds `/tmp/nazo-state-round5-timing.lock`. A job's attempt receipt
is durable before spawning; failures/timeouts are retained and never retried to
select a better result. Disk pressure stops unattempted jobs without erasing
successful or adverse data. Physical host exclusivity/NUMA/PMU remains unverified.
This guest reports AMD EPYC 9V74 with CPUs 0-8; old Xeon performance is not pooled.

No hot-path result can compensate for an ordinary-path regression. Default
promotion requires complete correctness and all normal controls, with no
consistent three-repeat ordinary-path throughput/CPU or P99/P99.9 regression.
Three repeats provide descriptive ranges, not confidence intervals. Material
instability, unqualified CPU or incomplete required cases prevents promotion.
A rejected candidate remains a reproducible diagnostic result; it is not merged
into a receiver merely because the source is small.

The final report must state separately: a source-proven mechanism, the controlled
progress observation, normal performance, the duration/correctness of persistence
control, and unresolved environment/SLO limits. Ordinary U mixed20 contains no
transactions or checkpoint; this work cannot claim to have explained that tail.
