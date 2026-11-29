# Q8 runner and independent evidence audit

Reviewer: `/root/experiment_review`. The reviewer did not author `run.py`, PLAN,
the measurement harness or its engine changes. The reviewer wrote the separate
`verify_results.py`, which imports no runner/harness validation code and never
starts an engine, compiler or benchmark.

## Pre-execution runner review

No launch-blocking source issue was found in the reviewed runner and final PLAN.

- New campaign directories are created with `exist_ok=False`; existing results
  are not overwritten or resumed. Every planned variant/repetition is named.
- The finite matrix has 15 conditions, 38 variants and 342 processes: five
  throughput, three latency and one census repetition per variant. Identical
  repeats use identical seeds across paired variants; ordering is balanced by
  the declared rotations/reversals rather than chosen after results.
- Exact Rust version, both separate feature artifacts, compile inputs and the
  dependency source snapshot are checked against the build receipt. Source
  bytes must be committed. HEAD, source bytes, receipt and actual ELF bytes are
  rechecked around each child. Dependency source bytes are checked again at the
  end. Report-only publication does not relabel the measured source.
- A cooperating process lock encloses each attempt. Lock waits use nonblocking
  polling and a 30-second progress notice; queued time is separately recorded.
  The 900-second budget counts active campaign time, excluding lock waits.
  Each child gets at most 45 seconds and the remaining active budget. This does
  not establish physical CPU exclusivity or bound arbitrary queueing delay.
- Timeout/interruption kills the child's process group, collects its remaining
  streams and preserves them. Validation/ordinary process failure is retained;
  later predeclared jobs still run without retrying or replacing the failed job.
  Source-identity failure prevents further jobs from receiving that identity.
  Only a complete all-success matrix can finish with `status=complete`.
- All attempted stdout/stderr bytes are gzip-preserved with compressed and
  uncompressed hashes and lengths. The final source receipt and every failure
  remain part of the manifest. Summary inclusion of successful rows is explicit;
  an incomplete campaign is not silently promoted to a complete result.

The runner's own checks are useful operational gates, not the independent
oracle. In particular, the separate auditor additionally verifies exact phase
operation counts/units, a pure logical trace checksum, the full schedule and
allocator/geometry conservation.

## Independent auditor

`verify_results.py CAMPAIGN --output REPORT.json` performs no measurements.
It reconstructs job order from mathematical ordering ranks, checks all 342
records against the plan, verifies all 684 raw streams and recomputes the
observations, summary and paired arithmetic independently. The complete raw
set can remain in `raw/` or be packaged with the same member paths in
`raw.tar.gz`; per-stream hashes still refer to unchanged original gzip bytes.
JSON evidence can likewise use a `.json.gz` sibling without changing its
decompressed identity. The derivable `observations.json` is optional: when
present it is checked, and when omitted every observation is reconstructed
from raw streams before verifying summary and pair arithmetic. The audit report
states whether that redundant file was independently present and verified.

The pure logic oracle independently replays the epoch-changing writes and read
checksums. It accounts for original, churned, surviving and regrown identities,
payload/version checksums, expiry/refill and clock-control samples. It does not
reuse the Rust state verification or the Python runner's `validate_stream`.

Every exact histogram is checked for strictly sorted positive-frequency bins,
sample conservation, maximum, nearest-rank quantiles and the four sample gates.
The sum of disjoint per-operation elapsed intervals must fit within the outer
phase interval. Low-count maintenance retains no invented tail percentile.
Per-run total equations are checked before any cross-run aggregation.

Requested allocated minus freed bytes must equal the phase live-byte change.
For native Nazo records the auditor reconciles resident payload allocation and
the physical table allocation with the constant remaining shard/container
overhead. It checks table capacity bounds and explicit shrink/non-shrink
geometry. These equations use allocator-requested bytes, never RSS as if it
were allocator payload. Kevy mapped reservations and asynchronous close are
kept outside that native ownership identity.

The published source tree can verify inputs even when commit metadata was
recreated during authenticated publication. Actual original ELF bytes are
verified when present; `--require-binaries` requires their availability.
Portable audits explicitly report unavailable binaries instead of claiming a
rebuild is byte-identical. No binary is executed.

All adverse rounds participate in medians/ranges and same-repeat ratios.
VmHWM decreases, if observed, are retained and named as anomalies rather than
corrected or discarded. Passing the audit establishes internal evidence
consistency; it does not establish physical isolation, PMU attribution,
concurrent linearizability, power-loss equivalence or a service-tail guarantee.

## Current status

This source review was prepared before formal campaign acceptance. The auditor
has not yet accepted a formal dataset. Its result must be attached separately
after the runner completes; this document is not a substitute for that result.

## Disclosed controller termination and proposed recovery

