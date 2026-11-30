# Independent review of the inherited persistence experiment

Reviewed fixed source and evidence:
`fea801e0e62a8936300f9520768d37836c7986ab`.
Original measured source:
`64edb1cb2b4b1203873b284272819c745368bd77`.

This is a source and retained-data review. No new timing, compilation, fault
experiment or external publication was performed by this reviewer.

## Conclusion

The inherited adverse observations are real entries in a complete experiment.
They are not yet causal proof that writev or lazy persistence clocks intrinsically
regress either workload. The experiment changed both mechanisms together,
randomized each Nazo instance's shard mapping independently, and did not measure
the write/sync/queue/scheduler phases during those observations. Retain all old
data, but use a new, declared ablation and phase diagnosis before deciding the
next production change.

## What the old experiment established

Source: [runner](../../persistence-minimum-cost/run.py),
[benchmark](../../persistence-minimum-cost/bench/src/main.rs),
[main CSV](../../persistence-minimum-cost/evidence/formal/main_runs.csv),
[extreme tails](../../persistence-minimum-cost/evidence/formal/extreme-tails.json).

- The complete main matrix contains five workloads, five implementations and
  three repeats. Every run has 100,000 successful calls and exact whole-value,
  cardinality and recovered-state checks.
- Baseline and candidate are linked into the same release binary; their
  production durability contract, frame bytes and serialized payload bytes are
  unchanged by the original candidate.
- Candidate/baseline order is AB in repeats 0 and 2 and BA in repeat 1. They are
  adjacent within each workload block. Scenario and external-control group
  order is shuffled deterministically. This is not an all-baseline-then-all-
  candidate experiment, although it has only three pairs and unbalanced AB/BA
  counts.
- For 64 B / one worker, P95, P99 and P99.9 increase in each of the three paired
  observations. P99 values (baseline -> candidate, microseconds) are
  `166.527 -> 174.079`, `155.647 -> 198.527`, and `136.703 -> 152.831`.
  CPU/op falls from `15.5 -> 14.6`, `14.7 -> 14.2`, and `15.0 -> 14.2` us.
- For 4 KiB / four workers, rate falls in all three pairs:
  `13179.384 -> 12871.697`, `11547.108 -> 11536.318`, and
  `11736.734 -> 11264.057` calls/s. The second difference is only about 0.09%.
  P99 and P99.9 are worse in the first pair and better in the other two.
  Therefore this is not a uniform shift of every recorded latency percentile.
- The 4 KiB logical WAL growth is identical, 413,700,000 bytes per measured
  run. Increased logical bytes cannot explain its candidate/baseline difference.

The point of retaining these observations is to constrain adoption, not to treat
three signs as an invariant of the algorithms. The 100,000 operations are
temporally coupled samples inside one run, not 100,000 independent trials of an
implementation-level performance effect.

## Causal gaps that matter for this task

### 1. Independently randomized contention topology

The benchmark calls `DurableStore::open_with_shards` for each separate process.
[DurableStore](../../../src/durable.rs) constructs `Store::with_shards`, which
[Store](../../../src/store.rs) implements with a fresh `RandomState::new()`.
The seed and key-to-shard map are neither fixed nor recorded. Disjoint worker
key partitions do not imply disjoint shards. At 256 keys / 256 shards, different
processes can have different cross-worker shard collisions, bucket layouts and
transaction lock sets. These can alter the number of concurrently ready WAL
frames and the caller-driven group-commit schedule.

This is a potential confound, not proof that it caused the observed difference.
It cannot explain contention in a single-worker run, although local bucket/cache
layout can still differ. The old map cannot be recovered from the saved data.

A diagnostic control can preserve the default production hasher while making
the tested topology equal: reuse a cloned RandomState across paired instances
inside one benchmark process through an explicitly benchmark-only construction
hook, or use a clearly labeled fixed-hasher snapshot solely for diagnosis.
Record actual key-to-shard mapping and collision counts. Do not silently change
production hashing or call fixed-hasher results production-default performance.
A one-shard diagnostic is an inexpensive alternative for eliminating random
shard routing, but changes the concurrency contract of the workload and must
not replace the ordinary 256-shard acceptance panel.

### 2. No same-host factorial separation

The formal comparison changes both four-frame vectored submission and lazy
wall/monotonic-clock capture. C1 writev-only and C2 combined local pilots occur
in different campaigns and are not a factorial ablation. The old report
correctly disclaims causal attribution to either component.

The smallest explanatory matrix is baseline, lazy-clocks-only,
single-frame-writev-only, and four-frame-writev, with exact inputs and at least
balanced order. The old combined candidate remains an explicit reference.
Normal acceptance needs the selected minimal candidate against the unchanged
baseline, not every exploratory variant forever.

### 3. Syscall counts do not expose the relevant time distribution

The separate strace counts are only 64 B workloads (1,024 measured calls), cover
the complete process, and are not filtered to the WAL descriptor or timed phase.
They prove fewer submission calls and unchanged sync policy, not a reduction
in write or sync latency. Their four-worker group sizes are influenced by
strace. They cannot diagnose the 4 KiB regression.

