# Independent mathematical review and acceptance oracle

Issue [#28](https://github.com/nazozero/nazo-state/issues/28); fixed parent
`e4743a0748e783bebbd7746edddb78c878ee7ef4`. This review uses the parent's
`sources/MARKED_GRAVER_RECOURSE.md` and `sources/verify_marked_graver.py`.
It does not inspect or execute any other researcher's live work.

Status: scoped mathematical proofs and an independent finite exact-token
oracle. These are not Lean-kernel proofs, a claim of worldwide priority,
concurrent publication proofs, or storage-engine performance results.

## 1. Audit of the inherited statement

The marked corollary is valid with its stated hypotheses. Conformal
decomposition forces all unrequested marker coordinates to zero and forces
exactly one summand to contain the distinguished unit marker. Its data
coordinates lie between the old and selected feasible post-state. The
unchanged box therefore contains the direct marked step.

The following boundaries remain necessary:

* A variable number of identity-specific placement constraints does not
  become a fixed matrix merely by counting their types.
* A newly tightened box need not contain the old endpoint; the original
  interval argument cannot silently use it. A capacity-as-RHS slack lift
  is a different, explicit reduction.
* Number of nonzero blocks, integer amplitude, bit work, bytes moved,
  native-object lifetime, and witness discovery are different costs.
* The inherited finite checker's proper-subvector search enumerates supports
  of vectors whose nonzero coordinates are all `+1` or `-1`. That is correct
  for its binary example. The same routine would be incomplete for a vector
  containing `2`, because it would omit the intermediate coefficient `1`.
* The parent finite check does not compute a complete Graver basis.

The new exact-decoration proof correctly retains every complete key and
native payload as physical data. Its count projection is many-to-one, and
it is not advertised as an identity decoder by itself. Class-homogeneous
placement permissions are a substantive restriction, not a consequence of
arbitrary-key equality.

## 2. An indivisible packet of marked requests

The single-marker proof extends to certain multi-anchor requests without
executing one logical change before the others. This is an elementary
augmentation of the inherited Graver argument; its usefulness is that
capacity relocation can involve two independently chosen anchors.

Fix `s` request roles independently of the block count `N`. For role `a`,
fix a local RHS increment `c_a` and a global RHS increment `d_a`. A request
chooses one anchor `j_a` for each role. Anchors may coincide. Let
`r[i,a]` be one nonnegative integer marker coordinate for every block and
role, and let the requested marker array `m` have one unit at each
`(j_a,a)` and zero elsewhere.

Use the local equations

    A x_i - sum_a c_a r[i,a] = b_i,

the original augmented global equations

    sum_i (B x_i - sum_a d_a r[i,a]) = b_0,

and the **additional global coupling equations**

    sum_i r[i,a] - sum_i r[i,1] = 0,     a=2,...,s.

All old markers are zero. The final request changes each local RHS by the
sum of the roles anchored there, and changes the global RHS by
`sum_a d_a`. These equations have fixed matrices if the roles and template
choices are fixed; an unbounded number of roles would change that claim.

**Packet lemma.** If the old state and an admitted requested post-state
share the coordinate box, one conformal Graver summand implements the
entire marked packet directly. Its augmented block support is bounded by
the stabilization constant of this enlarged fixed matrix.

**Proof.** Decompose `(y-x,m)` conformally into primitive integer kernel
vectors. In any summand, every marker is zero except possibly at the
designated coordinates, where it is either zero or one. Thus the total
marker of each role is also zero or one. The coupling rows say these
`s` totals are equal. Therefore a summand contains either no request
markers or every one of them. Because the sum has total one in every role,
exactly one summand contains the whole packet. Its data coordinates are
between `x` and `y`, so they obey the unchanged box. Its kernel equations
give all prescribed local increments and their prescribed global total.
Apply the fixed-matrix support bound to this one summand. QED.

For a one-unit quota transfer from block `j` to block `k`, use two roles:
`c_minus=-1`, `c_plus=+1` in the capacity row, `d_minus=d_plus=0`, and the
coupling `sum r_minus = sum r_plus`. No token is logically inserted or
deleted. This differs from an unmodelled box shrink: capacity must already
be an RHS with an explicit nonnegative slack.

The proof also illustrates a general sufficient condition: a requested
nonnegative marker vector must have no nonzero proper conformal subvector
satisfying its marker-only balance equations. The equal-unit-role system
is one explicit family with that property; no complete characterization
or cheap arbitrary packet test is claimed here.

### Controls and limits

Without the coupling equations, take two independent data coordinates with
local equations `x_1-r_1=0`, `x_2-r_2=0`. The requested difference
`(x_1,x_2;r_1,r_2)=(1,1;1,1)` splits into
`(1,0;1,0)+(0,1;0,1)`. Neither summand carries the whole request. This
refutes the unique-packet step without coupling; it does not refute every
bounded-recourse statement for a fixed-size batch.

Equal role totals larger than one can split into several unit packets.
Unboundedly many roles can increase the matrix, its Graver constant, and
the encoding cost. Atomicity here means a single feasible mathematical
state transition, not a machine-atomic or crash-atomic publication.

The checker enumerates all `2^s` marker subvectors for `s=2..8` and confirms
that the coupled equal-unit construction has only the zero and full
marker patterns. This verifies examples of the proof; it does not replace
the proof for arbitrary `s`.

## 3. Independent proof of the typed residual-path claims

Fix `q` types. Block `i` has one physical slot for each type, occupancy
subset `S_i`, and integer capacity `0<=c_i<=q` with `|S_i|<=c_i`.
Every occupied slot owns one distinct full-key/native-payload token of that
type. Equal types do not imply equal keys or interchangeable payload
identities. They imply only the same permitted physical slots.

The three operations checked here are:

1. `grow(j,t)`: the old layout is saturated, `|S_i|=c_i` for all blocks,
   and `c_j<q`; increase `c_j` by one and add one exact fresh type-`t`
   token. The fresh token may occupy any permitted block.
2. `insert(t)`: keep capacities and add one exact fresh type-`t` token.
3. `shrink(j)`: decrease positive `c_j` by one, preserving every exact
   old token. If the old occupancy already fits, zero movements suffice.

The old-state residual graph has a vertex for each type and physical
block. A vacant slot gives an edge `type -> block`; an occupied slot gives
an edge `block -> type`. Compressing two consecutive edges gives
`a -> b` when a block lacks type `a` and contains type `b`.

For grow, the terminals are missing types in `j`, and intermediate
witness blocks exclude `j`. For insert, a terminal is any missing type in
a block with old spare capacity. For a nontrivial shrink, sources are the
occupied types in `j`; the initial token is removed from `j`, intermediate
blocks exclude `j`, and terminals are spare-capacity blocks other than `j`.

### Completeness and the lower bound on old-token movement

Take any exact feasible target placement and compare its occupied slots
with the old placement. Direct old-only occupied edges `block -> type`
and new-only occupied edges `type -> block`. For insertion the fresh type
has net outgoing imbalance one; all other type vertices are balanced.
For saturated grow, every block except `j` is balanced and `j` has net
incoming imbalance one, because the final total occupancy equals the new
total capacity. For general insert, any block with net incoming imbalance
had spare capacity in the old state. For a nontrivial shrink, `j` has
strictly positive outgoing imbalance; every possible terminal with net
incoming imbalance had old spare capacity.

Decompose this finite directed difference into paths from positive to
negative imbalance and cycles. At least one path starts at the fresh
type, or at block `j` for shrink, and reaches an admissible terminal.
Take a simple path and stop at its first admissible terminal. Its edges
are edges of the old residual graph, so the prescribed type search can
find a path no longer than this one. Each `block -> type` edge of the
path removes an old occupied slot. Its exact old token must change block:
there is only one slot of that type in that block, and the target leaves
that slot empty. Therefore the number of these edges is a lower bound on
the number of old token relocations of this target. Same-type identity
swaps on count-unchanged slots only add cost and do not invalidate this
lower bound.

### Why arbitrary witnesses on a shortest type path cannot collide

Suppose the same block witnesses two edges on a shortest type path. It
lacks the first edge's entering type and contains the later edge's leaving
type. Therefore it also witnesses the direct edge between those types,
which shortcuts the path. This contradicts shortestness. If an insert or
shrink terminal block were an earlier witness, its vacancy at that earlier
entering type and its old spare capacity would allow earlier termination.
For grow, the terminal anchor was excluded from all witnesses explicitly.

Thus **every** selection of witnesses for a shortest type path uses
distinct blocks, disjoint from its terminal and any excluded anchor.
This is stronger than requiring the finder to solve a new matching
problem after it has chosen the type path.

### Attaining the lower bound with exact identities

For grow/insert, carry the exact fresh token along the path. At a witness
block, install the carry in its vacant type slot and pick up the existing
token from the next type slot. At the terminal, install the final carry in
the vacant slot. No existing token is reconstructed or replaced by another
token of its type. With `ell` type edges, exactly `ell` old tokens change
block and `ell+1` blocks change. The path uses distinct types, hence
`ell<=q-1`.

For shrink, first pick up the exact source token from `j`, then do the
same transfers. Exactly `ell+1<=q` old tokens change block, across at most
`ell+2<=q+1` blocks. The source block reaches the lower capacity and each
intermediate block preserves its occupancy. In all cases the achieved
movement count equals the residual lower bound, so it is globally minimum
over exact feasible endpoint placements for these operations.

This is an application of residual augmenting-path reasoning to the exact
decorated model, not a claim to have invented augmenting paths. The new
proof obligation is the full-identity lift and its relation to the charged
movement metric. It does not prove a minimum over payload bytes, writes,
allocation work, discovery work, or concurrent histories.

### A material scope control: fresh identity pinned to the anchor

Take `q=2`, old masks `(A,B)`, and grow block zero while inserting fresh
type `A`. The declared operation can place fresh `A` in block one and move
the old `B` to block zero: one old-token movement. If the fresh `A` itself
must occupy block zero, the old `A` must also move to block one, giving two
old-token movements. The checker independently enumerates both optima.
Physical pinning is a different interface and must not inherit the
unpinned movement formula.

## 4. Independent acceptance checker

`verify_exact_layout.py` uses two separate methods:

* The exact oracle enumerates each distinct old identity's block destination
  and the fresh identity's destination. Every type uses an injection into
  its physical slots. It considers even identity swaps that leave count
  masks unchanged. It filters by the requested capacities and computes the
  true minimum old-token relocations.
* A separate finite type-path enumerator enumerates simple paths, then
  **all** physical witness choices for shortest paths. It checks the
  no-collision lemma and executes token transfers. The resulting decoder
  checks complete keys, class-slot legality, capacities, uniqueness, and
  native payload object identity.

One canonical labeled old placement per occupancy pattern is sufficient
because globally renaming distinct same-type identities is a bijection of
all allowed old/target pairs and preserves the operation and movement
cost. This symmetry does not collapse target assignments to count vectors:
every assignment of every distinct old label is still enumerated. An
intentional native payload clone with identical metadata is rejected.

Finite scopes:

| Operation scope | Types and blocks | Capacities |
|---|---|---|
| Saturated grow | `q=2, N=1..4`; `q=3, N=1..3` | Exact old occupancies |
| Insert and shrink | `q=2, N=1..3`; `q=3, N=1..2` | Every `|S_i|<=c_i<=q` |

The TSV interface is:

    q  n  operation  anchor  kind  old_masks  old_capacities  expected_old_moves

Columns are separated by tabs; the two vectors use comma-separated decimal
integers. Operation is `grow`, `insert`, or `shrink`. General insert uses
anchor `-1`; shrink uses kind `-1`. Infeasibility is reported by minimum
`-1`. Old slot `(i,t)` has token ID `i*q+t` when occupied; a fresh token has
ID `N*q`. These labels are exact, not fingerprints.

The TSV is regenerable scratch evidence. Only checker source, compact
receipt, source hash, and vector digest belong in the research checkpoint.
Example command from the repository root:

```bash
python3 research/issue28-marked-layout/verification/verify_exact_layout.py \
  --vectors /workspace/scratch/d009f4a29d70/issue28-oracle.tsv \
  --out research/issue28-marked-layout/results/exact-oracle.json
```

The command performs finite enumeration only. Save its source checkpoint
before execution. No live branch, retained timing matrix, original H=5
search, or external solver is invoked.

## 5. Extension oracle and the virtual-anchor support proof

`verify_extensions.py` uses the same exact target-permutation oracle for
all capacities at `q=2,N=1..3` and `q=3,N=1..2`. It covers grow requests
whose old layout is not saturated and every named-token retag to every
class, including a no-op retag. Retag changes the token's class while
preserving its complete key, payload object, and old home for movement
accounting. The TSV operation is `retag`, with `anchor=i*q+t` identifying
the named old token rather than a block. Every target token injection is
still enumerated. Generating this file is not itself a test of Rust: the
Rust verifier must consume it and check admission, exact requested kinds,
native identity, rejected-state preservation, and optimum movement.

```bash
python3 research/issue28-marked-layout/verification/verify_extensions.py \
  --vectors /workspace/scratch/d009f4a29d70/issue28-extensions.tsv \
  --out research/issue28-marked-layout/results/extensions-oracle.json
```

The implemented finder gives a virtual vacancy at a grow or retag anchor
priority over ordinary vacancies for the same reached type. This detail
also proves a useful support bound when grow starts from a nonsaturated
state. A capacity-only anchor must be counted even when insertion ends
elsewhere. If the chosen path ends at the virtual anchor, it uses at most
`q` blocks as before. If it ends elsewhere, every type along that path
must already be present in the virtual anchor mask: at the first missing
type, the search would have terminated at that anchor, and at the same
final type the anchor has priority. The virtual mask has at most `q-1`
types. The path therefore uses at most `q-1` physical blocks, plus the
separately changed anchor, still at most `q` blocks. The retag virtual mask
is obtained after removing the named old type, so the same cardinality
argument applies.

This bound uses both shortest-path ordering and the specified terminal
priority. It must not be asserted for arbitrary selection among terminal
blocks without that argument. This is a proof about support; the extension
oracle separately checks the exact movement optimum of the exposed methods.

## 6. Weighted exact identity: a positive theorem and two distinct limits

The weighted extension in `theory/identity.md` is valid under its stated
restriction: survivors retain their classes, a movement penalty is
nonnegative, and it depends on the moved identity rather than its chosen
destination. After a named deletion, the survivors at a source cell are a
subset of its former tokens. For a conformal reduction of a count delta,
the required number of departures from every source cell can only decrease.
Choose these fewer departures from the exact identities moved by the
original endpoint and match them to the new deficits. Class-homogeneous
permissions make this possible, and the selected moved-identity set is a
subset of the original one. Therefore any monotone moved-set objective
cannot increase. The additive special case selects the cheapest required
number of surviving identities at each source cell.

This is stronger than saying a count-level L1 objective is preserved. It
retains the identities on which the objective is actually evaluated. The
global optimum may therefore be sought among marked primitive witnesses
for these operations, while a weighted maintained finder still needs the
extra ordered-index and donor-selection costs stated in the discovery note.

`verify_weighted.py` makes two finite comparisons independently of the
Rust finder:

* For every exact feasible endpoint in small typed-slot instances, it
  computes the minimum weighted cost of the actual identity assignments
  and checks the fixed-endpoint departure formula. Across all endpoints it
  compares the global optimum with the optimum restricted to primitive
  marked count/slack directions. Primitive verification enumerates every
  proper integer conformal subvector, including intermediate amplitudes
  when a slack coordinate has absolute value greater than one. Only the
  active request-template marker needs to appear in this checker: all
  other template markers are zero in the candidate and therefore forced
  to zero in every conformal subvector. Omitting those zero coordinates
  does not weaken the primitive test for the full augmented template set.
* In a one-class model with up to two distinct donor identities per block,
  it enumerates all exact assignments and checks that moving the required
  `k` cheapest survivors attains the fixed-count endpoint optimum.

The first comparison uses `q=2,N=1..3` and `q=3,N=1..2`, all valid old
capacities, insert, named delete, unit shrink, unit capacity growth, and
grow-and-insert. Three weight profiles include unequal and zero weights.
This is a finite certificate, not an implementation of weighted search.

### Retag refutes the monotonicity inference, not every optimal-witness theorem

Take three full one-capacity blocks holding exact tokens `P:A,Q:A,R:B`.
Retag `P` to `B`, with movement weights `100,1,1`. A count endpoint
`(B,B,A)` can retain `P` at its old block and move only `Q,R`, costing two.
A conformal marked primitive endpoint changes the second block from `A`
to `B` while leaving the first block's count unchanged: `(A,B,B)`. Exact
identity then requires `Q` to replace `P` at the first block and `P` to
move to the second, costing 101. Conformal count reduction increased the
identity movement cost because retag raised a survivor class count above
that coordinate's original count. The checker retains this exact witness.

Another endpoint retags `P` in place and costs zero. Thus this control
refutes the stated monotone extraction inference outside its hypotheses;
it does not prove that all retag models lack an optimal primitive witness.

### Destination-dependent cost can force unbounded exact support

Use one type and `n+1` one-capacity blocks. Token `i` starts in block `i`
for `0<=i<n`, and block `n` is empty. Shrink block zero's capacity to zero.
The unique post-count vector simply moves occupancy from block zero to
block `n`; its augmented marked direction is primitive with support two.

Charge zero for a token staying at its old block, one for token `i` moving
to block `i+1`, and `n+1` for every other destination change. Moving every
token to its successor costs `n`. Any endpoint of cost at most `n` can use
only stays and successor moves. Token zero must leave its now-disabled
block, which forces token one onward, and so on. Therefore this endpoint
is uniquely optimal: all `n` old tokens move and `n+1` exact physical blocks
change. Directly moving token zero to the last block costs `n+1` for
`n>1`. The checker enumerates all `n!` exact target assignments for `n=1..8`.

This is a genuine parameterized failure of bounded **optimal exact
support** under arbitrary destination-dependent penalties, even though
unweighted feasibility still has a two-block count witness. It does not
contradict the destination-independent weighted theorem.

```bash
python3 research/issue28-marked-layout/verification/verify_weighted.py \
  --out research/issue28-marked-layout/results/weighted-oracle.json
```

## 7. Accepted evidence and final scope of this review

The retained receipts report:

| Check | Result and precise scope |
|---|---|
| Primary exact oracle | 10,937 requests; 9,938 shortest-path witness choices checked; retained parent positive/negative controls and unit-amplitude primitive checks |
| Final Rust primary replay | 10,937 matches: 8,673 admitted, 2,264 infeasible; exact identities, addresses, requested post-state and one-time drops checked |
| Extension exact oracle and Rust replay | 7,909 matches: 7,266 admitted, 643 infeasible; nonsaturated grow and named retag including no-ops |
| Weighted finite oracle | 29,994 weighted optimum comparisons and 1,298 distinct marked-vector primitive checks |
| Multiple donors in one class cell | 302 exact weighted endpoint comparisons with up to two donor identities per block |
| Weighted countercontrols | Retag costs `2` versus `101`; destination-dependent family for `n=1..8` matches its parameterized proof |

The sources are `verify_exact_layout.py`, `verify_extensions.py`, and
`verify_weighted.py`; receipts are the corresponding JSON files in
`../results/`, plus `rust-primary-final.json` and `rust-extensions.json`.
The two additional Python checkers explicitly share the primary exact-token
enumerator. They are independent of the Rust path finder, not three mutually
independent implementations of the same oracle. The same named lifecycle
sequence runs in both Rust replays and must not be counted twice as distinct
coverage. Observed Rust work-counter maxima cover admitted requests; they
are not exhaustive worst-case costs over all possible states or failures.

The declared template accounting was checked separately. The general
capacity/role-slack family has

    q + q + q(q-1) + 2 + 2q + q = q^2 + 4q + 2

request columns, data dimension `2q+1`, local row count `q+1`, and global
row count `q`. Thus `q=2` gives 14 request columns and augmented dimension
19; `q=3` gives 23 columns and augmented dimension 30. Removing the role
slacks and role-capacity-change columns gives the bounded specialization
`T_b=q^2+2q+2`, data dimension `q+1`. All stated matrix coefficients are
in `{-1,0,1}`. Packet coupling adds its explicitly charged `s-1` global
rows. None of these arithmetic dimensions includes the separate full-key,
payload, pointer, index, or capacity bit storage.

No remaining contradiction was found in the scoped exact lift, packet
lemma, residual-path construction, weighted no-retag extraction, or the
implemented unweighted typed-cell behavior. The proofs and finite tests
support mathematical discovery, explicit construction, and the stated
sequential prototype. They do not supply a universal arbitrary-key placement
algorithm, an efficient full-key dictionary index, an implemented generic
Graver catalogue finder, a weighted Rust finder, a closed compression of
all identities into fixed-dimensional counts, or an engine-level concurrency
and durability result. In particular, doubly linked witness-list maintenance
can write neighboring link nodes outside the token path; bounded data-block
support is not a declared-footprint isolation proof. Those limits remain
research questions, rather than failures of the proved restricted results.
