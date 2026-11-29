# A periodic quotient with sparse current defects

Date: 2026-11-29, Asia/Shanghai. Continuation of Issue #24 / #19 after the
square-zero construction; the mathematical parent is C13
`2b4febf6b64767eca4e4682d3c9323e07433247f`. This second construction is kept
separate from the first executable source freeze. No old benchmark is rerun.

**Status:** self-contained construction and proof, awaiting its own source
freeze, independent review and bounded correctness checks. No hardware
performance or fieldwide originality claim is made. Periodic polynomial
identities and linear aggregation are prior art. The new work within this
investigation is an exact online representation that combines the smallest
periodic residual with arbitrary current defects, while preserving all raw
values and ordinary updates.

## 1. Why extend the zero-background construction?

The first construction stores dense high halves and sparse low/high
differences. Its coefficient-query cost depends on the number of nonzero
differences. Dense but highly repetitive differences may still force a
large scan, even though their observable update effect has a much smaller
quotient. A zero background is one particular representation choice.

Here we use one fixed periodic background, store only current deviations
from it, and maintain a small exactly sufficient aggregate for the
background contribution. A generic point mutation changes one deviation
entry; it never forces a gcd computation or a change of basis. The price is
an additional d maintained aggregate values and, on some updates, one extra
aggregate write. That trade is explicit rather than hidden in an uncharged
reconstruction step.

The representation answers every raw point and every coefficient of the
length-2q cyclic product. It supports arbitrary point changes on either
factor. Its fast regime is a class of current states, not a restriction on
the update API and not a promise that the state stays sparse forever.

## 2. Fixed background and exact representation

Let F be a field of characteristic two. Choose integers q>=1 and d>=1 with
d dividing q, and fixed scalars alpha,beta in F. They are supplied parameters,
not coefficients inferred for free at runtime. Write

    m=q/d,
    G(z)=1+z^d+z^(2d)+...+z^((m-1)d),
    f(z)=z^q-1,
    epsilon=1+z^q.

As before, split the raw factors into halves:

    x=x0+z^q x1,  y=y0+z^q y1,
    sx=x0+x1,     sy=y0+y1.

All half polynomials have degree less than q. Define the *current* defects

    dx=sx+alpha G,       dy=sy+beta G.                   (1)

Addition is subtraction in characteristic two. Their support sizes are Dx
and Dy. No assumption is made that they are small; small current support
is the regime in which the algorithm's bounds are useful.

Store:

* x1 and y1 as q field values each;
* the nonzero coefficients of dx and dy in sparse maps;
* d field values for

      c=(beta x1+alpha y1) mod (z^d-1);                (2)

* alpha,beta and the index parameters.

The raw state remains exactly recoverable. For 0<=i<q,

    x_i=x1_i + alpha [d divides i] + dx_i,
    x_(i+q)=x1_i,                                     (3)

and similarly y_i=y1_i+beta[d divides i]+dy_i. Missing sparse entries mean
zero. Thus arbitrary native **scalar** point observations remain available;
the d-coordinate aggregate does not replace or erase the high halves.
By `FUTURE-OBSERVABILITY.md`, Theorem 7, arbitrary future point updates and
product queries can reveal those factors even without explicit raw queries.

For fixed parameters, (1) is an invertible coordinate split. The extra c is
derived current metadata maintained to make product queries local. No event
history or obsolete support pattern is part of the representation. This
does not assert that a search tree's physical node layout is history
independent.

## 3. One minimum-dimensional residual with local updates and queries

The elementary identity

    G(z)(z^d-1)=z^q-1                                  (4)

implies, in F[z]/(f),

    G v = G (v mod (z^d-1)).                           (5)

The polynomial G c has degree less than q and consists of m copies of c.
Multiplication by epsilon repeats those copies into both halves. Therefore
every coefficient of epsilon G c is just c_(k mod d).

**Theorem 1 (periodic residual factorization).** If alpha,beta are not both
zero, the map

    (x1,y1) -> G(beta x1+alpha y1) mod f

has rank exactly d. A factorization through c in (2) has one nonzero per
nonzero input column and one nonzero per output row. A point change in x1
or y1 changes at most one c-coordinate, and a coefficient query of the
residual reads one c-coordinate.

**Proof.** Reduction modulo z^d-1 sends z^i to z^(i mod d), so each input
column affects one coordinate, scaled by beta for x1 and alpha for y1.
Since at least one of alpha,beta is invertible in F, every vector c in
F^d is attained. Multiplication by G maps a degree-<d polynomial to its
repeated coefficient vector and is injective. Thus the image has dimension
d, the c-state is sufficient, and no proper linear quotient can retain all
these residual observations. Over a finite field with Q elements, Q^d
different residuals give a d log2 Q bit lower bound for a deterministic
exact source-free residual encoder, counting value-dependent metadata.
The stated sparsity follows directly from the folding and repetition maps.

