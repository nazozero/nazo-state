# From bounded marked moves to maintained candidate sets

Issue: [#28](https://github.com/nazozero/nazo-state/issues/28).  
Fixed mathematical input: `e4743a0748e783bebbd7746edddb78c878ee7ef4`,
`research/cross-track-audit/sources/MARKED_GRAVER_RECOURSE.md`.  
Date: 2026-11-29. Status: proved statements in the models below; no claim of
worldwide priority. The representative-set argument is elementary matching
theory. Existing dynamic integer-programming algorithms are credited in
[`sources.md`](sources.md).

## 1. What the index is allowed to know

Consider the fixed-template integer model from the parent:

\[
A x_i=b_i,\qquad \sum_i Bx_i=b_0,\qquad l_i\le x_i\le u_i.
\]

The data block dimension is `d`. A request `(j,t)` changes the local RHS at
`j` by `c_t` and the global RHS by `d_t`; all boxes are unchanged during this
request. The number of request templates, `A`, `B`, and their coefficients
are fixed independently of the block count `N`. The old state is feasible,
and a request is admitted precisely when the requested post-fiber is nonempty.

Write `A'=[A,-C]`, `B'=[B,-D]`. The parent proves that a feasible update
exists with one unit marker at `(j,t)` and at most `g=g(A',B')` nonzero
augmented blocks. That proof supplies existence, not a data structure.

A **recipe** specifies a marked-block data displacement `v`, and an ordered
list of `k` nonzero silent displacements `u_1,...,u_k`, with `k<=g-1`, such
that

\[
Av=c_t,\quad Au_r=0,\quad Bv+\sum_{r=1}^k Bu_r=d_t.
\]

Its realization assigns the silent roles injectively to distinct blocks
other than `j`. The marked displacement may be zero: the marker can change
even when the data block does not. Zero silent roles are removed. A complete
finite marked catalogue contains the marked recipes obtained from the
`g`-block augmented Graver basis, after deleting zero blocks and retaining
only vectors with exactly one positive unit marker and every other marker
coordinate zero. All distinct marker placements must be included, or
canonicalized with their distinguished role retained.

**Why this catalogue is finite and complete.** Stabilization bounds support
for every `N`. Delete zero blocks of any marked Graver vector and pad to `g`
blocks. It remains a kernel vector. Any proper conformal kernel subvector
after padding would be zero on padded coordinates, hence would give a proper
conformal subvector before padding, a contradiction. The converse lifting
uses the same argument. Thus a finite fixed matrix supplies a finite catalogue
and a finite coordinate-amplitude bound as well as a support bound. This is
not a practical catalogue-size bound. Computing the catalogue is separate
preprocessing, and a small-`N` search is not a completeness certificate.

Let `H` be the number of recipes and let `U` be the set of their distinct
silent vectors; write `m=|U|`. For a role vector `u`, define

\[
E_u(x)=\{i:l_i\le x_i+u\le u_i\}.
\]

Since `Au=0`, local equalities are automatically preserved. Because every
recipe already has its global sum fixed, the only remaining conditions are
local eligibility and distinct block identities. This factorization is
essential. The index may read the full numeric block and bounds to maintain
`E_u`; it is not allowed an unpriced oracle for key-dependent placement
rules or pairwise compatibility.

## 2. Sharp finite representatives with excluded anchors

**Theorem 1 (candidate truncation).** Let a recipe have `k>=1` roles with
eligibility sets `E_1,...,E_k`, and let `F` be an excluded set with
`|F|<=e`. Choose any subset

\[
R_r\subseteq E_r,\qquad |R_r|=\min(|E_r|,k+e).
\]

There is an injective realization `f(r) in E_r\F` if and only if there is
one using `R_r\F`. The retained candidate union has size at most `k(k+e)`.

**Proof.** Only the forward direction needs proof. Consider any subset `J`
of roles. If some `E_r`, `r in J`, has size at least `k+e`, then its retained
set has at least `k` elements outside `F`, so the union of candidates for `J`
has at least `k>=|J|` elements. Otherwise all eligibility sets in `J` are
retained in full, and their union outside `F` satisfies Hall's inequality
because the original injective realization exists. Hall's theorem gives a
matching saturating all roles. The reverse implication is inclusion. QED.

An equivalent constructive proof repeatedly replaces an assigned block that
is outside its role's retained set. At most `k-1` currently assigned blocks
and `e` excluded blocks can occupy that retained set, so one unused candidate
remains. The replacement preserves every other role assignment. This proof
also explains why it is not enough to retain only one witness per role.

**Sharpness for arbitrary representatives.** Take `k` identical eligibility
sets of size `k+e`. Retain the same `k+e-1` elements for every role, and choose
`e` of those elements as `F`. The original sets have exactly `k` admissible
elements, but the retained sets have only `k-1`. Thus no smaller universal
per-role threshold works under arbitrary truncation. The case `k=1,e=1`
already fails if the sole retained witness is the marked block itself.

For one marked anchor and no other exclusions, `e=1` and `k<=g-1`, so retaining
the first `g` blocks of each eligibility list is sufficient for every recipe.
For `k=0`, simply test the marked block; no matching or representative access
is needed.

Additional excluded blocks are a selection restriction, not an automatic
isolation guarantee. Completeness with such exclusions requires a feasible
target that leaves those protected data blocks unchanged. Its conformal
marked summand also leaves them unchanged, so the same proof then applies.

## 3. A fully charged dynamic finder

Maintain one doubly linked eligibility list for each `u in U`, with at most
one membership per block per vector. Stable block IDs index the membership
nodes; an absent membership is explicitly recorded. Head insertion and known
node removal require constant pointer/index updates. The lists contain every
eligible block, not just the first `g`, because later updates can exhaust the
current prefix. No fixed finite witness cache is assumed to replenish itself.

For request `(j,t)`:

1. Enumerate the fixed recipes of template `t`.
2. Reject a recipe if `x_j+v` violates the marked box.
3. For each silent role, read at most `k+e` list entries and remove excluded
   IDs from its temporary candidate set.
4. Find an injective assignment on the resulting finite bipartite graph.
   Exhaustive assignment is a correct first implementation; a standard
   augmenting-path matcher is another option.
5. Apply the chosen displacements at the operation boundary. Recompute
   membership predicates for every changed block and every `u in U`.

The list is a selection certificate. Its invariant is exactly
`i in list(u) iff l_i<=x_i+u<=u_i`. Updating a block can change only that
block's memberships, so inductive maintenance is local in the number of
changed blocks. Changes to RHS values do not invalidate other lists.

Let `K` be the largest number of silent roles and `e` the maximum exclusions.
One crude but explicit bound for exhaustive assignment is

\[
Q=O\bigl(H[d+K^2(K+e)^2+K^2(K+e)^K]\bigr)
\]

arithmetic/index operations per query, allowing pairwise ID comparisons to
deduplicate candidates and to check each assignment. A matcher can replace the last term
with a polynomial in `K(K+e)`. Initialization takes `O(Nmd)` arithmetic
operations plus catalogue construction. A completed move changing `h`
blocks takes `O(hmd)` membership work, plus the data changes and list-link
updates. The index occupies `O(Nm)` machine words plus catalogue storage.
The parent gives `h<=g`; none of these formulas suppresses `m`, `H`, `g`, or
their possible enormous dependence on the matrices.

The arithmetic statement is independent of `N` after initialization. In a
bit model, addresses cost `ceil(log2(N+1))` bits and comparisons/additions
depend on the bit width of `x,l,u` and catalogue entries. Overflow checks or
multiword arithmetic are required if values do not fit the chosen word. It
is not a constant-bit-cost theorem.

### Alternative: one signature list per block

The full eligibility signature of block `i` is the `m`-bit set
`sigma_i={u in U:i in E_u}`. Maintain one list for each of the at most `2^m`
signatures and one list node per block. This changes index space to
`O(N + 2^m)` address words plus `Nm` signature bits, and a block update still
needs `O(md)` predicate work. To answer a role, inspect signature buckets
containing it and collect the needed representatives. Query work can now
depend exponentially on `m`, while each block has only one list membership.
Neither representation is uniformly superior. A sparse map of nonempty
signatures replaces the fixed bucket directory by an additional lookup cost.

### Dynamic capacity

Adding or removing an already empty, independently addressable block can
insert or delete its memberships in `O(md)` work. This is an algebraic/index
statement; obtaining memory, stable IDs, growing a directory, and free-ID
reuse need their own accounting. Moving a `Vec` of inline records during
growth is not zero-copy merely because the abstract block set grew by one.

Local changes to bounds can also update memberships locally. They do not,
by themselves, prove that the old marked catalogue still contains a legal
move. The parent changed-box counterexample remains valid. A narrow positive
extension is immediate: if **both the old state and a feasible target lie
inside the new box**, conformal interval containment can use that new box,
so the same existence proof holds. A pure relaxation has this property.
If the old state is excluded by the new box, an explicit reduction or a new
proof is necessary. If bounds change at many blocks, maintaining the index
is charged once per affected block even when the eventual data move is small.

## 4. Minimum support is different from minimum native movement

**Theorem 2 (a minimum-support marked element exists).** Under the unchanged
box model, some feasible marked Graver element minimizes the number of
changed **data** blocks over all feasible poststates.

**Proof.** Choose a feasible poststate `y` minimizing that integer count.
Decompose `(y-x,e(j,t))` conformally and take its unique marked element `h`.
It is feasible by the parent proof, and every nonzero data block of `h` is
a nonzero block of `y-x`. Therefore it changes no more data blocks than the
optimum and must itself attain the optimum. QED.

The same argument applies to any movement objective `M_x(delta)` monotone
under conformal reduction: `h` conformal to `delta` implies
`M_x(h)<=M_x(delta)`. Examples are nonnegative weighted coordinate `L1`
movement and nonnegative weighted changed-block counts. For uniform changed
block cost, score every feasible recipe by its number of nonzero data roles
(including its marked role only when `v!=0`) and choose the least score.
Arbitrary representatives preserve feasibility and therefore preserve that
uniform recipe score.

The generic theorem alone does **not** prove minimum transported native
objects or bytes. A count coordinate can stay unchanged while different
exact tokens exchange places. An exact lift must supply the movement cost.

The weighted-lift theorem in [`identity.md`](identity.md) supplies one
positive bridge. Suppose a request deletes prescribed named old tokens and
inserts new ones, does not change surviving tokens' classes, and all placement
permissions depend only on class. Give each surviving old token a fixed
nonnegative relocation weight independent of destination. At block/class
`(i,t)`, let `r[i,t]` be the number of the **named** deleted tokens and let
`F[i,t](a)` be the sum of the `a` cheapest surviving relocation weights in
that block/class. For a count displacement `delta`, exact optimal survivor
movement to that endpoint is

\[
M(delta)=\sum_{i,t}F[i,t]\bigl(\max(-delta[i,t]-r[i,t],0)\bigr).
\]

This cost is conformal-monotone: if `delta[i,t]>=0`, both original and
conformally reduced displacement require zero outgoing survivors there;
if `delta[i,t]<0`, a conformal reduction can only decrease the required
outgoing count. Nonnegative weights make `F` nondecreasing. Therefore some
marked Graver move (or a correctly coupled multi-mark move for a fixed
composite request) attains the globally minimum exact weighted survivor
relocation cost. This is a conditional positive result, not merely a count
support estimate.

More strongly, Theorem 2b there constructs a conformal lift whose moved
surviving-identity set is a subset of the original realization's moved set.
Corollary 2c therefore covers any nondecreasing destination-independent cost
on that identity set, including some correlated setup costs. This preserves
an optimum inside the marked catalogue but need not produce separable role
costs or a cheap evaluator. The additive specialization above is what feeds
the independent per-role candidate finder.

For every silent recipe role `u`, the selection cost at block `i` is then
the locally computable sum `sum_t F[i,t](max(-u[t],0))`. Marked anchors use
their separately known deletion counts and are excluded from silent
assignment. This is precisely the separable assignment interface of
Theorem 3 below. The cost of obtaining the cheapest outgoing tokens is
additional work: unbounded-capacity blocks may need a scan or maintained
local order statistics. The one-cell-per-class prototype avoids that local
selection problem, but its current arbitrary mask-bucket witnesses still
do not implement weighted optimum selection.

Destination-dependent costs, survivor class changes, negative weights, or
per-key allowed destinations require new arguments. A surviving token's
class change can create `E[i,t]>x[i,t]`, breaking the simple conformal
monotonicity calculation. The failure of that calculation alone is not a
proof that every differently constructed weighted algorithm is impossible.

There is, however, a genuine support obstruction for arbitrary pair costs,
proved in `identity.md`. With one class, tokens in blocks `0,...,n-1`, a
hole in block `n`, and unit capacities, shrink block zero to capacity zero.
The unique count endpoint changes only blocks zero and `n`. Assign cost
one to moving a token from `i` to `i+1`, zero to staying, and `n+1` to every
other relocation. The optimal exact-token plan shifts every old token one
block, costing `n` and touching `n+1` blocks. Any plan using a shortcut costs
more. This fixed-one-class example shows that optimizing destination-dependent
exact movement can require unbounded decorated support even when the count
endpoint has support two. The metric and per-token cost assumptions cannot
be omitted from a minimum-movement claim.

## 5. Weighted representatives and a discovery lower boundary

Suppose each silent role `r` assigned to block `i` has an additive cost
`w_r(i)`, with no pairwise or assignment-dependent terms. Instead of arbitrary
representatives, retain the `k+e` cheapest eligible blocks for that role,
breaking ties by stable ID.

**Theorem 3 (cost-preserving truncation).** These retained sets contain a
minimum-cost injective assignment whenever one exists.

**Proof.** Start with any minimum-cost assignment. If role `r` uses an
unretained block, all its `k+e` retained candidates cost no more than that
block. At most `k-1+e` are assigned elsewhere or excluded. Replace the role
by an unused retained candidate. This does not increase total cost and does
not change other assignments. Repeat for every offending role. A finite
minimum-cost assignment remains. QED.

For costs depending only on `(u,i,current local state)`, maintain an ordered
set for each `u`. A balanced comparison tree gives `O(m log(N+1))` ordered
membership work per changed block, plus cost evaluation and numeric
comparisons. Query still sees a parameter-bounded number of candidates.
If cost or eligibility depends on an arbitrary incoming key or anchor, a
single precomputed list need not answer it; the key-dependent search or
number of maintained request categories must be charged.

Arbitrary representatives fail even for `k=1,e=0`: retaining a cost-10
candidate and discarding a cost-1 candidate preserves feasibility and loses
the optimum. Retaining cheapest candidates also fails for nonseparable pair
costs. With two roles, each locally ranked candidate set can discard a pair
that is jointly cheap because the cost is a relation between chosen IDs.

There is an elementary comparison-model boundary. An exact minimum selector
over `N` arbitrary ordered costs, followed by deletion of the selected
element, sorts the costs in `N` operations. Consequently linear preprocessing
and `O(1)` worst-case work for both exact minimum discovery and deletion
cannot all hold in that model: their total would contradict the
`Omega(N log N)` sorting bound. This is a total-work statement; it does not
rule out expensive sorted preprocessing, bounded integer domains, radix
methods, or unweighted feasibility selection. The closely related sorting
reduction in the 2026 convolution-tree paper is credited in `sources.md`.

## 6. Why the metadata cannot be silently omitted

In the no-index oracle model, `N` blocks carry arbitrary eligibility bits,
and one query may inspect a chosen block's bit. To decide whether an eligible
block exists requires `N` probes in the worst case: an all-zero transcript
until the last probe is indistinguishable from a state whose only eligible
block is still unprobed. Even when existence is promised, finding a verified
witness requires linear worst-case probes (or `N-1` plus inference of the
last address if an unprobed inferred witness is allowed).

Thus bounded recourse alone supplies no low-cost discovery algorithm. The
maintained index removes the scan by recording information during
initialization and every relevant update. A stale list is not a certificate.
For example, after the sole eligible block changes state, returning its old
ID produces an infeasible move. A cache holding only `g` IDs without complete
membership maintenance can also require a global search when all its IDs
become ineligible although other witnesses remain.

## 7. Exact identity, geometry, and publication boundaries

The candidate lemma uses distinct **block identities**. It does not replace
distinct keys by types. To apply it to a native layout, a separate exact lift
must show that every returned integer recipe can transport the actual
opaque tokens, preserve their keys and native payload identity, and implement
the named logical request. Any stable token arena, key-to-token directory,
slot permutation, backpointer, free list, or retained native borrow belongs
to the full state and cost ledger.

If a key is restricted to a request-dependent pair of slots, or if two
chosen blocks must be adjacent, compatibility no longer factors as
`i in E_u` plus distinctness. The representative theorem does not preserve
such relations. Likewise, touching `g` blocks need not touch geometrically
nearby blocks; the index can return arbitrary addresses. This is bounded
support, not bounded physical radius, cache-line count, or NUMA distance.

All results are sequential operation-boundary claims. A reader observing a
half-updated list and half-applied layout can get a false witness. Atomic
publication, concurrent writers, reclamation, panic staging, precise TTL,
and durable synchronization require separately proved protocols. The list
index introduces shared metadata even if its maintenance touches only a
bounded number of records.

## 8. Realizable signatures for the concrete typed-cell model

For the prototype's fixed `q` types, a block has occupancy set
`S subseteq [q]`, exact total capacity `c` with `|S|<=c<=q`, and a derived
vacancy flag `v=[|S|<c]`. A residual exchange `a->b` is locally available
exactly when `a notin S` and `b in S`. A terminal insertion of type `a` is
available exactly when `a notin S` and `v=1`.

Thus the pair `(S,v)` determines all current local discovery predicates.
One list per such pair uses at most `2^(q+1)` bucket heads and two link fields
per block, in addition to the actual occupancy and capacity. The prototype
computes the bucket ID from that mask and capacity rather than storing it
as an additional field.
Relinking a changed block is constant pointer/index work after computing
its new mask and flag. No full-key or payload scan is needed to maintain
these predicate buckets. A full key lookup for a named logical operation
is a separate cost.

To find one edge witness while excluding a named block `j`, inspect the
eligible mask buckets and read their first two IDs. If a bucket contains a
non-`j` witness, one of those two is a witness. The same rule applies to a
terminal query. Building/revealing a `q`-type residual graph by scanning the
bucket directory has a crude `O(q^2 2^q)` bound independent of `N`; the
choice to use this bound pays an exponential factor in the fixed type count.

An alternative keeps a list for every ordered type-pair predicate. It uses
up to `O(Nq^2)` memberships but avoids scanning mask buckets for each edge.
When a single type bit `s` is filled, only edges leaving `s` toward occupied
types and edges entering `s` from empty types change. This is `O(q)` list
changes, not `O(q^2)`. Emptying `s` reverses them. A type swap is two such
changes; its actual implementation can combine them. Terminal indexes also
depend on the vacancy flag: crossing full/nonfull can change `O(q)` terminal
memberships. These are precise metadata/discovery tradeoffs, not evidence
that an extra index is free.

### How much of this local signature is necessary?

For a nonempty proper mask `S`, its exchange relation is
`([q]\\S) x S`. This relation uniquely recovers `S`: project its ordered
pairs onto their second component. For each such mask the two vacancy flags
give different terminal sets. An empty mask with vacancy has every type as
a terminal. A full mask and an empty zero-capacity block have neither an
exchange nor a terminal and are indistinguishable for these **current,
unanchored** witness predicates.

Consequently there are exactly `2^(q+1)-2` distinct current-predicate
signatures for `q>=1`. Any local classifier whose signature alone answers
all these predicates must distinguish that many cases. This is a local
summary statement, not a lower bound on all possible global indexes,
physical encodings, machine words, or native identity storage. The simple
`2^(q+1)` bucket directory deliberately does not exploit the two empty
predicate states' equivalence.

The signature is **not** a sufficient closed state for future updates.
For `q=3`, occupancy `{a}` with capacity two and occupancy `{a}` with
capacity three both have the same mask and vacancy flag. After inserting
`b`, the first block is full and the second is not. Exact capacity or slack
must therefore remain in the underlying state. Recomputing the bucket key
from that state is legitimate; trying to update only the compressed key is
not. This is a finite countercontrol against silently confusing current
predicate equivalence with update congruence.

There is an exact finite strengthening. Let local geometry states be all
valid `(S,c)`, `S subseteq [q]`, `|S|<=c<=q`. Allow partial operations
`insert(a)` when `a notin S` and `|S|<c`, and `delete(a)` when `a in S`,
leaving capacity fixed. A self-contained state quotient that preserves
operation availability and evolves correctly under every common legal
operation sequence must distinguish **every** `(S,c)`.

To prove this, different masks are distinguished by availability of deleting
a type in their symmetric difference. For the same mask with `c1<c2`,
insert `c1-|S|` distinct missing types. The common sequence is legal in both
states. One further missing-type insertion is legal only at capacity `c2`.
Thus no two states can be identified. Conversely storing `(S,c)` plainly
suffices. The exact number of such geometry states is

\[
\sum_{S\subseteq[q]}(q-|S|+1)
=(q+1)2^q-q2^{q-1}=(q+2)2^{q-1}.
\]

This uses the standard future-distinguishability argument for a state
quotient. It separates a compact **current query** classifier from the
larger **update-compatible** local geometry. It does not require the index
bucket ID to store all geometry itself: retaining exact capacity elsewhere
in the same charged physical block is precisely the proposed solution.

### Vacancy dominates an exchange in insertion-only search

Suppose a search is inserting a carried type `a`, and a proposed exchange
witness block lacks `a` but has spare total capacity. That block can accept
`a` directly. Exchanging out another token and continuing would use strictly
more old-token relocations than stopping. Therefore a shortest insertion
path uses only full blocks as its nonterminal exchange witnesses. It is
sound to inspect terminal candidates at each reached type before expanding
exchange edges, and then query exchange buckets only with `v=0`.

This also helps prove witness distinctness. If a final terminal block were
an earlier exchange witness, its original vacancy and the missing type at
that earlier occurrence would have permitted earlier termination. Ordinary
repeated exchange witnesses can be removed by their direct earlier-empty
to later-occupied shortcut. These arguments concern the original state
used to plan one sequential insertion. They do not justify reuse of stale
paths under concurrent mutation, and they do not automatically apply to a
shrink or a named replacement protocol.

### A retained physical-placement scope control

The grow-and-insert model increases capacity at block `j` but does not pin
the fresh token to `j`. In the two-type example, `j` contains old `A1` and
another block contains `B1`. Grow `j` and insert fresh `A2`. Move `B1` to
`j` and put `A2` in the other block: one old token relocates and `A1` stays.

If the external request additionally requires fresh `A2` physically at `j`,
that same count-level endpoint requires moving `A1` to the other block and
`B1` to `j`: two old tokens relocate. The global logical map is identical
in both variants, but the stronger address constraint changes the native
movement optimum. This is not a bug in the unpinned model. It shows why
native movement cannot be inferred from aggregate count support without
declaring which physical placements the API promises.

## 9. What this contributes to the present research

The fixed parent stopped at existence plus an explicitly permitted full
scan or `N^g` enumeration. This note gives a charged transition from that
existence statement to a maintained finder, a sharp exclusion threshold,
and a distinction between uniform support optimality and exact native-byte
optimality. It also records where request-dependent identity and dynamic
bounds break the reduction.

The ingredients are classical Graver stabilization and elementary matching
representatives. Dynamic Graver-related data structures already exist.
This is a new derivation and interface inside this repository, not evidence
of a globally new algorithm. It becomes a storage result only when an exact
layout lift and its maintained indexes instantiate all hypotheses.
