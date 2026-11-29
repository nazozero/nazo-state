# Multi-period feedback through shared gcd images

Date: 2026-11-29, Asia/Shanghai. #24 continuation.
Status: independently reviewed proof-only construction. See
[`MULTIPERIOD-REVIEW.md`](../review/MULTIPERIOD-REVIEW.md) for the separate
symbolic check. No new test, benchmark, finite search or formal proof-kernel
execution is claimed.

This extends the crossing-partition feedback model to several overlapping
action periods and query periods. It also identifies the correction space
using the same cyclic module that underlies the predecessor's multi-period
fold quotient. The state values may be arbitrary and dense. Periods and
their compact operation descriptors are fixed, charged schema parameters.

## 1. Logical state and operation contract

Fix N>=1, a finite set A of positive action periods dividing N, and a finite
set B of positive query periods dividing N. The N logical values x_i are
indexed by 0<=i<N. Define the residue-indicator matrix U_a and fold matrix
C_b by

    (U_a)_(i,j)=[i mod a=j],
    (C_b)_(h,i)=[i mod b=h].                         (1)

The interface permits arbitrary point increments/assignments and raw point
queries, all selected fold queries (C_b x)_h, and compact actions

    add(a,j,delta): x_i+=delta for every i mod a=j,
    feed(a,j,b,h,alpha):
       add(a,j,alpha*(C_b x)_h).                    (2)

The feedback source is the pre-operation fold. Parsing these compact
descriptors is part of the operation. An arbitrary enumerated dense update
is not silently replaced by a valid period descriptor. A simultaneous
batch of feedback actions must snapshot all its source values before any
tag change; sequential feedback has a different contract.

For the update/query identities, arithmetic may be in a declared unital
commutative ring R. Dimension and information statements in Section 4
require a field F, and nonlinear finite-state counts require F_Q. Compute
integer multiplicities before embedding them in R. Integer division is
not division by a possibly zero element of a finite field.

## 2. Exact intersection matrix without a square-free hypothesis

For a in A and b in B, let

    d_ab=gcd(a,b),
    c_ab=ι(N/lcm(a,b)) in R,                        (3)

where ι embeds integers into R.

**Lemma 1 (residue-intersection operator).** The feedback block is

    (C_b U_a)_(h,j)
        =c_ab * [h congruent j mod d_ab].           (4)

**Proof.** The simultaneous congruences i congruent j mod a and i congruent
h mod b have a solution exactly when j congruent h mod gcd(a,b). When
solvable, their solutions form one residue class modulo lcm(a,b). Since
that lcm divides N, exactly N/lcm(a,b) positions occur in [0,N). Each
contributes one copy of the tag. Embedding this integer count gives (4).

Over a field, the block has rank d_ab if c_ab!=0 and rank zero otherwise:
after grouping compatible row/column residues, there are d_ab disjoint
nonempty constant blocks, each of rank one. Over a ring with zero divisors,
the identity still holds, but this field-rank conclusion is not asserted.

When a and b are coprime, (4) is the replicated complete-grid rank-one
matrix. General gcd d gives d independent overlap components. No Fourier
transform, distinct-root assumption or division by N is involved.

## 3. Shared images and complete operation costs

Keep a residual vector r and one tag vector p_a of length a for every
action period:

    x_i=r_i+sum_(a in A) p_(a,i mod a).               (5)

Keep residual folds s_b=C_b r for b in B. If b=N, s_N is exactly r and
uses the raw array directly; no duplicate cache is allocated.

For each a, form the distinct active gcd set

    D_a={gcd(a,b): b in B and c_ab!=0}.              (6)

For each d in D_a, define the current tag image

    z_(a,d,t)=sum_(0<=j<a: j mod d=t) p_(a,j).       (7)

Several query periods with the same gcd use this one image. If d=a, (7)
is p_a itself and aliases the tag vector. Only the distinct proper images
d<a are separately stored. A block with c_ab=0 needs no image for that
query, even though the corresponding tags may affect raw values.

**Theorem 2 (closed multi-period feedback representation).** Every fold
query is exactly

    (C_b x)_h=s_(b,h)+
       sum_(a in A: c_ab!=0)
          c_ab*z_(a,d_ab,h mod d_ab).              (8)

