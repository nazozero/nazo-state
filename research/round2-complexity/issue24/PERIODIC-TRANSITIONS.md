# Exact migration of periodic aggregates and partition summaries

Date: 2026-11-29, Asia/Shanghai. Issue #24 / #19. This is a post-C15
mathematical continuation from the verified source freeze
`544862f8652e6e9621567d6999e9c80831fbe036`. It does not modify that checkpoint's
checkers or repeat any historical experiment. The results below are
self-contained exact deductions; independent review and any later finite
corroboration are recorded separately. No fieldwide novelty or engine
performance claim is made.

## 1. The specific migration question

The periodic-core construction chooses a divisor d of a cyclic half-length q
and the characteristic-two polynomial

`G_d = sum_(j=0)^(q/d-1) z^(j d)`.

For fixed coefficients alpha,beta, it uses the d aggregates of the current
high halves

`c_i^(d) = sum_(j mod d=i) (beta*x1_j + alpha*y1_j)`.

The desired new core period e also divides q. Both factors and all these
aggregates refer to the same **current** state; no event log is available or
needed. If alpha and beta are unchanged, how much of the raw high arrays
must be read to construct every `c_r^(e)` from the old d aggregates?

This is an auxiliary-summary migration question. It does not include changing
the sparse defect representation, choosing a profitable new template,
publishing it to concurrent readers or preserving live old observers. Those
costs are treated explicitly in Section 7.

Discard an inactive factor whose coefficient is zero from this particular
aggregate problem. Let v be the number of active factors, either one or two;
if v=0 all aggregate values are zero and require no raw reads. Write their
nonzero coefficients as `lambda_f`, and their raw vectors as `a_(f,j)`.
For v>0, the source has `v*q` scalar cells. A read returns one original factor
coordinate, not the already combined value `beta*x1_j+alpha*y1_j`.
That difference matters when v=2.

Old aggregates are supplied without charge in the raw-read theorem. Arithmetic,
matrix/plan construction and output writes are also excluded from that one
metric. Sections 5–7 give their constructive accounting. The lower bound
allows deterministic adaptive probing and nonlinear exact computation, with
no additional value-dependent source. All raw values are arbitrary.

The proof uses only linear observations and works over any field, although
the periodic-core application itself uses characteristic two.

## 2. A general exact rule when old summaries are partition sums

The periodic formula is a special case of a broader tractable planner.
Let a finite set Omega of n raw coordinates be partitioned into nonempty
blocks `P_1,...,P_d`. Every raw coordinate j has a fixed nonzero coefficient
`lambda_j`. The retained old summary is

`c_i = sum_(j in P_i) lambda_j * a_j`.

The new desired observations are an arbitrary fixed linear vector `D a`.
Write `D[:,j]` for its column at j. Each coordinate has a fixed nonnegative
read cost `w_j`, independent of its value. Define its normalized target column

`rho_j = D[:,j] / lambda_j`.

For each old block and each distinct normalized column rho, define the class
weight

`W_(i,rho) = sum_{j in P_i : rho_j=rho} w_j`.

**Theorem 1 (exact partition-source migration cost).** The optimal worst-case
raw-read cost to determine all of `Da` is

`tau_w = sum_(j in Omega) w_j - sum_(i=1)^d max_rho W_(i,rho)`.          (1)

An optimal plan leaves unread a maximum-weight normalized-column class in
each old block and reads every other coordinate. This is an exact optimizer
for the stated structure; it does not invoke a generic coset-leader solver.

**Necessity.** Follow any exact algorithm on the zero input and let U be its
unread coordinates. If two unread coordinates j,k in one block have unequal
normalized columns, perturb them by

`a_j=1/lambda_j`, `a_k=-1/lambda_k`.

Every old summary stays zero, and every probed coordinate stays zero. The
entire adaptive execution is therefore unchanged. But the target changes
by `rho_j-rho_k`, which is nonzero. This contradicts exactness. Hence every
old block's unread coordinates lie within one normalized-column class.
Their total saved cost is at most the sum of the class maxima in (1).
This proof works in characteristic two as well: subtraction is addition,
and unequal normalized columns still have nonzero difference.

**Sufficiency and a constructive decoder.** Choose a maximizing class rho_i
for each old block. After reading its other coordinates, the weighted sum
of the unread class is

`r_i = c_i - sum_{j in P_i and read} lambda_j*a_j`.

Its contribution to the target is exactly `rho_i*r_i`. Add all explicitly
read target contributions and all these reconstructed class contributions.
This returns `Da` exactly and attains (1). Empty or zero-cost classes cause
no problem; a deterministic tie choice fixes the plan independently of data.

The theorem supplies both an optimum and a small certificate: the selected
classes, their equality comparisons, the per-block class weights and the
maximum checks. For explicit finite-field columns, grouping equal columns
and comparing the weights is polynomial work. Reading and comparing those
columns is preprocessing, not free online access. A simpler exhaustive
pairwise comparison of columns also gives a polynomial planner without
requiring a randomized fingerprint or a unit-cost hash oracle.

