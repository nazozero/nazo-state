# Active periodic coefficients and the exact future quotient

Date: 2026-11-29, Asia/Shanghai. Issue #24 / #19, continuing the periodic
quotient and exact partition-migration results. This is a new mathematical
continuation, separate from the C17 executable source freeze. No existing
Rust module or checker is changed and no experiment is run for this document.

**Status:** self-contained parameterized construction and proofs, awaiting
independent review. The mechanism is a specialization of future-observation
closure, with an explicit local dynamic representation. Neither that general
principle nor periodic convolution is claimed as a new mathematical invention.

## 1. Two operations that must have different contracts

`PERIODIC-QUOTIENT.md` fixes a period d dividing q and background coefficients
alpha,beta. Its raw low/high sums have the form

    sx = alpha G + dx,       sy = beta G + dy,
    G = 1+z^d+...+z^(q-d).

There are two distinct reasons to change alpha.

* A **logical bulk mutation** adds delta G to the actual low half x0. The
  high half x1 and the defect dx can remain unchanged, while
  alpha <- alpha+delta records the entire mutation.
* A **representation change** keeps every raw value fixed and substitutes
  a different background. Then dx <- dx+delta G is required in
  characteristic two. An explicit defect map can acquire q/d entries.

This document adds the first operation to the update API. It does not make
the second operation free. A bulk mutation arrives as the compact descriptor
`(factor, delta, fixed period d)`. Reading a separately enumerated list of
q/d point mutations still costs the size of that list; recognizing a compact
descriptor inside arbitrary input is not a free oracle.

The old maintained quantity

    c = beta X + alpha Y,
    X = x1 mod (z^d-1),       Y = y1 mod (z^d-1),       (1)

can change in all d coordinates when one background coefficient changes.
Retaining only its current value hides information needed by future legal
coefficient changes. We first identify exactly how much future information
is needed, then give a local representation attaining it.

## 2. Exact closure of a controlled coefficient family

For this section, F is any field. Let X,Y be arbitrary vectors in F^d.
Let the current public coefficient row be t=(beta,alpha) in F^2. An
observation chooses an index i and returns

    o_i = t (X_i,Y_i)^T = beta X_i + alpha Y_i.         (2)

Allowed coefficient updates are t <- t+w for any supplied w in a fixed
F-linear subspace W of F^2. The update contract supplies a fixed basis of W
and its combination coefficients, or uses the unrestricted W=F^2 interface.
Membership in a changing implicitly defined family is not part of the claim.
Known additive updates to individual X_i and Y_i are also allowed.

Define

    P = span_F({t} union W),       r = dim P.          (3)

Thus r is zero, one or two. All initial pairs X,Y are permitted. Compare
future behaviors starting with the same t and W; coefficient parameters are
not secretly supplied as an extra source of information about X,Y.

**Theorem 1 (exact controlled-mixture quotient).** Two pairs X,Y and X',Y'
have identical observations after every legal finite future update sequence
if and only if

    v (X_i-X'_i, Y_i-Y'_i)^T = 0
    for all v in P and every i.                       (4)

If T is any r-by-2 row basis of P, the rd field values

    Z_i = T (X_i,Y_i)^T,        0<=i<d,               (5)

form an exact sufficient closed state for this subsystem. The basis P is
unchanged by every allowed coefficient update. The minimum linear state
dimension is rd. Over a finite field F_Q, there are exactly Q^(rd) future
equivalence classes, so any exact deterministic source-free encoding, even
nonlinear, needs at least rd log2 Q bits of value-dependent information.

**Proof.** The reachable coefficient rows are precisely t+W. Their linear
span is P: t belongs to this affine set, and each w is the difference of
t+w and t. If (4) fails, there must be a row in t+W and a coordinate i for
which (2) differs. Otherwise every row of their span would annihilate the
difference. A coefficient update to that row, followed by that coordinate
query, distinguishes the two states. No high-vector mutation is required.

Conversely, apply the same future updates to both states. Their differences
X-X' and Y-Y' stay fixed because the high-vector additions are known inputs.
Every future coefficient row lies in P, so (4) makes every future output
equal. This proves necessity and sufficiency, including interleaved queries.

