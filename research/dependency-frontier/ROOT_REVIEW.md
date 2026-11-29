# Root integration review

Date: 2026-11-29. Scope: Issue #29's isolated subtree only.

## Accepted

- The sharp finite-horizon recourse proof has a matching upper strategy,
  adaptive lower construction, separate minimax oracle and full small-policy
  enumeration. Named-chain event recourse is not conflated with physical writes.
- The fixed-orientation structural proof supports the three successive
  representations. Earlier accepted implementations and failures remain intact.
- The final generated-pair proof uses raw one-color semantics and Shape before
  deriving vector membership. It does not assume false distributivity for
  arbitrary vector dominance. The API supplies same-history parent IDs.
- Actual Rust sources were compiled using exact 1.100.0 / Edition 2024 with
  -D warnings. The 2/3/4 focused tests passed. External set/poset checks passed
  all 17,344 traces for each new backend. Root reviewed the written proofs and
  both independent source reviews before accepting these receipts.
- Complete-prefix replay and implicit heads preserve transitive dependency
  closure, not original direct-edge audit identity. Sparse recovery has explicit
  missing-control/false-dependency counterexamples and an accepted width-drop
  lemma; it is the next open construction, not a finished recovery protocol.
- Known adaptive covering, online dimension, dynamic coloring, persistence,
  vector-clock and dependency-logging foundations are credited. No global
  originality, strongest-control dominance or engine speed claim is made.

## Cost and interface checks

The operation-count comparison separates auxiliary color records from the
common one-event certificate. The long-tail Dense burst is 65,534 auxiliary
records at N=65,536; Runs appends two; Pair appends none. All create the new
event certificate. Pair's `control_words=2` means two additional frontier words
beyond the ordinary Vec header; all event stamps remain O(N). Allocation
capacity growth, native effect bytes, arbitrary-Key lookup and persistence
framing are additional. Source-header wording "No clocks" refers to no
wall-clock reads; the structure is of course a logical causal clock.

General generated-ideal equality/subset is not raw vector equality/order.
Arbitrary raw pairs, late old edges, stable-ID reuse, arbitrary removal,
multiwriter publication, allocation-panic atomicity, safe concurrent Vec
access and physical sync are not included in the proven scalar contract.
Preserving those limits is part of correctness, not a reason to discard the
finite scientific construction.

## Evidence and scope review

Verified all 16 retained receipt-to-source SHA-256 bindings in the first,
refined and operation-count evidence plus the mathematical checker receipts.
The primary report/recovery links resolve locally. Compiler identity and host
layout are recorded separately. The final manifest binds all retained source,
proof and compact receipt files, excluding itself and ignored bytecode caches.

No binary, full exhaustive trace or large benchmark dataset is included.
Only `research/dependency-frontier/` differs from the exact fixed parent.
No other live track, production source or main ref was changed. Source layout
checks and `git diff --check` pass. No optional full-engine timing matrix or
unrelated test expansion was performed.