New separate diagnostics should record actual WAL bytes and writes per sync,
batch-size distribution, write wall time, sync wall time, queue residence, and
post-sync wake/publication time. Associate slow operations with their own phase
durations or ticket/batch; comparing unrelated P99 values is not a decomposition.
Single-worker 64 B is particularly valuable: there is no follower queue or
application shard contention, so its latency can be divided directly into
serialization/preparation, submission, synchronization and return work.

### 4. CPU profile includes initialization and full recovery

The follow-up profile has 181/202/88 user-mode samples for baseline/candidate/
Kevy, 999 Hz, and covers the complete command. Nazo deserialization samples
are from reopen/replay, not the ordinary write path. It also excludes kernel
execution and blocked time. See the inherited
[profile review](../../persistence-minimum-cost/evidence/profile-followup/REVIEW.zh_CN.md).

Vec<u8> Postcard serialization is a valid direction to inspect, but the sample
percentages do not quantify its steady-state write cost. Collect phase-scoped
CPU or a separate stage-timing run; do not pool its intrusive timings into the
normal performance panel. A byte-specific Serde representation can test an
encoding hypothesis, but changing the benchmark's stored type is an explicit
representation change, not a transparent improvement of generic V.

### 5. Environment and resource attribution are incomplete

The original guest has four logical CPUs representing two cores with SMT.
Workers share the process affinity set; they are not bound one per physical
core. The environment snapshot reports a KVM guest and an ext4 mapper-backed
filesystem, not a verified isolated device. It has no per-run scheduler,
pressure, steal-time or device service-time intervals. `cpu.max` was unavailable
at the probed root path; no effective nested cgroup quota was established.
None of these facts demonstrates that interference caused the regressions.

CPU is measured in /proc ticks. At CLK_TCK=100 and 100,000 operations, one tick
is 0.1 us/op. The 4 KiB paired changes are -0.2, +0.1, and -1.0 us/op; the first
two are only two ticks and one tick respectively. Retain tick uncertainty when
describing small CPU effects. Thread/process CPU clocks or getrusage at phase
boundaries would provide finer observation without extra per-operation work.

## An explanation already constrained by the retained data

Unequal worker completion is real, but the 4 KiB regressions are not merely one
straggler extending an otherwise equally fast run. First-to-last finish spreads
are about 64/36 ms (baseline/candidate, repeat 0), 41/77 ms (repeat 1), and 46/47
ms (repeat 2); each is below 0.9% of its full run. Repeat 2 slows every worker by
roughly the same 0.35 s, while the full elapsed-time difference is 0.358 s.
This rules out an explanation based only on a changed last-worker drain tail
for that repeat. It does not identify a write, sync, scheduling or group-size
cause. The exact source is the retained `worker_finish_ns` arrays.

## Minimal experiment recommendations

1. Freeze source/binary identities and an ordered, balanced matrix before
   measuring. Use the shared timing lock and keep all attempts and failures.
   Start with the two questioned workloads plus one mixed50 guardrail; expand
   the selected candidate to all five original workloads before delivery.
2. Diagnose one-worker 64 B and four-worker 4 KiB separately. For the latter,
   record batch sizes and matched shard topology. Do not solve single-worker
   sync-tail noise by introducing group waiting or a dedicated writer.
3. Measure stage costs in a separate executable/configuration and retain paired
   total/phase observations. On-CPU profiles alone cannot explain fdatasync
   wall time or follower blocking.
4. Keep exact logical bytes/recovery checks, warm/cold recovery labels and
   default-hasher acceptance runs. Use a tmpfs run only as a diagnostic control
   that removes real persistence latency; it cannot pass durability acceptance.
5. Prefer removing a demonstrated allocation/serialization/submission step.
   Reject new strategy modes, delays or thresholds if the full-path panel does
   not show a clear benefit with CPU and tails included.

## Competitor contract audit

The inherited [comparability matrix](../../persistence-minimum-cost/COMPARABILITY.md)
sets a defensible narrow successful-path comparison: established file namespace,
successful synchronous acknowledgements and complete atomic single-key/two-key
blind writes. It does not claim identical complete fault contracts.

- Kevy 7.0.0 `Always` may expose new memory state after sync error. Multi-shard
  `atomic_all_shards` has a retained partial-recovery counterexample. Keep tx2
  restricted to one-shard `atomic`; do not label that result a general
  cross-shard durability equivalent.
- Redis/Valkey AOF `always` synchronize before normal responses. Ordinary
  incremental SET/MSET AOF has a different corruption/integrity contract from
  Nazo frames. Include transport/client/server resource costs and preserve the
  no-auto-rewrite bounded-append scope.
- The primary Nazo baseline/candidate comparison retains the full same
  contract. Full-contract external equivalence cannot be manufactured by
  reducing Nazo checks or ignoring known failure differences.

The original 75-run panel is a complete bounded append comparison, not a
long-term maintenance, open-arrival SLO, physical power-cut or universal
cross-product superiority result. This review found no reason to weaken its
correctness oracle or to discard its negative observations.