Every t+w has an expansion lambda T, so (2) is computed as lambda Z_i.
An additive change (u,v) to one coordinate pair changes only Z_i by
T(u,v)^T. Coefficient changes do not alter Z. Moreover

    span(t+w,W) = span(t,W),                          (6)

so the same T is valid for the whole orbit; no accumulating chain of basis
changes is necessary. Since T has row rank r and the d coordinate pairs are
independent, the map (X,Y)->(Z_i)_i has rank rd and is onto F^(rd).
Equation (4) says its fibers are exactly the future classes. This proves the
linear dimension bound and the finite-field class count.

All persistent state that depends on X,Y counts toward the information bound,
including addresses, choice of decoder or a data-dependent basis. For an
infinite field, the dimension statement here concerns linear encodings;
cardinality alone does not prohibit a nonregular set-theoretic encoding into
fewer field symbols. The constructed decoder and updates are linear in the
retained high-vector information.

### 2.1 A minimum quotient with bounded access on both sides

There is no difficult sparse-basis search in this two-dimensional control
plane. Choose its basis explicitly:

| r | Retained vector at each residue | High-vector update fanout | Core query |
| --- | --- | --- | --- |
| 0 | no values | zero | zero |
| 1 | b_x X_i+b_y Y_i for one fixed nonzero b spanning P | at most one scalar | one retained scalar, scaled by the current lambda with t=lambda b |
| 2 | X_i and Y_i | at most one scalar for a one-factor update | beta X_i+alpha Y_i, at most two retained scalars |

For r=1, obtain lambda from one fixed nonzero coordinate of b. For r=2 use
the identity basis, so a one-factor high update never writes both summaries.
A simultaneous change of both factors pays for both inputs and may write
both. The basis coefficients and t are ordinary constant-size parameters;
their storage and arithmetic are not omitted. The r=1 basis is selected from
the supplied coefficient family, not from the raw high-vector values.

For unrestricted independent coefficient changes W=F^2, r=2 even when the
current t is zero. Thus the exact future requirement is 2d symbols, whereas
the current observation rank is either d or zero. If W is one-dimensional,
then r=1 when t is in W and r=2 otherwise. With W=0, a fixed nonzero mixture
has r=1, reproducing the fixed-background core. These are controlled changes
of the actual observation contract, not an online guess at which information
the application will later request.

## 3. Instantiation as a dynamic cyclic-product representation

Now assume characteristic two, q>=1, and fixed positive d dividing q.
The logical raw factors have 2q coefficients each. Work in

    A = F[z]/(z^(2q)-1),       epsilon = 1+z^q,
    x = x0+z^q x1 = sx+epsilon x1,
    y = y0+z^q y1 = sy+epsilon y1.

Here epsilon^2=0 and G(z)(z^d-1)=z^q-1. Alpha and beta are now mutable
logical state parameters. Defects are current values

    dx = x0+x1+alpha G,       dy = y0+y1+beta G.       (7)

The unrestricted implementation-level construction retains:

* both high arrays x1,y1, totaling 2q field values;
* sparse maps of current nonzero dx and dy, with support sizes Dx,Dy;
* the two folded arrays X,Y from (1), totaling 2d values;
* current alpha,beta, the fixed q,d and normal map/vector metadata.

Every raw scalar is available. For 0<=i<q,

    x_i = x1_i+alpha[d divides i]+dx_i,
    x_(i+q) = x1_i,                                  (8)

with the analogous formula for y. The high arrays remain stored because the
full interface includes arbitrary ordinary point mutations and raw queries.
The 2d quotient is auxiliary information used for local product queries;
it is not the dimension of the complete raw state.

### 3.1 Ordinary and bulk update invariants

A low/high pair update of x at i with supplied deltas u0,u1 is

    x1_i <- x1_i+u1,
    dx_i <- dx_i+u0+u1,
    X_(i mod d) <- X_(i mod d)+u1.                    (9)

