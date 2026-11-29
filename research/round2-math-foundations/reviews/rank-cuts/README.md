# Rank model with mechanically certified redundant cuts

Prepared 2026-11-29 UTC. This standalone scratch prototype implements the **final planned 145-clause family** for the next parent-controlled experiment. No four-slot SAT search was run by this agent, and no production or repository-tracked file was modified. The prior `rank-origin-prototype` is unchanged.

## Mathematical change

The base rank model and its 31,579 concrete-derived clauses remain intact. The new encoder appends only consequences of that model:

| Added family at `m=4,d=1` | Clauses | Meaning |
| --- | ---: | --- |
| Normalized logical-keyset coverage | 49 | Each keyset has at least one selected layout |
| Homogeneous full layouts | 48 | Each of the all-home-0 and all-home-1 full keysets has at least two selected layouts |
| Homogeneous `(m-1)`-record layouts | 48 | Each corresponding partial keyset has at least two selected layouts |
| **Total** | **145** | No new variables |

Coverage follows by constructing any logical keyset from empty through legal insertions. It includes keysets containing both homes of one residue and the empty keyset. The normalized keyset counts by occupancy are `1,2,5,12,29`, giving 49 coverage clauses.

Both multiplicity families are added only when `m>2*d+1`. The full-layout proof compares extreme insertions into one selected normalized partial shape; the partial-layout proof compares extreme deletions from one selected full shape. The target survivor-position vectors differ in `m-1` coordinates. One common layout cannot be within `d` moves of both when `m-1>2*d`. Both arguments require rank membership coupling. They do not establish these multiplicity constraints for the unrestricted finite model.

For each affected group `G`, the encoder adds `OR(G except x)` for every `x in G`, exactly encoding AtLeast2. Each full or `(m-1)`-partial homogeneous group contains `m!` position layouts. The code imposes no upper bound or unique representation requirement. No other conditional or exploratory cuts were added.

The proof is recorded in `../rank-cut-analysis.md`. The finite-to-arbitrary-ordered-universe bridge and its restricted scope remain those of the previously reviewed rank model.

## Independent mechanical equivalence certificate

Every one of the 145 clauses was independently checked as **RUP against the original base rank CNF alone**: negate that proposed clause and derive a contradiction by unit propagation. Each check starts with fresh assignments and counters. No previous added cut is used, and no branching or SAT solver is invoked.

A second, simpler verification function replays each saved unit derivation directly against the original reason clause and preceding assignments. It binds the initial assumptions exactly to the negation of the proposed cut and checks that the final recorded base clause is false. This replay uses no occurrence table or propagation counters. Known positive/negative controls and deliberately corrupted assumptions, units and conflict indices test the checker boundaries.

All 145 derivations and all 145 reason-trail replays passed, comprising **35,161 propagated literals**. Therefore the frozen augmented formula is logically equivalent to the base formula: the new conjunction consists entirely of already implied clauses. This finite implication certificate is computational evidence with inspectable checker code, not a claim of a Lean/kernel-checked proof or a proof of satisfiability/unsatisfiability of the base model.

Files in `validation/`:

- `verify_added_cuts_rup.py`: independent occurrence-queue producer and direct reason-trail verifier.
- `rup-results.json`: per-cut RUP outcome, propagation counts and final conflict clause index.
- `rup-traces.json`: complete negated assumptions and unit/reason traces for all cuts.
- `m4-d1-added-clauses.rup`: the exact 145 appended positive clauses, in order.
- `base-rank-m4.cnf` and `cuts-m4-d1.cnf`: exact frozen before/after formulas.

## CLI and certificate dispatch

New modes preserve the existing argument convention:

```text
origin rank-cuts-cnf     m u moves output.cnf  [canonical]
origin rank-cuts-witness m u moves output.json [canonical]
origin rank-cuts-solve   m u moves output.json [canonical]
origin check result.json
```

They require rank scope, `u=m`, `2<=m<=4`, and `moves<=1`. The explicit model variant is `rank_coverage_full_partial_multiplicity_v1`. Base rank and original finite modes continue to work and receive their own variant names; historical certificates without the new variant field retain their original interpretation.

Accepted cut-variant classifications are `rank_cuts_feasible_witness_verified` and `rank_cuts_unsat_with_checked_proof`. The positive path uses the **unchanged** full-embedding/keyset-position rank checker. The negative path reconstructs the exact cut variant and uses the unchanged frozen-input native proof checker. A cut certificate with a wrong/missing variant, wrong scope or wrong certificate classification is rejected rather than dispatched to another formula. A solver false response without a proof remains explicitly no verdict.

## Validation

Rust 1.100.0, Edition 2024; unchanged dependencies and Cargo.lock. Eight Rust tests, strict Clippy and release build passed. Nineteen tiny/check/export CLI invocations passed. The original finite positive and historical base-rank negative certificates remain checkable. The new tiny `(2,2,0)` cut instance has a checked 148-byte negative proof with 119 processed checker steps. No positive complete rank anchor is claimed.

Independent Python enumeration checked the exact appended clause families for all six supported `(m,d)` pairs with `m in {2,3,4}` and `d in {0,1}`, including the boundary where `m=2*d+1` and multiplicity clauses are omitted. For the target instance, all 31,579 original rank clause lines are byte-identical in the augmented prefix; its 145-clause suffix matches the separately generated mathematical groups exactly. Repeated full exports are identical.

## Frozen target identity

The final augmented target has **1,053 variables, 31,724 clauses and 657,130 bytes**.

| Item | SHA-256 |
| --- | --- |
| Final Rust source | `d10e7b422476e32d87ba5560c359836b50a2a8581bfe7a001f7f93bec9519c10` |
| Scratch release executable | `bed6b8ae488350f2e64521db745f314d82607e28dfb9e35e8930f37f670e30da` |
| Base rank CNF | `1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353` |
| Final augmented CNF | `569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68` |
| Exact 145 added clauses | `8355db85723c0a9c14c8f46c1ac39627161b3d59d5354030efc6da4711edaa39` |
| Complete RUP traces | `8f5924fcd749034c8a9a0d6dc6e843a5ff77457436818961bfff07cd96d1570e` |

`READY_MANIFEST.json` records these identities, all build commands and the final family. Source, lockfile and build identities were captured before expensive work and rechecked afterwards. The code forbids unsafe locally; third-party solver/checker dependencies remain part of the disclosed research trusted base.

## Preserved intermediate preflight

The earlier 97-cut preflight, performed before the parent finalized the dual partial family, is retained in `origin-coverage-full-v1.rs`, `prebuild-before-partial-cuts.json` and `validation-before-partial-cuts/`. It was never used for an open four-slot search. Its different encoding identifier and hashes are superseded by the explicit final variant above; do not mix those artifacts with the 145-cut run.

## Handoff

Independent review is complete in `../rank-cuts-code-review.md`, with no blocking issue found in the final Rust hash and RUP/replay code. The reviewer separately loaded all 145 persisted traces and replayed them against the exact base and augmented suffix, without rerunning the producer or a SAT solver; see `../rup-independent-replay.json`. The parent can integrate the source, rebuild in its own path, require the exact augmented CNF hash above, and checkpoint source/build/formulas/cut certificates before its single declared experiment. A different build path can change the executable hash, so the parent should record its actual binary identity. No runner or tracked research-branch mutation was made here.
