# Native lifetime experiment contract

Parent: #33, `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`.
Compiler: Rust **1.100.0**, Edition **2024**, LLVM **23.1.5**.
Freeze executable sources and the contract before timings. Each completed
campaign must bind the exact commit, source hashes, Cargo.lock, compiler,
binary hash, commands, order, affinity and environment to compact numeric data.

## Hypothesis and operation boundaries

The target is the complete native-object publication/lifetime path. A smaller
scalar installation count is not an accepted substitute. Candidate proofs
must separately establish acquisition before first dereference, snapshot
atomicity, stable addresses, ownership transfer, safe retirement and reuse.

Read: acquire one coherent state, dereference real non-Clone native payloads,
reduce data into an observable checksum, then release its protection. No
speculative read of an unprotected object is admitted. Both hot short borrows
and deliberately retained borrows are required. Allocation and arbitrary
destructors are outside the short read only if the API actually keeps them out.

Write: construct/move the supplied values, allocate required storage, admit the
operation, publish, and perform the algorithm's ordinary retirement work.
Deferred destruction remains a charged lifecycle cost: report a separate final
drain and retained-object counts, never call unbounded deferred work free.
Pure publication with preallocated inputs may be a labelled decomposition but
cannot replace the full path. Preparation closures must have identical retry
and exactly-once/at-least-once semantics in a given comparison.

## Required matched controls

| Track | Candidate and controls | Restrictions |
|---|---|---|
| Immutable whole-state borrow | Candidate; ArcSwap 1.9.5 `load`; `RwLock` borrowed guard | RwLock can block writers throughout the borrow; report this progress difference |
| Retained immutable ownership | Candidate retained guard; ArcSwap `load_full`; `RwLock<Arc<State>>` clone under read lock | All keep the acquired state valid while later publications proceed |
| Native partial replacement | Candidate and an Arc-owned per-object state with the same unchanged-object sharing | Copying payloads or replacing unchanged values weakens equivalence |
| Conflicting updates | One, two and four writers, three readers; same logical overlapping operation | Replacement and read-modify-write are distinct contracts; lost increments are not accepted |
| Paused acquisition/borrow | Deterministic barriers at named stages plus bounded publications | Distinguish a pause before protection from a protected reference; do not infer progress from timed stress |

ArcSwap and a simple paid lock control are mandatory. Crossbeam, Seize and
Papaya are not present in the initial dependency cache; absence does not
justify treating known hazard/epoch mechanisms as novel. Available controls
must be pinned in Cargo.lock. Previous Registry Lock/Arc bridge can serve as a
compatibility cost reference, but it is not the strongest baseline by itself.

## Minimum decisive matrix

First validate and measure one root and one complete native state, with 1, 7
and 64 members where the candidate supports them; touched payload sizes 64B
and 4096B. Keep distinct logical changes and noop policy explicit. Avoid
crossing all parameters before the first cost discriminator is understood.

1. Single-thread read and full replacement: warmup, no clock inside the
   throughput batch, then a separate latency pass.
2. Zero writers plus 1/3 readers, and 1 writer plus 1/3 readers. Report achieved
   write and aggregate read rates together. This isolates the acquisition
   cost from conflicting writer admission.
3. 2/4 overlapping writers plus 3 readers, after an appropriate theorem and
   deterministic correctness test exist. Report retry/failed-CAS/admission
   counts and actual completed writes, not attempted operations.
4. A held old state over thousands of replacements and a held reader during
   slot/address reuse. Verify payload and stable addresses, exact live/drop
   counts and final drain. Record RSS/PSS in an independent untimed run.
5. A partial-update/deletion/layout transition, if implemented, with a reader
   retaining an old layout. Charge directory and native-owner maintenance.

Tests of dynamically changing members/layouts must not be described as
complete-map evidence unless arbitrary keys, exact collisions and lookup costs
are actually exercised. A native group is still a scoped group.

## Timing and machine-code discipline

