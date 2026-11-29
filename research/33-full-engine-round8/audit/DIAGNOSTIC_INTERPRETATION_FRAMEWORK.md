# Interpretation contract for the two round-8 diagnostics

This document fixes definitions and allowed inferences before reviewing the
formal diagnostic results. It contains no inferred result, performance verdict
or selected repeat. The normal timing campaigns, callback diagnostic and
scheduler diagnostic remain distinct evidence sets.

## Campaign identities must stay visible

| Diagnostic | Same-ELF controls | Meaning of `candidate` | Primary observations |
| --- | --- | --- | --- |
| Original 34-process callback phases | F7 Baseline and C1 retirement; Kevy7 only on the compatible bytes surface | C1 retirement reuse | Systematically sampled stage/wall/thread-CPU distributions and same-operation top64 samples |
| New 16-process scheduler diagnostic | F7 Baseline, C1 retirement, C2 retirement plus reverse normal release | C2 reverse normal release | The unchanged callback observations plus per-worker schedstat snapshots around completed work |

The original phases ELF is SHA-256
`98f9460077298fed33fa328c640675da7457cd235be3b1a9840e971af215c6c1`.
The scheduler ELF is SHA-256
`f8d6ceb11cdfb8e215226311e4f6b7ee285f4119b7a76f03fa4bad7529147163`.
An identical backend label does not make these implementations or executable
images interchangeable. Do not multiply gains across executables, substitute a
diagnostic throughput field for a normal result, or pool the two sample sets.
The independently hosted CI CPU profiles are a third, separately scoped source
of CPU-stack evidence.

## 1. Original callback phases

### What each observation means

| Quantity | Definition and useful interpretation | Boundary |
| --- | --- | --- |
| Sample count by role | Exact deterministic count at operation indices divisible by 1024, classified by the frozen role trace | Systematic sampling can alias the 100-operation role period and deterministic keys; it is not a random sample |
| Pre-callback wall time | Operation start to callback entry | Includes hash/probe, lock admission, lookup and observation work; cannot be called pure lock wait |
| Callback wall time | The actual source-bound callback interval | Meaning depends on the operation: value observation/construction and callback instrumentation; it is not a universal engine-only stage |
| Post-callback wall time | Callback exit to public operation completion | Can include publication, release, synchronous retirement/Drop and return work; it does not isolate any one of them |
| Operation wall and thread CPU | Two observations associated with the same sampled operation | Their clock boundaries differ; subtraction is not exact blocked time |
| Exact-bin marginal ranks | Ranks reconstructed separately for the measured quantity and role | Different marginal P99 values may belong to different operations and must not be added |
| Top64 joint samples | Complete pre/callback/post/wall/CPU records selected by greatest wall time within a role | Describe these retained operations only, with no worker/op identifier or population-tail admission |

For bytes SET, the three callback stages and their sums are **unavailable** and
must remain null. Whole-operation wall and CPU observations remain usable. An
empty role has no samples and supports no latency inference.

For complete callbacks, stage sums equal wall time for each retained operation.
The ratio `sum(stage) / sum(wall)` over the retained top64 is a wall-weighted
description of those actual retained samples. It is not the fraction of total
process time, an average population tail composition or a causal attribution.
The analogous all-sample sums describe only the systematic sample set. Preserve
the exact role count alongside every rank or fraction; these diagnostic counts
do not support a newly admitted P99.9 population claim.

### Source-supported questions this can resolve

If the same-ELF C1 transaction control changes the observed post-callback cost,
that is consistent with changing retirement work in that stage. A simultaneous
change in pre-callback observations can be consistent with shorter incumbent
critical sections affecting later callers. Neither pattern alone identifies an
allocator instruction or proves a lock wakeup count. Corroborate with the
source/ELF change and the independently measured normal control, retaining
adverse outcomes as well as favorable ones.

Unmodified point and compatible bytes paths are negative controls for the
transaction-specific production change. Their variation can expose shared
environment and instrumentation sensitivity; it cannot directly prove a
transaction-retirement saving. Native non-Clone values and Kevy's byte command
surface have different contracts and must not be collapsed into one relative
engine cost.

## 2. Phase-boundary scheduler snapshots

