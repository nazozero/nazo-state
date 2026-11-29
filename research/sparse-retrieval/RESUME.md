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

## Next executable action

1. Freeze the uniform-gain hypothesis separately: choose {2,8} on every
   ordered pair over GF(256); its pairwise products {4,16,64} are disjoint.
   Prove arbitrary-H triple independence, implicit coefficient storage and
   the cost of stable typed coordinate routing.
2. Attempt exact optimality of the smallest successful forbidden-component
   decoder; preserve any H=4 dense-potential exception.
3. Investigate a Whitney switch across a fixed two-vertex separator. Only two
   hint values may need rewriting, but computing the correction and updating
   the orientation metadata must be charged. Preserve all-query correctness.
4. Implement and independently check the next accepted construction using
   Rust 1.100.0 / Edition 2024. No engine benchmarks or protected searches.

The authoritative latest SHA is the one linked by Issue #27. This file does
not embed its own commit hash. Use `git log -1` after selecting that SHA.
