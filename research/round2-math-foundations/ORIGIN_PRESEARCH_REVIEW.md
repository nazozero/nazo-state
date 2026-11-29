# Independent pre-search review: contextual origin decoder

Date: **2026-11-29 UTC**. Reviewer track: `/root/algorithms_sources`.

Reviewed only the requested files in `nazo-state/research/round2-math-foundations/`: `FINITE_MODEL.md`, `prototype/src/origin.rs`, `prototype/Cargo.toml`, its lockfile/toolchain declaration, and the locally installed Varisat 0.2.2 proof/checker source. No other research branch, Issue, or candidate was inspected. Root files were not modified. All reviewer experiments were placed in `/workspace/scratch/cc4c10fe9090/origin-review-work/`.

## Decision

**The finite model, its CNF closure encoding, the independent positive checker, and the optional two-singleton symmetry restriction are consistent in the stated sequential boundary model.** An original **blocking defect in negative-certificate validation** was found and reproduced. Root's phase-separated input-axiom guard fixes the demonstrated defect and was independently checked with both forged and legitimate tiny traces.

No finite-model feasibility search was run in this review. The only SAT solver invocations were tiny proof-checker regressions, including a two-variable four-clause formula. This review does not decide `(4,4,1)`, establish literature novelty, authorize a merge, or establish an engine implementation/performance result.

## 1. Blocking finding: a proof could import its own axioms

### Original failure

The original `Contradiction` processor counted `CheckedProofStep::AddClause { clause: [] }` as a checked contradiction. More fundamentally, `Checker::check_proof` accepts native `ProofStep::AddClause` commands as additional **input axioms**, even after `Checker::add_formula(expected)` has loaded the intended CNF. The wrapper did not bind these later axioms to the intended input.

Relevant installed crate sources, all version 0.2.2:

- `varisat-internal-proof/src/binary_format.rs`: `CODE_ADD_CLAUSE` and native parser/writer.
- `varisat-checker/src/state.rs`: `ProofStep::AddClause` dispatches directly to `add_clause`.
- `varisat-checker/src/clauses.rs`: `add_clause` accepts and stores a new input clause without RUP inference.
- `varisat-checker/src/processing.rs`: `CheckedProofStep::AddClause` is explicitly an input-formula clause.

Two small counterexamples were checked against the known feasible **`(m=4,u=2,d=0)`** model, whose dedicated-key-slot witness is independently accepted:

| Native proof | Bytes / hexadecimal | Original wrapper | Guarded wrapper |
|---|---|---|---|
| Add a new empty input clause, then End | 12; `1f01004608530a7de40c6b02` | Incorrectly accepted | Rejected |
| Add input units `x` and `¬x`, then End | 16; `1f03011f0303004608530a7de40c6b02` | Incorrectly accepted | Rejected |
| End without contradiction | 10; `004608530a7de40c6b02` | Rejected | Rejected |
| New empty axiom without End | 2; `1f01` | Rejected as incomplete | Rejected |

The second counterexample shows why deleting only the `AddClause(empty)` recognition would be insufficient: injected nonempty axioms can lead to a formally checked empty clause for a different formula.

### Reviewed fix

Root introduced a shared phase flag. The flag remains false while loading the expected CNF and becomes true before reading the proof. In proof phase, **every genuinely new `CheckedProofStep::AddClause` is rejected**. Nonempty assumptions are rejected. Only checked `AtClause(empty)` or `FailedAssumptions(empty)` establish contradiction.

This is a sufficiently narrow guard for this nonincremental UNSAT task. It rejects a newly strengthened input while allowing legitimate replay of original clauses as duplicates. The proof still must parse through its explicit End marker and establish contradiction; an accepted prefix or SAT transcript is insufficient.

## 2. Remaining native-proof operations

No stronger user-variable mapping restriction is needed for the reviewed fixed-CNF soundness argument:

