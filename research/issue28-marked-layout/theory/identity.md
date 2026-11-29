# Exact identity as a decorated integer fiber

Issue: [#28](https://github.com/nazozero/nazo-state/issues/28). Parent evidence:
`e4743a0748e783bebbd7746edddb78c878ee7ef4`. This note reads only that fixed
checkpoint, especially `sources/MARKED_GRAVER_RECOURSE.md` and
`sources/DYNAMIC_REPRESENTATION_INTERFACES.md` under `research/cross-track-audit`.

Status: mathematical construction and proofs in an explicitly restricted
sequential model. The count projection is **not** an exact identity decoder.
Exact records are additional, retained physical state. No concurrency,
durability, universal key-placement rule, or world-first claim is inferred.

## 1. The representation that is actually being proposed

Fix a finite class set `T={0,...,q-1}`. A token is an owned record containing
its complete key, its native payload, and its class. Distinct live tokens
have distinct complete keys. Equality is full key equality; neither a hash
nor a class label substitutes for it. The class may be an explicit layout
tag, or a finite classification of a value. Its meaning and cost belong to
the interface. Arbitrarily many different keys can have the same class.

There are `N` physical blocks. Token placement is permitted exactly when its
class-count vector satisfies the stated block constraints. Within a class,
every token is permitted in every slot belonging to that class. There are
no additional token-specific allowed-block sets. This last assumption is
essential: the frozen adjacent-slot forcing chain does not satisfy it.

A complete physical state consists of:

1. Native tokens, each retained exactly once, assigned to physical blocks.
2. Occupancy and any required class, capacity, slot, or directory metadata.
3. Local capacity parameters and logical global class totals.

The logical decoder scans these tokens and returns the exact key-to-native-
payload map together with any public capacity parameters. It checks complete
key uniqueness. The mathematical projection `Q` forgets token identities and
returns the integer class counts `n[i,t]` and derived slack coordinates.
`Q` is deliberately many-to-one. Token permutations inside a count fiber
are retained in the physical representation, not discarded by compression.

A practical implementation may store stable owning pointers and move only
these pointers. This retains payload identity and address stability while
the owner is live, but costs one charged pointer/handle plus its ownership
machinery. Alternatively it may move native values, in which case their
actual bytes and move/drop semantics must be charged. These alternatives
are not interchangeable cost models.

## 2. A precise two-way reduction, and what it is not

For a fixed exact logical record multiset `L`, let `m_t` be the number of its
tokens of class `t`. Let `F(m,b)` be the integer fiber of legal counts and
slacks with these totals and local capacity parameters `b`.

**Lemma 1 — exact decoration.**

* Every valid physical placement of `L` projects to an element of `F(m,b)`.
* Every element of `F(m,b)` lifts to a physical placement of the **same**
  exact tokens `L`, and decoding any such lift returns exactly `L`.

Proof. The first direction is counting. For the reverse direction, enumerate
the actual tokens of each class and the required class slots in all blocks.
Their numbers agree by the global total equation. Choose a bijection and
place each owned token in its matched slot. Class-homogeneous placement
permissions make every assignment valid. No token is duplicated, replaced,
or reconstructed from a numerical summary. Full keys and payloads are
unchanged. QED.

This is a reduction between an exact decorated state space and a count
fiber **for each fixed exact record multiset**. It does not assert that the
integer vector alone determines `L`. In particular, an arbitrary integer
solver cannot invent the correct native payload from type counts. The
lifting algorithm must be supplied the actual existing tokens and the
explicitly requested inserted/updated token. Their storage is part of the
representation and their transfer is part of the algorithm.

An integer-only encoding of all identities would need a separate theorem;
Section 8 shows why familiar small additive summaries do not provide one.

## 3. Lifting a requested change, including a named deletion

Consider one requested logical insert, delete, or payload/class replacement.
Its exact key must first be resolved using the complete physical state.
For deletion or replacement, let `j` be the block containing that exact key.
For insertion, `j` can be the block whose capacity parameter is changed;
it is not an implicit promise that the inserted record must occupy `j`.
This API exposes the logical map, not physical home addresses.

Let `x` be old counts, and let `y` be any count-level witness for the requested
post-state. Define `S` as the union of all changed data-count blocks and all
request anchor blocks. For a single marked request the augmented Graver
support already contains its anchor block, even if its data-count delta is
zero. No block outside `S` needs to be changed by the construction below.

First perform the logical token edits in a staged description:

* Deletion removes exactly the named token, not an arbitrary token of its
  class.
* Replacement preserves the named key and obtains the exact requested new
  payload/class; the former payload is returned or dropped according to the
  declared operation. The mathematical note does not execute callbacks or
  claim panic-safe publication.
* Insertion contributes the exact fresh token, with no previous home block.

For every surviving old token, retain its old home block and use its
**post-request** class. Let `E[i,t]` count these tokens. Thus an ordinary
insert has `E=x`; deleting class `a` at `j` gives
`E=x-e[j,a]`; changing class `a` to `b` at `j` gives
`E=x-e[j,a]+e[j,b]`. Inserted tokens are not included in `E`.

Let `I_t` be the number of newly inserted tokens of class `t`. For a single
insert it is one in one coordinate and otherwise zero. Correct post totals
mean

    sum_i y[i,t] = sum_i E[i,t] + I_t.

**Theorem 2 — exact local lift and optimal endpoint relocation.**

Assume only class-homogeneous placement constraints. Every feasible count
witness `y` lifts from every old exact decorated placement to the requested
exact logical post-state. It need touch only blocks `S`. Among transfers
that implement this particular `y`, the minimum number of surviving old
tokens whose endpoint block changes is exactly

    M(E,y) = sum_(i,t) max(E[i,t] - y[i,t], 0).

Equivalently,

    M(E,y) = ( ||E-y||_1 - sum_t I_t ) / 2.

Proof. In each block/class cell keep any `min(E[i,t],y[i,t])` of its actual
surviving tokens. Mark every excess token as a donor. For each class, the
number of donor tokens plus newly inserted tokens equals the total number
of still empty required slots, by the global total equation. Pair these
tokens with the deficient slots and move each donor exactly once. A donor
block has `E[i,t]>y[i,t]`; a deficient block has the reverse inequality,
so no donor needs a spurious transfer back to its own block. Outside `S`,
`E=x=y`, hence all tokens remain. Every actual surviving identity appears
once, the named deletion is absent, and the requested fresh/updated token
appears once. The decoder therefore returns the required exact map.

For the lower bound, block `i` can retain at most `y[i,t]` of its `E[i,t]`
surviving class-`t` tokens. At least `max(E[i,t]-y[i,t],0)` must change home.
Summing gives `M`, which the construction attains. Finally, for each class,
total deficit minus total excess equals `I_t`; adding total deficit and
excess gives the L1 identity. QED.

The minimum concerns **endpoint block relocations**, not in-block slot
shuffles, physical copies caused by a container reallocation, persistent
writes, finding work, temporary staging storage, or atomic publications.
For `u[i,t]` identical class roles, arbitrary free roles can realize the
endpoint without changing other identities; a compact-array implementation
may nevertheless move additional handles and must report that separately.

### Why the anchor is necessary

Take two class-`a` tokens `K` and `L` in blocks 0 and 1. Delete the named
token `K`, but choose a valid count witness `y=(1,0)`. The count delta is
zero at block 0 and minus one at block 1. Merely deleting the token at the
negative count coordinate would incorrectly delete `L`. The exact lift
deletes `K` at block 0 and moves `L` from block 1 to block 0. It changes
both blocks. The marked block is 0 and the count-change block is 1, so both
are charged by the augmented support.

This example also distinguishes an exact identity lift from the invalid
argument “the total class count is correct, so the deletion is correct.”

### Weighted exact movement and a conformal identity-subset theorem

For this extension, a request may insert fresh records, remove named
records, and change declared capacity RHS values. **No surviving record
changes class.** Let `r[i,t]` count the exact named records removed from
block `i`, class `t`. They must actually be present; their identities are
resolved before applying the theorem. Then `E=x-r`. An endpoint with count
delta `delta` has `y=x+delta`, so its compulsory survivor-departure demand is

    k[i,t](delta) = max(-delta[i,t] - r[i,t], 0).

Fresh records have no previous block, so they do not contribute to survivor
movement. Removal/drop costs and fresh allocation costs are separate, even
when unavoidable across all endpoints.

Assign each surviving token `u` a fixed nonnegative weight `w(u)` for
changing its endpoint block. It must be independent of the destination and
independent of which other identities move. Let `F[i,t](k)` be the sum of
the `k` cheapest weights among the exact surviving class-`t` tokens whose
old block is `i`, with `F[i,t](0)=0`.

The weight is a declared mathematical charge. It equals transported bytes
only when the implementation actually moves those bytes once. Moving an
owning pointer does not transport all heap bytes reachable from that pointer;
cache locality and destination-dependent latency are not captured by this
additive source-token model.

**Theorem 2a — exact weighted minimum for a fixed count endpoint.**

    W(delta) = sum_(i,t) F[i,t](k[i,t](delta))

is the minimum total weight of surviving records changing block among all
exact identity lifts of that count endpoint.

Proof. At least `k[i,t]` of those exact local survivors must leave their
old block. Nonnegativity implies that any such set costs at least the sum
of its `k[i,t]` cheapest available weights. Conversely, choose exactly
those cheapest donors in each cell, keep every other survivor, and match
the donors plus fresh records to deficient same-class cells as in Theorem
2. Placement homogeneity and destination-independent costs make every
pairing valid at the same cost. Each chosen old record changes block once.
QED.

The records removed by the named operation are excluded from each order
statistic. A fast summary containing a removed key's weight cannot be used
without correcting that exception. Maintaining or computing the required
order statistics is a charged algorithmic problem, not part of this
existence theorem.

**Theorem 2b — conformal lifts can preserve mover-set inclusion.** Let
`h_n` be a count displacement sign-compatible with and coordinatewise no
larger in magnitude than `delta_n`. Suppose `x+h_n` is another count witness
for the **same exact request**. For every exact realization of `delta`
whose moved surviving-identity set is `U`, there is an exact realization
of `h_n` whose moved surviving-identity set `U_h` satisfies

    U_h is a subset of U.

Proof. If `delta[i,t]>=0`, sign compatibility gives `h_n[i,t]>=0`; both
departure demands are zero. If `delta[i,t]<0`, then
`delta[i,t]<=h_n[i,t]<=0`, hence

    max(-h_n[i,t]-r[i,t],0)
        <= max(-delta[i,t]-r[i,t],0).

The given realization of `delta` moves at least the latter number of exact
survivors from that old block/class cell. Choose from its moved set exactly
the former number. Keep all other survivors and match chosen donors plus
fresh records to the deficits of `x+h_n`, as in Theorem 2. The chosen sets
are subsets of `U`, and all tokens still have the same class. QED.

Destinations in this new realization may differ. The theorem preserves
which identities need move, not their source-destination pairs, execution
order, in-block slot numbers or borrowed-reference behavior.

**Corollary 2c — a globally optimal exact move has a marked Graver
representative.** Assume the unchanged-box fixed-template model and either
a single request marker or an explicitly coupled fixed request packet
whose conformal decomposition has one complete request-bearing summand.
All affected identity anchors must be included in that marked support.
Let the cost be any nondecreasing function `C(U)` of the set of surviving
identities whose endpoint block changes, with no destination dependence:

    U' subset U implies C(U') <= C(U).

