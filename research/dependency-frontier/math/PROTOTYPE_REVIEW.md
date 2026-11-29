# Independent static review of the sequential symbolic prototype

Reviewed `../frontier.rs` and `../PROTOTYPE_PLAN.md` after the mathematics was
written. This review used the exact Rust source and the invariant proofs; it
did not edit that source or use the Rust program as the mathematical oracle.
Compiler/runtime validation belongs to the separately recorded root checks.

Reviewed source SHA-256:
`c6a6a245d50fcc46a0539791a82779d32622925541aa372ae62cf2cd1247d15f`.
Reviewed prototype-plan SHA-256:
`df3f5e10a9dd70e755a9e36073557f6bb026fc64d2d24572443b1e6ad49075fb`.

## Verdict

No correctness defect found in the reviewed symbolic transitions, top-based
width check, staged snapshot bounds, old-parent dependency decoding, or
monotone certificate cuts. This is a finite sequential construction. There is
no concurrent publication, filesystem durability, or arbitrary payload claim.

## Specific proof obligations checked

1. **Width validation is complete.** Each active component has two incomparable
   chain maxima. If neither lies in the new predecessor downset, they and the
   new event form a three-element antichain. If exactly one is included, its
   whole chain is included, and the incomparable complement lies in the other
   chain followed by the singleton tail. If both are included, the whole
   component and sealed prefix are included, leaving only a tail suffix.
   With no active component, the old poset is a chain. Thus these tests do not
   merely detect one particular kind of width-three input.
2. **Dependency oracle is implemented.** The predecessor set is the union of
   retained principal ideals for the supplied old parent handles. Such a union
   is a downset. The API defines these as the complete input edges; this does
   not discover undeclared application conflicts. Unknown handles are rejected
   before structural mutation; duplicates only repeat charged query work.
3. **The snapshot's `events.len()+1` is intentional.** `snapshot()` is called
   after staging the new structural representation and before pushing its
   event certificate. For a universal event, the resulting tail includes that
   staged event. Both join branches set `tail_lo=n+1`, so the same expression
   makes the tail empty and does not duplicate the new event.
4. **Node creation is bounded.** Universal insertion uses at most four nodes;
   active-component joining uses at most six; suffix-only joining uses at most
   eight, including up to two prefix-sealing concatenations and two snapshot
   concatenations. Empty operands allocate no node. This counts logical node
   records, not allocator expansion or copying a Vec's backing allocation.
5. **Expression lookup handles gaps.** Each concatenate has increasing disjoint
   child ranges. Routing by the right child's first event eventually reaches
   a run or rejects a range; a gap cannot be accepted as a real event.
6. **`last_prefix` preserves the cut.** The tested predicates are ideals on a
   chain, hence monotone. Endpoints establish the nontrivial case; the right
   child's first event determines the correct child. The run-level binary
   search returns the last present true event. Concatenation gaps are never
   used as assumed-present endpoints.
7. **Historical and combined certificates remain meaningful.** A principal
   ideal of an old event remains an ideal after up-growing extension. Its
   stored roots and cuts are immutable. Union and intersection of the two
   represented ideals are ideals, so rematerializing cuts on current roots
   is valid. The implementation does not take componentwise maxima/minima of
   incompatible historical root coordinates.
8. **Costs are separated.** Dependency tests, parent-certificate queries and
   node visits are distinct counters. Unbalanced expression depth remains
   linear in the worst case. The CLI's old-node clone/debug comparison and
   complete pairwise certificate checks are validation scaffolding, not an
   update benchmark.

## Minor wording observation

The comment describing Debug-string equality as a "byte-level" check should
say structural-value immutability. It compares the displayed fields, not the
raw memory bytes or padding. This does not affect the algorithm or the claim
that its methods never mutate existing node fields.

## Limits of this review

No physical crash model, weak-memory execution, integer-wrap semantics, or
allocation-failure recovery was inferred from the source. The finite CLI caps
mask histories at 63 events; the conceptual proofs are not limited by that
test encoding. The declaration that a new event's parent slice specifies all
dependencies is essential to the width and ideal proofs.