Update y by replacing x1,dx,X with y1,dy,Y. A single raw point update is
the case with one of u0,u1 zero. Equal paired deltas leave the defect
unchanged. Zero defect entries are removed from the sparse map.

A bulk operation x0 <- x0+delta G is simply

    alpha <- alpha+delta.                            (10)

It changes no high entry, fold or defect entry. The y operation updates beta.
If the API restricts coefficient updates to W, the pair of supplied bulk
deltas (delta,eta) must satisfy (eta,delta) in W.

**Theorem 2 (arbitrary-history invariant).** Equations (7)-(8) and the fold
definitions remain exact after every finite interleaving of ordinary point
or pair mutations and the declared bulk mutations. An ordinary one-factor
pair operation touches at most two dense scalar locations and one logical
map entry. A one-factor bulk mutation changes one coefficient parameter.

**Proof.** Equation (9) is the invertible low/high coordinate update, and
folding a high monomial at i changes exactly residue i mod d. In (10), the
logical low/high sum and its background both change by delta G, so their
characteristic-two difference dx stays fixed. The high array and its fold
are unchanged. The proof for y is identical. Each operation preserves the
invariants, so induction handles arbitrary histories without storing them.

The dense-location count is a count of scalar read-modify-write locations.
A sparse-tree entry change still pays its search, node and allocator costs.
A compact mutation affecting many raw logical values is not an instruction
to materialize or publish all those raw values. An observer requesting them
all pays their output size. Concurrent atomic publication and persistence
protocols remain separate engineering obligations.

### 3.2 All product coefficients, including ordinary carries

Define coefficient tests

    g(t) = 1 if 0<=t<=q-d and d divides t, else 0,
    g2(t)= 1 if 0<=t<=2(q-d) and 2d divides t, else 0.

For k in [0,2q), set i=k mod q and j0=k mod d. Every full cyclic-product
coefficient is

    h_k = beta X_j0 + alpha Y_j0 + alpha beta g2(k)
        + alpha sum_(j in supp(dy)) dy_j g(k-j)
        + beta  sum_(j in supp(dx)) dx_j g(k-j)
        + (dx dy)_k
        + sum_(j in supp(dy)) dy_j x1_((i-j) mod q)
        + sum_(j in supp(dx)) dx_j y1_((i-j) mod q).    (11)

The term (dx dy)_k is an ordinary coefficient, with out-of-range indices
excluded. The g and g2 range predicates likewise retain ordinary carries.

**Proof.** Since epsilon^2=0,

    h = sx sy + epsilon[(x1 sy+sx y1) mod(z^q-1)].

The ordinary base product is
alpha beta G^2+alpha G dy+beta G dx+dx dy. The folded cross product is
G(beta X+alpha Y)+(x1dy+dx y1) mod(z^q-1), using
Gv=G(v mod(z^d-1)) modulo z^q-1. Multiplication by epsilon repeats each
cross coefficient into both halves. Characteristic two gives
G^2=sum_t z^(2td) as an ordinary polynomial. Expanding these terms yields
(11). This derivation uses the current alpha,beta and proves the formula
after every allowed operation, including simultaneous changes of both.

In particular, changing alpha by delta and beta by eta contributes an
ordinary mixed term delta eta G^2. A procedure that adds only the two old
first-order effects would lose this term. The representation does not apply
that incomplete delta rule: it evaluates the current product in (11).

The two defect loops can fuse their ordinary and cyclic contributions,
exactly as in the fixed-coefficient representation. A coefficient query uses
at most two fold reads, Dx+Dy high reads, Dx+Dy+min(Dx,Dy) support visits,
and min(Dx,Dy) sparse lookups. Its field multiplications are at most
2(Dx+Dy)+min(Dx,Dy)+3, including the two core products and alpha beta.
Coefficient parameters and indices incur constant additional accesses.

### 3.3 Complete cost ledger and the actual trade

With balanced search trees for defects:

| Resource or operation | Bound |
| --- | --- |
| Stored scalar values, unrestricted coefficients | 2q+2d+Dx+Dy+2 |
| Additional storage | sparse keys/nodes/slack and ordinary array/index metadata |
| Initialization | 4q raw input reads, O(q+d) arithmetic, plus sparse map construction |
| Equal paired one-factor mutation | at most one high RMW and one fold RMW |
| Arbitrary one-factor pair/point mutation | at most two dense RMWs and one map-entry change; O(log(D+1)) map work |
| One-factor compact bulk mutation | at most one coefficient RMW; no fold or support traversal |
| Raw point query | one high read, plus a defect lookup and background test for a low coordinate |
| Full product coefficient | O(1+Dx+Dy+min(Dx,Dy) log(max(Dx,Dy)+1)) |
| Work depending on prior history length | none in the mathematical representation |

Initialization can construct X,Y and the defects in one pass over the four
raw halves. The high arrays can be moved into storage; the low input arrays
need only be borrowed and read. This is an algorithm description, not a new
Rust implementation or a measured access-count result.

For a restricted coefficient family, replace X,Y by the rd values in
Theorem 1 and compute the first two terms of (11) from them. Its specialized
basis retains at most one fold write per one-factor high mutation and at
most two fold reads per core query. Thus the scalar storage bound becomes
2q+rd+Dx+Dy+2, plus the constant-sized supplied control basis.

The extra d values compared with the unrestricted fixed-mixture state buy
constant-cost genuine bulk mutations. They do not guarantee a memory win
over every direct representation. Dense current defects can still make the
query slower and the maps larger than a direct coefficient dot product.
The useful regime depends on current defect support and the requested bulk
update API, not on the number of earlier operations.

## 4. The 2d necessity is real, and its scope is exact

There is a closed convolution submodel in which the quotient from Theorem 1
is the complete future information about the high arrays. Restrict to dx=dy=0,
allow equal low/high pair mutations and the declared coefficient bulk
mutations, and query any full product coefficient. Omit raw point queries
and unequal pair mutations from this **restricted** submodel. It is closed:
these permitted operations keep dx=dy=0. Here

    h = alpha beta G^2 + epsilon G(beta X+alpha Y).   (12)

For k=0,...,d-1, subtracting the known scalar alpha beta g2(k) from h_k
reveals exactly beta X_k+alpha Y_k. Conversely all product coefficients
follow from those d mixture values and the known parameters. Known pair
updates fold to known coordinate additions. Consequently Theorem 1 applies
to the actual full-product query family: there are exactly Q^(rd) future
classes of high-array states at fixed current coefficients over F_Q.

For unrestricted coefficients, use the future setting (alpha,beta)=(0,1)
to expose X, and (1,0) to expose Y. These are legal bulk mutations from any
initial coefficient pair. Every independent pair X,Y in F_Q^d is realizable
by high arrays, for example by placing those values only at positions below
d. Thus Q^(2d) future classes are attained. A current c=0 or a single current
d-vector cannot encode them in fewer than 2d field symbols of total
source-free information. The representation with X,Y attains the bound.

This does **not** prove that every full engine needs 2d *extra* values in
addition to its raw arrays. If those arrays remain accessible, X and Y can
be reconstructed from them. For one residue that costs q/d reads from each
needed factor in the direct method. Omitting the summaries shifts work to
queries or migration. The full unrestricted raw API also distinguishes high
states inside a common folding fiber, so rd is not its complete future
quotient. Those distinctions stay in the charged high arrays and defects.

The same distinction gives an explicit rescue lower bound. Suppose the only
old auxiliary observation is c=X, with current alpha=0,beta=1 and zero
defects. Apply the logical bulk mutation alpha<-1. The new core is X+Y.
If the only source for the missing Y is individual raw y1 coordinates, every
one of the q coordinates must be read to materialize all d new core values:
an unread coordinate can be changed alone without altering c or any read,
but changes its target residue. For a single requested residue, all q/d
coordinates in that residue must be read. This zero-input argument permits
adaptive addresses and nonlinear exact deterministic decoding. A retained
Y summary removes those reads by paying its storage and update maintenance.