Use an escaping backend receiver and observable checksums. Inspect the actual
optimized timed loops, not only detached instruction probes: required atomic
accesses, actual native payload loads, release, allocation and destruction must
remain where the contract charges them. LTO removed a control in round four;
the rejected data remain a warning, not reusable measurements.

Choose reproducible balanced/randomized variant order across at least three
repeats. Preserve every admitted condition, every repeat and reversals; never
rerun merely to obtain better medians. Keep throughput and latency passes
separate, disclose timing overhead and sampling ratio, and record sample counts.
Writer latency fields are null when unsampled. Aggregate reads/s inverse is
not individual-call latency. Per-run P95/P99/P99.9 summaries are medians and
full min/max ranges across runs, not pooled quantiles or confidence intervals.
No service-SLO claim without a declared arrival process and queues.

### First executable campaign

`scripts/run_campaign.py` invokes `prototype/target/release/bench`; it never
rebuilds the executable implicitly. Default budget is 300 seconds, with three
repeats and 180 ms measured windows. There are 32 declared workload conditions,
each with three backends and distinct throughput/latency processes. Conditions
are shuffled by a recorded seed; backend order rotates across repeats so each
backend occupies every order position for a condition. Per-process timeout is
30 seconds. No outlier rejection is applied.

All writers increment the value at exact key 0; failed conditional proposals
are destroyed and retried until one update succeeds. The independently checked
final sum of all values must equal the pre-window sum plus successful writes.
Inputs are known pure payload constructors, not user callbacks silently retried.
Readers use a full-cycle stride across all keys. Payload is non-Clone, owns
touched 64B/4096B storage, and every read checks the selected byte against its
version. The state contains 8, 64 or 1024 keys. This is a native immutable-map
path with exact integer keys, not a claim about arbitrary application key cost.

Both controls use a sorted cached-hash directory, RandomState hashing,
partition_point and exact-key equality, matching the candidate's lookup
organization. The baseline Entry carries key, value and optional deadline;
unchanged native Entries are shared by Arc. Separate processes obtain separate
RandomState seeds and hence different directory permutations. Their algorithmic
organization matches; exact physical placement and hash values are not paired.
Small differences cannot be uniquely attributed to the lifetime protocol.

Point reads release the root before reading their selected native object. The
candidate narrows its slot certificate; ArcSwap/RwLock clone the selected Arc.
Whole-snapshot reads retain their respective root protection through iteration.
RwLock's whole-snapshot path clones the root Arc and releases the lock before
reading payloads, so the measured borrow does not block later writers.

The throughput clock is checked once per 64 reads or 16 successful writes;
reported elapsed times include the final block and its possible overrun.
The separate latency process samples point reads 1/64, whole snapshots 1/1 and
writes 1/4. A sampled write includes its complete unsuccessful retry sequence.
Quantiles include Instant overhead; sample counts govern how little can be
inferred about P99.9 in a short window. The latency-process operation rate is
not substituted for unsampled throughput.

The candidate runs its collector on vCPU0 with a 200 microsecond sleep after
each pass; actual pass counts and measured collector time are recorded. Other
workers use distinct vCPUs1..7. The main coordinator also uses vCPU0 while
waiting for joins. Controls use an idle collector loop; their ordinary Arc
destruction is charged to the thread that releases ownership. Every run reports
a final collector pass after workers finish, plus retained-view/object counts.
Retained objects may be current-state objects whose original birth views were
retired; a nonzero count is not automatically unreachable garbage. Domain drop
occurs before the benchmark process exits and is covered by the runner's whole
process CPU/wall time, not by individual-call latency.

Use fixed real durations after warmup and cap each subprocess. Initial smoke
is at most 60 seconds; freeze a targeted campaign before its execution. No
physical exclusivity, topology or NUMA claim follows from a successful vCPU
pin. Record affinity failures and wall-time overrun as failed admission, not
silently accepted samples.

