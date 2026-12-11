# Worker affinity R3: default CGU1 artifacts and paired lifecycle oracles

This source-only kit prepares two independent normal release artifact jobs and two independent focused correctness jobs. Root publishes and executes them. No helper, compiler, test ELF, service, observer or benchmark was executed during this kit's preparation. Successful build or oracle results alone will not establish performance acceptance.

## Fixed source pair

| Role | Published commit | Exact Git tree | Equivalent local source |
| --- | --- | --- | --- |
| parent | `f602aeb3c2bc69f830d1f97d5749468acfe7d145` | `e424e5167752dbf1cd9c52a4c3486b8412f90a76` | `707b3fca999d010e88a96c850365e837eb3d83da` |
| worker | `80aaf7fcd61883f492adff2f0c9855a806c61883` | `eebdc9d68bd735cd6240d6ecf27bbf521ab4ab27` | `fd328e86c985a24f2c8643a207704b070cf18f3e` |

The pair stays on product base `d34931731a2aeb5585c93c7d323a76c079c8ea8c`. It does not silently use later PR heads. Both arms have the same five Linux common oracles. The candidate adds the separately frozen affinity-preserving lazy worker and five private oracles; it does not contain the independent lazy-completion candidate. Source manifests are part of the pinned trees. The public identities come from root's R3 publication receipt; the equivalent local immutable trees were independently checked during source preparation. CI checks its actual source HEAD and tree again.

The actual R2 failure remains in its original record: run 48859413400, correctness job 150245931407, 223 passed / 1 failed / 1 ignored. `already_inherited_mask_serves_first_lua_without_an_affinity_set_attempt` immediately asserted zero active permits after joining only the reactor and observed one. R3 changes four test retirement waits, preserving the original three-second deadlines, all assertions and every production byte. Worker Task/completion ownership can survive reactor join; busy release alone is not a destructor barrier. The R3 source correction does not itself prove eventual cleanup. This kit runs the corrected resource conditions on the real test ELF, retaining any repeated failure.

## Normal default release build

The normal artifact portion is a narrow derivative of `completion-service-build-r1`. Only exact source identities, role/provenance labels, helper deployment paths and this plan change. The one normal Cargo command, compiler contract checker, dependency capture, child ownership, five driver links and original measurement bytes remain unchanged.

The normal profile is the checked-in profile: Rust 1.100.0 / commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, O3, ThinLTO, debuginfo1, Native CGU1 and service CGU1, Cargo jobs1. There is no service128 override, target-CPU specialization or weaker fallback. Each arm uses the same `source` checkout path, `build-target` path and helper path on a separate Ubuntu24.04 hosted job. The wrapper verifies Ubuntu24.04/glibc2.39, exact helper pins and both workflow copies.

The normal build command remains:

```text
cargo build --release --offline --locked --message-format=json-render-diagnostics \
  -p nazo-state-server --lib --bin nazo-state-server -vv
```

Repository-local packages are explicitly cleaned in the owned target and every actual local artifact must be fresh. The three actual first-party rustc commands must show O3 / CGU1 / debug1; libraries use the recorded ThinLTO bitcode contract and the final server uses ThinLTO. Actual Cargo profile and complete exact feature markers are checked independently of source declarations:

- Native: `fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector`.
- Service lib/bin: `cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector`.

Native does not acquire an artificial default marker. Source, manifests, Cargo.lock and profile remain exactly pinned. These features are not reconstructed from a workspace development build.

After this single successful normal lib+bin build, the captured exact rlibs link the same five drivers, in the same order: ordinary Native, ordinary wire, ordinary Commands/request, Lua wire, Lua Commands/request. Direct links retain O3 / CGU1 / ThinLTO / debug1 and the same check-cfg flags. Every captured rlib/shared library identity is checked before and after every link. There is no failed-build inheritance or additional normal service build. No linked executable is run by this artifact job.

Eleven of the established fourteen source files are byte-identical to the completion kit: `frozen-originals.json`, `run.py`, `summary.py`, `driver.rs`, all five Lua script files, `panel.json`, and `smoke.json`. Original ordinary driver SHA256 remains `3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`; Lua driver remains `9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66`. New manifest builder kind is `single-normal-cargo-worker-affinity-d349-default-r1`; the reader accepts only these two published sources and this exact new source set. Historical artifacts are not relabelled.

## Independent same-ELF oracle jobs

Each role has a separate Linux job and a newly created empty `oracle-target`, with no restored target cache. It selects only `nazo-state-server --lib` with the package's default full features. It does not pass `--all-features`, avoiding unrelated `research-uring` union changes. This is an explicitly separate O0 / debuginfo1 / debug-assertions-on / overflow-checks-on correctness build, not the O3 performance artifact. The actual test profile and full Native/service feature lists are checked in the Cargo compiler-artifact stream. This distinction remains in every receipt.