If the request is admitted, some globally minimum-cost exact endpoint is
realized by a request-bearing Graver element, and its identity lift touches
only that element's marked support.

Proof. Choose a globally optimal exact endpoint and its count displacement
`delta`. A minimum exists: there are finitely many surviving identities,
so the attainable sets `U` and their costs form a finite nonempty set,
even if the auxiliary integer fiber itself is unbounded. Apply conformal
Graver decomposition to the full augmented difference. The unique complete
request-bearing summand `h` is feasible in the common box and implements
the same requested RHS change. Theorem 2b supplies an exact lift with
`U_h subset U`; its cost is no greater. Global optimality gives equality.
All unmarked blocks outside the support have unchanged counts, no named
removals and no fresh-record obligations, so they can retain all original
tokens. QED.

Theorem 2a is the useful additive, locally evaluable special case of this
more general monotone set-cost statement. Some correlated costs are allowed,
for example a nonnegative setup cost paid once per source block from which
any survivor moves, or a nondecreasing cost of the union of moved identities.
The theorem does **not** supply a cheap method to evaluate or optimize an
arbitrary set function. Additive identity weights are what make separate
per-block role costs available to the finite representative finder.

This corollary is stronger than merely minimizing over an already chosen
finite move catalogue: it proves that restricting to request-bearing
Graver candidates retains an optimum over **all** feasible exact endpoints
for the declared cost model. Catalogue construction, witness search,
local cheapest-donor discovery, full-key lookup, payload lifecycle and
publication remain separate costs. An initially slow exhaustive finder
is therefore a valid construction without being mislabeled inexpensive.

