# Root review and first new execution record

Date: 2026-11-29, Asia/Shanghai. Reviewed source freeze:
`544862f8652e6e9621567d6999e9c80831fbe036` (C15).
All referenced files in this review are read at that immutable commit.
This review stays inside the #19/#24 investigation. No other concurrent
research candidate, prior benchmark rerun, hardware test or Lean run is used.

## Independent scope

Root independently reviewed `BOUNDARIES-AND-PRIOR-ART.md` and
`scripts/verify_transition_bounds.py`, whose author is the independent-bounds
researcher. Root also checked the future-observability and sparse-frame proofs
against their definitions, and read the entire Hodge Rust implementation.
Root authored the square-zero construction/cyclic witness and therefore does
not label its own review of those files independent. Their separate review is
`REVIEW-BOUNDS.md`; the future-observability researcher also independently
checked the cyclic algebra and ideal-rank interface.

## Transition theorem and checker

The model is precise: all old Cx is available for free, new scalar raw probes
have fixed nonnegative costs, and the output is the entire Dx. The zero-input
execution argument forces ker([C;E_I]) to lie in ker(D) even for an adaptive
nonlinear decoder, because every probe remains zero on a common-kernel
perturbation. Annihilators give exactly the stated row inclusion. Conversely
the row inclusion gives a fixed exact decoder. This proves the optimum in
that model; charging C reads, computation and planning requires the separate
ledger. A single-row query and a joint migration correctly have different
support objectives.

The information deficit delta and the residual codimension t yield
delta<=tau<=t. The all-ones missing row attains tau=t with delta=1. The
scalar coset-leader reduction is exact; its NP-hardness premise is clearly
attributed to the classical coding result, with the original scanned-paper
retrieval limit disclosed. It is not presented as an unconditional running
time lower bound. The syndrome graph and quotient-subspace graph have the
stated finite search spaces, and nonnegative weights justify removing repeated
or dependent generator uses. Planning output is not confused with an already
cheap runtime update.

The membership theorem correctly distinguishes arbitrary coordinate arrays
from sparse input lists or supplied valid generator coordinates. Every
coordinate whose unit vector is outside K is required on the zero execution;
all other coordinates can be removed without changing membership. The
materialized rank-one shear correctly has zero information deficit but can
require n-1 fixed-slot writes. These are representation/model boundaries,
not general impossibility claims for state storage.

The checker independently compares raw indistinguishability on all vectors
with quotient-space planning, scalar coset enumeration and membership tables.
Its canonical elimination and quotient remainder maps preserve row spaces;
the direct side does not merely compare the planner with itself. The finite
scope is all binary subspaces at n=1,2,3,4. It corroborates, and does not
replace, the general proofs.

## Future semantics and connected frames

The affine mode closure uses legal future pullbacks in the correct order.
The bilinear signature is both sufficient and necessary because the update
contract includes arbitrary one-sided coefficient inputs. Compatibility
makes its derivative arrays invariant across both evolving factors, not
merely during a fixed-y phase. The finite-field count removes form radicals
and distinguishes attainable signatures from the rank of a list of polynomial
functions. Initial-state-dependent transforms remain counted metadata.

For the torus, root checked B and C with their oriented local formulas:
C^T B=0, translations commute with both operators, and the two sparse terms
in H_s use a_(t-s) and b_(t+s), respectively. Both arbitrary-edge fallbacks
and the local frame-transfer formulas preserve all raw edges and all
translations. The general-input parsing and repeated-entry initialization
costs are explicit. The global topological pairing cannot be dropped when
local divergence/curl vanish; the retained F5 example is valid.

The one-write theorem counts distinguishable successors of one physical
state. Its matching generator-coefficient construction makes the minimum
number of F_Q cells exactly the number of projective update directions.
It covers nonlinear and noncanonical representations only under the stated
fixed-alphabet/full-state accounting assumptions. It is not a lower bound
unchanged under packed wider cells or uncharged address metadata.

## Actual execution, after source publication

`scripts/run_checks.py` executed once from C15. All seven declared commands
passed. Exact source hashes, compiler identity, stdout and finite result
objects are retained in `evidence/checks.json`.

- Rust 1.100.0 / Edition 2024: nine tests passed, zero failed; formatting
  passed; Clippy with all targets and warnings denied passed.
- Transition bounds: 4,774 joint cases, 1,224 scalar cases and 90 membership
  cases passed over all binary subspaces in dimensions one through four.
- Independent direct-output ideal-rank checker: 21,844 residue pairs and
  1,496 square-zero basis pairs passed; the carry counterexample was retained.
- Bilinear future checker: 6,400 configurations, 102,400 initial states and
  495,616 transitions passed; 135,424 derivative-invariance checks passed
  across 2,977 compatible configurations. The scalar count had 241 binary
  compatible cases. Ten ternary rank-three families supplied 103,518 more
  update checks. Rotation/reset and 5,460 independent ideal-rank cases passed.

The independent-bounds researcher read the result without rerunning it,
confirmed its own counts and the match between checker hashes and the driver
manifest, and checked all eight review-file hashes against the source bytes.
No failed candidate run or omitted experimental case occurred in this first
execution. Compiler/test-driver elapsed text is provenance, not a performance
measurement or an engine ranking.

## Continuing work

The first witnesses do not finish the research. The next concrete development
is a periodic-background construction that makes a dense compatible image
admit a one-read, one-update aggregate core plus sparse general deviations.
Its online aggregate-basis transitions and higher-dimensional frame redundancy
are being proved in separate documents and will receive their own source
freeze and bounded verification. Full native-key semantics, concurrent
publication and durability remain open application work.