This refines the general systematic-read theorem in
[`BOUNDARIES-AND-PRIOR-ART.md`](https://github.com/nazozero/nazo-state/blob/544862f8652e6e9621567d6999e9c80831fbe036/research/round2-complexity/issue24/BOUNDARIES-AND-PRIOR-ART.md).
That general problem can encode minimum-weight coset search. Here the old
summary rows have disjoint supports, so the kernel constraints separate by
block and make the optimum explicit. The proof is an elementary structural
specialization, not a claim that coding-theoretic planning in general became
easy.

## 3. Two partitions: component rank versus overlap traffic

Now let the target be weighted sums over another nonempty partition
`Q_1,...,Q_e` of the same raw coordinates, with the **same** coefficients
`lambda_j`:

`b_r = sum_(j in Q_r) lambda_j*a_j`.

The normalized column is just the coordinate vector of its target block.
Thus Theorem 1 becomes

`tau_w = sum_j w_j - sum_i max_r sum_{j in P_i intersect Q_r} w_j`.       (2)

Build the bipartite overlap graph with one node for each old block, one for
each new block, and an edge when their intersection is nonempty. Let gamma
be its number of connected components.

**Theorem 2 (information deficit for partition migration).** The number of
new independent field observations beyond the old summaries is

`delta = e-gamma`.                                                       (3)

**Proof.** Multiplying each raw coordinate by its nonzero lambda is an
invertible diagonal coordinate change. It does not change dimensions. An
element of the old row space is constant on each P block; an element of the
new row space is constant on each Q block. Belonging to both forces the two
constants to agree across every overlap edge. Therefore their common space
has one freely chosen constant per connected component, of dimension gamma.
Each partition's disjoint nonempty rows are independent. Hence
`dim(row old + row new)-dim(row old)=e-gamma`.

This proof never divides by a block size and remains valid when the field
characteristic divides one of those sizes. The analogous statement over a
finite field F_s gives exactly `s^delta` new target possibilities on each
old-summary fiber. It is an information count, while (2) is a probe count.

A local overlap rule also explains when zero new reads are possible. Every
old block must lie inside one target block; equivalently the new partition
is a coarsening of the old one. In that case gamma=e, both delta and tau
are zero, and new sums are combinations of old sums. In general, a small
number of target directions can cross large old blocks, requiring many
source probes even when their information dimension is small.

## 4. Exact periodic specialization

Return to d|q, e|q and v active factors. Let

`g=gcd(d,e)`, `ell=lcm(d,e)=d*e/g`.

An old residue i and a new residue r intersect iff `i=r mod g`. In that
case their intersection contains `q/ell` coordinate positions per active
factor, hence `v*q/ell` raw cells. This follows from the Chinese remainder
description of solutions modulo ell and the fact that ell divides q.
The overlap graph has g connected components, each a complete bipartite
graph between the compatible residue classes.

**Theorem 3 (periodic information/read separation).** For unit-cost reads,
fixed nonzero factor coefficients and no extra combined-value copy,

`delta = e-g`,

`tau = v*q - d*(v*q/ell) = v*q*(1-g/e)`.                                (4)

The minimum is attained by a fixed plan; allowing adaptive read addresses
or nonlinear exact reconstruction cannot improve it.

**Proof.** Equation (3) gives delta. Every old block has target-overlap
classes of the same size `v*q/ell`, so (2) gives tau. Equivalently, any
old block's unread coordinates must all fall in one new block: otherwise
the two-coordinate kernel perturbation in Theorem 1 changes separate
new sums without changing any old sum. Keeping one entire overlap class
per old block is both necessary at this saved-volume bound and sufficient.

Examples and limiting cases:

| Parameters | New information delta | Optimal raw reads tau |
| --- | --- | --- |
| e=d | 0 | 0 |
| e divides d | 0 | 0 |
| d=1, e=2, q even | 1 | v*q/2 |
| q=30, d=6, e=10 | 8 | 24*v |
| e=q | q-d | v*(q-d) |

The d=1,e=2 family gives an unbounded parameterized separation between one
new field value and the raw work needed to learn it. The formula also makes
clear that a stored combined array of length q would change the access
model: with one combined-cell probe its v multiplier would disappear, but
that array's storage and ordinary update maintenance would have to be paid.

## 5. An optimal online construction without searching residue assignments

For this uniform periodic case a particularly simple plan attains (4).
Compute the target aggregates with residue labels

`r=g,g+1,...,e-1`

directly from their raw coordinates. There are e-g of these new bins, each
containing `v*q/e` source cells. Read each such source cell once. Leave all
positions with new residue in `[0,g)` unread.

For each `a=0,...,g-1`, use

`b_a = sum_{i mod g=a} c_i^(d) - sum_{r mod g=a, r>=g} b_r`.              (5)

Both sums on the right describe the complete residue-a class modulo g;
subtracting the already computed target bins leaves exactly b_a. This is
the explicit constructive decoder promised by the lower bound. It needs
no factorization search, matching algorithm or state-dependent planner.

The loops can enumerate the actual read positions as `j=r+t*e`, for
`r>=g` and `0<=t<q/e`, avoiding an unnecessary scan of positions left
unread. With explicit field coefficients and public d,e,q, the ledger is:

| Cost | Bound for this plan |
| --- | --- |
| New raw cells read | Exactly `v*q*(1-g/e)` |
| Old aggregate values read | At most d; this simple plan uses all d when building a changed representation |
| Target scalar outputs | e values, whose storage and writes are charged separately |
| Field arithmetic | `O(d+e+tau)`, including active-factor scaling and additions |
| Planning | gcd/divisor checks and index-loop construction; no value-dependent search |
| Extra temporary value space | e target values plus at most g accumulation values; accumulations can reuse output slots |
| History-dependent work | None |

If e=d the old array can be reused without migration. If e divides d,
equation (5) computes every new bin from old summaries with no raw reads.
For other changes, installing e materialized outputs and retiring the old
d-array remains real work. Formula (4) counts only new raw traffic, not all
these actions.

For nonuniform raw read costs, use (2) to choose a maximum saved-cost overlap
for each old bin. Those choices need not coincide with the simple `[0,g)`
choice. Compute leftover old-block sums and route them to their selected
new bins, as in Theorem 1. Arbitrary per-coordinate costs require inspecting
their descriptions during planning; their discovery is not free.

## 6. What if the factor coefficients change too?

The clean factor v in (4) assumes the same fixed alpha,beta before and after
the period change. Theorem 1 identifies the more general rule. On an old
active coordinate, normalize the new target column by its old coefficient.
Two unread coordinates in an old bin may be retained together only if these
normalized target columns are identical.

For example, with two old active factors and unchanged new weights, their
normalized columns at a shared new residue coincide, so both factors can be
left unread in that overlap. If their new/old coefficient ratios differ and
both target weights are nonzero, those columns belong to different classes;
the same saved-cell count no longer applies. If an old inactive factor
becomes observable, each of its coordinates has no old-summary constraint
and must be read whenever its new target column is nonzero. A unit-vector
perturbation proves that necessity.

This prevents a period-change theorem from silently being reused for an
arbitrary change of both period and factor mixture. It also gives a constructive
extension: partition old active coordinates by exact normalized column and
apply (1), adding the forced reads from previously unconstrained coordinates.
No conjectured generic sparse basis conversion is needed for this restricted
class.

## 7. Scope: aggregates are only one part of a template transition

The result does not establish a cheap full transition from the G_d template
to G_e. Keeping the same logical differences requires

`dx_new = dx_old + alpha*(G_d-G_e)`,
`dy_new = dy_old + beta*(G_d-G_e)`.

In characteristic two, even a zero old defect can become nonzero on

`q/d + q/e - 2q/lcm(d,e)`

positions for each nonzero background coefficient. This is the size of the
symmetric difference of the two monomial-support sets. Equal support locations
cancel; all other locations remain. The mathematical support count does not
say that every possible representation must materialize each position, but a
sparse map that explicitly records them pays that cost. Template selection,
defect normalization and their possible effect on future query costs remain
separate questions.

The same applies to additional retained summaries. Keeping both period
representations, an already combined raw array, a source-specific cache or
live historical versions changes the available observation matrix and may
reduce migration reads. Their maintenance, storage and lifetime then count.
The theorem concerns exactly the one supplied old partition summary plus
the declared raw source, not a lower bound against those richer designs.

An algorithm can also choose not to construct all e aggregates immediately
and answer requested coefficients lazily from the raw state. It then has a
different materialization obligation and cost distribution. This is the same
distinction exposed by the C15 zero-to-q residual-rank jump: rank change does
not force every algorithm to install a new minimum-dimensional state eagerly.

## 8. Evidence, attribution and next discriminators

The overlap-component rank proof, two-coordinate indistinguishability
argument and constructive completion above are exact for arbitrary parameter
sizes. No solver or finite experiment is a premise. The general systematic
linear-data-structure and coding connection is credited in the C15 bounds
report, including the original
[ITCS 2020 paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol151-itcs2020/LIPIcs.ITCS.2020.35/LIPIcs.ITCS.2020.35.pdf).
The present result is a precisely scoped structural specialization and
generalization for this dynamic representation; a literature search has not
certified that the partition characterization is new to the field.

The useful new discriminator is concrete: old partition structure converts
an otherwise difficult sparse-rescue planning problem into equal-column
grouping, and periodicity reduces it further to explicit gcd and loop formulas.
It simultaneously states how much information is missing, how much raw input
must be read, and how to attain that read bound. These quantities are not
interchangeable.

Next tasks:

1. Independently review Theorems 1–3 and (5), including nonbinary fields,
   unequal old/new partition sizes and nonproportional factor coefficients.
2. If a finite checker is added, freeze it in a new checkpoint. Compare direct
   indistinguishability with the overlap formula on small partitions; do not
   rerun C15 or the historical 228-case matrix merely to obtain another test.
3. Seek a template-switch invariant that controls both aggregate rescue and
   sparse defect migration. Equation (4) alone is not that invariant.
4. Explore incremental retention of shared partition information without a
   history-growing chain of pending transforms, and charge the update fanout
   of every retained aggregate.

The research remains active. This theorem package is a checkpoint and a
constructive next step, not a completed dynamic state engine.