Initial host inspection: x86_64 guest exposes vCPUs 0..8; `/proc/cpuinfo`
reports Xeon Platinum 8573C and hypervisor. Sysfs CPU topology and cgroup quota
files are absent. A fresh self-only cycles `perf_event_open` probe is required
in the execution receipt; absent PMU access means cycles/instructions/cache
misses/coherence traffic remain unmeasured. Address/64 support may be recorded
as an exact structural fact but not relabelled measured coherence traffic.

## Independent acceptance

Before interpreting timings, independently verify the API equivalence, source
and binary identities, all returned counts/checksums and machine-code paths.
Recompute all reported summary numbers from compact raw rows. Negative controls
and paused-reader counterexamples belong beside favorable cases. Stress is
not a Rust weak-memory proof. Real file sync is not power-loss evidence when
the observed filesystem is tmpfs. A result may motivate a new representation
without establishing a generally superior engine.

## C2 targeted follow-up, frozen after C1 data

C1's original executable/data remain bound to their own checkpoint. The C2
benchmark adds optional trailing arguments `total_writes_per_s` (default 0,
saturated) and `background|inline64` (default background). The new runner is
`scripts/run_followup.py`, writing separately to `results/followup/`.

Build the same C2 source twice: default features as `bench-sc`, and
`--features release-narrowing` as `bench-release`. Preserve both binaries and
their SHA-256 hashes. The feature variant reports backend `cut_release`, and
the default reports `cut`; the runner checks this identity. The root
announcement/validation and collector scan remain SC. Only the independently
reviewed certificate narrowing and return stores differ in the ordering
experiment. These are separate binaries from one source checkpoint, not the
same binary or a change to the fixed C1 measurements.

The ordering matrix is deliberately small: 8/64-key point reads with one reader
and no writer, a 64-key whole snapshot with one reader, a saturated 64-key
one-writer/three-reader point workload, and the latter at target 100k writes/s.
The first four compare SC and Release variants; the paced condition also has
ArcSwap and RwLock controls. Payload is 64B throughout this matrix. The
no-catch-up pacer sets its next start to the actual start plus one period.
After a scheduling delay or slow operation it does not issue catch-up writes.
It records skipped whole periods and actual achieved throughput. An offered
100k/s does not imply all implementations achieved equal write pressure.

The severe C1 4096B write-path regression motivates a separate collection
experiment: 8/64 keys with one writer/no readers, plus 64 keys with one writer
and three readers. Compare default-SC background collection, default-SC
writer-inline collection after every 64 successful writes, and the two normal
Arc baselines. This jointly changes collection placement and batching policy;
it is not a uniquely isolated test of cross-thread deallocation. Batch 64 is
fixed before running, not tuned from results or promoted to a new algorithm.
Only one writer is admitted in inline64 mode. Its sole collector capability
exists for the entire window; no background worker concurrently claims it.

Inline collection belongs to the 64th write's measured service time. C2's
separate latency process therefore samples **every write**, avoiding alias
between the earlier 1/4 periodic sampler and batch 64. Read sampling is
unchanged. Throughput remains unsampled and its rates are the comparative
throughput observations. All policies wait for readers to finish before their
final drain. The phase wall interval includes final collection; the lifecycle
interval runs from immediately before the coordinator enters the start barrier
through final state validation and destruction of the domain/current native objects. Final destruction and
final-drain times are separately recorded. Starting before that barrier conservatively includes any remaining worker setup
and barrier wait. It prevents an unscheduled coordinator from starting its clock
after workers have already done measured work. This is not a hardware-global
service-arrival timestamp; whole-process wall time remains separately recorded.

The runner reports completed writes divided by that lifecycle interval, plus
whole-process CPU/wall time. Collector observations record the maximum owned
retired-view count before its pass, and maximum retained views/objects after
a pass. These are **observed maxima**, not continuous peak allocations or
the uncut predecessor chain growing between scans. They cannot substitute for
an RSS/PSS census or an exact global live-object counter.

There are 24 backend/condition combinations, three repeats and separate 1s
throughput/latency processes: 144 invocations, approximately 144s plus setup and
retirement tails, capped at 300s total/30s per process. Two-variant order is
alternated, and four-variant order rotated across three repeats; the latter
does not cover all four positions equally. Preserve actual order, all cases,
all reversals and the different observed write pressures.
# C3: publication-edge support discriminator

