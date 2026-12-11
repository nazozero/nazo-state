# Session E: ordinary storage capability cost

This is a finite performance experiment for **one exact product commit** in
three feature closures. It measures ordinary string operations when neither
JSON nor Search is used. It does not replace the independent capability,
expiry, persistence, feature-union or indexed-document correctness gates.
The caller must select a product commit that has passed the relevant gates.

The implementation has been prepared for review and plan-only validation.
No local Rust build, product execution or performance result is implied by
the source or a `planned_only` receipt.

## Execution and ownership

Use an isolated Linux GNU runner, Python 3.11 or newer, and exactly Rust and
Cargo 1.100.0. The script owns a new output directory, one detached source
worktree, its private Cargo target, frozen dependencies, binaries and child
process groups. It never resets or compiles the supplied checkout. It never
removes unrelated processes or another session's build directory.

```sh
python3 research/pr158-session-e-20261211/ordinary_study.py \
  --repo /runner/source \
  --ref 0123456789abcdef0123456789abcdef01234567 \
  --output /runner/artifacts/ordinary-plan \
  --cargo /runner/toolchain/bin/cargo \
  --rustc /runner/toolchain/bin/rustc \
  --plan-only
```

The SHA is a placeholder, not a default or a claim that any gates have passed.
Replace it with the exact reviewed commit, including its test-only followups.
An abbreviated SHA, branch, tag or moving head is rejected. The output must
be new and outside both product and harness checkouts. To execute, use a new
output path and omit `--plan-only` after the candidate's correctness gates
and the independent runner allocation are confirmed.

Plan-only mode validates paths and the SHA syntax, copies and hashes the
harness, generates the common plans, and checks both complete cycles with an
independent Python byte map. It starts **no subprocess**: no Git, toolchain
version command, compilation, linking, Native/Embedded/TCP operation or
performance measurement. The SHA is resolved only during execution.

Execution has a fixed 45-minute wall budget. Allow additional workflow time
for the always-running evidence upload. There is no automatic retry, resume,
tolerance increase, failed-sample removal or adaptive workload change.

## Reused build and measurement machinery

`capability_study.Study` supplies exact Git source verification, toolchain and
environment checks, explicit host/target separation, actual Cargo JSON
feature/profile verification, content-addressed dependency copies, and
standalone linking. Small explicit hooks choose the release profile, capture
the server executable and select ordinary drivers. The original correctness
entry point retains its O0 profile, handoff oracle and library-only build by
default. This experiment does not use an O0 ELF as performance evidence.

`run.py` supplies the serial alternating schedule, barriers, private listener
startup, process identity/tick sampling, RSS/PSS observations and bounded
histogram verification. `ci_study.completed_rows` and `paired_summary` supply
the existing schedule and paired-ratio checks. These files are copied and
hashed unchanged; their existing performance builder is not invoked.

`service_driver.rs` is reused unchanged. It only imports capability-independent
storage and Embedded APIs. It supports any nonempty prepared query list;
the number eight is its **warmup cycle count**, not a query-count restriction.
`ordinary_driver.rs` imports only `ByteStore`, `Native`, `serde_json` and the
standard library. The old native research driver unconditionally references
JSON/Search types and cannot be used for a reduced closure.

## Exact feature closures and profile

All three builds use the same detached source worktree at the same absolute
path and the same exact commit. Every source file, actual Cargo artifact,
rlib, driver source, server image and link command has a retained receipt.

| Closure | Cargo selection | Actual core features | Actual service features |
|---|---|---|---|
| full | Service defaults | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector | Committed default closure, including default/json/search |
| reduced | No defaults; sentinel, vector, timeseries, probabilistic | fixed-clock, key-watch, persistence, probabilistic, timeseries, vector | Exactly sentinel, vector, timeseries, probabilistic |
| union | No defaults; nazo-state/search plus the four reduced service features | Same eight features as full | Same four features as reduced |

Each build requests both the service library and server executable. Product
artifacts and standalone drivers use release O3, LTO off, debug information
zero, 128 codegen units, debug assertions off and overflow checks off. Cargo
uses two jobs, `--locked`, incremental compilation off and an explicit native
GNU target triple. Build-script optimization stays at zero in every arm.
Conflicting profile, target, wrapper and Rust flag environment values are
removed and recorded. Cargo's actual profile and feature sets must match;
directory names alone are not evidence.

Before any later Cargo invocation, all selected dependencies and the server
ELF are frozen. A frozen dependency shares no inode with the mutable target.
The standalone Native and service drivers link only to those frozen copies.
No flavor-specific cfg is added to ordinary drivers. ELF hashes are verified
before and after panels; raw Cargo JSON and verbose stderr remain available.

Full and union have identical core feature sets. Their core rlib and Native
ELF hashes are compared explicitly, without requiring or manufacturing
equality. Native full/union is a natural control for service-only trimming;
it is not an expected performance gain. Server, Native driver and service
driver **file sizes** are recorded separately. Rlib bytes are not a memory
measurement. No stripping or feature deletion happens after a build.

## One common ordinary program

There are two workloads, each exercised through Native, Embedded and TCP:

| Workload | Seed | Complete measured cycle | Post-check |
|---|---|---|---|
| GET-only | SET and GET all 4096 keys at version 0 | GET all keys in ascending order: 4096 commands | GET all keys at version 0 |
| Mixed 50/50 | Same seed | For every key, SET version 1 then GET it; for every key, SET version 0 then GET it: 16384 commands | GET all keys at version 0 |

