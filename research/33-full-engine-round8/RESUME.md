# Recovery — active round-eight measurement and I/O recovery

Latest published source checkpoint is `1704eff06ff0c0e5034d3de834fe76cc67cfbb3b`.
Scientific C1 source is fixed at `68c0777e523d7790cf0be2b379184b6be9d8baa6`
([Draft PR #53](https://github.com/nazozero/nazo-state/pull/53)). Do not rerun any
attempted job or modify its source, PLAN or formal binaries.

## Current execution state

The original 282-job campaign stopped at ENOSPC after the progress record for
163. Exactly 164 complete records (000–163) were independently recovered and all
stdout hashes checked. Task 164 was attempted before the failed archive write;
its engine status and output are unknown. Do not call it an engine failure or
repeat it to repair the table. Jobs 165–281 were never started by that process.

The original controller did not participate in the shared host timing lock.
Every recovered prefix result is **nonexclusive observational, ineligible for
causal adoption claims**. See the explicit correction in
[RUNNER_REVIEW.md](audit/RUNNER_REVIEW.md) and
[IO_RECOVERY_PROTOCOL.md](audit/IO_RECOVERY_PROTOCOL.md). Subsequent locking does
not retroactively change that provenance. Do not pool segments for adoption.

`audit/io_recovery_campaign.py` is now queued/running with only unchanged original
jobs 165–281. Its output is `/tmp/nazo-p8-io-suffix-9a14c82de1a3`, progress log
`/tmp/nazo-p8-io-progress-9a14c82de1a3.log`. The live controller is **not resumable
by starting it again**; it rejects an existing output directory. Read its
checkpoint/attempt records and process state first. Controller source and its
imported `audit_campaign.py` are frozen in [IO_CONTROLLER_START.json](audit/IO_CONTROLLER_START.json).
Runtime tool session at this checkpoint: 80884; inspect files if that handle is
unavailable. Every complete subprocess uses the common advisory flock, preserves
stdout before analysis, and records CPU affinity and lock identity.

Recovered prefix artifacts are in
`/tmp/nazo-p8-recovery-9a14c82de1a3/independent/`. `runs.hist.jsonl.xz` preserves
all 164 records, 328 role distributions and 9,309,664 exact bins in 6,400,020
bytes. `damaged-provenance.json.xz` retains the original log, incomplete fragment
and the 1,649 compressed suffix bytes needed to reconstruct the original damaged
gzip from the canonical prefix. Reconstruction was actually verified byte-for-byte.

The separately named `unlock-order/` control changes only two normal exits, on
top of C1: six added / one removed production lines. Its three-backend normal
panel has 144 processes / 180,000,000 operations, with F7, C1 and C1+reverse release
in one ELF. Plan SHA is `027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91`.
The first admission stopped before compilation at a formatting check; that
failure and the formatting-only revision are preserved. Corrected validation
passed: 59 ordinary + 2 doc tests, 4 release lifetime tests, strict Clippy, fmt
and 15 tiny correctness admissions. The actual ELF's reverse iteration and
lock-external native frees were inspected. See `unlock-order/validation/`.

**The C2 normal controller is now queued/running: do not start it again.** Tool
session 12066; output `/tmp/nazo-p8-c2-9a14c82de1a3`, log
`/tmp/nazo-p8-c2-progress-9a14c82de1a3.log`. Its new independent plan has no data
dependency on the interrupted C1 campaign. The two controllers both hold the
same lock over every complete subprocess, so their work is serialized even
though both controllers are alive. This scheduling change does not alter either
plan, executable or arguments. C2 binding receipt is
`unlock-order/validation/BUILD_NORMAL_BINDING.json`, SHA
`771dd6316ce4a45f39f553311bd577e3017829e5365a9321ea93ca13f5c9ff3c`.
It explicitly references the historical author BUILD and later byte-equality
commit binding; it is not another build. C2 ELF SHA:
`be5755e312870405415326c950c9d607d2e842163403372cbb7bddfcd89dfb81`.

An additional, separately named `scheduler-diagnostic/` is being prepared.
The read-only environment probe found per-thread schedstat counters available.
This diagnostic adds two bracketed snapshots per worker around completed work,
retains existing sampled callback boundaries, and does not modify C1/C2 normal
source. Its finite panel is 16 diagnostic processes / 23,600,000 operations.
Author admission and independent source/build review are now complete: 4 sampler
tests, strict Clippy, and 5 tiny correctness cases passed. The initial default
json! macro recursion-limit failure and zero-load waiting cancellation remain
recorded. The corrected diagnostic changes only its compilation recursion limit.
The parent explicitly admitted the finite 16-process diagnostic after independent
review. It cannot supply normal performance claims.

A one-shot dependency queue is already alive (tool session 9166):
`scripts/run_diagnostic_queue.py`, log
`/tmp/nazo-p8-diagnostic-progress-9a14c82de1a3.log`. **Do not start another.**
It waits for the two existing normal receipts, then runs the frozen 34-process
callback diagnostic followed by the 16-process scheduler diagnostic with the
unchanged locked runner. Outputs are `/tmp/nazo-p8-phases-9a14c82de1a3` and
`/tmp/nazo-p8-scheduler-9a14c82de1a3`.
[DIAGNOSTIC_QUEUE_START.json](audit/DIAGNOSTIC_QUEUE_START.json) records the
execution decision and exact input hashes. A failed normal gate or diagnostic
ends this queue; it never reruns a job or restarts a normal controller.

## Required completion order

1. Let the current I/O suffix and C2 normal controllers finish under the shared
   lock. Never launch the same attempt twice. Review all failures.
2. Run `audit/audit_io_recovery.py` after the suffix receipt exists. Its output
   explicitly accounts for 281 verifiable results plus one unavailable attempt;
   it must not call the original measurements complete. Generate the separate
   C1 segment tables from the audited small CSVs.
3. Run `audit/audit_locked_c2.py` after C2's receipt is complete, using its normal
   binding receipt. The normal controller is already active, not a future command.
4. Let the already-running dependency queue execute the frozen 34-process
   `DIAGNOSTIC_PLAN.json` and then the admitted 16-process scheduler diagnostic.
   Never start a second copy. No normal performance claim may use these timings.
5. Independently audit the complete callback and scheduler evidence with
   `audit/audit_original_phases.py` and `audit/audit_scheduler_diagnostic.py`.
   Preserve joint top-64 samples, raw counter text and observation windows. Do
   not add marginal phase percentiles or label a wall-minus-CPU residual as exact
   blocked time or as per-operation tail attribution.
6. Independently audit all exact distributions/CSV/identities, compact the
   remaining records losslessly, complete Chinese findings and F_HANDOFF, and
   publish a fixed research checkpoint. No production adoption decision has yet
   been made; preserve negative throughput, CPU and tail results.

Shared cooperative lock: `/tmp/nazo-state-round5-timing.lock`, held for complete
setup → measurement → destruction. Build/test/heavy-archive work also coordinates.
This is not proof of physical exclusivity, fixed frequency or PMU availability.

## Inherited source admission

Parent complete engine: `ac8f72426d1563c524b933df5c50b9980f461033`.
Inherited P7: `8250e7456092ccb880f4ef38478255d44b47d9f5`.
Branch: `research/33-full-engine-round8`.

The complete transaction retirement candidate, native lifetime tests, full public
engine harness, exact finite PLAN and independent allocation census are present.
Production code changes only retirement storage (17 added / 10 removed lines),
plus a targeted private error test. Normal timing has no census or phase hooks.
No eighth-round throughput, CPU or tail conclusion exists at this checkpoint.

The independent allocation census has 144 consistent counts and 342 exact native
destructions. Replacement-only pairs delete two retirement allocations; actual
deletion retains one. This is not a performance adoption decision.

PLAN.json fixes 21 cases, 282 processes, three repeats and separate throughput /
latency passes: 1,336,800,000 completed operations if all processes succeed.
The runner retains every run and checks source / ELF before and after timing.
Source reviews and the actual release ELF admission must pass before execution.
Independent phases diagnostics preserve the 64 slowest joint observations per
role; marginal phase percentiles must never be added as a tail attribution.

Do not repeat the seventh-round 390-process P campaign, F's 450/108 observations,
or Q's completed 403/31 processes. Read their fixed checkpoints instead.
Do not adopt the rejected guard array, fair unlock, general lock replacement or
full-hash prefilter. Preserve the existing rejected-value Drop fix.

Environment-specific toolchain:
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Cargo cache for all current dependencies, including Kevy 7:
`/workspace/scratch/f24e11454917/toolchain/cargo`.
Current guest allows affinity CPUs 0–8. Physical exclusivity/topology and PMU
remain unverified; fresh diagnostics will record actual availability.

No main merge is authorized. GitHub issue #33 and F's #42 are the authorized
research checkpoint and delivery channels. This repository-backed work is
preserved in the independent research branch, not duplicated elsewhere.
