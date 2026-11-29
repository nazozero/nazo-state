# I/O interruption and timing-protocol amendment

## Status and scope

The first campaign did **not** finish successfully. It failed while writing the
compressed result archive because the workspace ran out of space. This was an
I/O interruption, not the clean total-budget stop admitted by
`continue_campaign.py`. That budget-only gate remains unchanged and does not
permit this incident to pass.

The original runner also did not participate in the common timing lock used by
other work on the shared host. Its recovered 164 observations are retained as
**nonexclusive observational evidence**, with `adoption_eligible=false`. The
initial source review's admission was insufficient to establish isolation; it
must not be read as an admission of causal performance or adoption conclusions.

The I/O suffix is a different execution segment with an explicitly amended
controller protocol. Its benchmark ELF, source, arguments, operations, order,
cases, repetitions and per-process timeout remain the original frozen values.
The original 282-job plan is not rewritten or shortened. Results from the two
segments must not be pooled into an adoption statistic.

## Evidence and attempt boundary

The interrupted archive has 25,546,752 bytes and SHA-256
`c8a0f576e8ac27c9143f1e7c23b7ced048ee99a96e6b95ac53f1c7b04b535157`.
The supplied complete recovered prefix contains the exact raw records for IDs
`000` through `163`, with a total raw length of 99,346,417 bytes. Each complete
record retains its original stdout SHA and complete histograms. A separate
artifact recovery verifies and preserves that prefix and the damaged suffix.

The progress log's last successful print is ID `163`. The subsequent traceback
identifies `zipped.write(line)` at frozen runner line 114. That statement is after
the subprocess call and its result/error handling, and before the progress
print and next loop iteration. Thus ID `164` was attempted and ID `165` had not
started. This control-flow evidence does not reveal ID `164`'s exit code,
correctness, operation counters or timings.

ID `164` is the Baseline `pair-vec64-hot` latency pass, repeat 1, with 8 workers,
250,000 operations per worker and 50% reads. Its status is
`archival_result_unavailable`, with `engine_status=unknown`. It is neither
declared an engine failure nor counted as a verified success. It must never be
rerun to repair the matrix. The 5,867-byte supplied partial record is retained;
its existence is not a usable result or a basis for inventing measurements.

The resulting accounting target is:

| Original IDs | Attempts | Available verified observations | Protocol |
|---|---:|---:|---|
| 000–163 | 164 | 164 | Original, common timing lock not held |
| 164 | 1 | 0 | Original; archival result unavailable |
| 165–281 | 117 | 117 if every suffix process validates | New common-lock segment |
| Total | 282 | 281 if the suffix validates | Two distinct execution segments |

Available logical operation counts are summed only from the 281 validated
records. ID `164`'s planned 2,000,000 operations are recorded as planned work,
not added to verified completed operations. No missing metric is imputed as
zero or borrowed from another repeat.

## Shared-host timing evidence

The original file metadata observed by the coordinator was:

| Artifact | Observed mtime, UTC |
|---|---|
| Original manifest | 2026-11-29 16:34:02.766958 |
| Interrupted archive | 2026-11-29 16:56:18.226448 |
| Progress/error log | 2026-11-29 16:56:18.229410 |

These are file timestamps, not exact operation-start or measurement-end times.
The log retains monotonic elapsed progress, but the original runner did not
record absolute UTC boundaries per process. The approximate overall interval
overlaps the separately disclosed unlocked work in issue #51. The entire
prefix remains nonexclusive rather than attempting to select supposedly clean
individual measurements from approximate time alignment.