Keys are `ordinary:` followed by a 16-character hexadecimal row number.
Every value has 32 bytes: its first eight bytes encode that row in little
endian, the next byte is its version, and the remainder is a deterministic
binary suffix. A GET that returns another key's value therefore fails.
Binary values also include normal string escaping cases. Every measured SET
changes bytes, including across cycle boundaries. This is a fixed Memory
working set, not a four-hot-key workload behind a larger seed.

The Python oracle decodes the generated request frames independently,
executes two cycles against a byte map, reconstructs complete RESP replies,
checks per-key command counts and verifies the final complete state.
Native and service use the **same frozen plan JSON**. The Native driver
parses its RESP requests outside timing into prepared SET/GET operations and
independently checks the complete key/value/phase contract. Inside timing it
calls Native APIs directly; it does not pay for RESP decoding or encoding.
The service driver sends the unchanged requests through Embedded or TCP and
checks the entire expected reply. There is no JSON, FT, vector, suggestion
or other capability object/command in either workload.

All 4096 keys are checked during seed, every full query cycle and the final
post-check. Both drivers warm up **eight complete cycles**. Native uses 16
shards, matching the unchanged Embedded driver; the unchanged TCP runner
starts its server with 32 shards. Only measurements **within the same
surface** are compared. There is one synchronous client, one connection and
no pipeline: these are serial latency/CPU/throughput observations, not
saturation, contention or multi-client scalability results.

## Timing and accounting

Prepared plans, Native RESP parsing, independent fixture checks, seed,
warmup and the fixed histogram allocation occur before the ready barrier.
The supervisor samples process clocks/memory, sends one newline, and the
driver starts its measured clock. Each query's latency includes the real
API/request and full reply verification. An owned Native GET result is
dropped before its latency timer ends. Histogram updates and loop/time
checks are included in elapsed throughput time, after the per-query timer.

Both histograms have 64 × 1024 fixed counters and allocate no per-query
measurement records. Their raw nonzero buckets, operation count, P99 lower
and upper bounds are independently checked by the orchestrator. Native's
post-run `done` event, exact operation count and whole-dataset assertion are
checked explicitly because the generic runner does not require Native done.

The time limit is checked after a complete cycle. A 5000 ms request can
therefore overshoot by a cycle: 4096 GET-only or 16384 mixed commands. The
actual `elapsed_ns`, complete cycle count and check interval are retained;
throughput uses actual elapsed time. No nominal-duration denominator or
query subsampling is substituted.

The measured report is emitted after the wall interval. The process remains
at a second barrier for resource sampling, before post-checks and teardown.
CPU from `/proc/PID/stat` spans ready to measured-report and includes bounded
histogram serialization/barrier work. Clock-tick resolution and process
start-time checks are retained. The supervisor does not claim to exclude
unrelated host activity; host CPU counters, boot identity and affinity remain
in the evidence.

Native and Embedded resource figures include the driver and storage engine.
TCP's primary CPU figure is the server; the client CPU, RSS and PSS are also
retained, and server-plus-client CPU/PSS ratios are reported. Summed RSS is
labeled as a process sum that can count shared pages more than once. No
client, fixture, response-validation, histogram or runtime cost is silently
subtracted or moved out of the accounting to claim an improvement. VmHWM is
the observed process high-water RSS, including preparation.

## Fixed paired schedule and stopping rule

The six cells are GET-only and mixed crossed with Native, Embedded and TCP.
For full versus reduced, first run same-full-ELF A/A, then A/B. Repeat the
same A/A-before-A/B process for full versus union. Every panel has four pairs
per cell and five seconds per run. `run.py` alternates role order by repetition
and case offset; every run has fresh processes and storage. The full baseline
is remeasured in each contrast rather than borrowed from another session.

The complete schedule has 192 runs and **960 nominal timed seconds**. Setup,
warmup, cycle overshoot, builds, linking and reporting add wall time. A panel
has a 420-second ceiling, each Cargo build an eight-minute ceiling, and the
whole job stops at its fixed 45-minute budget.

The A/A gate uses the existing median of paired second/first ratios, with
inclusive bounds of 0.95–1.05 for throughput and primary process CPU/op, and
0.85–1.15 for P99. All six cells must pass. A failed gate immediately stops
subsequent panels without retry or bias subtraction; the raw data remain.
TCP total CPU and both processes' memory are reported alongside the primary
gate, not removed from the evidence. A/B summaries show paired ratios and
complete raw measurements; passing means the data are complete and verified,
not that an optimization is accepted or that overhead is zero.

The result applies to ordinary operations with unused JSON/Search at this
working set and concurrency. It does not justify removing functionality in
a workload that uses it, nor claim equivalent persistence, indexed writes,
cross-node behavior or saturated throughput from this Memory experiment.

## Evidence to retain

Always upload root JSON declarations/results, the frozen `harness` and
`plans`, `commands`, each `builds/*/manifest.json`, raw `builds/*/cargo*`, source
receipts, `configs`, and every `runs` directory. Retain the three frozen
server images and both drivers for each closure when artifact size permits;
their sizes and hashes are already in the manifests. Exclude mutable
`private-target`, dependency copies/CAS and worktrees from routine uploads,
while leaving them in the runner-owned output until job cleanup. A failed
build or invalid measurement is evidence to diagnose, not a successful
counterexample or a performance result.