`oracle-gate.py` performs exactly these owned stages:

1. Capture and verify the exact Rust compiler version.
2. Run the existing complete source-manifest check on the fully materialized source checkout.
3. Run `cargo test --offline --locked -p nazo-state-server --lib --no-run --message-format=json-render-diagnostics` with debug1 and incremental disabled.
4. Freeze the actual server library test ELF, record all test-build dependency identities, and run the copied same ELF with `--list`.
5. Run that exact ELF with `script::work:: --show-output --test-threads=1`.

The parser requires the exact selected roster, no missing/extra/duplicate/ignored or failed selected tests, and final pass/filter totals derived from the actual whole-ELF list. The parent must execute five common tests. The candidate must execute those five plus all five private tests. It does not infer these passes from a generic Engine green status.

The common tests cover worker panic/receiver close ordering; claimed dispatch cleanup without fake completions; failed dispatch preserving unrelated reactor connections; duplicate installation preserving the store and runtime lifetime; and real same-process affinity before/after narrowing, concurrent first and warm Lua calls, ordinary KV and teardown. The four first INCR calls and four warm calls must retain the source oracle's atomic results.

The private tests cover an unused worker source serving ordinary requests without entering a worker view; startup failure and retry on the same reactor while KV stays available; terminal shutdown rejecting a cold handoff; capture failure preserving runtime bind/KV/Lua/release; and an already inherited mask serving first/warm Lua without any set attempt. Original assertions retain source/view/probe counts, active permits, prefix ACK/EOF, Weak release and the bounded ownership-retirement checks. The last two Linux probes must emit their exact success reports. The injected failures remain cfg(test) faults, not proof of an actual restricted kernel or OS resource outage.

The job requires at least two available logical CPUs and records the actual helper affinity without pinning it. The common oracle itself captures runtime, narrowed reactor and worker masks inside one process. Its output must show `multiple_cpus=true`, the reactor on one allowed CPU and the worker restored to the complete original runtime mask. A single-CPU run is rejected as insufficient widening evidence, rather than passed without that part of the contract. This is a logical-mask proof; it is not a claim of physical-core isolation or exclusive host capacity.

The test ELF and dependency identities are rechecked after the actual run. Raw list/output/error streams, actual Cargo rows, source/compiler/profile/features, masks, counters implied by the executed exact source assertions, and the frozen test ELF are archived. The helper records test elapsed time only as operational evidence and does not treat these few correctness calls as latency samples.

## Resource exception and complete cost boundaries

A successful initial affinity observation permits delayed worker startup. If the initial observation fails, compatibility requires the candidate to start the worker eagerly at the original unpublished runtime-bind point, inheriting the kernel's actual mask. That fallback retains the eager thread, channel and source-owner costs. It is explicitly covered and labelled, never counted as an unused-feature zero-thread result.

For normal lazy startup, the first call retains thread creation, channel/readiness handshakes, current-mask reading, required restoration/readback, engine-view entry and claim/permit ownership. Already-equal masks must avoid an unnecessary set; a genuinely failed restore remains a local failed attempt that is joined before retry. Warm requests retain the existing sender path. The inline affinity state and retained cold source/context also have a construction/lifetime cost; no inline-versus-Box win is assumed.

These jobs do not measure memory, CPU efficiency, throughput or P99. Normal paired O3 artifacts will feed the already reviewed full Lua/ordinary panel machinery, including controls, AA repetitions, first activation, warm execution and shutdown/resource observations. No existing workload, threshold, budget, histogram or pipeline is changed here. Completion polling overhead remains outside this candidate and must not be presented as removed by a lazy thread alone.

## Supervision and failure evidence

The normal build wrapper retains its original 70-minute outer / 60-minute inner-stage limits within a 90-minute job. Its cleanup and quiescent-only archival are unchanged. The oracle job allows 30 minutes for its fresh debug compile and five minutes for the complete selected test process; individual source assertions still retain their original three-second deadlines. Test iteration count and semantic thresholds are not widened.

Every oracle subprocess is owned from Popen through all subsequent record/save/wait operations. On an interruption or timeout, only a still-unreaped live child's owned process group may be killed; it is waited and its group must become absent before output is hashed or archived. No signal is sent to a reaped process-group number. An interrupted Popen assignment, surviving group, uncertain cleanup or failed save is not converted into a no-child proof. Unknown ownership permits only the top-level failure receipt to be archived, preventing live Cargo/test output from being packaged as stable evidence.

All failed runs, timeouts, absent markers, insufficient CPU masks, library changes and source/feature/profile mismatches remain failures with raw receipts. The same workflow bytes are deployed both under the helper directory and `.github/workflows/pr158-worker-affinity-service-artifacts-r1.yml`; source pins bind both execution entry points. Parent and worker are separate matrix arms with fail-fast disabled. This kit neither updates PR #158 nor merges anything; root owns publication and final acceptance.