### Countercontrols for the weighted extension

**Survivor retyping breaks the conformal monotonicity proof.** Use three
capacity-one blocks with exact tokens `P:A`, `Q:A`, `R:B`, respectively.
Retag the surviving token `P` from A to B. Give P weight 100 and Q,R weight
1. Consider target class occupancies `(B,B,A)`: P can stay in block 0,
while Q and R exchange blocks 1 and 2, for total movement weight 2.
Its count displacement replaces A by B in blocks 0 and 1 and replaces B
by A in block 2. The marked primitive that replaces counts only in block
1, while carrying the request marker at block 0, is conformal to that
displacement. Its target counts are `(A,B,B)`: exact identity requires P
to move from 0 to 1 and Q from 1 to 0, at weight 101. The retagged P creates
a positive entry in `E-x`; reducing a positive count displacement can then
increase departure demand. Thus an arbitrary conformal marked summand need
not preserve or reduce the identity movement cost. This example refutes
that inference; it does not by itself prove that every optimal marked
representative is impossible for every retag model. In this small example,
retagging P in place is itself a cheaper marked solution.

**Destination-dependent costs destroy the bounded-support optimum claim.**
For any `n>=2`, use one class and blocks `0,...,n`, all of capacity one.
Token `K_i` starts at block `i` for `0<=i<n`; block `n` is empty. Request
only a capacity shrink at block 0 from one to zero, preserving every exact
record. The final counts are forced: block 0 empty and blocks `1,...,n`
full. The primitive marked count movement touches only blocks 0 and n.
For token `K_i`, assign endpoint movement cost 1 to destination `i+1`,
cost 0 to staying at `i`, and cost `n+1` to every other destination.

