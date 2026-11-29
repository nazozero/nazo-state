# Independent static measurement review

Review date: 2026-11-29 UTC. Reviewer: the public-source/prior-art audit agent,
independent of the prototype author within this research effort. This is an
internal review, not the external independent scientific review required for
merging. No benchmark, build, performance counter session, or test was run for
this review. Only this research branch's specified prototype and runner were read.

## Verdict

The revised harness is suitable for **shared-host, fixed-slot diagnostic
experiments**. Both small corrections identified below were applied and verified
by a targeted static follow-up at commit `1f3b902` before the diagnostic batch.
Its outputs do not establish
engine superiority, a new algorithm, physical-resource isolation, steady-state
latency, or equivalence to a durable general-purpose store. The source already
states most of these limits clearly.

There is no evidence that measured stale-state preparation is hidden in setup:
the `stale` workload charges both the preliminary sweep and the subsequent
extensions to its measured foreground preparation. The newly separated
notification sweep and terminal expiry also prevent foreground-only reporting
from concealing the explicitly executed post-burst cleanup.

### Two concrete changes identified and subsequently verified

1. **Remove the unmeasured full-slot read pass between the notification sweep
   and terminal expiry.** In `foreground`, after `sweep(0)`, the loop asserting
   `s.read(k) == k` touches every record immediately before the next timed sweep.
   This artificially warms leaf storage and can displace index cache lines. The
   reported sum of the two maintenance timings therefore does not describe an
   uninterrupted burst-to-drain sequence. Existing operation-success checks,
   `terminal.removed == n`, post-terminal absence checks, and separate correctness
   tests permit removing this intervening pass without discarding the main
   measured-run sanity checks. Alternatively, describe and account for that
   extra traversal explicitly, but removing it is the smaller correction.

2. **Avoid unnecessary sequentially consistent stores in the eager-heap
   control.** Its local `bound` is only used while holding the relevant leaf lock,
   and eager writes additionally hold `maintenance`; the cleaner holds both too.
   Eager `note_deadline` and eager `repair` therefore do not need a `SeqCst`
   atomic update to communicate with lock-free observers. On common targets a
   strong atomic store can add physical cost to every changed deadline, including
   extensions for which delayed structures intentionally skip index updates.
   Using `Relaxed` access in the eager branch, or using its protected heap key,
   avoids an avoidable comparator penalty. The delayed protocol's ordering must
   remain independently justified; this recommendation does not relax it.

These are measurement/comparator corrections, not allegations of a known
semantic correctness defect. Both were outstanding in the initial snapshot.

### Follow-up verification at 02:02 UTC

Commit `1f3b90266c7b64b01c5d6f0790b087c7f4e1381a` removes the intervening
full-slot validation pass, preserving the post-terminal absence checks. It uses
`Relaxed` bound access for eager heap updates and eager repair while preserving
`SeqCst` in the delayed inbox protocol. The reviewer read both modified regions;
no execution was needed for this targeted verification.

| Changed source | Follow-up SHA-256 |
|---|---|
| `prototype/src/bin/measure.rs` | `25c645bd9cdc4cd2d5d67d4666e007ab23975867a045f857df7c3ced63d96943` |
| `prototype/src/inbox.rs` | `4b4832e4870493d90c4da34f5d057e455369247d3075da715efeba604470aa7d` |

The runner's hash remains the one listed in the initial source table. These
corrections resolve the review's two concrete pre-batch requests. No additional
blocking measurement defect was found within this static review's scope.

## Source identity

Git HEAD at review: `b3514a4dcbc100f85db14be6d7220595cb4419b9`. The prototype and
runner were untracked working-tree additions at that HEAD, so the hashes below,
not the commit alone, identify the reviewed implementation. Snapshot inspected
around 01:58–02:01 UTC; paths are relative to `research/math-physics-round2/`.

