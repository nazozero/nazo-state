# Frozen first hypotheses and acceptance plan

This is the preparation checkpoint, written before new candidate batches.
None of the conjectures below is accepted merely because it appears here.

## G: one redundant row and exact read locality

For raw edges of a regular high-girth graph, compare all vertex-parity hints
with the code omitting one vertex hint. Both have worst update support at most
two. Conjecture: the extra linearly dependent row can strictly reduce the
worst exact single-target read cost under bounded other-raw unavailability.
Prove a pointwise formula, cover every target and every declared failure set,
and account for the extra writes on edges touching the restored vertex.

## A: field-valued sparse coefficients

Replace GF(2) incidence columns by at-most-two-support columns over a stated
finite field. Characterize forbidden gain constraints and seek all-target
families that exceed the binary-coefficient feasible region with equal symbol
width, hint count and maximum update support. Projective/MDS constructions are
prior art, not the innovation claim. Count multiplication and metadata work.

## B: shared-support decoding changes the optimization problem

For k target edges, use vector potentials p_v in GF(2)^k, ground p_0=0,
target differences equal the corresponding basis vectors and forbidden-edge
differences zero. Hypothesis: the exact deterministic adaptive worst-case
batch cost is

    sum_v hint_cost[v] [p_v != 0]
      + sum_allowed_e raw_cost[e] [p_u != p_v].

This counts each observed cell once across all outputs. Prove the all-zero
transcript lower bound for the entire target subspace. Attack the proposed
reduction from weighted 3-terminal multiway cut using just two target edges
from ground, all other raw edges available and zero-cost hints. This would
show why separately optimal scalar cuts need not optimize joint retrieval.

Constructive control: n-cycle raw edges, all n vertex hints, k consecutive
missing targets (1 <= k < n). Hypothesis: exact joint cost k+1, versus
sum_{j=1}^k (1+min(j,k+1-j)) when decoding each independently with all other
targets still forbidden. Record when previously recovered symbols or retained
observations change that comparator.

## Before any expensive experiment

First derive the complete model and a counterexample attempt. Small acceptance
batches must use direct coefficient checks and independent decision-tree DP,
not only graph cuts. Initial per-command budget: 60 seconds; bounded jobs may
continue after a recorded checkpoint. No unbounded SAT/matrix search, no H=5
search, no hardware benchmark. Stop a finite batch when its predeclared cases
finish; retain exact counts, compiler identity, source and receipt hashes.

Next executable work: prove G/A/B, implement parameterized Rust construction
and support certificates, extend the independent checker to simultaneous
targets, and explicitly seek failures of guessed monotonicity or locality.