Point increment delta at i changes r_i and the one corresponding bin of
each proper residual fold b<N. A tag increment p_(a,j)+=delta changes one
bin z_(a,d,j mod d) in every retained proper image d<a for that a. These
rules and (8) remain correct after arbitrary finite operation sequences.

**Proof.** Substitute (5) into C_b x and apply (4). The nonzero columns of
each compatible block sum exactly to (7), proving (8). A point residual
increment belongs to one bin of each residual fold. A tag increment
belongs to one bin of each of its retained gcd images. Thus every update
preserves all definitions. A feedback action first uses (8) to compute its
delta and then uses the same tag-increment rule. Induction proves the full
history without retaining that history.

Let m=|A|, B0=B without N, D0_a=D_a without a, and

    M=sum_(a in A)a,
    S=sum_(b in B0)b,
    Z=sum_(a in A) sum_(d in D0_a)d,
    t_b=|{a in A:c_ab!=0}|.                         (9)

The scalar-value storage is exactly N+M+S+Z for this constructor, plus
vector/index metadata, period/coefficient tables and ownership of any
unrelated native payloads. The work profile is:

| Operation | Charged current value support |
| --- | --- |
| Raw point read | one residual plus m tags |
| Point increment | one residual and one bin for every b in B0 |
| Point assignment | raw point read to obtain delta, then the increment rule |
| add(a,j,delta) | one tag and one bin for every d in D0_a |
| Fold (b,h) | one residual-fold/raw value and one tag/image for each of t_b active a |
| feed(a,j,b,h,alpha) | the fold support, then one tag and cardinality(D0_a) image changes |

Index arithmetic, multiplication by c_ab/alpha, parameter lookup and
initialization are additional real work. Starting p=0 gives all tag images
zero. One pass over r builds residual folds, costing one raw input read per
position and one destination accumulation per b in B0, plus allocation and
zero initialization. No state-density threshold or periodic rebuilding is
used. Costs can still grow with the number of periods and retained images.

Distinct proper images are deliberately retained when that gives one lookup
per contribution. For d1 dividing d2, a d1 image can instead be reconstructed
from d2/d1 image bins. That reduces storage and update fanout but increases
query work; it is a real trade, not free deduplication. Combining contributions
across different a may permit further sharing, but no globally minimal cache
or uniformly optimal support claim is made here.

For one fixed a, if a source-free subsystem must preserve each of its
separate active images, their information rank over F is
deg lcm_(d in D_a)(X^d-1), by the predecessor fold theorem on length a.
Keeping all image arrays may exceed that dimension to retain small supports.
These per-a ranks must not be summed and advertised as the minimum cache for
the combined observations: the combined contributions may share information.
If D_a is empty, the corresponding image rank and storage are zero.

## 4. Exact correction dimension, including repeated roots

The tags in (5) contain M values, but their logical correction space is

    W=sum_(a in A) im(U_a) subset F^N.             (10)

Assume A is nonempty and let

    f_N(X)=X^N-1,
    h(X)=lcm_(a in A) (X^a-1),
    k=deg h.                                      (11)

**Theorem 3 (correction rank and full gcd formula).** Over every field,

    dim W=k
      =sum_(nonempty T subset A)
         (-1)^(|T|+1) gcd{a:a in T}.              (12)

The inclusion-exclusion sum is an identity of ordinary integers. It is not
computed modulo the field characteristic. The formula remains valid when
the characteristic divides N or any of the periods.

**Proof by the cyclic polynomial module.** Identify a vector with its
degree-less-than-N polynomial in F[X]/(f_N). A periodic tag vector p_a
maps to

    p_a(X) G_a(X),
    G_a(X)=1+X^a+...+X^(N-a)=f_N(X)/(X^a-1).       (13)

Thus im(U_a) is the ideal generated by G_a in this quotient. The sum of
these ideals is generated by their monic gcd G. Every X^a-1 divides f_N;
comparing multiplicities of each irreducible polynomial gives

    G=f_N/h.                                      (14)

The ideal generated by a monic divisor G of f_N has dimension N-deg G:
its distinct degree-less-than-N representatives are G times polynomials
of degree less than N-deg G. Consequently dim W=deg h=k. This proof uses
actual irreducible multiplicities, not counts of distinct roots.

