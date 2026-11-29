# Round 2: independent mathematical foundations

Status: **active research, no breakthrough claim, no merge authorization**.
Issue: https://github.com/nazozero/nazo-state/issues/16
Branch: `research/round2-math-foundations-20261129`
Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903` (verified main at intake).
Source cutoff: 2026-11-29 (Asia/Shanghai).

## Contract

Research finite, exact state-storage computation using recent mathematics and
proof methods. Preserve `docs/semantics.md`: linearizable single-key operations,
isolated declared-key transactions, exact exclusive TTL, borrowed read callbacks,
and sync-before-publication for synchronous durability. Different semantics must
be labelled as different models, not performance improvements.

Use Rust **1.100.0**, Edition **2024**; verify `rustc -Vv` and `cargo -V` before
experiments. Prefer stable safe Rust. No main merge without independent review.
Do not read other concurrent round-2 candidates. Public literature and the four
frozen first-round checkpoints below are allowed.

## Frozen first-round sources

| Track | Commit | Initial report paths |
|---|---|---|
| Independent model | `077272bbb76d34bf13019087d81b9240439d0a9b` | `research/independent-state-model/RESUME.md`, `JOURNAL.md`, `LIMITS.md`, `NEXT_QUESTION.md` |
| Data layout | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | `research/data-layout/README.md`, `STATUS.md`, `theory/RESULTS.md` |
| Concurrency | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | `research/concurrency/RESULTS.md`, `STATUS.md` |
| Space/time | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | `research/spacetime/REPORT.md`, `STATUS.md` |

Read with `git show COMMIT:PATH`; do not resolve mutable research branch heads.

## Immediate next actions

1. Install and verify Rust 1.100.0; record physical CPU, allowed CPU set, cgroup,
   isolation capabilities. Shared-hardware microbenchmarks cannot establish a
   formal engine-level superiority claim.
2. Read frozen reports and baseline source. Save a deduplication/failure ledger.
3. Finish dated source audits: all seven Millennium problems; other important
   mathematics/Lean proofs; dynamic data structure and complexity literature.
   Separate theorem scope from verification status and prize recognition.
4. Select candidate questions only after a precise finite-computation mapping;
   derive invariants, costs, falsifiable predictions and counterexamples first.
5. Implement/prove/model-check promising finite candidates. Commit and push each
   effective step and update the issue body. Save pending commands before long
   operations; retain compact complete raw output and reproduction scripts.

## Recovery

Clone only this branch, read this file and `JOURNAL.md`, then the evidence ledgers.
The absence of conversation history must not change the research contract.
Do not infer that a checkpoint, timeout or end of a turn completes the programme.
If a run was interrupted, inspect recorded output and process state before rerun.

## Current result

CP2 adds independently reviewed moment boundaries and a finite SAT experiment.
Read FIRST_ROUND.md, sources/millennium.md, sources/other-mathematics.md and
results/environment.json. Rust 1.100.0 is installed at the standard user path.
This guest cannot establish exclusive physical CPU resources, so formal timing
comparisons are blocked. Do not convert CPU affinity into a claim of isolation.

Read TRANSFER_MAP.md, MOMENT_THEOREM_REVIEW.md and MOMENT_PROBE_REVIEW.md.
Moment arithmetic has been checked independently and reproduced on Rust1.100.0.
It does not establish novelty or an engine benefit. Low-order moments cannot
provide the proposed universal shortcut in the stated information model.

Next executable work: finish the presearch review of FINITE_MODEL.md and the
input-bound proof checker, rebuild the exact committed release binary, then run:

```sh
python3 research/round2-math-foundations/run_origin.py anchors
python3 research/round2-math-foundations/run_origin.py open-case
```

Do not start open-case until anchors and independent review pass. The runner
refuses to overwrite a manifest, saves started state before solving and records
interruptions without a verdict. Inspect existing result directories first.
Presearch gates passed at CP3; CP4 records all five completed, checked anchors.
Do not rerun the anchors. Next command is the open-case command above. All
anchor classifications match the known mathematical expectations, and the
positive witnesses pass the frozen independent Python checker too.
Read ORIGIN_MODEL_REVIEW.md and ORIGIN_PRESEARCH_REVIEW.md, including the explicit
dependency trusted base and proof-input injection correction.
Proof files accompany accepted negative results;
positive results retain complete selected-state witnesses. Parent metadata fixes
the exact source, compiler, binary, case and resource limits.

No concurrent/durable/full-engine candidate yet exists. All original scope and
independent review requirements remain in force.
