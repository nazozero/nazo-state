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

## Next executable action

Continue the three frozen hypotheses in HYPOTHESES.md. Prove the graph locality
formula and batch vector-potential equivalence, establish the algebraic
comparison's exact alphabet, and run only small bounded candidate checks.
Subtask outputs are not accepted until independent root review.

The authoritative latest SHA is the one linked by Issue #27. This file does
not embed its own commit hash. Use `git log -1` after selecting that SHA.