For completeness, for nonnegative integers e_a the identity

    max_a e_a=sum_(nonempty T subset A)
                    (-1)^(|T|+1) min_(a in T)e_a

follows by writing each side as a sum over levels t>=1 and applying ordinary
set inclusion-exclusion to the events e_a>=t. Apply this to the valuations
of every irreducible factor in X^a-1, multiply by that factor's degree, and
sum. It expresses deg h as the alternating sum of degrees of polynomial
gcds. Finally, over every field,

    gcd_(a in T)(X^a-1)=X^(gcd{a:a in T})-1.       (15)

The ordinary exponent Euclidean algorithm proves (15): for u>v,
(X^u-1)-X^(u-v)(X^v-1)=X^(u-v)-1. Repeating this identity uses no division
by an integer and remains valid in positive characteristic. Its degree is
the integer gcd, establishing (12).

Over F_Q, the tag-to-correction map has Q^k outputs and kernel dimension
M-k; every correction has Q^(M-k) tag representations. An arbitrary exact
source-free encoding of the correction alone needs at least k log2(Q)
bits. This is not the information dimension of the complete logical state:
raw point queries still distinguish all N arbitrary x values. Nor does it
prove M tags are universally required. They are this constructor's explicit
support-preserving redundant representation. A k-coordinate basis exists
but can make tag mutations or raw queries dense.

## 5. Worked characteristic-two example

Take N=60, A={4,6}, B={10}, F=GF(2). Then

    c_(4,10)=60/20=3 -> 1,    gcd(4,10)=2,
    c_(6,10)=60/30=2 -> 0,    gcd(6,10)=2.          (16)

Only the two-value image z_(4,2) is retained. The six-period tags affect
raw values but have zero contribution to every ten-period fold, because
each compatible intersection contains two values. This is an exact
characteristic-dependent cancellation, not permission to drop those tags
from raw state.

The constructor stores 60 residuals, 4+6 tags, 10 residual folds and two
image values, totaling 82 scalar values before metadata. A raw point reads
one residual and two tags. A native point increment changes its residual
and one ten-fold bin. A four-period tag increment changes its tag and one
two-fold image bin; a six-period tag increment changes only its tag. A
ten-fold query reads one residual-fold bin and one image bin.

The correction dimension is 4+6-gcd(4,6)=8, while M=10 tags are retained.
Repeated roots are explicit here:

    X^4-1=(X+1)^4,
    X^6-1=(X+1)^2 (X^2+X+1)^2,
    h=(X+1)^4 (X^2+X+1)^2,       deg h=8.         (17)

This is a symbolic substitution into the proofs, not an executed experiment.
u64 XOR/AND can represent 64 parallel GF(2) copies of the example, but is
not GF(2^64) multiplication or ordinary integer state arithmetic.

## 6. Migration and relation to the previous research

Adding a query period b requires its current residual fold C_b r and any
missing gcd images of the current tags. Existing summaries may help, but
their exact supplementation costs remain the parent's tau problem; a new
query family is not free. Adding a new action-period tag vector initialized
to zero preserves x, but allocates its tagged/image schema and changes
future query support. Removing nonzero tags requires re-expression in the
remaining correction space or materialization into r. Changing N or arbitrary
membership invalidates the static intersection formula unless its deviations
are represented and charged, for example through current exceptions.

C19 `MULTIPERIOD-TRADEOFF.md` proves the polynomial-lcm dimension for a
source-free family of fold observations, including repeated roots. The
correction-space result here is its transpose-side counterpart, with the
full integer inclusion-exclusion formula and an independent ideal proof.
The Chinese-remainder intersection count and polynomial identities are
classical tools; no literature-priority claim is made for them.

The earlier periodic convolution representation answers coefficients of a
bilinear cyclic product and must retain ordinary-product carry terms and
current defects. This construction answers linear folds of an arbitrary
raw state under specified feedback actions. It does not accelerate arbitrary
nonlinear convolution, remove the previous dense-defect counterexample, or
show that every state engine has a useful multi-period action family.

The contribution is the explicit shared-image feedback construction and its
joint current information/support ledger, together with a precise link
between the predecessor quotient and this redundant action space. Whether
its period-dependent costs help a real workload is a separate experiment.
