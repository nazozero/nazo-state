# Third construction hypothesis: erase the auxiliary color index

Frozen before the new pair-clock experiment; Issue #29, 2026-11-29.

The preceding Prefix/FrozenCuts proof suggests representing every *generated*
certificate by two exclusive arrival thresholds. A full chronological prefix
of length k uses (k,k). A new nonuniversal event takes the coordinatewise
maximum D of its complete supplied parents and replaces its own final-color
coordinate with its fresh arrival number. Universal events use (n+1,n+1).
Old event stamps never change.

Keep only the two latest permanently colored arrival numbers L0,L1; the frozen
prefix length is max(L0,L1). Width acceptance compares D_i with L_i. The virtual
coloring is a proof device, not materialized history. Hypothesis: principal
reachability is exact componentwise comparison; generated ideal union/meet is
coordinatewise max/min; this can remove the tag, prefix index, normalization,
expression nodes and finalization loops from the previous constructions.

## Strict acceptance boundary

- Prove that old tail binding cannot alter old generated certificate meanings.
- Prove the exact event-stamp comparison theorem using eventual color and
  causal monotonicity; finite equality alone is insufficient.
- Independently compare every exact ideal and principal relation through eight
  events, plus nested max/min closure at a separately bounded size.
- Test width-three, missing-parent, and fabricated-raw-pair negative controls.
- Do not confuse generated certificates with arbitrary canonical color cuts.
  With a=(1,1), b=(0,2), their meet (0,1) denotes the empty set just as (0,0)
  does. Raw coordinate equality/order is NOT semantic equality/subset for all
  generated ideal certificates. Record this failure explicitly.
- Maintain event identity, complete supplied dependencies, no late old edges,
  and the up-growing width-two assumption. Global arrival sequencing is part
  of the model; no decentralized ID allocation claim.

Prior adaptive chain covering and online dimension already motivate stable
small-coordinate representations (Felsner, Bosek–Micek). Establish the exact
costed construction and limits; do not rename vector clocks as an invention.

Implement separately as `pair_clock.rs`, safe Rust 1.100.0 / Edition 2024.
One event stamp is two machine words; physical Vec growth and allocation are
charged separately from constant logical record creation. Initial run budget
60 seconds; checkpoint source and independent checker before exhaustive runs.