The kernel [schedstat documentation](https://docs.kernel.org/scheduler/sched-stats.html)
defines cumulative per-task runtime in nanoseconds, runqueue waiting in
nanoseconds and timeslices. The
[`thread-self` documentation](https://man7.org/linux/man-pages/man5/proc_thread-self.5.html)
identifies the calling thread. The sampler takes baseline differences of each
worker's own raw observations and preserves the read-start/read-end brackets.

| Quantity | Permitted report | Do not infer |
| --- | --- | --- |
| Runtime delta | Observed per-worker scheduled CPU accounting between snapshots | Exact equality with the separately bracketed thread-CPU interval |
| Runqueue-wait delta | Observed per-worker runnable-delay accounting between snapshots | A named lock, a second park/wake, host steal, or the cause of an individual sampled tail |
| Timeslice delta | Observed increment in the kernel's third counter | Equality with voluntary plus involuntary context switches or a one-to-one lock-wakeup count |
| Sum across workers | Aggregate worker-time and counter increments; optionally divide by actual completed operations with units explicit | Process elapsed time, since workers overlap |
| Raw zero | The counter returned a zero delta in that interval | Proof that accounting is enabled, that all waiting is covered, or that delay was absent |
| Read/parse error or nonmonotonic counter | Explicit unsupported/error state and null delta, with retained raw input where available | Substitute zero, drop the worker silently, or change the denominator without disclosure |

The initial snapshot is after warmup and the start gate. The final snapshot is
after the completed loop and existing worker CPU/rusage endpoints. Both reads
are timestamp-bracketed. The operation-loop interval excludes preload, warmup,
final validation, drain and Store destruction; synchronous retirement within
each public operation remains inside it. Kernel accounting updates can lag the
userspace reads, so even correct placement cannot make those counter windows
identical to the loop interval.

The counter interval also includes first-snapshot parsing and boundary
observation work. Final-snapshot parsing lies outside its final read bracket;
process phase completion includes additional diagnostic JSON construction and
joining workers. Runtime, thread CPU and wall observations therefore have
different boundaries and overhead. Report those intervals and any discrepancy;
do not rescale counters to force agreement or label
`wall - thread CPU - runqueue wait` as exact blocked time.

Mixed workloads expose one aggregate delta per worker, without a read/write
division. Merged top64 operation samples have no worker or operation identity.
A worker's runqueue delta cannot be joined to one of those samples, nor can the
aggregate be allocated to roles according to operation counts.

### What the geometry controls separate

| Control | Concrete contrast | Remaining ambiguity |
| --- | --- | --- |
| Same keys | Shared keys and shared transaction shard pair | Key identity, shared shard admission and scheduling coexist |
| Different keys on the same shard pair | Retains the two-lock admission geometry while changing key identity | Does not count the hypothesized second wait or rule out lookup/cache effects |
| Disjoint shard pairs | Removes cross-worker contention on the transaction shard pair | Retains clocks, allocation, shared hardware and scheduler effects; not a zero-cost control |
| Scalar, Vec64 and inline4096 values | Changes construction, allocation, representation and retirement cost on the same public contract | The compiler can eliminate or transform moves; actual emitted code controls the byte-movement claim |
| Baseline hot point reads | Omits transaction write-guard release | Readers still update a shared reader-lock word; not a hardware no-contention baseline |

Observed runqueue waiting can narrow the previously unresolved wall/CPU gap to
an aggregate runnable-delay observation. It does not reveal the identity of a
wait owner or prove the proposed low-lock wake followed by a high-lock wait.
Other writers entering the high shard, partially overlapping lock sets and
Err/panic paths remain explicit counterexamples or unmeasured cases. Reverse
release does not promise to remove every second wait.

## Reporting and decision rules

1. Verify the complete source/PLAN/build/ELF bindings, command, final-state
   oracle, operation counts, role counts, affinity and common-lock receipts
   before interpreting distributions. Retain failures and timeouts.
2. Present raw supported observations first, preserving nulls and zeroes with
   their different meanings. State the scope of the exact window and role.
3. Separate an observation, a source-supported explanation consistent with it,
   and the causal mechanism that remains unresolved. Hardware cache traffic,
   coherence misses and exact blocking are not supplied by these instruments.
4. Use the unchanged same-ELF normal C2 controls and prescribed repeats/passes
   for any adoption claim. These single-run, instrumented diagnostics provide
   explanation candidates and boundary evidence, not a new normal speedup or
   user-facing SLO.
5. Preserve all predefined negative controls. Do not replace an unfavorable
   process, choose a favorable repeat, pool different executable images or
   extrapolate a diagnostic sample P99 into P99.9.

The shared advisory flock serializes cooperative full subprocesses. It does
not establish exclusive ownership of the physical host. That limitation must
remain attached to both diagnostics and the normal campaigns.