| Source | SHA-256 |
|---|---|
| `prototype/src/bin/measure.rs` | `a7115a297458d19a07e85d64f21986c57a77b01e639aaea10de4b742a4303837` |
| `prototype/src/tree.rs` | `2922eaad9c1128264a4b48b50e856c756bdb2c42159f2f28b4b9bf98f74f8674` |
| `prototype/src/inbox.rs` | `2ce814d308d9e1b79c5134698e70745107a4cdf22ecffb69a82799aa05897bf9` |
| `prototype/src/scan.rs` | `6446cf3a4ae5c103adcc67da51f43071af1bbc4182f3a536b180764bc489b435` |
| `prototype/src/lib.rs` | `6a58247db6cc230075d1bc9eeb66b764882cf6c6ace45d8a0efcd979054cd3be` |
| `prototype/Cargo.toml` | `a0849116f187e450064402ab5c43313de669a5ef30d4f0dfad2e28a155440855` |
| `prototype/rust-toolchain.toml` | `6b1cf8341d9a08d76c6deb1e9df90a0b208d0ef0d00ee05e0173e9cd4f0f425d` |
| `prototype/Cargo.lock` | `af6de88ca8aebf75e0d713db56b09dc152a1398774cd1934b72b6f100bd671b9` |
| `run_diagnostics.py` | `b102f8e6fdff5f609995509eac86201dfa5b8dff07deafcd599ced25fd4a955a` |

## Improvements verified in the revised source

| Earlier risk | Revised behavior observed |
|---|---|
| Increasing work with worker count | Runner fixes foreground work at 262,144 operations and divides it among 1, 4, and 8 workers. |
| Timing worker startup/join as useful work | Each worker returns its start/end instants; `foreground_ns` spans earliest start to latest finish. `phase_wall_ns` retains barrier/join-inclusive timing separately. |
| Calling `sweep(0)` a complete debt drain | `notification_maintenance_ns` is explicitly distinguished from `terminal_expiry_ns`; the latter uses a cutoff beyond every generated finite deadline and must remove all `n` records. Both contribute to `maintenance_ns`. |
| Unreported reset work | Maintenance-case reset time is recorded as `excluded_reset_ns`; it is not included in the reported measured lifecycle. |
| Setup field implying construction time | `population_ns` names the prepopulation plus initial normalization phase; object construction precedes it. |
| Disjoint workloads called shared uniform | The runner uses `read_partitioned`, `extend_partitioned`, and `shorten_partitioned`. |
| Shared-key resets called globally monotone shortening | The strengthened suite names the workload `reset_hot` and records that interleaving causes mixed shortening/extension. |
| Only a scanning comparison | Controls now include scan, flat global minimum, binary minimum tree, eager indexed heap, and delayed inbox heap. |
| Missing raw data and run identity | Runner retains raw operation samples, all commands, source/binary hashes, seeds, shuffled order, whole-child resource usage, and manifest completion state. |

The terminal cutoff is `FAR + ops + 1`; generated extended deadlines are at most
`FAR + ops`, while shortened/reset deadlines are smaller. For the configured
positive operation counts, the cutoff therefore covers every populated slot.
This is a static argument about the configured workload, not a claim of having
executed it during this review.

## What the timing and workload actually establish

### Phases and semantic scope

All controls use fixed stable integer slots, native `u64` values, the same
explicit-time live-record predicate, borrowed read callbacks, and per-slot locks.
The measured foreground uses `now = 0`, so records remain live until the explicit
cleaner phase. There is no key hashing, dynamic resizing, arbitrary payload
allocation, transaction, WAL, commit visibility protocol, durability, or crash
recovery in this experiment. It is not yet an equivalent-functionality comparison
with Nazo-State, Valkey, or Kevy Embedded.

Writers finish before cleanup begins. The experiment measures a burst followed
by maintenance; it does not measure writer/cleaner overlap, steady-state backlog,
expiration accuracy under ongoing writes, cleaner-induced writer tails, or
reclamation of values still borrowed by readers. The eager control can block
writers for its entire sweep while delayed controls have different overlap
behavior; that difference is outside the present measured schedule.

The measured lifecycle begins after construction/population and ends after
explicit expiry and destruction of these `u64` records. It excludes store
construction, population, final store deallocation, and the separately identified
between-round resets. Use `foreground_ns` for foreground throughput and
`foreground_ns + maintenance_ns` for this particular burst-and-expiry cycle;
neither is an unrestricted whole-engine end-to-end latency measure.

### Scaling is not an isolated change in parallelism

