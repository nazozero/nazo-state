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

Follow the latest checkpoint section below. The initial literature/toolchain/
baseline audit is complete; do not restart it or repeat exhausted solver runs.
Checkpoint each distinct effective step and keep all model scopes explicit.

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

CP11 freezes the reviewed 145-cut rank experiment. Read RANK_CUTS.md and
RANK_CUTS_REVIEW.md. All 145 clauses are independently RUP against the original
rank formula; the exact saved reason trails replayed independently and at root.
No earlier cut is used as an assumption. This proves equivalence, not feasibility.
The final source is d10e7b42... and root binary f057db68...; the exact target CNF
is 657,130 bytes, 1,053 variables / 31,724 clauses, SHA-256
569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68.

CP12 records the single rank-cuts run as **UNDECIDED after proof-output cap**:
SIGXFSZ at32MiB,4.1363s, not300s. Read RANK_CUTS_RESULT_REVIEW.md and
results/origin/rank-cuts/{manifest,archive,independent-result-audit}.json.
All artifacts and the exact CP11 source/formula/binary chain were independently
checked; the incomplete JSON is rejected by the certificate checker. No solver
is running. The entire unchecked stream is losslessly preserved; do not rerun
this exact search or infer a negative result from its size.

CP13 proves and independently reviews a stronger structural theorem. Read
HOMOGENEOUS_CORES.md, HOMOGENEOUS_OBSTRUCTION.md and HOMOGENEOUS_REVIEW.md.
In any full rank-model family, both homogeneous full homewords0000/1111 must have
EXACTLY2 layouts. Common-center deletion geometry bounds any homogeneous family
with a common center by2 full layouts. If either had≥3, its four single-opposite
words need≥2 each; total≥11+8+6=25 contradicts24 visible full permutations.
Two edge cores are likewise impossible. Only middle+middle (≥22 total layouts)
or middle+edge (exactly24 if feasible) remain. This is not a full UNSAT theorem.

Independent standard-onlyRust audits check all23 relative full cores, dual pairs,
2,304 exact eligibility comparisons,1,104 common-target comparisons and all15
star subsets. Root rebuilt/reproduced all saved outputs exactly. No new solver
run was used. reviews/homogeneous/ preserves code, raw tables and identities.

CP14 completes the analytic impossibility theorem. Read RANK_THEOREM_STATUS.md,
RANK_THEOREM.md, RANK_THEOREM_REVIEW.md and RANK_GEOMETRY_REVIEW.md. The accepted
manuscript SHA is56029b285e6d8e9b123101035628aa03b49919a9f8041cee81d62b03d1d6522a.
Both homogeneous cores must be middle; mixed multiplicities exhaust24 layouts;
the two unique alternating words then leave at mostone layout where at leasttwo
are required. This rules out the rank-coupled m4/u4/d1 family analytically.

The scope explicitly requires at least4 distinct residues. That qualification
was found by independent review and corrected before acceptance. Two full-chain
team reviews and two independent standard-onlyRust terminal audits are saved;
root rebuilt and exactly reproduced all raw outputs. No Lean/kernel theorem or
successful SAT refutation is claimed. All earlier resource failures remain
computational no-verdict records; they are not premises of the new proof.

Next: save the separately reviewed Ramsey signature extension and its original/
formal-source audit, keeping the infinite-universe claim and huge finite Ramsey
threshold separate from machine-word universes. Then formulate the finite-
universe boundary question: u3 is feasible, unrestrictedu4 remains open, while
sufficiently large universes will be excluded by the extension. An S4-seeded
positive extension experiment may be proposed after duplicate-research screening;
no new source/search protocol or run is yet frozen or authorized by this note.

Read ORIGIN_PRIOR_ART.md and sources/origin-prior-art-manifest.json. Implicit
permutation encoding, multiple rewrite representations and small coset codes
are established ideas. The current local model may erase onlyfour home bits per
four-slot bucket; it does not prove removal of the baseline cached64-bit hash.
A packed-bitplane control and generic-key/collision/decoder/movement/publication
costs are required before any engineering transfer. No priority or gain is claimed.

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
only a necessary subsystem, not complete-model feasibility. It is not rank-
equivariant; the explicit normalization collision is saved with the rank audit.

No long process is running at CP14; no next solver run is yet declared. No concurrent/durable/full-engine candidate
exists. This guest cannot establish exclusive physical CPU resources: formal
Baseline/Valkey/Kevy performance comparisons are blocked. Affinity is not
isolation. Keep the programme open, checkpoint each effective step, and never
merge main without independent review.
