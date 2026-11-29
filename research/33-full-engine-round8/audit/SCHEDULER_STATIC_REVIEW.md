# Scheduler diagnostic: independent frozen design review

**Static design and build admission pass.** The only execution-interface blocker
found during review was a missing `repeat` field in the initially prepared jobs.
The author corrected the generator before the final freeze: every job now has
`repeat: 0`, `phase: "throughput"` and a separate diagnostic-kind marker. No CLI
argument, condition, operation count or operation-loop statement changed. The
frozen 16-process panel is available for the parent's explicit execution decision;
this reviewer has not launched it.

Reviewer: `full_harness`, author of the original measurement harness, but not the
scheduler sampler, diagnostic crate changes, plan generator or author admission
driver. This review used source and metadata reads on CPU 0, independently
rechecked the author's existing small admission outputs, and ran pure synthetic
Python audit fixtures. It ran no benchmark, build or live performance analysis.

## Bound artifacts

| Artifact | SHA-256 |
|---|---|
| Final scheduler PLAN | `e8cf13c0583db81e702bf7d7065e23dff81cad59125a0984806ffdc6987b18b9` |
| Diagnostic main | `1fbd82aedee3ebfdd06a921d0391375eb25cd6d1c615bf8aeb6603f2a2019e7a` |
| Scheduler sampler | `5d66d757720d0fb6f55d761543dcdb349be13a073a0c80776ba05ca37fe6d5e0` |
| Final author build/admission receipt | `33845f4b1aa7183147dd88fd2dcff303bb6e3f780840eb29ccc105bae6aeb662` |
| Actual phases ELF | `f8d6ceb11cdfb8e215226311e4f6b7ee285f4119b7a76f03fa4bad7529147163` |
| Independent diagnostic auditor | `ce231c051af0a0c41286f58dae09b8223cdde57eae6b53d11ddfa7cd2dc98094` |

`SCHEDULER_STATIC_REVIEW.json` binds all 11 source/configuration inputs, the
controller and its validation dependency, these artifacts, and the independent
admission recheck. The actual Cargo depfile resolves to exactly seven Rust
sources: the new main and sampler, the frozen C2 baseline/retirement/phases
modules, and the C2 engine lib/store. All 18 protected original source/ELF hashes
in the author receipt still match current bytes.

The final independent plan expansion gives **16 processes and 23,600,000
operations**. Five selected C2 conditions use all three controls; the last case
is the baseline-only native hot point-read control. Each process has one fixed
attempt, a 90-second timeout, and the panel has a 1,440-second active budget.

An earlier admission stopped at compilation because the enlarged `json!` macro
exceeded Rust's default macro recursion limit. The final new crate adds only
`#![recursion_limit = "256"]` for that compile-time requirement. The failed
admission and an earlier cancelled lock wait remain separately preserved by the
author. They are not formal measurement attempts.

## Exact public work remains intact

The complete `for op in 0..args.ops` block, extracted from its leading indentation
through its matching closing brace, is **764 bytes and byte-identical** to the
frozen C2 harness. Its SHA is
`1cc2f05f7c6d9ea240f7b763960993cf819e65b179575331a8896c55858eedbd`.
The full source diff adds path references, feature/diagnostic markers, the
compile-time recursion limit, and boundary observations. It leaves the operation
choice, key mapping, native value creation, callback/publication path, synchronous
retirement, checksum, fixed phase sampling, final oracle and Store cleanup intact.

Neither `/proc` access nor an added polling operation appears inside that loop.
The existing `phases` feature remains required and `census` is rejected at compile
time. This is a separate diagnostic ELF; its measured timings are not substitutes
for the normal C2 timing panel.

## Thread identity and error behavior

