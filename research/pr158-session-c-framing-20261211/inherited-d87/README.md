# Session C independent repeat: tracking and array

This is a new, predeclared repeat of the completed first-round study at commit `a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19`, Actions run `48767846324`. It does not modify, replace, trim or pool the first-round observations. `inheritance-a5.json` records every original file copied from that exact Git commit. The source, feature, build, wire and correctness contracts are inherited; only the explicit repeat panel, duration/budget, topology and boundary evidence below change.

First-round result links and raw archives remain in the separate evidence publication owned by session C. No large ZIP or ELF is copied into this harness.

## Exactly three independent jobs

| Study | CLI topology | Performance panel |
|---|---|---|
| tracking | isolated | seven tracking/control cases below |
| tracking | two-reactor-smt | the same seven cases |
| array | isolated | seven array/control cases below |

Each job builds baseline `3207c15d75d926846fde6d3e368d4de81a4dca3d` and its one independent candidate serially at the same absolute source path. Tracking candidate is `9e426c48db70d85ffaf9a74dccb7d412cedb6b8c`; array candidate is `f8b1f20333d3e535996a6b93324d32ba67ac94cd`. Exact trees and ancestry remain in `plans.py`. No header repeat or array SMT job is declared. An unsupported request fails explicitly; there is no topology fallback.

Tracking retains the original geometry of: `none-tcp4-p16-resp2`, `peer-tcp4-p16-resp2`, `self-tcp4-p16-resp2`, `peer-tcp4-p16-resp3`, `mixed50-peer`, `write-mixed50-peer`, `sync-mixed50-peer`. All retain keys64, values32, pipeline16 and four measured clients. The none/peer/self spectator semantics and setup barrier remain unchanged.

Array retains: `mget-n4-wire32768-resp2`, `mget-n8-wire32768-resp2`, `mget-n16-wire32768-resp2`, `mget-n8-wire65536-resp3`, `tcp4-mget-n8-wire32768`, `tcp4-mget-n9-wire32768`, `mget-n8-below-entry-32764`. All retain Memory/P1, keys32, exact values and MGET widths from the original panel. MGET is one command regardless of returned key count. The 32764-byte negative control remains below the large-array entry threshold; eligibility from request geometry is not branch instrumentation.

The original three functional smokes per study are inherited unchanged, including smoke cases outside this repeat's narrower performance panel. They use the original one-batch/1ms functional protocol and never count as performance samples. The exact three wire Rust tests and both baseline/candidate network101 plus tracking45 correctness suites also remain.

## Repetition and gates

Every performance case has six same-ELF A/A pairs, then six A/B pairs. Both use `ABBAAB` as the first role of each two-run pair: six pairs are twelve runs, not six runs. Each stage therefore has 84 rows; each job has 168 performance rows and a minimum declared timed duration of 840 seconds.

Every performance client must reach 5000ms and at least 1000 measured batches. The Rust loop boundary budget is 12000ms, not a hard wall deadline: a blocking batch can exceed it. The maximum batch count remains ten million. No workload geometry, sample requirement or failure is silently reduced.

The WAL budget is a fixed 512MiB for every arm, replacing the first-round 128MiB budget to accommodate the longer write interval. This is a checked upper bound and does not allocate a 512MiB workload in advance. The 256MiB aggregate MGET driver allocation estimate remains. Persistent runs still require SIGKILL/reopen and final-state verification. Successful WAL/data is hashed and removed after recovery verification, retaining small raw evidence; failures retain the full attempt. The root workflow should include `perf-storage/**` for failures that cannot complete the normal archive move.

A/A median paired B/A must remain within [0.95,1.05] for throughput, server CPU/command, client CPU/command and their sum; batch P99 uses [0.85,1.15]. All A/B pairs still run after an A/A bound failure. Such cases remain diagnostic and invalid for positive claims, with a non-green overall result. No A/A subtraction, trimming, threshold change, cross-job pooling or automatic candidate acceptance is allowed. All pair directions, memory data and controls remain relevant even when the median gate passes.

## Physical topology and actual thread gate

`isolated` requires two observed physical sibling groups. It uses one server logical CPU from the first physical group and one client logical CPU from the second. This deliberately remains the first round's one-server/one-client physical-core layout even if more cores are available. TCP4 shares that one client CPU.

`two-reactor-smt` requires at least two observed physical groups, each with at least two allowed SMT siblings. The two server CPUs come from different physical groups; the two client CPUs are their respective SMT siblings. Logical masks are disjoint, but server/client pairs share physical resources. This is not eight-core isolation. A known CPU quota below two cores is unsupported. Missing, overlapping/inconsistent, or insufficient sibling information is unsupported. All jobs keep server maxclients=5.