The shared-lock evidence was supplied from
[issue #42 comment 7259316295](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259316295):
the other investigation's known unlocked interval was
2026-11-29 16:52:22–16:54:47 UTC, followed by an interrupted invocation; preceding
compilation and short preflight work also lacked the lock. The coordinator
acknowledged this campaign's protocol failure in
[comment 7259449218](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259449218).

## Suffix controller

`io_recovery_campaign.py` is separate from both the original runner and the
clean-budget continuation script. It refuses an existing output directory and
permits only the exact original jobs `165..281`. Before creating results it
holds the common lock while validating the complete recovered prefix, damaged
archive SHA, original manifest, progress/traceback boundary and frozen
source/ELF identities.

The live output is a new directory under `/tmp`, defaulting to
`/tmp/nazo-p8-io-suffix-9a14c82de1a3`. Each job has separate immutable stdout,
stderr, complete gzip record, start checkpoint and result checkpoint. A global
checkpoint is atomically replaced after each state transition. Startup records
are fsynced before the subprocess is invoked. An interrupted or reserved
attempt is never automatically retried.

The controller captures stdout and stderr through pipes into memory, matching
the original process-output mechanism. It persists both raw streams and fsyncs
them before parsing the large JSON/histograms. A private 64 MiB file is truly
preallocated with `posix_fallocate`. Only `ENOSPC` releases this reserve, and
only the identical persistence operation is retried. The subprocess call is
outside that retry function. Both files and containing directories are fsynced;
this improves survival of process-level failures without claiming power-loss
durability of a temporary filesystem.

The controller is pinned to CPU 0. The child's initial full CPU affinity is
restored before exec, because the unchanged harness discovers CPUs with
`sched_getaffinity` before applying its own coordinator/worker pins. Simply
inheriting the controller's one-CPU mask would change the benchmark and make
the multi-worker harness fail. The full child mask and controller CPU are
recorded in the recovery manifest.

For every whole subprocess, including setup, measurement, teardown and result
checkpointing, the controller holds an exclusive advisory flock on
`/tmp/nazo-state-round5-timing.lock`. It records UTC wait, acquisition and
release times, file-device/inode identity, process PID and process UTC bounds.
The open descriptor and path inode must agree before and after the protected
interval. Lock waiting does not consume the 90-second subprocess timeout or
the separately disclosed active-process execution budget. The controller also
requires at least 256 MiB free space on `/tmp` and the workspace before starting
another job. These controls coordinate participating work; they do not prove
exclusive use of the physical host.

The frozen runtime controller SHA-256 is
`6c5f945bb667710b49925ffe3c769cbd3fc8a2e90cec9acb57396f0cbe05be99`.
Its imported audit helper SHA-256 is
`d282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f`.
Neither file is to be edited while the suffix process is active. The recovery
does not rebuild the benchmark binary.

## Independent accounting and paired summaries

After the suffix receipt exists, run the separate auditor:

```sh
python3 research/33-full-engine-round8/audit/audit_io_recovery.py
```

Its default output is `/tmp/nazo-p8-io-audit-9a14c82de1a3`. The auditor imports
the fixed arithmetic/histogram audit primitives, but never imports or executes
the recovery controller. It holds the common lock and uses the coordinator CPU
while inspecting full evidence. It verifies all available stdout identities,
exact histograms and rank admission, role/worker accounting, formulas, raw
stream files, per-job checkpoints, source/ELF identities, lock inode continuity
and UTC coverage. The ordinary complete-campaign auditor remains strict and
will not call the interrupted original campaign complete.

The new output deliberately says `passed_with_unavailable_attempt`,
`accounting_complete=true` and `measurements_complete=false`. Its files are:

- `attempt-ledger.json`: all original 282 IDs in order, including the explicit
  unknown result for 164.
- `summary.csv`: all 281 available observations, with their protocol segment
  and permitted comparison scope; no winner selection or pooled estimate.
- `paired_summary.csv`: every original case/pass/repeat/backend pair, keeping
  the left/right observations, ratios when available, and protocol scope.
  Only the Baseline/candidate pair containing unavailable 164 is marked
  unavailable. Candidate 165 remains in the individual observations.
- `IO_RECOVERY_AUDIT.json`: identities, checks, segment counts, the missing
  result and limitations. It does not certify causal attribution or adoption.

The original compressed archive, recovered prefix, fragment, log and all
successful observations remain evidence. The I/O incident and missing result
cannot be turned into a normal complete receipt, and the lock amendment cannot
retroactively make the original unlocked prefix an isolated experiment.