The original controller stopped after 181 archived successful attempts. Its
manifest remains `running`, not a normally finalized `incomplete` manifest.
The operator's `CONTROLLER_TERMINATION.json` records a tool-level exit with
code 130, the original manifest hash, 362 prefix gzip files, no suffix outputs,
and a separate lock-only coordination guard. The exact UTC of the termination
call was not instrumented. Therefore the guard receipt does **not** establish
that termination occurred while the guard still held the lock. The original
waiting-interruption continuation contract must reject this state; no missing
`stop_reason`, `source_after` or final timing may be synthesized for it.

A separately disclosed recovery can preserve the 181 archived observations
and collect the remainder, provided its receipt retains this uncertainty. Only
job 182 can have an unarchived prior attempt: the frozen runner must write
that job's raw streams before it can advance to job 183. Absence of all suffix
raw files rules out later advancement under that runner; it does not prove
that job 182 never started. Job 182 is the fifth throughput repetition of
native `inline4096`, 16 shards, Q8 shrink, paired with already archived job 181
(Q8 retain). A new observation for job 182 must be labelled recovery, not a
proven first attempt. A completed archive would contain 342 observations and
342 or 343 physical attempts, with one possible unavailable prior result.

Required evidence for that narrower recovery contract is an unchanged
original manifest and prefix raw bytes; an explicit copy/hash of the operator
termination receipt; observed original tool-session closure and a documented
gate against a remaining benchmark process; identical source, binaries,
arguments, seeds and schedule; and a
single new independent output directory. Subsequent failure is retained and
does not authorize another recovery. The last waiting telemetry is an
accounted active-time lower bound, not an original final timer. Any unknown
active interval must be disclosed and conservatively reserved for the shared
900-second budget rather than silently assigned zero.

The operator's process gate opens each actual frozen ELF with
`O_WRONLY|O_CLOEXEC`, closes it immediately without writing, creating or
truncating, and checks unchanged hashes, device/inode, size and modification
time. The observed success supports absence of an exec write-denial holder
for those inodes; it is not a global process enumeration or a proof about all
executable mappings. Linux's
[pre-content/HSM exception](https://kernel.googlesource.com/pub/scm/linux/kernel/git/jack/linux-fs/+/0357ef03c94ef835bd44a0658b8edb672a9dbf51)
can skip executable write denial, so that mechanism's applicability must not
be promoted into an unconditional kernel-wide absence proof. The original
session's exit code and subsequent unknown-session result remain separate
observations.

The revised operator receipt reserves the entire 428.88458824157715 seconds
from guard release to its post-termination check against the active budget.
Together with the last waiting telemetry's 67.1505859979734 known active
seconds, this leaves 403.96482576044945 seconds for the continuation. The
reserve includes review and idle time and is not measured benchmark activity.

`verify_results.py` remains unchanged. Its acceptance of a completed recovery
archive would establish the internal consistency of its 342 archived rows,
not restore a missing original attempt or certify the original no-retry
protocol. This operational qualification must accompany its report. Before
observing recovery results, the reviewer recommended a sensitivity check that
also evaluates the native inline/shrink throughput conclusion using the four
unaffected repeat pairs, retaining all five pairs and all raw evidence in the
main archive. This requires analysis only, not additional measurements.

The reviewer then read the complete recovery controller and parsed its syntax
without executing it. The reviewed controller SHA-256 is
`87361552874aec09ccdf3b71557f294fc3af99307b78b62800543efc67670af4`;
the operator receipt SHA-256 is
`7a2acc3a86b80f5506f9eedf426135e91848d37e59d29932a8ce37202463f08e`.
That controller is accepted to start under the disclosed recovery contract.
It requires an explicit termination receipt for the untouched `running`/181
state, preserves canonical prefix gzip bytes, labels job 182 as recovery,
charges the conservative reserve, and refuses a second continuation or any
output-bearing job. It checks the same source and ELF identity before and
after every attempt and performs full dependency verification at the end.
Its final source receipt is explicitly from the continuation, and
`strict_original_campaign_complete` remains false.

No final dataset has yet been accepted. The complete archived matrix and its
separate operational provenance still require independent post-run review.


## Publication closure addendum

The start authorization and prospective342-record discussion above are
historical. The single reviewed continuation stopped again after253 archived
observations; its no-second-continuation rule was followed. The original full
gate remains unchanged and explicitly rejected the incomplete matrix. No
normal finalization was fabricated. The independent reviewer subsequently
validated the separate partial entry point,253 preserved observations/506
streams, the completed190-throughput block, the predeclared sensitivity and
the portable package. See [SECOND_INTERRUPTION_REVIEW.md](SECOND_INTERRUPTION_REVIEW.md),
[PARTIAL_ARCHIVE_AUDIT.json](PARTIAL_ARCHIVE_AUDIT.json), and
[PACKAGE_AUDIT.json](PACKAGE_AUDIT.json). Those partial results do not supersede
[INCOMPLETE_FULL_GATE.json](INCOMPLETE_FULL_GATE.json)'s rejection.
