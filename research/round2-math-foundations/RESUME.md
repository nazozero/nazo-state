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

## Current result and next action

Read FIRST_ROUND.md; sources/{millennium,other-mathematics,data-structures}.md;
TRANSFER_MAP.md; MOMENT_THEOREM_REVIEW.md; MOMENT_PROBE_REVIEW.md.
Rust1.100.0 is installed at /home/agent/.cargo/bin/{rustc,cargo}. The mathematical
moment audit is reproduced; no novel efficient engine follows from it.

Read FINITE_MODEL.md and ORIGIN_{MODEL,PRESEARCH,RESULT}_REVIEW.md. CP3 froze the
input-bound proof checker after independent review. CP4 completed all5 anchors
with checked certificates and independent positive-witness replay. Do not rerun
them. CP5 preserves the first `(4,4,1)` attempt: **UNDECIDED**, terminated by the
32MiB proof-output cap after3.846s, not by the300s wall budget. No SAT/UNSAT claim.
Its full unchecked prefix is losslessly compressed; results/origin/open-case/
archive.json gives restoration and raw/archive hashes. Do not overwrite this run.

CP6 introduces a separately reviewed `witness` mode. Read the last section of
FINITE_MODEL.md, ORIGIN_WITNESS_MODE_REVIEW.md, and
results/origin/witness-mode-build-record.json. The encoder/helpers are byte-for-
byte identical to CP3. The mode writes no negative proof stream. Only a complete
checked positive witness is accepted; unsupported UNSAT gives no verdict.

CP6 was pushed and the following single invocation was started at
2026-11-29T02:01:11.595418Z with a300s budget. Inspect its manifest and process
state before doing anything; do not launch a duplicate:

```sh
python3 research/round2-math-foundations/run_origin.py witness-open
```

It exports and hashes the exact ordered DIMACS formula, then allows a single300s
invocation of `(4,4,1,canonical=true)` in a new results directory. Do not overwrite
an existing manifest. Inspect process state and saved files before any rerun.
After it stops, independently replay any complete positive witness with both
the Rust checker and frozen first-round Python checker; every other outcome
remains undecided. Save/checkpoint the result before a distinct next experiment.

CP7 saves the verified48-state permutation/three-record-face construction in
PERMUTATION_RELAXATION.md, prototype/src/permutation_audit.rs and
results/origin/permutation-*.json. It covers128 primitive transitions and is
only a necessary subsystem, not complete-model feasibility. The rank-equivariant
finite-to-unbounded bridge is the next separately reviewed analytical work.

At CP7, the CP6 witness-only invocation may still be running. Its external exec
session was52766; do not assume that session exists in a new environment. The
manifest in results/origin/witness-open/ is the recovery record. No concurrent/durable/full-engine candidate
exists. This guest cannot establish exclusive physical CPU resources: formal
Baseline/Valkey/Kevy performance comparisons are blocked. Affinity is not
isolation. Keep the programme open, checkpoint each effective step, and never
merge main without independent review.
