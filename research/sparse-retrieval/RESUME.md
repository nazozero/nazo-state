# Recovery checkpoint

Task: https://github.com/nazozero/nazo-state/issues/27
Branch: `research/27-sparse-retrieval`
Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`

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

## Next executable action

Continue the four-unavailable frontier in separate files. Freeze the support
Hall bound and the proposed one-gain exponent w(u,v)=v(u+v), for 1<=u<v<=H.
Use a field element of order greater than 6H^2; check the three four-cycle
factorizations and all column ranks in a small independent field instance.
Study whether the C3/C4-free zero-edge graph also proves exact local query
optimality; do not silently extend the three-unavailable theorem. Preserve
small-dimension counterexamples, field-size and arithmetic costs. Rust1.100.0,
Edition2024; no engine benchmark or protected search.

The authoritative latest SHA is the one linked by Issue #27. This file does
not embed its own commit hash. Use `git log -1` after selecting that SHA.
