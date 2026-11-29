# Independent number-theory and algebra research

**Active research; no production integration or main-branch merge.**
Research date boundary: 2026-11-29, Asia/Shanghai.
[Issue #18](https://github.com/nazozero/nazo-state/issues/18), branch
`research/number-theory-algebra-round2-20261129`.

## Current scientific finding

Two exact polynomial page candidates were derived, proved within their model,
implemented in safe Rust 1.100.0 / Edition 2024, tested against adverse cases,
and measured with five matching controls. **Both failed the integration gate.**
Each has zero strict median wins in 128 phase/configuration comparisons and
zero wins in sixteen complete consistent-backend lifecycle comparisons.
The source freeze, all 4,480 raw rows, independent arithmetic review, failures
and limits are preserved; see [RESULTS.md](RESULTS.md).

The experiment is a real, serialized, vCPU-affinity diagnostic. Exclusive
physical/vCPU resources were not established, so it is not the requested formal
isolated experiment. The kernels also lack the baseline's TTL, concurrent
borrowing, transactions and durability. There is no measured Baseline/Kevy/Valkey
engine-level improvement and no established original state-store breakthrough.

Research continued beyond this negative screen. A two-probe sparse-encoding
boundary was proved, together with three-probe and one-redundant-cell
counterexamples. A Rust certificate exhaustively checked 57,501 small row sets
and 107,877 inverse columns. It remains a model-specific consequence of known
incidence algebra, not a new fast index. The next discriminator was completed:
rectangular insertion requires exactly the smaller free component to change,
or the whole free component when grounding it, for a nonzero residual. This
formula passed1,646,644 independent brute-force comparisons. It also exposes
linear-cost insertions despite redundancy; see [SPARSE_REPAIR.md](SPARSE_REPAIR.md).
The remaining construction question and recovery actions are in [RESUME.md](RESUME.md).

## What the source audit established

The research inspected primary papers, actual pinned formal source and
independent assessments. It did not infer theorem status from press coverage.

| Area | Supported scope at the date boundary | What is not inferred |
|---|---|---|
| RH / GRH | Released Lean statements prove RH and the specified Dirichlet-L-function GRH claims; MIT and Waterloo publish independent build, statement, axiom and kernel checks | No blanket claim about every L-function, a completed human exposition, a prize decision, or a local replay by this project |
| Hodge | CM abelian varieties: selected Lean endpoint inspected, separate mathematical follow-up and expert report examined | No general smooth-projective Hodge solution; source presence is not our own transitive proof replay |
| BSD | Low-Selmer-corank claims and the November CM analytic-rank-one preprint inspected with precise hypotheses and dated expert assessment | No arbitrary-rank theorem or unobserved Lean certificate |
| Constructive algorithms | Polynomial retrieval, Bloomier, universal hashing, sparse retrieval, dynamic/resize and linear-data-structure prior art inspected | No originality merely from independently rediscovering an established construction |

Sources, versions, exact theorem endpoints, hashes, validation state and access
limitations are in [number-theory.md](sources/number-theory.md),
[algebra.md](sources/algebra.md) and [algorithms.md](sources/algorithms.md).
The RH proof's covolume cancellation and large-parameter construction, finite
no-carry sphere method, Hodge switching constraints and BSD defect-transfer
method were examined at the level of operations and hypotheses. No inspected
deep theorem yet supplies a practical exact-state primitive with a favorable
construction/repair/probe budget.

## Research artifacts

| Artifact | Contents |
|---|---|
| [RESUME.md](RESUME.md) | Exact identity, independence boundary, recovery commands and next actions |
| [JOURNAL.md](JOURNAL.md) | Checkpoint-by-checkpoint decisions, including failed routes |
| [BASELINE_AND_SCOPE.md](BASELINE_AND_SCOPE.md) | Pinned first-round inputs, exact baseline contracts, comparison gates |
| [CANDIDATES.md](CANDIDATES.md) | Concrete hypotheses, counterexamples and dispositions |
| [INTERPOLATION_PROOF.md](INTERPOLATION_PROOF.md) | Full C1/C2 invariants, update identities, counting proof and cost analysis |
| [SPARSE_BOUNDARY.md](SPARSE_BOUNDARY.md) | Exact tree/inverse-column boundary, two counterexample families and finite certificate |
| [SPARSE_REPAIR.md](SPARSE_REPAIR.md) | Exact rectangular insertion repair, sharp insert-only total, deletion adversary and finite certificate |
| [SLOT_LABEL_SPAN.md](SLOT_LABEL_SPAN.md) | Restricted-label affine-span boundary, grounded-cycle construction and legal permutation repair witness |
| [ENGINE_COMPARISON_GATE.md](ENGINE_COMPARISON_GATE.md) | Concrete native/byte/durability contract tiers and missing exclusive-resource evidence |
| [kernel/](kernel/) | Stable safe Rust candidates, matched controls and correctness suites |
| [EXPERIMENT_PLAN.md](EXPERIMENT_PLAN.md) | Pre-timing workloads, strong controls, cost/accounting and resource gates |
| [RESULTS.md](RESULTS.md) | Full diagnostic interpretation, all lifecycle cells, representative absolute times and limitations |
| [results/](results/) | Complete compact raw finite/hardware evidence and provenance |
| [review/](review/) | Independent finite, code, harness and arithmetic reviews; author self-audit is labeled separately |

The only Nazo-State prior research read was the authorized first round at its
pinned commits. Other contemporaneous second-round candidate bodies, branches
and results were not read. Supporting reviewers belong to this one track.

## Acceptance obligations

The goal remains a substantially original computable structure that improves
equivalent state-store semantics. A theorem name, asymptotic bound, proof
checker verdict or favorable restricted timing does not discharge that goal.
Every transition requires its own evidence: source result, computable model,
algorithm, scoped correctness, charged cost, implementation, adversarial
validation, and appropriately controlled hardware comparison.

New code uses Rust 1.100.0 and Edition 2024. Native values remain borrowed and
uncopied; any proposed metadata encoding must preserve full-key equality and
include its own location, construction and repair work. The next candidate
must justify an actual advantage over direct storage and strong matched
controls before acquiring engine-level complexity. Deferred work must charge
its eventual cost. No main merge without independent review.