When alpha=beta=0 the background residual has rank zero. The prototype
still retains its allocated d-entry c array, which stays zero; selecting
the original zero-background component instead is a possible explicit
space choice. No claim of minimum allocated space covers that degenerate
implementation case.

This gives a simultaneous result for the background subsystem: its
minimum representation dimension is d, its update fanout is at most one,
and its coefficient query support is one. It is not a statement that the
full raw data has only d dimensions. The sparse defects and complete raw
values stay represented and charged.

## 4. Full coefficient formula, with all ordinary carries retained

Work in A=F[z]/(z^(2q)-1), where epsilon^2=0. The earlier identity is

    h=sx sy+epsilon[(x1 sy+sx y1) mod f].               (6)

Substituting (1), the ordinary base product is

    B=alpha beta G^2 + alpha G dy + beta G dx + dx dy,  (7)

while the cyclic cross term is

    r=G c + (x1 dy+dx y1) mod f.                      (8)

Products in (7) are ordinary polynomial products. They are **not** folded
modulo f; their upper coefficients are genuine carries into the high half.
Only the cross term in (8) is folded.

For integer t define

    g(t) = 1 if 0<=t<=q-d and d divides t, else 0,
    g2(t)= 1 if 0<=t<=2(q-d) and 2d divides t, else 0.

In characteristic two G^2 is the sum of the z^(2jd), because every cross
term appears twice. Hence g and g2 are exactly the coefficients of G and
G^2; each can be evaluated by a range test and a remainder test. Set i=k
mod q. For every 0<=k<2q,

    h_k = c_(k mod d) + alpha beta g2(k)
        + alpha sum_(j in supp(dy)) dy_j g(k-j)
        + beta  sum_(j in supp(dx)) dx_j g(k-j)
        + (dx dy)_k
        + sum_(j in supp(dy)) dy_j x1_((i-j) mod q)
        + sum_(j in supp(dx)) dx_j y1_((i-j) mod q).     (9)

**Proof.** Equation (7) gives the four ordinary contributions; (4)-(5)
turn the periodic part of (8) into G c. The remaining two cross terms have
the standard cyclic coefficient expansion. Multiplication by epsilon
copies each cross coefficient into both halves, while epsilon G c has
coefficient c_(k mod d). Adding these terms proves (9) for every raw
state, including dense defects and ordinary updates outside compatibility.

### 4.1 An explicit carry discriminator

Take q=4,d=2,alpha=1,beta=0, dx=0, dy=z^3, and x1=y1=0. Then
G=1+z^2 and the true product is G z^3=z^3+z^5. In particular h_1=0
and h_5=1. Folding G dy modulo z^4-1 would incorrectly create a low
coefficient at 1. The range check in g(k-j) is necessary.

Even with no defects the square must be ordinary: q=3,d=1 and alpha=beta=1
give G^2=1+z^2+z^4. Its six product coefficients alternate between one
and zero. Replacing it by a folded base and repeating would not preserve
these observations.

## 5. Every ordinary update stays local

For arbitrary deltas u0,u1 applied to the low/high pair i,i+q of x, use

    x1_i       <- x1_i + u1,
    dx_i       <- dx_i + u0+u1,
    c_(i mod d)<- c_(i mod d) + beta u1.                (10)

For y replace dx,x1,beta by dy,y1,alpha.

**Theorem 2 (online invariant).** Equations (1)-(3) and (2) remain exact
under every finite sequence of these updates, hence every observation in
(9) remains exact. A paired update touches at most two dense scalar
locations and one sparse-map entry. For equal paired deltas u0=u1, the
defect map is untouched. Zero sparse entries are deleted immediately.

**Proof.** The first two assignments are the invertible low/high coordinate
change: the high half changes by u1 and its low/high sum changes by u0+u1.
The background is fixed, so the defect has the same change. The definition
of c is linear in the high halves, and a monomial at i folds to the single
coordinate i mod d. Thus its exact change is beta u1. The y proof is the
same. Induction establishes all invariants and the query formula after an
unbounded history. Removing zero entries changes only their representation,
not their value.

The three-location bound refers to logical scalar/entry locations, not
three machine stores. A BTreeMap insertion, removal or lookup performs its
normal tree-node work and may allocate or deallocate. Inputs supplied as an
ordinary list must be parsed and applied; there is no free membership
oracle. Sequential correctness is proved here. A multi-update transaction
must still use a correct publication protocol if intermediate states are
not observable under its contract.

## 6. Complete cost ledger for the simple implementation

The Rust witness uses BTreeMap for defects, moved Vec high arrays, and a
d-entry Vec for c. Query loops fuse the two uses of each defect coefficient:
one visit contributes both the cyclic high-value term and, when its range
predicate holds, the ordinary background/defect term. The ordinary dx dy
coefficient visits the smaller support and searches the other map.

