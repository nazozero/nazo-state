# Optional durability: build, replay, and evidence checks

This study has two source generations: **A1**, which produced the historical v4/host-admission/component evidence, and **A2**, which adds the explicit synchronization policy. Use the generation identified by the observation, rather than substituting the final candidate into an older benchmark. The strong baseline is exactly `af3f425c13d345e168eddb91dec60ee53baee237`; do not substitute the current default branch. This study uses Rust **1.100.0**, Edition 2024, release/ThinLTO/one codegen unit, the ordinary published hash choices, and 256 shards.

For exact historical A1 source replay, use commit `925a0e7b12674ee8a19c16886a885c6c44a4b1a5` and overlay the frozen v4 source snapshot, or use the preserved original ELF. The commands in the historical v4 sections below are run from that A1 checkout. A fresh build of the final compatible benchmark is a new source/executable identity; it cannot replace the recorded v4 ELF or its observations.

## Build the same harness against both engines

The candidate and baseline must use the same complete harness snapshot and Cargo.lock. The baseline build disables only the harness `async-api` feature and changes its `nazo-state` dependency path; it does not contain an alternative benchmark loop. `run.py build` makes that copy and builds both versions. Give it a **new** output directory. It acquires the project's shared timing lock, writes compiler stdout/stderr, records all source SHA-256s before and after the builds, and writes executable paths and hashes to `binaries.json`.

```sh
# For historical v4, run from the A1 checkout with its frozen overlay.
rustc --version
cargo --version

git worktree add /absolute/path/nazo-baseline af3f425c13d345e168eddb91dec60ee53baee237

python3 research/optional-durability/run.py build \
  --output /absolute/path/optional-build \
  --baseline /absolute/path/nazo-baseline
```

The build is offline to preserve the already-resolved dependency set. The Cargo cache must contain the exact lockfile packages. On this research host the installed toolchain was selected with:

```sh
source /workspace/scratch/f24e11454917/toolchain/env.sh
```

This is a host-specific convenience path, not a project dependency. Verify that the invoked compiler reports 1.100.0 on another host.

## Functional checks precede performance

The public references must be built from the pinned official source versions: Kevy Embedded **7.0.0**, Redis **8.12.0** (`215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2`), and Valkey **9.2.1** (`d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`). Redis and Valkey run as fresh controller-owned processes. An existing user service is never used.

```sh
python3 research/optional-durability/run.py run \
  --output /absolute/path/optional-smoke \
  --binaries /absolute/path/optional-build/binaries.json \
  --panels core,confirm,kevy,resp --smoke \
  --redis-bin /absolute/path/redis-server \
  --valkey-bin /absolute/path/valkey-server
```

The short smoke cases test functionality; their rates are not performance evidence. Historical v1–v3 smoke receipts are retained under `results/`. The pre-measurement review identified the still-enabled Kevy automatic AOF rewrite setting; v4 explicitly disables it through the official builder. Only the final v4 rank binaries are used by the formal screen. The four v4 Kevy smoke cases check the final effective settings. The unchanged v3 crash executable has exactly the same SHA-256 as v4's crash executable and retains its own correctness receipts.

## Reproduce the fixed 420-observation screen

```sh
python3 research/optional-durability/run.py run \
  --output /absolute/path/optional-screen \
  --binaries /absolute/path/optional-build/binaries.json \
  --panels core,confirm,kevy,resp,regression \
  --seconds 2 --latency-seconds 2 \
  --redis-bin /absolute/path/redis-server \
  --valkey-bin /absolute/path/valkey-server
```

The plan is written before execution and cannot be changed in place. Completed or failed observations are never replaced by retries. The same command can continue a campaign without rerunning completed IDs; a partially written ID is retained as incomplete and will fail the audit. A new attempt requires a new output directory and must keep its separate identity.

The runner sets the process CPU allowlist before opening an engine. Nazo's writer, Kevy's maintenance thread, and the owned RESP server inherit the same four guest CPUs. This is a shared total CPU budget, not proof of physical host exclusivity. All setup, measurement, final drain, and owned-server teardown for a case occur under `/tmp/nazo-state-round5-timing.lock`. Raw data directories are fresh and removed after a case unless `--keep-data` is specified; stdout, stderr, server logs, and execution receipts remain.