Shifting every token one block to the right costs `n`. Any endpoint using
a non-successor move costs at least `n+1` and is worse. Without such a move,
K_0 must move to block 1, forcing K_1 to 2, and so on; hence the optimal
endpoint uniquely moves all `n` identities and touches all `n+1` blocks.
Its neutral-count intermediate blocks are invisible to the integer count
delta. Therefore arbitrary source-destination costs can require unbounded
identity recourse despite a fixed one-class template and a two-block
primitive count witness. This is an actual failure of the stronger global
claim outside the stated cost model, not merely a gap in its proof.

**Negative movement rewards violate monotonicity.** If every old record
earns cost -1 when moved, a silent derangement can lower the objective
although it changes no count coordinate. A marker-only realization of a
zero count request then need not be optimal. Nonnegative additive weights
or, more generally, a nondecreasing identity-set cost are necessary
assumptions of the claimed comparison.

## 4. Combining the lift with the frozen marked theorem

Take the frozen theorem's fixed matrices `A,B`, finite request-template
matrices `C,D`, unchanged coordinate box, and augmented matrices

    A'=[A,-C],       B'=[B,-D].

Suppose the count/slack model in this note has such a reduction, and a
requested logical update has at least one feasible post count state. The
frozen marked theorem supplies a conformal marked Graver witness `h` whose
augmented support contains at most `g(A',B')` blocks. Let `y=x+h_data`.
Theorem 2 lifts it to the requested exact-token state using only those
blocks. In particular the anchor costs no extra `+1` beyond **augmented**
support, though it can cost an extra block relative to data-count support.

Thus the complete decorated family, not just a specially chosen canonical
representative, is closed under every admitted operation in this model.
Repeated legal operations follow by induction. This proves operational
boundary closure; it says nothing about observations between component
writes, outstanding borrowed references, concurrent readers, or crashes.

### A useful amplitude refinement

For fixed augmented matrices, N-fold stabilization is stronger than just
an abstract support bound. A sufficiently large fixed `g`-block Graver
basis yields all larger-N Graver elements by block lifting/permutation.
Because this fixed basis is finite, there is a finite constant

    K = max { ||v||_1 : v in the stabilized fixed-block Graver catalogue }

independent of `N`, right-hand sides and coordinate bounds. Pad smaller
instances to the same size. Consequently the selected primitive marked
move satisfies `||h||_1<=K`. No unbounded positive multiplier is needed:
its distinguished binary marker equals exactly one.

If count coordinates count individual tokens, then an insert/delete/class
change modifies `E-x` in at most two unit coordinates. Theorem 2 bounds
surviving-token relocation by `(K+2)/2`, or by the sharper exact formula
when the witness is known. A coarser always-valid integral bound is `K+2`.
This refinement does not make `K` small or cheaply computable. It also
does not bound bytes when a single token owns an arbitrarily large payload.
Stable owning pointers give bounded handle moves while all payload bytes,
allocations, dereferences and lifetime rules remain explicit costs.

The stabilization and conformal decomposition are established theory;
the contribution here is the exact-token transfer reduction and its cost
accounting, not a newly proved Graver stabilization theorem.

## 5. Dynamic capacities without the changed-box mistake

Fix `q`. A flexible integer model has coordinates in each block

    x_i=(n[i,0],...,n[i,q-1], s[i,0],...,s[i,q-1], v_i)

with the **unchanged** coordinate bounds `0<=x_i<infinity`, and equations

    n[i,t] + s[i,t] = u[i,t]             for each class t;
    sum_t n[i,t] + v_i = c_i;
    sum_i n[i,t] = m_t                  globally for each class t.

Here `u[i,t]` is the number of permitted roles of class `t`, `c_i` is total
usable block capacity, and the nonnegative `s,v` are slacks. For each finite
nonnegative RHS every count/slack coordinate is bounded by its own finite
RHS, despite using a common unbounded box.

The dimensions and matrices are:

| Parameter | Value |
|---|---:|
| Local data dimension `d` | `2q+1` |
| Local equation count | `q+1` |
| Global equation count | `q` |
| Nonzero coefficient values | `1` in the data matrices |
| Data box | Nonnegative orthant, unchanged by requests |

For local row `t<q`, `A[t,n_t]=A[t,s_t]=1`; the final local row has one
in every `n_t` and in `v`. All other entries are zero. `B` is the identity
on `n` and zero on slacks. The role capacities `u`, total capacities `c`,
and logical totals `m` are right-hand sides, not matrix coefficients.

A capacity increase/decrease of one at block `j` changes only the final
local RHS by `+1/-1`. A role increase/decrease of one changes one of the
first `q` local RHS coordinates. Insert/delete of a class changes one
global RHS coordinate. A class replacement changes two global coordinates.
Specified combinations such as “increase capacity at j by one and insert
one class-a token” are finite request templates when `q` is fixed.

