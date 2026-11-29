# Frozen initial hypotheses and acceptance tests

## H1: exact decorated lifting

For fixed q placement classes, store every distinct full key/native payload
as an opaque record in a class-compatible cell. Counts obey fixed local/global
integer matrices. If relocation legality depends only on class and local
capacity, a marked count move lifts to an exact record move within its support
and any explicitly marked identity anchor. The decoder reads real records;
the projection to counts remains many-to-one. Prove both existence of physical
representatives and lifting from **every** old representative, including named
delete and type-changing update. Track minimum survivor relocations separately
from integer support. Countercontrols: aggregate collisions and the parent's
identity-dependent allowed-slot chain.

## H2: a constructive finite typed-slot model

Each block has q typed cells, at most one record of each class, capacity c_i
in 0..q, and occupancy at most c_i. A vacancy variable makes capacity a local
RHS, keeping the coordinate box fixed. The first finite operation is a
saturated grow-and-insert: increase c_j by one and add a fresh exact record of
type t. Residual type edges a->b are witnessed by a non-j block with empty a
and occupied b. Terminal types are empty cells in j. A shortest type path
should give a minimum-survivor-movement exact witness, at most q blocks,
without needing a full Graver basis. Prove distinct witness blocks instead of
assuming it. Then extend to preexisting vacancies, shrink, and named actions.

Independent acceptance enumerates exact labeled record placements and all
legal targets, compares minimum movements, and checks the unchanged payload
identity. Initial finite budget: q=2,N<=4 and q=3,N<=3; stop and retain a
counterexample if a claimed bound fails. No unbounded SAT search.

## H3: bounded discovery certificates

For a finite marked move catalogue with k silent roles and e excluded anchors,
keep k+e arbitrary representatives of each exact role eligibility set. Test
whether injective role assignment existence is preserved; prove it by Hall or
exchange, and retain the sharp truncation failure. Maintaining the full lists
has a real metadata and update cost. A weighted variant requires cheapest
representatives, not arbitrary ones. Compare against existing dynamic n-fold
and sparse-IP work before stating novelty.

## H4: coupled marks for capacity transfer

For a fixed number s of anchored subrequests, each role marker has total one.
Add global equalities between role-marker totals. Hypothesis: in any conformal
Graver decomposition, the roles occur together in a single summand, yielding
a bounded-support atomic composite request. Without coupling they can split.
Prove matrix dimensions, repeated anchors, fixed s, and unchanged-box scope;
do not generalize to an unbounded batch or promise publication atomicity.

## Expensive-work checkpoint policy

This file and the parent reproduction are committed before new enumeration or
prototype execution. Each bounded checker command and timeout is recorded in
`RESUME.md`; subsequent receipts contain source hashes. Timeout is unfinished
work, never a negative mathematical verdict.