The workloads are the eight cells in PLAN.md. Throughput workers inspect a controller stop flag once per 64 operations and perform no per-request clock read. Full-latency passes are separate. Successful writes flip each caller-owned key's complete payload; queue-full rejection does not advance that key's generator version. Shared transactions atomically replace one common key and one caller-owned key. This is deliberately different from #66's distinct keys sharing a shard.

Every Async queue-full rejection is counted separately and charged to total CPU. The report includes write throughput, rejection rate, and the accepted read/write mix. A mixed-load total throughput increase accompanied by a changed accepted mix is not an equal-mix performance win. The final explicit barrier is timed separately and included in drain-inclusive throughput and CPU. No tail percentile is promoted past its own population gate: P99.9 requires at least 100,000 samples for that role.

Kevy EverySec/No retain their default staging ring and background maintenance, with automatic rewrite disabled. Redis and Valkey automatic rewrites are also disabled. Their everysec/no policies do not have the same acceptance, process-crash, error, or hard loss-window contract as heap Async. Cross-shard Kevy transactions are not used as a crash-atomic Nazo equivalent. RESP deployment measurements include client plus server CPU and use a different call path from embedded APIs.

For the post-window drain of RESP everysec/no, the harness explicitly switches to `appendfsync always`, performs an ordered sentinel SET, then restores the measured policy. This is a separate forced final confirmation; it is not attributed to the normal policy's per-request guarantee and is not called WAITAOF.

## Independent residual-lag diagnostic

```sh
python3 research/optional-durability/run.py run \
  --output /absolute/path/optional-lag \
  --binaries /absolute/path/optional-build/binaries.json \
  --panels lag --seconds 2 --latency-seconds 2
```

These are four additional diagnostic processes, not part of the 420 ranking observations. An observer captures a fence approximately every 20 ms and then waits for that already-accepted prefix. Each sample records `fence_capture_ns` and `remaining_confirmation_ns`. This measures residual prefix-confirmation delay from the sample, not a complete per-request acceptance-to-sync latency distribution. The normal observations separately retain pending bytes, pending records, and accepted-minus-durable lag in records. Peaks sampled every 20 ms are labelled as sampled peaks.

## Process-kill and dependency-prefix oracle

```sh
python3 research/optional-durability/run.py crash \
  --output /absolute/path/optional-crash \
  --binaries /absolute/path/optional-build/binaries.json
```

The twelve planned cases are Async, Write, Async-sync, and strict Sync, each killed after 17, 257, or 4097 externally observed accepted events. Every transaction updates `root=sequence` and a unique child containing its full sequence/predecessor payload. The controller reads with a deadline using selectors, sends SIGKILL, and drains all remaining complete newline-terminated events. A partial final line is kept in the raw event file but is not counted as an acknowledgement.

The controller checks contiguous sequence/ticket identity, monotonic confirmation prefixes and timestamps, and requested confirmation semantics. A successful case must reach its target and exit from SIGKILL; timeout or premature exit cannot become success merely by recovering an empty database. Recovery verifies every child, all bytes, dependency closure, the exact resident count, the absence of later orphans, and retention of externally written and durable-confirmed prefixes.

The writer timestamps events with `CLOCK_MONOTONIC`; the controller records its own monotonic timestamp immediately before sending SIGKILL. Reported missing-ACK timestamp spans and ages at that signal are observations. A single missing ACK can have a zero span. They do not establish a hard maximum loss-time bound. SIGKILL retains the operating-system page cache and does not certify physical power-loss behavior.

## Recompute and verify identity

```sh
flock /tmp/nazo-state-round5-timing.lock \
  python3 research/optional-durability/analysis.py /absolute/path/optional-screen

flock /tmp/nazo-state-round5-timing.lock \
  python3 research/optional-durability/analysis.py /absolute/path/optional-lag
```

The analyzer checks planned configuration, effective Kevy rewrite settings, accepted/rejected accounting, per-role histogram populations and merged bins, P99.9 qualification, CPU and wall/rate arithmetic, final Async prefix drain, and sampled admission bounds. Invalid observations stay in raw files and audit errors but are excluded from aggregates. CPU windows under 50 ms remain as raw values with explicit qualification warnings; paired CPU ratios carry both baseline and candidate qualification flags. The independent audit additionally recomputes worker sums, all progress invariants, quantiles, and source/executable identities.

`analysis/processes.csv` is one row per valid observed process; `aggregates.json` retains counts, medians, minima, and maxima; `regression-pairs.json` contains matched-round candidate/baseline ratios. The markdown report never substitutes ratios of unrelated medians for paired estimates. Raw stdout retains the complete HDR bucket populations and sample observations.