The template set must be written down. If the basic set includes only
single unit changes and replacements, its size is a function of `q`, not
`N` or capacity magnitudes. An arbitrary capacity jump by `k` is either a
new unbounded-magnitude request family, or `k` unit operations with their
own admission and intermediate-state analysis; it is not automatically
one bounded request. Likewise, changing many distinct blocks at once is
not a single-anchor template.

For complete parameter accounting, one concrete fixed family is the
following. Let `e_cap` be local row `q`, and `e_role(t)` local row `t`.
Every type choice is expanded as a separate column in `C,D`.

| Request family | Local increment c | Global increment d | Columns |
|---|---|---|---:|
| Insert class t | 0 | +e_t | q |
| Delete named class t | 0 | -e_t | q |
| Retag named a to b, a!=b | 0 | -e_a+e_b | q(q-1) |
| Total capacity +1 or -1 | +/-e_cap | 0 | 2 |
| Class-role capacity +1 or -1 | +/-e_role(t) | 0 | 2q |
| Grow total capacity and insert class t | +e_cap | +e_t | q |

Thus `T=q^2+4q+2`, the augmented local dimension is `2q+1+T`,
and the augmented local/global row counts are `q+1` and `q`. Every
augmented coefficient is in `{-1,0,1}`. For q=2 this is T=14, data
dimension5 and augmented dimension19; for q=3 it is T=23, data dimension7
and augmented dimension30. These are matrix parameters, not the physical
record-storage dimensions. RHS values need their actual capacity/count
bit widths; native keys and payloads retain their full separate bytes.

The bounded one-role specialization removes the q role-slack coordinates
and the 2q role-capacity-change templates. Its data dimension is `q+1`,
local row count1, global row countq and full mathematical template count
`T_b=q^2+2q+2`. The Rust prototype implements insert, named delete/retag,
shrink and grow-insert; standalone capacity growth is a trivial modeled
template but is not an additional public prototype method. Initialization
and append are separately charged operations, not hidden marker columns.

**Lemma 3 — dynamic-capacity reduction.** Every admitted unit change in
the declared finite template set fits the unchanged-box marked theorem,
including a capacity decrease that forces token evacuation.

Proof. Capacities occur only in local RHS values, while `A,B` and the
nonnegative box remain identical. Augment with the finite template columns.
Both old and feasible new states satisfy the same augmented equations.
The frozen proof applies. Theorem 2 then implements the witness exactly.
QED.

This explicitly repairs the frozen changed-box negative control by changing
the model: it does not retroactively validate the failed original model.
For example an old constraint `n<=u` becomes `n+s=u`; lowering `u` is now a
local RHS request, so a marker-only move is not in the augmented kernel
unless the required slack/count change is also supplied.

The physical realization of a block with large `c` may require a large
container. Finite integer dimension does not mean constant physical bytes,
constant allocation cost, or constant time to find a donor inside it. The
bounded prototype can use `u[i,t]=1`, `0<=c_i<=q`, and fixed role cells.
The unbounded-capacity theorem and that bounded prototype are separate
claims.

## 6. A small nontrivial exact layout

Set `q=2`, class names `A,B`, and one role per class in each block. Use
`n_A,n_B in {0,1}` and vacancy `v in {0,1,2}` with

    n_A+n_B+v=c_i,        0<=c_i<=2,
    sum_i n_A=m_A,        sum_i n_B=m_B.

This is the bounded specialization with `d=3`, one local equation, two
global equations, `A=[1,1,1]`, and

    B=[[1,0,0],[0,1,0]].

The box is fixed for the entire experiment. Capacities remain RHS values.
Every occupied role contains a complete exact token. The binary role
constraint is a genuine model restriction, not a claim about arbitrary
ordinary hash buckets.

### Grow-and-insert, forcing a relocation

All blocks initially have capacity one and are full. Block `j` contains
the exact A-token `(key=a_old, payload=V_old)`. Another block `k` contains
the exact B-token `(key=b, payload=W)`. Increase `c_j` to two and insert
the fresh A-token `(key=a_new, payload=V_new)`.

Put the B-token from `k` into the B-role of `j`, and put the fresh A-token
into the A-role of `k`. The original A-token at `j` remains. Exactly two
data blocks change and exactly one surviving old token changes home. The
full key and payload of the moved B-token remain unchanged.

If no B-token exists and every block is already full of an A-token, this
particular request is infeasible in the fixed-N one-A-role model. It must
be rejected or supplied an explicitly charged new block/role; ordinary
free total capacity alone is not sufficient admission. The same restriction
is already present in the integer system and must not be hidden from API
semantics.

### Capacity shrink, forcing a relocation

Let both blocks have capacity two. Block `j` contains exact tokens A1,B1;
block `k` contains A2 and has one free total-capacity unit. Shrink `c_j`
to one without changing the logical map. B1 must move from `j` to `k`:
the A-role at `k` is occupied. Again two blocks change and one exact
surviving token relocates. Counts alone select a class; the lift transfers
the actual B1 token and no other identity.

