# Recovery checkpoint

Task: https://github.com/nazozero/nazo-state/issues/27
Branch: `research/27-sparse-retrieval`
Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`

Read [REPORT.zh_CN.md](REPORT.zh_CN.md) for the current scientific synthesis,
[VERIFY.md](VERIFY.md) for bounded reproduction, and MANIFEST.json for source
bindings. The consolidated report does not supersede individual hypotheses
or erase counterexamples. Mathematical evidence is complete through C3.

## C0 — preparation and inherited controls

Verified remote Issue #27 and the fixed parent's identity. Created a separate
checkout from that exact commit. Read the graphic decoder proof, independent
reviews, task contract and relevant verification instructions. Did not access
live #19/#22/#23/#24 or rerun the H=5 search.

Independent acceptance checked 660 bounded encodings/cost/availability
configurations: 524 recoverable and 136 impossible, exact agreement between
q enumeration, adaptive decision trees and frozen Rust cuts. Negative controls
include zero target, unavailable parallel target, charged parallel read,
constrained-input boundary and corrupted support rejection.

## C1 — first accepted mathematical families

Read graph/COMPONENT_COSTS.md, algebra/THEORY.md and BATCH_THEOREM.md,
together with their receipts and verification/BATCH_REVIEW.md. The graph
cost/compression theorem, sharp sparse gain-code capacity with a greedy
finite-field construction, and exact shared-support representation are proved
within their models and independently checked. See JOURNAL.md for counts.

## C2 — uniform construction and dynamic recoding accepted

The authoritative uniform theory is algebra/UNIFORM_THEORY.md, with updated
Rust source and independent receipt. Read verification/UNIFORM_REVIEW.md and
ROOT_REVIEW.md for lower-bound scope, nonlinear footprints, prior-art
correction and the H=4 counterexample. graph/WHITNEY_SWITCH.md gives a true
dynamic encoding change; its correction and terminal RMW reads are charged.
graph/BIPARTITE_COMPARATOR.md prevents a false all-around performance claim.

## C3 — four-unavailable frontier accepted

Read algebra/FOUR_UNAVAILABLE.md, graph/FOUR_ERASURE_REVIEW.md and
verification/PRIOR_ART_REVIEW.md. The final explicit exponent is u*v, with
field-element order M>3H^2. The earlier v(u+v) formula remains a correct
predecessor but is superseded. The capacity, equality-support and exact
all-H read theorems have separate hypotheses; the alphabet lower bound is
field-linear only. All hints remain available in this model.

The F257 Rust prototype's complete finite batch covers H=3..6: 8,518
queries, 2,388 rank subsets, 168 exact small support optima, 4,096 updates.
The separate graph checker repeats those rank configurations independently;
do not double-count them. Actual F257 storage uses u16 cells restricted to
0..256, not all native u16 payloads. No large search is running.

## Next executable mathematical action

1. Read the exact current report and source-bound receipts before changing
   a hypothesis. Preserve the fixed parent and this directory's isolation.
2. Study whether four-unavailable full capacity can be attained over a field
   of size O(H), closing the gap between |K|>=H and the current O(H^2)
   sufficient family. First analyze short-cycle identities symbolically.
3. Before finite search, create a separate frozen plan giving the gain rule,
   field representation/order, H range, independent rank oracle, complete
   target/forbidden query family and stopping budget. Initial cap: one core,
   60 seconds, H<=6; save any counterexample rather than expanding silently.
4. A candidate must retain capacity binom(H,2), two fixed dependencies per
   raw and the entire declared raw-unavailability domain. Charge coefficient
   discovery/storage and field width. Re-prove the H=5 read-optimality step
   if the gain formula changes; no-triangle/no-four-cycle alone is insufficient.
5. If the field gap resists progress, examine the precise nonlinear alphabet
   boundary under globally fixed dependencies. Do not replace that premise
   with merely two actual changed cells or reuse a linear field lower bound.

Read-only literature comparison is also useful before making an originality
claim. Rust1.100.0/Edition2024 remains required for new prototypes. No engine
benchmark, protected H=5 search or background process is part of this checkpoint.

The authoritative latest SHA is the one linked by Issue #27. This file does
not embed its own commit hash. Use `git log -1` after selecting that SHA.