Before interpreting a run, compare every receipt's `binary_sha256` with its intended build manifest; compare the build's source-before/source-after manifests; compare the copied baseline harness with the candidate snapshot except for the dependency path. The formal host's pinned executables are:

| Executable | SHA-256 |
|---|---|
| v4 candidate benchmark | `a50cb2dde7386191c53811410565bddb0c5bcae87f7c4d04b77f702e0f9ce8d3` |
| v4 baseline benchmark | `0cbd9be6d47430f8f35620b6355bec20461f889575e9665bcf10f945c1b12dc3` |
| v3/v4 crash oracle | `d6a69043c595d6869297b438218f1277b07332e4b079e05ebed02f556ef15877` |

On the original host, the final manifest is `/workspace/scratch/aa65c106dd42/harness-build-v4/binaries.json`. New hosts must record their own executable hashes and environmental receipts; binary-path differences and newly built identities are not silently substituted into historical observations. The fixed two-second screen is a bounded characterization and regression gate, not a long-duration production capacity certification or a physical-device causal proof.

## Historical resource event and separately identified continuation

The original host exhausted its shared volume in original case 231,
`kevy-r2-write-t4-b4096-kevy-no-throughput-candidate`. Its empty stdout and receipt
remain present and invalid. The failed owned WAL was inventoried and archived
before its disposable directory was removed. The analysis of `results/screen-v4`
therefore retains **419 complete observations plus one invalid**, rather than
claiming a successful 420-observation campaign.

The independent `recover_run.py` controller checked the exact v4 ELF identities,
the original 20 source inputs and the unchanged original plan, then executed
only its 189 previously unexecuted IDs. It separately ran `results/recovery-v4`:
the single `write/4/4096` cell, all nine Nazo/Kevy modes, both passes and all three
rounds, 54 observations. Those 54 do not fill or replace original case 231.
`results/lag-v4` contains the four previously registered lag observations.

```sh
python3 research/optional-durability/recover_run.py sequence \
  --screen research/optional-durability/results/screen-v4 \
  --binaries /workspace/scratch/aa65c106dd42/harness-build-v4/binaries.json \
  --recovery research/optional-durability/results/recovery-v4 \
  --lag research/optional-durability/results/lag-v4 \
  --redis-bin /workspace/scratch/aa65c106dd42/redis-8.12.0/src/redis-server \
  --valkey-bin /workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server
```

This command preserves the historical host identities; a fresh build on a new
host uses the ordinary fresh-screen commands above. Each continuation phase
retains its controller SHA, source manifest, original-artifact classification,
space checks and completion receipt under `recovery-controller/`. The recovery
controller's 6.5 GiB check acquired and released the common lock immediately
before unchanged `run_case` acquired it again. That was a **non-atomic preflight
check**, with a possible intervening build; the limitation is recorded in
`results/RECOVERY_CONTROLLER_NOTE.json`. No active controller source was silently
changed. Subsequent controllers check capacity after acquiring the same lock
lease used for the complete measured case.

The independent recovery and lag analyses completed 54/54 and 4/4 respectively.
The lag diagnostic's small observer populations support descriptive median/max
remaining-prefix waits; they do not qualify per-operation durable tail SLOs.

## Explicit host backpressure follow-up

The original fail-fast results exposed substantial queue-full admission cost.
The separately registered `ADMISSION_FOLLOWUP_PLAN.md` fixes four cells, two
host adapters, two passes and three rounds. All 48 observations remain separate
from v4. The private harness adds only explicit retry of its known pure SET and
deterministic two-Put mutations, with a prefix wait outside store locks after a
returned `WouldBlock`. It does not retry arbitrary user callbacks. Its complete
logical-request timer includes all rejected attempts and waits.

`admission-followup/README.md` gives the build, eight-shape functional gate,
48-observation run and analysis commands. Both adapters share the frozen ELF:

| Executable | SHA-256 |
|---|---|
| Admission v1 benchmark | `23d73bcf1e149e848dbc71f7ff66f6ea144a1d8d1024c293fbfb87715ee93005` |

The original host manifest is
`/workspace/scratch/aa65c106dd42/harness-admission-v1/binaries.json`; its 28 source
inputs matched before and after build. `results/admission-v1/analysis/` retains
the complete role histograms' audit, individual worker retry counts, physical
admission equations, same-ELF check and 24 matched-round pairs. All 48 passed
1,584 original accounting checks and 21,005 additional admission checks. The
host and fail-fast accepted tail populations retain their different meanings.

