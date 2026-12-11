# Session A: preregistered owner and clock follow-up

This is a new experiment. It has not run and provides no product or performance
result. The completed [original study](https://github.com/nazozero/nazo-state/actions/runs/48771842284)
retains its **`inconclusive-aa`** result and all 96 observations. This follow-up
does not reinterpret that result, repeat it to select a favorable run, change
its tolerances, or discard its outliers.

The original artifact is `16518895229`, 14,061,864 bytes, SHA-256
`3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088`.
Its three full-feature builds and three executions of the same 48-case recovery
oracle succeeded. The new design responds to a measured duration cap and actual
same-binary variance. It adds a neutral-versus-neutral calibration before the
neutral-to-view contrast, and makes calibration decisions independently for each
cell.

## Frozen sources and shared infrastructure

| Source | Exact SHA |
| --- | --- |
| parent | `3207c15d75d926846fde6d3e368d4de81a4dca3d` |
| neutral | `256f8cabf863a2a7dc38b1aaa0d19b3c15014f04` |
| view | `65b93f999e632c67441a6aae459b8aa79e144e9a` |
| clock | `2b6909b6942e676e6f8538bd3007794dc4deb1fd` |

Later PR heads are not substituted for these frozen research sources. The new
runner imports the unchanged original `study.py`, `run.py`, and `driver.rs`,
checks their exact SHA-256 identities before running, and reuses the original
build, dependency-feature verification, driver compilation, ELF/symbol identity,
raw retention, timing, memory/CPU accounting, pairing and interpretation helpers.
It does not modify the original experiment or its code.

The profile remains **`full-o3-off-cgu128`**: Rust 1.100.0, O3, LTO off, debug
information off, CGU128 including release build overrides, two Cargo jobs and
incremental off. It remains a research profile, separate from default ThinLTO.
Every source uses one complete service library-plus-binary Cargo invocation.
Actual core and service feature sets, real compiler ELF identity, three actual
first-party O3/CGU128 commands and all dependency artifacts are checked and
retained. Native and commands drivers link that invocation's complete service
feature union. The identical wire ELF is checked across the selected sources.

Each job creates one detached worktree in the verified checkout object database.
All selected arms build sequentially at that same absolute path. Frozen ELF
copies are made before cleaning core/service artifacts for the next arm. Every
arm runs the same standalone 48-case SyncGroup recovery oracle against its own
already-built server. The oracle's ACK/NZSYNC, key-sharing and size controls
remain unchanged; they establish healthy-OS process-crash recovery, not power-loss
durability or observed coalescing.

## Separate jobs and causal boundaries

The workflow has two independent GitHub-hosted runner jobs. Builds and
measurements within each job are serial; neither job consumes the shared local
`heavy.lock`. The clock job has no dependency on an owner result.

| Job | Built arms | Measurement order |
| --- | --- | --- |
| owner | parent, neutral, view | parent AA → parent/neutral → neutral AA → neutral/view |
| clock | parent, clock | parent AA → parent/clock |

Each arrow denotes the next completed phase. Every phase has the entire fixed
panel and four planned pairs per cell, with exactly two AB and two BA orders.
The complete schedule is written to `plan.json` before any measurement. A/B
observations are conditional on that cell's own calibration, with explicit
non-execution records when the gate rejects the cell.

The second owner calibration actually uses the **neutral ELF for both roles**.
It does not reuse parent AA, another cell's result, or another job's measurements.
Parent-to-neutral and neutral-to-view are separate effects. Their ratios are not
multiplied or relabeled as a directly measured parent-to-view effect. Absolute
results from the owner and clock runners are not compared.

A separately explicit `--mode direct` is available for a future independent
parent-AA/parent-to-view study, using only parent and view builds. It is absent
from the workflow matrix and the owner schedule, and is not executed by this
predeclaration.

## Fixed owner panel and duration corrections

The owner panel retains all 12 original cells. At least four allowed logical
CPUs are required; otherwise preflight fails explicitly. The runner does not
silently reduce the panel. Server/client masks remain disjoint, using separate
physical-core groups when the exposed topology permits; four dedicated client
cores are not assumed.

| Surface | Memory | Write | Sync |
| --- | --- | --- | --- |
| commands | 32 B, 5 s | 32 B, 1 s | 32 B, 5 s |
| request | 32 B, 5 s | 4 KiB, 1 s | 64 KiB, 5 s |
| TCP, one client | 32 B, 5 s | 4 KiB, 1 s | 32 B, 5 s |
| TCP, four clients | 32 B, 5 s | 64 KiB, 1 s | 32 B, 5 s |

Every cell still requires at least **1,000 measured batches per client**. The
driver ceiling is **20 seconds**. All scalar schedules are the unchanged
`mixed50` workload. The 64 KiB cells retain pipeline 1 and 16 keys per client;
other cells retain pipeline 16 and 64 keys. Setup and four warmup batches remain
unchanged. The histogram remains whole-batch closed-loop latency including
reply checks, not per-command open-loop arrival latency.

Two cell budgets change prospectively:

- **c05 request/Write/4 KiB: 1 GiB → 2 GiB.** Every one of the original eight
  observations reached the 30,771-batch limit at 0.939770222–0.961727478 seconds.
  They all verified their replies/final state/reopen, but failed the one-second
  target. This cap is not accepted as a shorter measurement.
- **c06 request/Sync/64 KiB: 1 GiB → 4 GiB.** The original 16,298-batch cap at
  6,645–9,129 observed batches per second projects only 1.79–2.45 seconds. Keeping
  that cap while requesting five seconds would predictably create a new duration
  shortfall. This estimate motivates the new bound; it is not a performance result.

TCP4/Write/64 KiB keeps its original 4 GiB budget. All other owner budgets remain
1 GiB. Actual free space must cover the declared cell budget plus 64 MiB before
a persistent run. Actual cap hits, WAL lengths, allocated lengths, storage
hashes and elapsed time are retained; a future cap/time shortfall still rejects
that cell. No storage payload is uploaded, and WAL bytes are not treated as
physical device traffic.

The independent clock panel retains the original eight 32-byte cells: Native
Memory GET, commands Memory mixed50, request Memory GET, TCP Memory GET/P1,
TCP4 Memory GET, commands Write mixed50, request Sync mixed50 and TCP4 Sync
mixed50. Memory and Sync use five seconds; Write uses one second; all have the
same 20-second ceiling and 1,000-batch minimum. Pipelines other than TCP GET/P1
remain 16, with 64 keys per client. All clock WAL budgets remain 1 GiB. Embedded
cells still use one connection and cannot establish shared-runtime concurrency
benefits on their own.

## Unchanged gates, explicit cell-local decisions

| AA metric | Maximum absolute paired-median displacement | Maximum displacement of any pair |
| --- | ---: | ---: |
| Throughput | 5% | 20% |
| CPU per command | 7.5% | 25% |
| Batch P99 | 15% | 35% |

Every RSS/PSS pair must remain within `max(5%, 4 MiB)` of its actual baseline.
Every cell needs four complete pairs, correct replies/final state/reopen, its
requested duration and each client's minimum sample count. These gates are
imported unchanged from the original runner.

A rejected calibration yields `not-run-aa-rejected` for **that same cell's**
A/B phase. Other eligible cells proceed. The failed cell, its original four
pairs and all rejection reasons remain in the summaries and raw artifacts.
`calibration-decisions.json` identifies the exact calibration phase, baseline,
candidate and per-cell decision. Every cell also has `execution.json`, including
zero-observation exclusions. No other cell's favorable observation can fill a
missing or failed cell.

A cell execution exception is retained with its traceback; its remaining
scheduled observations are explicitly incomplete and are not retried. Any such
exception stops the entire job: a failed cleanup cannot leave an earlier process
running while later observations are collected. Only completed calibration
decisions are cell-local. A global deadline or termination is recorded before
raising its exception, remains sticky across archival, and ends a globally
incomplete job. The original cleanup/retention implementation and its bytes stay
frozen. Missing or unsuccessful measurements are not filled in.

This policy was tightened during independent review **before the first follow-up
product run**. A Python-only control found that the original failed-cell archiver
can preserve an earlier local exception while retaining a later cancellation in
its archive receipt. Without the sticky state, the new per-cell continuation
would have started more observations. The review also identified an uncertain
cleanup path; stopping on every execution exception avoids relying on an absent
cleanup-error file as evidence that no process survived. Neither correction
changes product sources, workloads, durations, thresholds or pairing.

A/B summaries retain all four paired ratios and the original review alerts:
throughput loss over 5%, CPU growth over 7.5%, P99 growth over 15%, or median
RSS/PSS growth over `max(5%, 1 MiB)`. These are descriptive alerts and are not an
acceptance budget. A complete subset never becomes global acceptance. The result
always has `performance_accepted: false`; any missing/rejected cell remains
visible in the job and contrast statuses.

## Runtime budget

In the previous real runner the full Cargo builds took 315.262, 232.877 and
191.830 seconds; the three driver sets took about 44 seconds in total. These
elapsed times include dependency reuse and are only planning inputs.

The owner schedule has 384 potential observations: nominal measured time is
1,408 seconds before startup, reopen, WAL hashing and summaries. Allowing the
larger five-second Sync WALs gives an estimated 2,600–3,000-second total job.
The independent clock schedule has 128 potential observations and 576 nominal
measured seconds, with an estimated 1,200–1,500-second total including two builds.
Combining both in one 52-minute budget would be unreliable, so they use separate
runners and separate evidence.

Both jobs retain a **3,120-second internal deadline** inside a 60-minute Actions
timeout, leaving cleanup/upload time. Estimates are not guarantees. Slow or
partial studies remain incomplete; no workload dimensions, sample counts or
durations are reduced to fit the deadline. `always()` uploads the original
compact evidence after any result, including rejected cells and partial phases.

## Infrastructure validation

```sh
python3 -m unittest discover -s research/pr158-session-a/owner-followup-20261211 -p test_followup.py -v
```

These synthetic controls exercise the actual phase/gating implementation with
temporary files and a mocked harness. They check exact source identities,
budgets/durations, four balanced pairs, failed-cell exclusion without cross-cell
substitution, the neutral AA source, retained non-retried exceptions, global
deadline propagation through the actual successful and failed-cell archiver,
sticky first cancellation, independent clock execution and the deferred direct mode.
They do not compile Nazo, run a service, acquire the heavy lock or collect product
performance evidence.