Fixed total operations removes a serious previous amortization bias: with fixed
operations per worker, a bounded inbox would accumulate at most `n` notifications
while total foreground work grew with worker count. That is now corrected.
However, each worker's disjoint working set shrinks from `n` to about `n/p`, its
operation count changes, and its random stream/deadline sequence changes. Cache
locality, deadline order, and trace redistribution therefore change along with
parallelism. Plot the result as scaling of this **partitioned workload**, not as
a causal measurement of synchronization alone.

For the planned `n = 16,384` and 1/4/8 workers, partition boundaries are multiples
of 64. Workers consequently do not share inbox bitmap words. This is a useful
low-contention condition, but it cannot demonstrate tolerance to interleaved
writers that modify different bits in the same word. `reset_hot` instead makes
all workers contend for one leaf; it does not isolate bitmap false sharing.
Neither observation requires adding a large test matrix before this first batch.

### Samples and tail claims

Every worker samples operation numbers 0, 128, 256, and so on. With the configured
fixed total of 262,144 operations, a run yields 2,048 foreground samples. The
nearest-rank p99.9 is the third-largest sampled value. It is a descriptive order
statistic of that small sampled set, not a precise estimate of a population tail;
three trial repetitions do not supply such precision by themselves. Keep the
existing `sample_` prefix and raw values when discussing it.

Sampling starts in phase across workers and includes their first operation.
Clock instrumentation and vector writes also contribute to batch cost. All
controls use the same policy, but absolute times describe the instrumented
workload. The merged sample array does not retain worker identity or execution
order across workers, so it cannot establish fairness or identify a starved
worker. Five maintenance rounds supply five maintenance samples, not a
steady-state cleanup-latency distribution.

## Comparator, resource, and accounting limits

The scan is a valid minimal baseline. The flat minimum control prevents quiet
root pruning alone from being credited to a binary hierarchy. The eager heap is
a useful exact-index control, but its single global writer lock is a choice of
implementation, not a universal lower bound for priority queues. It also reuses
an extra per-slot bound field; its memory number must not be described as the
minimum possible indexed-heap memory.

The delayed heap currently repairs dirty items individually and expires heap
roots individually. Dense work can cost `O(n log n)` even when a bulk rebuild or
partition-plus-heapify is `O(n)`. The Go dense-heapify precedent is already
recorded in `PRIOR_ART.md`. The first batch can expose this crossover, but its
results should not become a final comparison against a deliberately weaker
dense-maintenance implementation. The proposed evidence-driven strengthened
control is appropriate.

`wait4` measures whole-child user/system CPU and peak RSS, including population,
validation, resets, output, and process overhead. The runner explicitly says
so. Do not divide those CPU numbers by hot-phase work and present the result as
hot-path CPU cost. `index_probes` counts implementation-specific logical events,
not instructions, actual loads, cache misses, or coherent cache-line transfers.
Its accounting also omits eager foreground heap activity from sweep statistics,
although elapsed time and whole-process CPU include that work.

`layout_bytes` is the comparable known struct/array layout for the particular
implementation. `metadata_bytes` has narrower and slightly different coverage
across controls; it is not a complete comparative memory bill. Neither includes
allocator rounding, thread stacks, kernel resources, payload-owned allocations,
or transient retirement-vector capacity. Whole-process peak RSS is a separate
measurement with different scope.

The runner executes one child at a time and uses affinity, but takes the first
allowed logical CPU IDs without establishing ownership of their physical cores,
SMT siblings, caches, memory bandwidth, or NUMA resources. It correctly records
`formal_isolation_requirement_met: false`. No formal performance conclusion can
be drawn under the user's physical-isolation requirement from these diagnostics.

The manifest checks reported Rust 1.100.0 and records binary/source hashes; the
project pins 1.100.0 and Edition 2024. The build command and build environment
must remain in the surrounding research checkpoint, since the runner's current
`rustc -vV` output alone does not attest which compiler produced an already
existing binary.

## Next action

The two pre-batch corrections have been applied. Checkpoint this review alongside
the corrected source, then run the explicitly classified diagnostic batch after
the author's planned correctness and smoke checks. Preserve raw
results and any failure before choosing a targeted stronger control. This review
does not request additional broad testing or authorize a production/performance
claim. Subsequent algorithmic or timing changes require a new source identity;
they need not restart this entire review.