Component results and the longer finite-window observations have their own
`COMPONENT_PLAN.md` and `COMPONENT_AUDIT.md`. The isolated component summary is
reproducible with the recorded script:

```sh
flock /tmp/nazo-state-round5-timing.lock \
  python3 research/optional-durability/results/components-v1/analysis/summarize.py
```

Its direct encoded-payload path and Async owned-payload path are not independent
additive stages, so their cost difference is never called an isolated queue
overhead. The synchronization-policy experiment has its own
`SYNC_POLICY_FOLLOWUP_PLAN.md`, worktree, source gate and ELF identity; it does not
alter the recorded A1 inputs or results.

## Source-generation boundary and final A2 replay

The A1 snapshots are complete for their declared inputs:

| Generation | Frozen source location on the research host | Historical executable |
|---|---|---|
| A1 v4, 20 inputs | `/workspace/scratch/aa65c106dd42/harness-build-v4/frozen-source` | v4 benchmark and v3/v4 crash ELF above |
| A1 host admission, 28 inputs | `/workspace/scratch/aa65c106dd42/harness-admission-v1/frozen-source` | admission v1 ELF above |
| A1 components, 8 inputs | `/workspace/scratch/aa65c106dd42/component-build/frozen-source` | `280e126ccf545c188cf333ffcfc0e16653d1ceb11396ef22648945b07d1d0506` |

For historical source replay on this host, create an A1 checkout and overlay the
frozen source files before running the corresponding historical commands:

```sh
git worktree add /absolute/path/nazo-a1 925a0e7b12674ee8a19c16886a885c6c44a4b1a5
cp -a /workspace/scratch/aa65c106dd42/harness-build-v4/frozen-source/. /absolute/path/nazo-a1/
```

For the historical host-admission case, additionally overlay its 28-input
snapshot on that A1 tree. Retain the original snapshot and receipts unchanged.
Rebuilding at a new filesystem path can change ELF identity even with identical
source; record the newly built hash and never substitute it into old receipts.

A2 adds `AsyncOptions.sync_policy`. The final root benchmark's `main.rs` receives
the necessary `..nazo_state::AsyncOptions::default()` struct update so its normal
entry point can compile against the final API while selecting EachBatch by
default. No measured loop changes. This is a new compatible source generation,
with a new hash; it does **not** identify the original v4 executable. Historical
generated harnesses and frozen snapshots are intentionally left untouched and
must use their A1 source context for exact replay.

The A2 experiment uses `sync-policy-followup/run.py` with explicit
`--v4-source-root` and `--engine` arguments. It checks only the nine v4 files it
actually reads: seven harness files plus the original controller and analyzer.
The new engine has an independent clean commit, source manifest and correctness
gate receipt. Consequently future changes to the main repository's production
sources or compatible benchmark do not rewrite the historical input identity.

The measured engine was the independent commit
`7d7c39bd55708e81141c93fc29c9494973ffaa5e`. Its ten functional shapes passed before
the fixed sixty policy observations and four new process kills. The definitive
commands are in `sync-policy-followup/README.md`. A fresh build uses the final
engine checkout and its reviewed commit/gate receipt while preserving the same
explicit A1 v4 control-source root. If relocating to different source paths,
preserve the old `generated/` directory with its manifest as evidence and start
a fresh generated directory; the generator records the new path dependency and
does not silently rewrite an old source generation.

| A2 executable | SHA-256 |
|---|---|
| Policy v1 benchmark | `da1d13259c4018e56e35d142a9bf2cf1c1a79473ea34bf32c6f9398d56d3230c` |
| Policy v1 crash oracle | `245eef962de2d61ab58d5c4a93996bf8fc8e1b883808fd4603aaf1ccd4b483fe` |

The host manifest is
`/workspace/scratch/aa65c106dd42/harness-policy-v1/binaries.json`.
`results/sync-policy-v1/analysis/` retains 60 valid observations, 1,980 original
checks, 37,663 policy checks and 30 matched-round pairs. The four new crash cases
keep complete pre-recovery directory bytes, per-file hashes and independent
frame/CRC scans. Recovery opens only a separate working copy and rechecks the
original/snapshot hashes afterward. All four observed D=0 and no lost observed
ACKs under SIGKILL; OS-cache retention is not a power-loss durability result.
