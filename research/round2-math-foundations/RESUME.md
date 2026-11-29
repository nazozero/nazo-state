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

CP8 records the CP6 invocation as **UNDECIDED after its300s wall budget**.
There is no running solver. Do not repeat the same search or overwrite its files.
Raw evidence is in results/origin/witness-open/; archive.json restores the exact
ordered CNF (SHA256 0c51dc6c378f26187076d9ebddf2ff2a6d60f80d41d991b1461909df11e22cce).
Integrity checks pass and the completed-certificate checker rejects its partial
result. Both open-case attempts therefore leave the unrestricted model open.

CP9 completes the separately reviewed rank-equivariant bridge and source freeze.
Read RANK_MODEL.md, RANK_MODEL_REVIEW.md, RANK_CODE_REVIEW.md,
reviews/rank/READY_MANIFEST.json and results/origin/rank-root-build-record.json.
The independently reviewed source is207a2c60...; root reproduced the exact
643,942-byte CNF SHA1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353.

CP10 records the rank-open attempt as **UNDECIDED after proof-output cap**:
32MiB exactly, SIGXFSZ,4.497s. No solver is running. See RANK_RESULT_REVIEW.md and
results/origin/rank-open/; archive.json restores both raw CNF and unchecked proof
stream. Do not rerun this mode or treat the prefix as an accepted certificate.

Next: independently prove/review model-implied coverage clauses and necessary
homogeneous-layout multiplicity clauses; expose them in a distinct strengthened
rank encoding with explicit certificate dispatch. Its formula is not byte-
identical to the base CNF: equivalence requires the recorded mathematical
lemmas. Freeze source/build/controls/protocol before any new open search.
The unrestricted finite model remains open even if a restricted rank theorem
is eventually obtained.

Read COMPARATOR_SEMANTICS.md before any futurebenchmark. It pins Valkey9.2.1 and
Kevy Embedded7.0.0 and separates native support, required adapters and unsupported
full-contract comparisons. All competitor fault traces are source-derived, not
runtime reproduced. No isolated-host performance experiment is eligible here.

CP9 also saves ALLOCATOR_TRANSFER_REVIEW.md, ALLOCATOR_RESERVE_REVIEW.md and
results/allocator-* with the standard-library Rust audit at
prototype/src/allocator_audit.rs. The symbolic two-type representative-cost
counterfamily is independently reviewed. Allocator integration is parked until
a real variable-length component and a charged online repair invariant exist.

CP7 saves the verified48-state permutation/three-record-face construction in
PERMUTATION_RELAXATION.md, prototype/src/permutation_audit.rs and
results/origin/permutation-*.json. It covers128 primitive transitions and is
only a necessary subsystem, not complete-model feasibility. The rank-equivariant
finite-to-unbounded bridge is the next separately reviewed analytical work.

No long process is running at CP10. No concurrent/durable/full-engine candidate
exists. This guest cannot establish exclusive physical CPU resources: formal
Baseline/Valkey/Kevy performance comparisons are blocked. Affinity is not
isolation. Keep the programme open, checkpoint each effective step, and never
merge main without independent review.