| Operation or resource | Charged cost |
| --- | --- |
| Stored scalar values | 2q+d+Dx+Dy+2; the final two are alpha,beta |
| Other space | map keys, tree nodes, allocation slack, q,d and vector/map metadata |
| Initialization | 4q raw scalar reads, fusing defect and c construction; map construction is O(q log(q+1)) in the simple implementation, plus O(q+d) arithmetic/index work |
| One high raw query | one dense value read |
| One low raw query | one dense value read, one defect lookup and one constant-cost periodic-background test |
| Equal paired update | at most one high-value RMW and one aggregate RMW; no defect-map operation |
| Arbitrary paired or point update | at most two dense RMWs and one map-entry change, with O(log(D+1)) tree work |
| One full product coefficient | one aggregate read, Dx+Dy high-value reads, and Dx+Dy+min(Dx,Dy) support visits |
| Extra sparse lookups in that query | at most min(Dx,Dy) |
| Background predicates | Dx+Dy+1 |
| Field multiplications in that query | at most 2(Dx+Dy)+min(Dx,Dy)+1 |
| Mathematical deferred cleanup | none; actual map/array destruction and allocator release remain |

The constants alpha,beta and index parameters require their ordinary
constant-cost accesses; the table does not count them as raw data probes.
“Field multiplication” is a model operation. Its bit or machine cost must
be stated for an implementation. The resulting deterministic query time is

    O(1+Dx+Dy+min(Dx,Dy) log(max(Dx,Dy)+1)),             (11)

with boundary cases interpreted using constant one. No term depends on m,
the number of background repetitions, or the length of the update history.
For d=1, alpha=beta=1 and Dx=Dy=0, the original low/high differences are
dense all-one vectors, yet a coefficient query reads only one maintained
aggregate. Both high halves can be arbitrary dense vectors.

When Dx and Dy become q, all semantics still hold, but scans and map
overhead can exceed the direct coefficient dot product. The additional d
aggregate values and writes also make this a different trade from the
zero-background representation. It is not a uniform performance win.

## 7. Rust witness and evidence plan

The source is first staged at `staging/periodic.rs`, then moved into
`prototype/src/periodic.rs` in its own published source freeze. It uses
safe Rust 1.100.0, Edition 2024. Low input halves are borrowed during
initialization; high arrays are moved into the representation. Queries
borrow current values and construct only a single scalar answer. No
payload cloning, event buffer or unsafe block is used.

Rust u64 XOR and AND implement 64 independent GF(2) lanes. Alpha and beta
are per-lane coefficients, not elements of GF(2^64). On a lane where they
are not both zero, the background residual rank is d; on a lane where
both are zero it is zero. The field-rank theorem is applied lane by lane,
never by treating arbitrary u64 AND multiplication as field multiplication.

Before execution, publish the source and exact commands. The new checks
must compare against the direct raw-array cyclic-convolution formula,
including:

1. All binary raw states for q=1,2,3, all divisors d, all binary alpha,beta,
   and every single-coordinate binary update on both factors.
2. Deterministic 64-lane histories with equal paired deltas, unequal paired
   deltas and ordinary low/high point changes, for non-power-of-two as well
   as power-of-two q and nontrivial divisors.
3. Dense periodic backgrounds with zero defects, followed by creation and
   exact cancellation of isolated defects. Check that query work follows
   current defect support and that the aggregate equals direct recomputation.
4. Both carry discriminators above, including the upper-half term from
   G dy. Check the access-count formulas separately from output equality.

These are bounded correctness and exact operation-count checks. They are
not a hardware benchmark or a rerun of the historical 228-case screen.
No dynamic native-key allocation, TTL, concurrent publication, object
destruction protocol or synchronous durability is implemented by this
scalar witness.

## 8. What has been resolved and what remains open

This family provides an explicit answer to one open discriminator: a
minimum-dimensional residual can have one-coordinate updates and
one-coordinate observation support, while arbitrary ordinary changes are
handled by exact current defects. The representation uses fixed parameters
and pays for their derived aggregate. It does not depend on online rank
search or on an assumption that every update is compatible.

Changing d, alpha or beta is not an available constant-cost operation.
It can change both c and every defect coefficient; a transition must
reconstruct and charge the new state. Useful next questions include a
local change of periodic background, several backgrounds with bounded
interaction, and lower bounds for converting between their sparse
representations. A small change of abstract rank does not settle those
costs.

The algebraic mechanism is related to classical cyclic-code ideals and
the quotient by a divisor of z^q-1, as attributed in
`SQUARE-ZERO-CONVOLUTION.md`. Folding by a periodic pattern and sparse
correction are familiar tools individually. Their use here must be
compared with dynamic compressed convolution and periodic-string data
structures before attaching a substantive originality claim. The
parameterized theorem and full general-update invariant are retained
regardless of that eventual attribution or hardware outcome.