### A named deletion with zero count change at its anchor

The example in Section 3 remains a necessary independent control. Deleting
A1 at `j` while a witness reduces class-A count at `k` must transfer A2
from `k` to `j`. The desired dictionary is `{A2}`, not `{A1}`. This tests
the detail that a type-only positive control cannot detect.

### A complete constructive theorem for saturated grow-and-insert

The following result replaces an unspecified Graver finder by a complete
finite combinatorial construction in a restricted, but nontrivial, exact
layout family. Use `q` classes, one role per class per block, arbitrary
capacities `c_i` in `0..q`, and assume **every old block is saturated**:
its occupied-role count equals `c_i`. Grow the designated anchor `j` by one
capacity unit and insert one fresh token of class `a`. Admission asks whether
any legal endpoint exists. The anchor must have old `c_j<q`.

Construct a directed graph on the `q` classes. For each non-anchor block,
add an edge `s -> t` when the old block lacks class `s` and contains class
`t`. Store an actual block as a witness for the edge. A terminal class is
one missing at the anchor. A path starts at the inserted class `a` and
ends at any terminal class. A zero-edge path is allowed.

**Theorem 5 — admission, exact construction and optimal recourse.**

1. The request is admitted if and only if this residual graph has a path
   from `a` to a terminal.
2. A shortest such path with `ell` edges implements the exact request with
   `ell` surviving-token relocations and `ell+1` changed blocks, where
   `ell<=q-1`.
3. No legal endpoint can relocate fewer than `ell` surviving tokens. The
   bound is therefore an exact optimum for this request model, rather than
   merely a generic Graver upper bound.

Proof of construction. Choose a shortest simple path
`a=t_0 -> t_1 -> ... -> t_ell`. Its edge witness blocks are distinct. If
the same block witnessed edges `t_p -> t_(p+1)` and
`t_r -> t_(r+1)` with `p<r`, that block originally lacked `t_p` and
contained `t_(r+1)`. It would witness the shortcut
`t_p -> t_(r+1)`, contradicting shortestness. None is the anchor by graph
definition. Carry the fresh exact token; in each witness block place the
carried token into its missing class role and take out the exact token in
the next path-class role. Carry that token onward. Distinct witness blocks
have not yet been modified when used, so each original edge condition is
still true. Each internal block keeps its occupancy. Finally place the
carried token into the anchor's missing terminal role. Only the anchor's
occupancy increases. Every old token is retained exactly once and each of
the `ell` displaced old tokens changes home once. QED construction.

Proof that a missing path certifies infeasibility. Let `R` be the classes
reachable from `a`. Suppose none is terminal, so the anchor already holds
all `R` classes. No graph edge leaves `R`. For any non-anchor block:

* If it holds every `R` class, it cannot increase its `R`-token count
  because there is only one role per class.
* Otherwise it lacks some `s` in `R`. It cannot contain any `t` outside
  `R`, since that would produce a leaving edge `s -> t`. Its old tokens
  therefore all belong to `R`. It is saturated and its capacity does not
  increase, so it too cannot increase its `R`-token count.

The anchor already holds all `R` roles and likewise cannot increase this
count even after capacity growth. No block can increase its `R` count, but
insertion of `a` requires the global `R` count to increase by one. This is
a contradiction. The reachable set is thus a compact, checkable admission
failure certificate. This is a Hall/augmenting-path style argument, not
a claim to have invented those classical principles.

Proof of optimality. Consider any feasible target counts `y`. At every
non-anchor block, saturation before and after gives equally many gained
and lost classes. Pair gained classes with lost classes arbitrarily.
Each pair is an old residual edge from a previously missing class to a
previously occupied class. At the anchor there is one more gained class
than lost classes. Global type conservation with one inserted `a` implies
that these directed edges contain a path from the inserted class to a
class gained at the anchor, after deleting cycles and source/sink paths
that are irrelevant to the inserted unit. More explicitly, if the source
itself is gained at the anchor, the zero path works. Otherwise it has
positive net outgoing flow; the usual finite flow decomposition reaches a
gained anchor class. Such a class is terminal in the old layout. Each edge
uses a distinct loss unit of a non-anchor block, so the path's length is
at most their total number of lost class units. By Theorem 2, that number
is at most the number of surviving tokens moved by any exact realization
of `y`. A shortest residual path is no longer. The constructed `ell`-move
endpoint attains this lower bound. QED.

All movements above describe a sequential staged operation with a carried
owned token. At an intermediate step the logical decoder would have to
include the carry to see every record; a concurrent reader protocol has
not been proved. The theorem concerns completed endpoints.

### The path is an actual marked Graver witness