This addition does not change any C1/C2 result. Their sources remain the exact
commits recorded in their receipts. C3 compares the existing tracing collector
against the new `edge-support` collector, with `release-narrowing` enabled in
both builds. Acquisition, immutable directory construction, native payload
representation, exact-key comparisons and root CAS remain common.

Two separate experiments answer different questions. `edge.rs` / `run_edge.py`
use fixed successful update counts with a held initial Root or one held Entry,
normal or constant hashes, sparse replacement and small full replacement.
The diagnostic payload includes allocated 4KiB storage and per-object native
destruction checks. This is a sequential complete-path discriminator with live
guards, not a concurrent scalability result. Its lifecycle includes native
initialization, all mutations/reads/collections, final guard release, validation
and Domain destruction. Common diagnostic ledger preparation is outside that
interval and inside process CPU/wall accounting. Initial duplicate-key checking
and full-update staging can be quadratic and remain charged.

`run_followup.py --edge-matrix` then uses the existing multithreaded benchmark:
six conditions, four variants, three repetitions, separate throughput/latency
processes, 500ms windows (144 processes). The two candidate builds have the
same collection placement in each condition. ArcSwap1.9.5 and RwLock+Arc use the
same immutable sorted-hash directory and exact native query/update contract.
Conditions include a preserved small pure-write reverse case, 1,024-key pure
writes, 1,024/16,384-key 3R/1W, and 64/1,024-key 3R/4W conflicting updates.
Inline64 is restricted to one writer; other candidate cases use the same
background collection policy. Successful conflicting writes still serialize
at the root CAS, and failed private staging remains part of the timed work.

For both experiments save actual source and binary hashes before execution,
retain every admitted run and every reversal, and check those hashes again at
completion. Run campaigns consecutively, never concurrently. Single child
timeout is30s; fixed-count campaign budget120s and concurrent budget240s.
Frozen source publication must precede either campaign. Short smoke, if needed,
is a separate correctness receipt and is never a comparative timing result.

The new metadata is explicitly paid: one removed-descriptor vector per View,
collector address-to-Owner index, pending death tokens, historical membership
queries and actual native destruction. Counters identify eliminated current
support marking and added owner/death work; wall time must decide whether the
substitution helps. Observed inventory maxima are not continuously sampled
allocator peaks. No PMU, physical-core isolation, weak-memory proof or general
engine superiority follows from this guest experiment.

## C4: unique native ownership through the publication partition

Compare three freshly rebuilt binaries from one frozen source: tracing,
`edge-support` with a persistent owner index, and `edge-ownership` with no
persistent birth-owner vector or owner index. All use `release-narrowing`.
Preserve C1–C3 binaries/receipts under their original names; C4 outputs use new
`edge-*-c4` and `bench-*-c4` paths. Do not relabel C3 data as partition results.

The fixed-count matrix is unchanged:12 conditions ×3 variants ×3 repetitions
=108 processes. Each variant occupies every run position per condition across
the three rounds. The concurrent matrix retains6 conditions and adds the third
candidate to the two existing candidates and two controls:6×5×2 passes×3 rounds
=180 processes,500ms windows. Its five-way order rotates through three of five
positions per condition, with actual order retained; it is not a perfectly
balanced five-round experiment. Budgets remain120s and240s, children30s.

Direct ownership changes inventory accounting: `retained_objects` counts only
pending deaths, excluding live current support, and `indexed_births` is zero.
Trace/index controls include separate live-birth responsibilities in their
inventories. The native created/live/dropped and per-identity ledger checks
retain identical coverage and expectations. A smaller inventory count alone is
not evidence that fewer native values or fewer allocator pages exist. The
partition still pays removed metadata, historical Root queries, temporary RAII
death batches and full current/unconsumed-edge/pending enumeration at Domain
destruction. Preserve failed-CAS, native destructor panic and owned return tests.