An implementation that explicitly materializes only the current c has a
separate write problem. If all Y_i are nonzero, the bulk alpha+=delta with
delta nonzero changes every c_i. Maintaining an explicit d-cell c array
requires d changed cells in that layout. This is not a write lower bound
against the factored X,Y representation, which changes one parameter and
forms the current mixture when read.

## 5. Coefficients, words and migration boundaries

All field theorems distinguish F from a machine-word product ring. If a
Rust witness later uses u64 XOR and AND, it represents 64 independent GF(2)
lanes. Unrestricted coefficient masks allow both coefficient directions in
each lane, giving 2d future bits per lane. A lane with a permanently
restricted coefficient family can have r=0 or 1. Arbitrary u64 AND is not
field multiplication in GF(2^64), and no such field-rank claim is made.

The period d stays fixed. Changing d alters the folds and can require the
exact raw rescue characterized in `PERIODIC-TRANSITIONS.md`. Changing the
permitted coefficient subspace W can enlarge P and require new information.
The cheap coefficient operations here stay inside one fixed update contract;
they do not authorize an arbitrary uncharged expansion of that contract.

Likewise, changing alpha while preserving the same logical x is still a
representation migration. Equation (8) then forces the compensating defect
change on the q/d positions of G. Keeping both an old and a new template, or
leaving a lazy sum of templates, changes the retained state and must charge
its storage, query work, update fanout and eventual normalization. The
single active parameter here represents actual logical state, not a history
of unresolved basis changes.

## 6. Prior art and the specific research advance

The future-span calculation is an elementary application of the observable
quotient principle already attributed in `FUTURE-OBSERVABILITY.md` to linear
systems, switched-system realization and weighted-automaton minimization.
Retaining a basis of mixtures to support later coefficient choices is not
claimed as a new general theorem. The value here is the exact finite-field
information count, the stable two-dimensional control basis, and its explicit
integration with the arbitrary-point-update cyclic-product representation.

Periodicity and sparse corrections already appear together in convolution
algorithms. Clifford, Kociumaka and Porat's
[arXiv:1708.05223v2](https://arxiv.org/pdf/1708.05223v2), Section 3,
Fact 3.5 and Corollary 3.6, use sparse periodic differences, their commutation
with convolution, and second differences to compute correlations. Golan,
Kociumaka, Kopelowitz and Porat's
[CPM 2020 paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol161-cpm2020/LIPIcs.CPM.2020.15/LIPIcs.CPM.2020.15.pdf),
Section 3, Observation 5 and Lemmas 6-7, explicitly connects sparse backward
differences to reconstruction of correlation and a sparse convolution-sum
problem. Their online model reveals new input indices over time. These
primary sources rule out presenting periodic sparse decomposition itself as
our new principle. We have not established a literature-level priority claim
for the full construction either.

The concrete advance within this investigation is a controlled online
extension: genuine compact bulk mutations can coexist with arbitrary point
mutations and immediate random coefficient queries, while the background
summary is chosen for the future coefficient family and the explicit
defects are chosen for the current state. The history is absent from both.
The transition from d to 2d retained background values has an exact reason,
an attained source-free lower bound, and a charged alternative using raw
reads. Ordinary carries and mixed bulk-update terms remain in the proof.

## 7. Next discriminators

1. Independently review the source-free quotient and the full/raw distinction,
   the ordinary carry formula and the genuine-mutation versus rebase contract.
   No new implementation or test is a prerequisite for these proofs.
2. Determine whether several independently mutable periodic backgrounds can
   share folded summaries without making generic point updates touch every
   background. The single two-dimensional coefficient plane does not settle
   that larger basis-sparsity problem.
3. Study a changing coefficient contract or changing period with an explicit
   budget for retained common information, raw rescue and defect migration.
   Maintaining every conceivable future summary would hide the main cost.
4. If the representation earns a Rust witness, freeze it separately and test
   real bulk logical changes against direct raw convolution. Include the
   simultaneous alpha/beta mixed term and controlled r=0,1,2 cases. Do not
   rerun already completed historical checks to count them as new evidence.

This is a continuing mathematical checkpoint, not a declaration that the
dynamic-state research or the full transaction-engine problem is finished.