In Memory and Sync-group under the SMT topology, actual `/proc` evidence must contain exactly `nazo-io-0` and `nazo-io-1`, each pinned to a single declared server CPU, with the two workers covering different CPUs. The same TIDs, names and affinity must remain through the measured interval. Isolated runs require no `nazo-io-*` workers. Write/write-group enters `reactor::serve` directly and remains a single-reactor control even under the SMT CPU layout; it likewise requires no named I/O workers. No claim about actual multi-worker scheduling is made before these observations pass.

Thread snapshots include every observed server TID, `comm` and affinity, plus observation start/end monotonic timestamps and validation errors. A missing or mismatched observation fails the attempt and preserves evidence instead of changing the intended topology. Reopen correctness is inherited; thread boundary snapshots describe the measured service instance.

Each TID snapshot also reads its `stat` once inside that same outside window, retaining the raw text and parsed `utime_ticks`, `stime_ticks`, and `starttime_ticks`, plus `clock_ticks_per_second`. The parser uses the first opening and final closing parenthesis around comm, so spaces or parentheses inside a thread name do not shift fields. Later analysis can report whether both named I/O workers accumulated CPU instead of inferring traffic from existence alone. Cumulative CPU changes do not enter the stable-thread gate: that gate still compares only TID/name/affinity. There is no nonzero CPU requirement, including for 1ms functional smokes, and no new performance gate.

## Added boundary evidence, unchanged Rust driver

The Rust driver remains byte-identical to frozen e2 SHA-256 `e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75`. It receives the declared duration/budget through its existing interface. Its hot loop, HELLO3 handling, response checks, command counts and barriers are unchanged.

The Python boundary order is:

1. All clients are ready and the existing spectator precheck finishes.
2. Record and verify server thread-before; record each blocked client's before sample.
3. Preserve the original server-before sample, original wall-start, run/measured barriers, original wall-end and original server-after sample.
4. Record blocked clients' after samples. Persist server/client raw counters and the exact wall endpoints, then record and verify thread-after before sending finish.

All new TID reads and evidence writes occur outside the existing server CPU/wall interval. The previous `time.monotonic_ns()-start` expression only becomes `end=time.monotonic_ns(); wall=(end-start)/1e9`, with no extra wall-clock call. The service CPU interval still brackets the coordinated wall interval and includes the pre-existing sampling skew; no bias is subtracted.

`sample(pid)` reuses its one existing `smaps_rollup.read_text()` result. It now retains the raw text and every kB field, including Pss_Anon/Pss_File/Anonymous/AnonHugePages/Private_* when provided by the kernel, without another `/proc` read. Both server and client boundary samples therefore preserve anonymous/file/huge-page explanations for PSS mode changes. First-round n8/64KiB had same-ELF A/A PSS bimodality; its +12.55% paired median must not be automatically attributed to the array optimization.

Artifacts add `server-boundaries.json`, `server-threads.json`, `server_boundary_samples`, `server_thread_observations` and `observed_topology`. Existing client boundary fields, driver JSON, histograms and all old accounting remain. P99 is still pooled whole-batch closed-loop latency; P16 is not single-command P99. Total CPU still means server plus measured Rust clients, excluding Python orchestrator/spectator and total host CPU. RSS may double-count shared pages; PSS is an endpoint observation, not a peak.

## Build and execution identity

The reviewed B-v1 builder, adapters, wire builder, correctness scripts and vendored E orchestration helpers are copied unchanged from a5f. Every job still uses Rust/Cargo1.100.0, O3/LTO-off/debug0/all-CGU128/jobs2, the original full core/server feature union, one fixed source worktree, a new private target for baseline, and first-party clean/fresh=false for candidate. Every ELF and complete dependency closure is frozen before switching source. One wire ELF is shared by every arm in that job.

B's `--actual-time` is the parent session clock-tool preparation observation `2026-12-11 11:16:23 UTC`. It is not presented as the CI build time. CI invocation/build timestamps remain separate. Root observed PR head `ff77e624151ad976ce7ef4440fe2a95b3e96c507` at `2026-12-11 11:30:02 UTC` and checked that the intervening service JSON optional-boundary change has no direct overlap with C's RESP/lib/tracking production functions; this is informational only, with baseline3207 and its full core8/server5 feature contract unchanged.

The workflow is maintained by root at `.github/workflows/session-c-repeat.yml`. This staging directory deliberately does not create a second workflow. The intended job timeout remains 60 minutes, study budget3120s, build timeout1200s and panel timeout1200s. Six pairs of seven cases at five seconds are 420 timed seconds per panel; setup/reopen, low throughput, per-client sample minima and runtime contention can consume additional time. Timeouts preserve the available evidence; they do not authorize shorter samples or a silently smaller panel.

Example preparation (no build/service):

```bash
python3 research/pr158-session-c-repeat-20261211/ci_study.py \
  --study tracking --topology two-reactor-smt \
  --repo /path/to/repository --output /new/owned/output --plan-only
```

Remove `--plan-only` only in the separately authorized root workflow. Preparation validation uses pure Python fixtures and source checks; it does not prove actual remote reactor creation, affinity, performance or correctness of a new binary.