| Operation | Why it does not reopen the new-axiom hole |
|---|---|
| `DuplicatedClause` | The checker found an already stored clause in proof-variable space. Repetition does not strengthen the formula. A formerly redundant stored clause was already justified as a consequence. |
| `TautologicalClause` | An input tautology is harmless and cannot create a contradiction. |
| `AtClause`, `UnitClauses` | The checker verifies unit-propagation implications; they do not assert fresh axioms. |
| `FailedAssumptions` | Only an empty core counts; its negation is the empty clause and is checked against the formula. Nonempty assumptions are rejected by the wrapper. |
| `Model` | Checks an assignment; it does not set the wrapper's contradiction flag. |
| Clause deletion | A deletion relaxes the clause set or uses the checker's validated simplification rules. It cannot strengthen a satisfiable input into an unsatisfiable one. |
| Variable naming, sampling mode, variable deletion | These affect metadata or validated elimination; user-name changes do not rewrite stored clause literals. |
| Hash-bit/name changes | Affect lookup of inference antecedents, which remain validated by the checker. |

The solver's `variables.rs` explicitly preserves the identity mapping during the initial nonincremental load, supporting separate formula/proof replay. Later user-name metadata does not mutate the preloaded mathematical clauses. A proof with a valid contradiction followed by an End marker remains a valid contradiction even if the file has irrelevant trailing bytes; rejecting such bytes could enforce a stricter serialization convention but is not needed for the theorem here.

This audit relies on the Varisat checker's implementation for validity of its individual inference/elimination steps. It is not a mechanized proof of that checker.

## 3. Model-to-CNF equivalence

Write `S` for the enumerated arrays of distinct exact keys and canonical empties, and `π(s)` for the residue/empty projection. The formula selects a subset `A ⊆ S` such that:

1. The empty array is in `A`.
2. `π` is injective on `A`.
3. For every `s ∈ A` and legal requested update `o`, at least one allowed physical successor lies in `A`.

**SAT → implementation.** Injectivity defines a fixed decoder from every selected visible arrangement to the full exact-key arrangement. For each selected array and operation, choose a selected successor by a fixed ordering. This gives a deterministic policy depending only on the current decoded array and current request, without retained history. Induction from the empty array proves closure for arbitrary finite update sequences. No bound on the static decoder's size or computation is needed at this feasibility stage.

**Implementation → SAT.** Collect its reachable boundary representations. Correct residue-only decoding implies projection injectivity. Total support for the legal operations implies existential closure. The empty representation is reachable. Setting exactly those states active satisfies the formula; unreachable selected states are unnecessary.

The legal operation alphabet is insertion of an absent key while capacity remains and deletion of a present key. Same-key value replacement, queries, absent-key deletion/no-op, and full-capacity rejection can leave the arrangement unchanged. This abstraction is consistent only when those API behaviors are intended; it does not encode transactions, retained value references, or concurrent observations.

### Exact identity and opaque payloads

The code uses exact identity `k = 2*q + h`, not only residue `q`, when enumerating arrays, excluding duplicate keys, preserving survivors, and counting changed positions. Thus two live keys with the same residue remain distinct. A transition can transport each survivor's opaque value with its exact identity without examining or re-encoding payload bits. Replacement may write a new opaque value at that identity's existing slot.

The model applies at **sequential atomic operation boundaries**. Intermediate erase/move/place states need not belong to `A` or be decodable. Temporary scratch within an operation is not retained decoder history. A result therefore does not imply concurrent reader safety, crash consistency, or stable borrowed-value addresses during movement. Root agreed to state this boundary explicitly.

## 4. One-survivor relocation: generator and checker agree

The positive checker groups selected arrays by exact keyset and counts surviving keys whose positions differ. It does not call `requests`, `successors`, or the CNF encoder.

For `d ≤ 1`, the final-position criterion exactly characterizes the procedural moves:

- **Insertion:** if one survivor changes position, its target cannot be occupied initially by an unmoved survivor. The inserted key was absent. Therefore the target is an initial empty slot. Move the survivor there, then place the new record in its final empty slot. A zero-change transition is direct placement.
- **Deletion:** erase the deleted key first. The changed survivor's target is then empty, since every other survivor stays in place. Move it once.
- A swap of two surviving identities changes two positions and is correctly excluded even if their residues agree.

The equality need not be reused automatically for higher move budgets or a model that constrains intermediate states. The code explicitly limits the supported domain to zero or one survivor relocation.

A reviewer-added exhaustive comparison covered **40,848 legal operation neighborhoods** for `(m=4,u=4,d∈{0,1})`, independently enumerating operations rather than calling `requests`. All procedural successor sets equalled the target-keyset/position-difference sets. This checks the target domain directly, extending the existing `(4,3)` comparison without running SAT.

State enumeration also has a simple independent count:

\[
|S|=\sum_{r=0}^{\min(m,2u)}\binom mr(2u)_r.
\]

For `(4,4)`, the occupancy counts are `1,32,336,1344,1680`, summing to **3393**. Legal-operation rows total `8*(1+32+336+1344)+4*1680 = 20424`. Visible patterns number `5^4−4*(4*4+1)=557`, excluding projections with three or four occurrences of one residue. These agree with the tests. The recursive enumerator generates each exact array once; its `u32` used-key bitmask is sufficient for the bounded eight-key domain.

## 5. Optional singleton canonicalization

The two forced keys are exact keys `0` and `1`, which share residue `0`. Closure from empty guarantees at least one selected singleton for each. They cannot occupy the same physical position: that would give the same visible array two different decoded identities. Choose one singleton of each; their positions are distinct.

A global permutation of the physical positions sends these two positions to `0` and `1`. It preserves emptiness, projection injectivity, exact-key sets, legal operations, and the number of changed survivor positions. Applying the same permutation to every representation and the static decoder proves that the two forced singleton clauses preserve feasibility.

This argument uses the current model's complete symmetry among physical positions. Additional home-specific movement restrictions, reserved slots, unequal slot capabilities, or address-dependent semantics would require a new proof. None are present in the reviewed finite model.

## 6. Smaller entry-point issue and documentation limits

The first inspected `check` branch passed any non-SAT classification into the negative-proof path and omitted the bounded-model check before `encode`. In particular, unsupported `moves > 1` would be encoded by the generator as its zero-move behavior. Root subsequently added the same `m/u/d` range check as `solve` and accepts only the two completed certificate classifications; the updated branch was inspected. This issue is resolved for the intended 64-bit host and valid JSON schema.

The project-owned source uses `#![forbid(unsafe_code)]`; this does **not** transitively forbid dependency unsafe. Installed `varisat-internal-proof` uses unsafe integer/byte transmutation and `varisat-checker` uses unsafe packed-clause storage operations. They are research dependencies within the trusted computing base, not audited production engine components. Root agreed to remove any claim that the entire dependency closure is safe Rust. The finite computational result must be described as checked by this trusted base, not as a Lean/kernel-checked theorem.

Toolchain was independently invoked via `/home/agent/.cargo/bin/rustc`: **Rust 1.100.0**, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, commit date 2026-11-09, target `x86_64-unknown-linux-gnu`, LLVM 23.1.5. Cargo declares Edition 2024 and rust-version 1.100.0. Varisat and checker are pinned to 0.2.2; `--locked --offline` validation used the copied lockfile.

## 7. Evidence bundle and final status

Reviewer bundle:

- `origin-review-work/reviewer-tests.rs`: independent extension, including a faithful original-wrapper reproduction, forged proof tests, a nonunit legitimate UNSAT trace, and full-target action equivalence.
- `origin-review-work/proof-fixtures.py`: reproducible native-proof fixture writer.
- `origin-review-work/*.proof`: four tiny adversarial/negative-control fixtures and one legitimate 40-byte trace.
- `origin-review-work/verification-results.json`: recorded outcomes and command.
- `origin-review-work/snapshot-manifest.json`: reviewed guarded-source and extended-test hashes.

The original reviewed `origin.rs` SHA-256 was `cd15ebfa2fbc2114ac0211d4b174859b5df68a72523818a57b23608bc4272999`. The guarded source copied before appending reviewer tests was `b996a17e6c35af5048d13e3854acece62328062ff89c7b61720f9007ca87405c`. Root made subsequent bounded-entry-point/documentation edits; their review is described above rather than silently treating these source versions as identical.

**Validation outcome: eight tests passed, zero failed.** Both forged proofs were accepted by the reproduced old wrapper and rejected by the guarded wrapper. A genuine two-variable, four-clause contradiction with no input unit conflict was accepted. Existing positive-witness and malformed/nonclosed-witness controls passed. All 40,848 target action neighborhoods matched.

No remaining blocking model/CNF/guard defect was identified within this review's scope. Preserve the corrected source, lockfile, model statement, proof/witness format, and this review before anchor searches. Any later UNSAT result still requires proof replay against the **exact frozen formula**; any SAT result requires the independent witness checker. This review is not an exhaustive audit of the solver, proof checker, compiler, dependencies, or engine semantics.