Use the bounded model `A=[1,...,1,1_v]`, `B=[I_q,0]` and the grow-insert
template `c=1,d=e_a`. For a simple path
`a=t_0 -> ... -> t_ell` with distinct witness blocks, put

    h_n = +e_(t_p) - e_(t_(p+1))    at witness block p;
    h_n = +e_(t_ell), r=1           at anchor j;
    h_v = 0                        in every block;

all other marker and data coordinates being zero. These vectors satisfy
the augmented local and global kernel equations by telescoping. They are
also conformally primitive, not just arbitrary feasible directions.

Indeed, in a conformal integer kernel subvector `z` of `h`, the local
equation at a non-anchor witness with zero marker and vacancy coordinates
forces its `+1,-1` count coordinates to be either both retained or both
zero. At the anchor, its positive terminal count coordinate and the marker
are likewise both retained or both zero. All path classes are distinct.
The global equations successively force the same choice at every path edge
and at the anchor: retaining the source-producing edge requires the source
marker; each intermediate class requires both adjacent edges; the terminal
requires the final edge and anchor. Thus `z=0` or `z=h`. For the zero-edge
path, the local and source equations directly give the same conclusion.

Hence `h` belongs to the augmented Graver basis and is a complete explicit
marked witness. Its augmented L1 norm is

    ||h||_1 = 2*ell + 2 <= 2*q,

and its support is `ell+1<=q`. This does not classify every element of the
full augmented Graver basis. It gives the actual primitive element needed
for every admitted request in the saturated grow-insert family.

### A sharp family for every number of classes

Use classes `1,...,q`. The anchor contains `{1,...,q-1}` and has capacity
`q-1`. For every `k` in `1,...,q-1`, create a non-anchor block whose old
occupied classes are

    {1,...,k-1} union {k+1},        capacity k.

Every occupied role contains a distinct exact-key/native-payload token.
Grow the anchor to capacity `q` and insert a fresh class-1 token. The only
terminal class is `q`. In any residual edge `a -> b` with `b>a`, the witness
must be block `k=a`, and `b=a+1`: a block `k>a` already contains `a`, while
a block `k<a` contains only classes at most `a`. Thus every path from 1
to `q` needs at least `q-1` forward edges. The consecutive path

    1 -> 2 -> ... -> q

exists, so the optimum is exactly `q-1` old-token relocations and `q`
changed blocks. This establishes tightness of the explicit class parameter;
the generic stabilized constant need not be computed to know this family's
exact answer. For `q=1`, the anchor is empty and the zero-edge case applies.

### What this theorem charges for finding

An implementation can scan all non-anchor blocks, build the class graph,
and run breadth-first search. With explicit role bits this costs
`O(N*q^2 + q^2)` elementary work and `O(q^2)` graph/witness storage,
in addition to exact-key absence lookup. It is a correct starting finder.
Fixed `q` makes graph search independent of `N` **only after** graph edge
availability and actual block witnesses have been obtained. A maintained
index may reduce that discovery cost, but its storage, updates, exclusion
of the anchor and handling of stale witnesses need their own proof.

The constructed path is familiar residual matching reasoning specialized
to an exact decorated class model. Its role here is to turn the inherited
existence question into a fully specified optimal-move algorithm with a
sharp parameter family and an infeasibility certificate. General novelty
outside this repository remains unestablished.

## 7. Growing the block population

The fixed-block theorem is uniform in `N`, but physically appending a block
is not itself free. An empty new block with capacities `u,c` has
`n=0`, `s=u`, `v=c`. Append that block first to embed the old state in an
`N+1`-block fiber with unchanged global totals. Its exact decoration is
empty. Then apply a fixed-N+1 marked request. This is a valid zero-extension
reduction, with allocation, initialization, capacity metadata and block
directory update charged separately.

Removing an empty block can use the reverse operation only when no token,
borrow, reader descriptor or persistent reference still names it. Physically
packing a block directory can move unrelated handles; stable block IDs or
the actual packing costs must be stated. The integer proof alone does not
provide them. With unlimited free growth, insertion can often avoid all
old-token moves by using a new block, so a meaningful packing algorithm
also needs an explicit space objective or budget.

## 8. What additive identity summaries cannot prove

**Proposition 4 — bounded additive summaries collide.** Let a universe of
`U` distinct keys have integer codes `phi(k) in [-H,H]^r`. An encoding of a
size-`k` key set retains only `sum phi(key)` and its cardinality. If

    binomial(U,k) > (2kH+1)^r,

two distinct size-`k` key sets have identical encodings.

Proof. There are `binomial(U,k)` distinct inputs and at most `(2kH+1)^r`
possible summary vectors. Pigeonhole principle. Query a key in the symmetric
difference of the colliding sets: exact membership answers differ. QED.

Thus exact decoding for all size-`k` sets requires

    r * log2(2kH+1) >= log2 binomial(U,k).

