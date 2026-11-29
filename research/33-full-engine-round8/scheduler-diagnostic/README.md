# Phase-boundary scheduler diagnostic

**Author admission passed. The author has not run the formal 16-process panel.**
The successful shared-lock window was 2026-11-29T18:14:45.109172Z through
18:15:23.634112Z. Four sampler/error tests, format checks, strict Clippy, the
phases build and five tiny correctness processes passed. Exact source/config
inputs and commands are frozen in [validation/BUILD.json](validation/BUILD.json)
and its unchanged raw [execution receipt](validation/BUILD_TEST_RECEIPT.json).

The frozen plan SHA-256 is
`e8cf13c0583db81e702bf7d7065e23dff81cad59125a0984806ffdc6987b18b9`.
The ELF at `bin/bench-scheduler-diagnostic-phases` has SHA-256
`f8d6ceb11cdfb8e215226311e4f6b7ee285f4119b7a76f03fa4bad7529147163`.

This is a separately compiled diagnostic based on the admitted C2 harness.
It adds one `/proc/thread-self/schedstat` read immediately after each worker's
warmup/start gate, and one after its completed operation loop and existing CPU /
rusage endpoints. It does not poll, change kernel settings, add privileges or add
any read to the operation loop. The parent owns permission to run the frozen
16-process panel; preparation and author admission do not execute that panel.

Only `harness/src/main.rs` and `scheduler.rs` change the Rust program. The full
candidate engine and the complete baseline/retirement Store modules are fixed
path references to admitted C2 source. The existing `phases.rs`, including its
64 slowest joint samples per role, is also referenced unchanged. All such inputs
are SHA-256 bound before build/run. Both `phases` omission and `census` selection
are compile errors. JSON output explicitly has `timing_admissible=false`.

## Meaning of the observation

The Linux kernel's [Scheduler Statistics documentation](https://docs.kernel.org/scheduler/sched-stats.html)
defines the per-task schedstat fields as cumulative CPU time in nanoseconds,
runqueue-wait time in nanoseconds and timeslice count. It prescribes differences
from an initial observation. The Linux man-pages
[thread-self documentation](https://man7.org/linux/man-pages/man5/proc_thread-self.5.html)
defines that directory as the task entry of the calling thread, so each worker
reads its own entry. The prior
read-only guest probe and a subsequent thread-self probe returned all three
fields, including nonzero runqueue-wait counters. That demonstrates availability
at those observations, not universal kernel accounting coverage.

Every snapshot retains the exact returned text, parsed unsigned counters,
read-start and read-end times relative to the common worker epoch, and any I/O
or parse error. Each delta uses checked subtraction. Missing/malformed data or a
counter decrease yields an explicit error and null delta, never a fabricated
zero. A successful raw zero remains zero and does not establish that accounting
is enabled or that delay was absent.

The output also brackets both thread-CPU clock observations and timestamps the
operation-loop boundaries. The inner and outer read-observation intervals bound
the userspace reads, not the kernel's last accounting updates. File-read and
parse work, CPU/rusage sampling, scheduler accounting lag and different clock
boundaries prevent an exact additive partition of worker wall time.

The intended worker window excludes preload, the 1,000 read-only warmup
operations, final validation, drain and Store destruction. Synchronous retirement
inside each public operation remains inside the loop. The existing full-lifecycle
fields still cover their broader lifecycle; they are not the denominator for
these worker schedstat deltas. Accounting lag can still blur the intended
start/end boundary even when the userspace placement is exact.

The raw runqueue delta can distinguish observed aggregate runnable delay from
the previously undifferentiated wall/CPU gap. It does **not** identify a specific
lock, prove a second park/wake, measure cache/coherence traffic, identify a host
steal mechanism, or assign queueing to an individual tail sample. In particular,
`wall - thread CPU - runqueue wait` must not be labelled exact blocked time.
Per-worker aggregate observations and the existing per-operation joint callback
samples have different resolutions and must remain separate. Workers overlap,
so summed runqueue time is worker-time, not process elapsed time.

The initial counter interval includes parsing after the first read and the
before-work rusage/CPU boundary calls. Parsing after the final read occurs
outside its read-end timestamp. The broader process phase also includes new
worker JSON construction and thread join completion. These costs are retained
and are another reason these process timings are diagnostic only.

The fixed 1-in-1024 callback sample scheme is unchanged. At the prescribed
counts it has substantially fewer than 100,000 samples per role; it does not
support a new P99.9 population claim. The phase prefix still includes hashing,
probe/lookup, lock admission and instrumentation, not pure lock waiting.
The sample period can alias with the 100-operation role period and deterministic
key sequence, so these are not random population-tail samples. The retained
merged top64 records have no worker or operation ID; a particular worker's
runqueue delta cannot be assigned to any individual record in that list.

## Frozen finite surface

`PLAN.json` is generated and SHA-256 bound after formatting, before compilation
and author admission. It contains five C2 transaction cases across all three
controls plus one baseline point-read negative control: exactly 16 subprocesses,
one attempt each, 23,600,000 completed-operation targets. Transaction arguments
reuse C2 case definitions exactly; the negative control reuses C1 native
`point-hotread` (8 workers × 1,000,000 operations, Vec64) with baseline only.

The diagnostic uses the throughput execution pass only to avoid an additional
all-operation wall-timer pass. Its phase samples and new boundary observations
remain enabled, and its throughput fields are diagnostic output, not normal
performance evidence. The plan retains hot-write, same-key mix, same-shard-pair
mix, disjoint and inline4096 conditions and the read-only point control. A
90-second process timeout and 1,440-second active budget bound the single panel.
There is no repetition selection, substitution for an adverse result or
automatic retry. Every child must hold the common advisory lock throughout
setup, work, validation, drain and Drop.

The point-read control does not execute transaction write-guard release, so it
can expose scheduler delay without that specific release-order mechanism. It is
not a no-contention hardware baseline: hot readers still update the shared
reader-lock word, and this diagnostic does not measure its coherence traffic.

## Author admission

`validate_locked.py` only formats new files, checks the format of the new crate,
runs the scheduler parser/error tests, performs strict Clippy, builds a phases
ELF, and runs five small correctness admissions. It never iterates `PLAN.jobs`.
The complete window holds `/tmp/nazo-state-round5-timing.lock`. Formatting uses
`skip_children=true`, so the referenced frozen C2 modules are not rewritten.
The controller preserves its initial CPU affinity for every child.

The tiny admission completed 31,000 operations and 16,000 existing warmup reads
across 16 workers. All raw snapshot parsing, delta arithmetic, timestamp ordering,
pinning and final-state checks passed. All tiny runqueue-wait differences happened
to be zero; those raw zeros are retained and do not establish absent waiting or
full accounting coverage. The earlier standalone probe did expose a positive
cumulative runqueue counter. No extra workload was run to force a nonzero delta.

Two pre-admission attempts are preserved: a wait-only controller cancellation
before adding required `repeat:0` plan metadata, and a compile failure from the
large diagnostic JSON macro's default recursion limit. The latter was fixed by
one compile-time `recursion_limit=256` attribute in this new crate. Its old
PLAN/source/logs are preserved, and the successful plan's complete job list is
byte-canonically identical to that failed attempt's list. No C1/C2 source,
control implementation, CLI argument or workload count changed.

Admission checks explicit error behavior, counter monotonicity, raw delta
arithmetic, timestamp ordering, final-state oracles, features, worker pinning and
preservation of the joint phase samples. It does not repeat the already admitted
unchanged engine suite. Build/admission receipts and raw logs are saved under
`validation/`; compiled outputs are ignored by Git.