The [Linux kernel scheduler-statistics documentation](https://docs.kernel.org/scheduler/sched-stats.html)
defines the three per-task fields as cumulative CPU nanoseconds, runqueue-wait
nanoseconds and timeslices. The [Linux man-pages thread-self documentation](https://man7.org/linux/man-pages/man5/proc_thread-self.5.html)
defines `/proc/thread-self` as the accessing thread's task directory. Each worker
opens `/proc/thread-self/schedstat` in that worker's own synchronous call stack.
There is no shared file descriptor, cached process-level snapshot or asynchronous
reader that could silently substitute the coordinator's counters.

Snapshots own their text and parsed values. Missing/unreadable files retain an
I/O error and null counters. Malformed, extra or overflowed fields retain their
raw text and a parse error. A decrease in any of the three counters returns a
nonmonotonic error and null delta, using checked subtraction rather than wrapping
or saturating. A successfully observed zero remains zero. It is not proof that
scheduler accounting is enabled or that no scheduling delay happened.

Task indices and CPU placement remain independently checked by the existing
worker oracle. Identical counter values across two workers are not evidence of
aliasing and are not rejected. Correct identity comes from the actual per-thread
access path and unchanged thread structure, not a requirement that counters be
numerically distinct. Timeslices are not relabeled as lock parks, wakeups, or
the sum of voluntary and involuntary context switches.

## Each interval has a distinct meaning

| Observation | Actual placement and included work |
|---|---|
| Loop wall interval | Starts immediately before checksum initialization and the unchanged operation loop; ends immediately after the loop. Includes the existing callback sampling and local sample storage. |
| Thread CPU delta | Clock samples are individually bracketed by wall timestamps before and after the loop. The CPU endpoints include their own clock/instrumentation boundary effects; they are not identical to the loop wall endpoints. |
| `getrusage` switch deltas | Read after the initial schedstat snapshot, before the first CPU observation, and after the last CPU observation, before the final schedstat snapshot. Their interval differs from both wall and schedstat intervals. |
| Scheduler deltas | Differences between two cumulative counter observations. The first file read follows the warmup/start gate; the second follows the loop and CPU/rusage endpoints. The read brackets enclose userspace file reads, not necessarily the counters' last accounting updates. |
| Worker `finish_ns` | Follows the final scheduler read and parsing. It precedes construction of the added diagnostic JSON objects. |
| Process `phase_ns` / CPU | Begins at the existing common epoch/gate and ends after all workers join. It includes worker start lag, new boundary work, added per-worker diagnostic JSON construction, thread return and join. |

The interval between schedstat observations includes the initial snapshot's
post-read parsing and the CPU/rusage boundary work. Final parsing occurs after
the final read-end timestamp. Kernel accounting may lag either observation, so
the delta can contain accounting effects outside an idealized exact loop
boundary. No assertion equates scheduler runtime with `CLOCK_THREAD_CPUTIME_ID`,
or bounds one by another interval as if the clocks and accounting updates were
identical.

Preload, the 1,000 read-only warmup operations per worker, final validation, drain
and Store destruction are outside the intended per-worker scheduler window.
Synchronous native retirement performed by a measured public call remains inside
the operation loop. Broader Store lifecycle clocks retain the previously defined
construction-through-Drop scope; they are not used as scheduler-window
denominators.

## Aliasing, aggregation and causal limits

Sampling remains systematic: operations `0, 1024, 2048, ...` in each worker. Under
the fixed role formula, sampled residues are `(88*k + 17*thread) mod 100`; each
worker visits only 25 of the 100 role phases. This does not alter full-loop role
counts, but it prevents treating the samples as an independent random draw from
the whole operation population. The deterministic key sequence can also be
correlated with the selected operation positions.

The independently calculated sample counts for one process are:

| Condition | Read samples | Write samples |
|---|---:|---:|
| Scalar hot-write | 0 | 784 |
| Vec64 hot / Vec64 same-shard / inline4096 hot | 390 | 394 |
| Vec64 disjoint | 980 | 980 |
| Baseline hot point-read | 7,816 | 0 |

Every role is below the 100,000-sample P99.9 admission threshold. Exact sampled
histograms and their nearest ranks remain useful diagnostics; they are not new
population P99.9 evidence. The preserved top64 samples associate stages within
each selected operation, so their stage sums can be checked. Marginal phase
percentiles must not be added. After merging, those samples have no worker or
operation identifier, and cannot be joined to a particular worker's scheduler
delta or a particular wall-time event.

Runqueue time is aggregate observed runnable delay. It does not identify a lock,
establish a second park/wake, measure coherence traffic, identify host steal, or
explain a particular P99/P99.9 sample. `wall - CPU`, with or without subtracting
runqueue wait, is not exact blocked time. Different boundaries, observation
overhead and accounting lag prevent that partition. Worker intervals overlap;
their summed runtime/wait values are worker-time and must not be called process
elapsed time. The independent auditor emits no fabricated blocked-time field
and preserves unavailable scheduler values rather than zero filling them.

## Independent admission recheck and formal audit

The author completed formatting, four sampler tests, strict Clippy, a phases
release build and five tiny correctness admissions. The independent recheck
validated the already saved raw outputs: **31,000 operations, 16 workers and
16,000 author warmup operations**. It rechecked final-state/count/pinning oracles,
raw snapshot parsing/differences, timestamp ordering, 60 distributions and 40
joint stage samples. All 16 observed scheduler deltas were available; their
runqueue deltas were zero. Those tiny observations are retained without an
inference of absent delay. Details are in `SCHEDULER_ADMISSION_RECHECK.json`.

The independent auditor imports only the frozen numerical core `d282…`, not the
runner or harness. Pure synthetic tests exercise malformed/absent counters,
regressions, corrupted deltas, zero and overflow handling, exact phase ranks,
joint-sample corruption, and a legitimate CPU sample larger than its distinct
wall interval. Formal auditing additionally binds the reviewed build/ELF/plan,
checks every immutable job record against canonical gzip bytes and the ledger,
verifies common-lock boundaries and affinity, recomputes role samples and all
five phase histograms, and preserves recorded failures/timeouts separately from
successful observations. Missing scheduler data may be a valid archived
observation while remaining unavailable for scheduler conclusions.

After parent-authorized execution is complete, use:

```sh
flock /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 \
  research/33-full-engine-round8/audit/audit_scheduler_diagnostic.py \
  --campaign /path/to/completed-scheduler-diagnostic \
  --output /path/to/new-independent-scheduler-audit.json
```

Defaults bind the final scheduler plan, final author build receipt and independent
frozen review. Common advisory locking coordinates participating processes; it
does not establish physical host exclusivity. No formal result or causal finding
is claimed by this static admission.