For `k` near `U/2`, the right side is `U-O(log U)`. Fixed `r` and polynomial
`H` therefore cannot suffice as `U` grows. The theorem is about this stated
bounded additive encoding, not every possible fixed-dimensional encoding.
One enormous integer can encode a whole set with exponentially large bit
width. Calling that one integer “one coordinate” does not make its storage,
arithmetic or decoding constant cost. Per-key conservation rows instead
grow the global dimension, invalidating the original fixed-template premise.

For a small explicit control, sets `{1,4}` and `{2,3}` have equal count and
equal sum but different exact keys. For any fixed finite number of power
moments, a stronger family is available: partition
`{0,...,2^(r+1)-1}` by parity of binary popcount. The two distinct halves
have equal sums of powers of every degree `0,...,r`. Indeed,

    product_(j=0)^r (1-z^(2^j))

has a zero of multiplicity `r+1` at `z=1`; applying `(z d/dz)^a` for
`a<=r` and evaluating at one gives the equal power sums. This is the
classical Prouhet/Thue-Morse construction and is credited as prior art.

The decorated model avoids these particular collisions by physically
retaining the distinct records; it has not compressed their information
into the aggregate vector. Two layouts with the same counts can decode
different maps precisely because their retained tokens differ.

**Proposition 6 — eligibility profiles force classes in this lift.** Suppose
the intended physical model assigns each exact key `k` a permitted block
set `P(k)`, and every otherwise vacant permitted placement is valid. In a
class-homogeneous lift whose only key-dependent constraint information is
`tau(k)`, equal classes must have equal eligibility profiles. Consequently

    q >= number of distinct permitted-block sets P(k).

Proof. If `tau(k)=tau(l)` but some block lies in `P(k)` and not `P(l)`, the
class-only constraints give the same verdict for their respective one-token
placements there, while the exact physical specification gives different
verdicts. This contradicts the two-way reduction. QED.

For the frozen forcing-chain family, key `i` has profile `{i,i+1}`. All
`N` profiles differ, so this homogeneous lift would need at least `N`
classes. Its supposedly fixed dimension would then grow with the instance.
Arbitrary distinct hash-neighborhood permissions similarly cannot be treated
as one class while preserving the intended placement constraints. This is
an impossibility result for the declared homogeneous reduction, not a
lower bound for every nonlinear or implicitly encoded data structure.
One can store an additional key-dependent placement decoder instead, but
then its state, parameters, evaluation and repair costs are additional
parts of the model and require a fresh lifting theorem.

## 9. Costs and limitations that survive every theorem above

| Item | What is proved | What must still be paid/proved |
|---|---|---|
| Exact identity | Actual surviving tokens are transferred bijectively | Full-key lookup, uniqueness checks, key bytes |
| Local closure | Any marked count witness lifts from any old decoration | Correct count witness and admissibility |
| Recourse | At most marked support blocks; exact `M(E,y)` token minimum for fixed endpoint | Finding the best endpoint or witness |
| Integer amplitude | Finite stabilized catalogue gives a uniform parameter-dependent bound | Computing the catalogue; practical constant size |
| Dynamic capacity | Unit changes in stated RHS templates preserve the box premise | Container allocation and metadata work |
| Payload | Owning-pointer movement can preserve native payload address | Pointer storage, dereference, ownership and lifetime |
| Lookup | Decoder can scan complete keys exactly | Cheap dictionary index is not supplied |
| Intermediate state | Completed sequential endpoints decode correctly | Concurrency, panic staging, TTL, persistence |
| Arbitrary key constraints | Not claimed | Token-specific eligibility destroys homogeneous lift |

The count model remains useful even if its first correct finder scans all
blocks. The next independent research question is whether useful moves can
be selected from maintained class/state certificates with a proved update
cost, instead of finding an uncharged donor by global inspection.

## 10. Prior-art boundary and source bindings

* Fixed-parent marked theorem and controls: [MARKED_GRAVER_RECOURSE.md](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/sources/MARKED_GRAVER_RECOURSE.md).
* Exact-state/interface cautions and forcing cycles: [DYNAMIC_REPRESENTATION_INTERFACES.md](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/sources/DYNAMIC_REPRESENTATION_INTERFACES.md).
* N-fold stabilization: De Loera, Hemmecke, Onn and Weismantel, *N-fold
  integer programming*, Discrete Optimization 5 (2008),
  DOI <https://doi.org/10.1016/j.disopt.2006.06.006>, especially Proposition
  4.1 and Theorem 4.2, as recorded in the fixed parent source audit.
* Conformal Graver decomposition and augmentation: Hemmecke, Onn and
  Weismantel, <https://arxiv.org/abs/0710.3003>, as recorded in the parent.

The parent source is the provenance for the invoked external theorems; this
note does not claim a fresh exhaustive literature review. Integer slacks,
count transport, token permutations, owning handles, pigeonhole bounds and
the Prouhet construction are established mechanisms. The proposed result
here is their explicit exact-identity lifting contract for the marked
dynamic model, including named-operation anchors, an exact relocation
formula, capacity-RHS reduction and a complete accounting boundary. Broader
novelty and performance claims remain unestablished.
