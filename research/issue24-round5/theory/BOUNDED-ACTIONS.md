# Bounded action coordinates with probe-assisted future information

Date: 2026-11-29, Asia/Shanghai. Continuation of #24 at C19
`6a6953abc6a8b16599e3af9fb6bd069d6e64a429`, informed by #32 C4
`c6e756f72f40f74ea821a45642817abc6c10715a`.

Status: parameterized proof draft, submitted for independent review. These
statements are not experimental results or a literature-priority claim.
The parent residual/periodic constructors and their counterexamples remain
valid. This construction changes the operation representation: it does not
switch a sparse container to a dense container.

## 1. The problem exposed by the dense counterexample

The #32 experiment charges traversal of every current defect in the prior
periodic representation. Dense arbitrary point changes can make that work
large. One possible escape is to make a different class of dense operations
closed in a bounded number of current coordinates. The raw state can then be
arbitrarily dense; costs depend on the declared action family, not on how
many nonzero values occur in the state.

Let F be a field and let the logical state be x in F^n. The interface allows:

1. every native point increment x <- x + delta e_i;
2. every raw point observation x_i;
3. an explicitly described family of dense actions
   x <- x + L_j x, where L_j is a fixed n-by-n matrix, or a supplied scalar
   multiple of one; and optionally observations A x declared below.

The index j and amplitude are compact input descriptors. Recognizing L_j
inside an arbitrary n-entry update vector is not free and is not the same
interface. We count all representation metadata. There is no operation log.

Because raw point observations are allowed, exact future logical information
is all n field coordinates. None of the results compress arbitrary raw
values below that information bound.

## 2. The minimal common image and the anchored residual

Let W be the span of all images im(L_j), with dimension k. Choose a full
column-rank matrix U in F^(n by k) with image W. There is a unique K_j in
F^(k by n) such that L_j=U K_j. Retain

    x = r + U p,                     (1)

where r has n arbitrary field coordinates and p has k. For the moment, any
needed K_j r may be computed directly. A native point increment changes
only r_i by delta. A dense action changes only

    p <- p + K_j r + K_j U p.       (2)

All right-hand sides use the pre-operation state. Raw query i returns
r_i+U_i p. There is no restriction on the support of r.

**Theorem 1 (closed arbitrary-history representation).** Equations (1)-(2)
are correct after every finite interleaving of the declared point and dense
operations. They use n+k independent field coordinates, regardless of the
length of the history. The dimension k is the smallest common linear
correction-space dimension that can contain all possible one-action changes.

**Proof.** A point increment changes (1) by delta e_i. A dense action changes
it by U K_j(r+Up)=L_j x. Induction proves arbitrary-history correctness.
The image of every L_j must lie in any proposed common correction space;
their span is W. Conversely W contains every action change. Neither action
invertibility nor square-zero compatibility is needed. In particular, a
singular action remains a valid operation.

### 2.1 The extra coordinates are bounded representational freedom

Over F_Q, the map (r,p)->r+Up has Q^k preimages per logical state. The
construction has n+k independent coordinates, whereas its logical quotient
has n. Cached summaries introduced below add stored cells, but no further
independent information.

All pairs (r,p) are actually reachable from (0,0). For any current p, a
sequence of point increments can set r to any prescribed value. Since the
images of K_j span F^k, one can build any desired p as sums of vectors K_j a.
Before applying action j, set r=a-Up; then its correction change is exactly
K_j a. Point increments can subsequently restore r to zero. Repeating this
construction builds arbitrary p, after which point increments set any r.

This also proves a restricted information lower bound. Suppose an
implementation has designated residual slots which change as r_i+=delta
under point increments and are untouched by every dense action. At a fixed
r, its other persistent state must distinguish Q^k possible corrections.
It therefore needs at least k log2(Q) bits of correction information. This
is an **anchored-residual layout bound**, not a lower bound for every state
representation. Directly storing x uses only n independent values and pays
for materializing dense changes. The additional k coordinates can be useful
even though future observations do not distinguish different representations
of the same x.

## 3. Source-free summaries and feedback compression

Let C in F^(d by n) be a full row-rank basis for the span of all rows of all
K_j. Then K_j=B_j C for unique B_j, and

    H = C U,        s = C r,
    p <- p + B_j(s+Hp).                         (3)

Native point increment i also updates s by delta C_:i. The correction p is
unchanged. Raw query i still returns r_i+U_i p.

**Theorem 2 (exact source-free residual signature).** If all K_j r must be
recoverable without accessing r and all r are allowed, s=Cr is sufficient
and has minimum linear dimension d. Over F_Q, any exact deterministic
possibly nonlinear signature must distinguish Q^d values. This remains a
source-free signature bound; permitting a few raw probes changes it.

**Proof.** The common kernel of the K_j is ker C. Therefore the vector of
all K_j r has Q^d values over F_Q. The signature must distinguish them;
Cr does. The current p is fixed while comparing inputs and does not encode
missing raw information. This is the standard observable-quotient argument.

The matrix H need not be dense in its useful representation. Let

    H = A D,       rho = rank H,

be a rank factorization, with A in F^(d by rho) full column rank and D in
F^(rho by k) full row rank. Retain the derived current value z=Dp. Then

    q = B_j(s+A z),
    p <- p+q,          z <- z+D q.              (4)

This avoids materializing the d-vector Hp after every control change.

**Theorem 3 (minimum source-free feedback dimension).** A signature of p
which must return Hp without reading p needs exactly rho independent linear
coordinates; over F_Q it must distinguish Q^rho values even if nonlinear.
The signature z=Dp attains this. If only the action increments B_j Hp are
observed, the same bound holds for the minimal coimage C above.

**Proof.** Rank gives the first claim. For the second, the stacked matrices
B_j have row span F^d: otherwise their products B_j C would not have the
same row span as C. Thus the common kernel of B_j H equals ker H. Hence
the family of action feedback values distinguishes exactly Q^rho classes.

The signature bound conditions on all other input, including s. It does
not forbid reading p instead or storing another coupled signature. Extra
cache cells are derived information, not new logical state.

### 3.1 Simultaneous update, query and feedback support

For an elementary action B=alpha e_j e_h^T, define

    delta = alpha (s_h + A_h z),
    p_j <- p_j+delta,
    z <- z+D_:j delta.                          (5)

The complete scalar work profile is:

| Operation | Value reads / changed values, apart from indices |
| --- | --- |
| Raw point i | r_i and support(U_i) control values |
| Native point increment i | r_i and support(C_:i) summary values; no p/z change |
| Elementary dense action (j,h,alpha) | s_h and support(A_h) feedback reads; p_j and support(D_:j) feedback changes |
| Observation (Cx)_h | s_h and support(A_h) feedback values |

All coefficient supports and address tables are charged. Dense matrices U,
C,A,D can defeat the advantage. Rank alone does not make these supports
small; the theorem identifies the four supports that must be controlled
together. A rank factorization can be precomputed once for a fixed family;
an online search for a sparse factorization has separate cost.

The stored value count is n+k+d+rho. Only n+k are independent because
s=Cr and z=Dp. Initialization reads all input residuals and constructs s;
p=z=0 is a valid initial state. No periodic normalization is required.

### 3.2 Batches have an explicit simultaneity contract

For B supplied as a compact sparse matrix, (4) applies the one logical
action x <- x+U B C x. All selected values of s+Az must be read from the
pre-action state. Sequentially evaluating elementary actions after earlier
p/z writes generally yields the product of actions, a different result.
One can stage all q values, then publish them under a separate synchronization
protocol. The algebra does not provide atomic concurrent publication.

For example, with n=k=d=1, U=C=1, two simultaneously requested unit
corrections mean x'=3x. Sequential application means x'=4x. Over GF(2),
the simultaneous sum leaves x unchanged while the first sequential action
already maps x to zero. Tests must distinguish these contracts.

### 3.3 Full-rank feedback with a small residual query support

A supplied decomposition H=A D+S also works when A D does not have the full
rank of H. Retain z=Dp, and read a source as

    (Cx)_h=s_h+A_h z+S_h p.

Changing p_j by delta still changes z by D_:j delta. Therefore feedback
reads depend on support(A_h)+support(S_h), and feedback writes on
support(D_:j); S p is never materialized. For example H=J+I is full rank
over GF(2) at even size, but z=sum p and one p_h read answer each source.
The source-free rank bound is not a physical-cost bound when p is probed.

The exact minimum additional control probes for source h, given Dp, is
tau(D,H_h), by the same zero-path argument as Theorem 4 below. A small-rank
plus small-support decomposition is not guaranteed to exist or be easy to
find. This is systematic linear-data-structure/matrix-rigidity machinery
applied recursively to feedback, with its separate support costs exposed.
This extension is proof-only unless a separate executable receipt says so.

## 4. A small raw probe can replace a full-dimensional signature

Theorem 2 is deliberately source-free. It can overestimate useful retained
information when current raw coordinates are cheaply accessible.

Choose any fixed summary C, not necessarily the full coimage. Suppose an
action has a supplied decomposition

    K_j = B_j C + E_j R_(I_j),                  (6)

where R_I selects the raw coordinates indexed by I. Then the exact action is

    q = B_j s + E_j r_(I_j) + K_j U p,
    p <- p+q.                                 (7)

The support I and coefficients are static or are part of the charged input
descriptor. The feedback family K_j U may itself have a shared low-rank
factorization. The residual array is untouched by the dense action.

**Theorem 4 (exact action supplementation).** For fixed p, supplied Cr and
arbitrary r, the minimum worst-case weighted raw-coordinate traffic needed
to determine the correction q for one action equals

    tau_w(C,K_j) = min_I { sum_(i in I) w_i :
                         row(K_j) subset row(C)+span(e_i : i in I) }. (8)

This permits adaptive addresses and nonlinear exact computation. Arithmetic,
reading Cr, decoding p, plan discovery and control writes are separate costs.
The claim concerns executing the action into the anchored p coordinates;
another representation can trade a deferred action for future work.

**Proof.** Sufficiency follows from (6). For necessity, run the algorithm
on r=0 at the fixed p. Its output correction is K_j U p. Every v with Cv=0
and v_I=0 follows the same probe path. Exactness forces K_j v=0. Thus
ker([C;R_I]) is contained in ker K_j, which is exactly the row inclusion
in (8). Since U is injective, different q are different logical action
results; they cannot be identified. This specializes the parent's exact
systematic supplementation theorem to the action protocol.

### 4.1 Dense independent actions with one summary and one raw read

Let F=GF(2), n>=2 be even, u=(1,...,1)^T, and for every j let

    v_j^T = 1^T+e_j^T,       L_j = u v_j^T.

Every v_j has n-1 nonzero entries. The n such rows are linearly independent:
if (J+I)a=0, then a=(sum a_i)1; summing and using even n gives sum a_i=0,
so a=0. Therefore the common input-row dimension d is n, even though the
common action-image dimension is k=1.

Retain x=r+u p and only the one summary s=sum_i r_i. For a supplied amplitude
alpha, use

    v_j^T x = s+r_j+p,
    p <- p+alpha(s+r_j+p).                     (9)

The formula uses n-1 odd, so v_j^T u=1. A native point increment changes
r_i and s; a raw point query returns r_i+p. Every action, point operation
and raw query has constant work, including arbitrary dense r and arbitrarily
long mixed histories. There is no sparse defect list. With alpha=1, the
action reduces to p<-s+r_j; singularity is valid and does not affect closure.

This is an exact three-endpoint separation for the action-input subsystem:

* with no summary, action j requires all n-1 of its raw inputs;
* one summary plus one raw input suffices for every action;
* with no raw inputs, all n independent summary coordinates are necessary.

The first and third claims follow from (8) and Theorem 2. The second follows
from v_j=C+e_j for C=1^T. One summary without a raw read cannot answer all
actions when n>1. This does not claim a full space/probe frontier or invent
the sum-excluding-one identity. It shows why coimage dimension and physical
action cost cannot be identified, even for a dense full-rank action family.

More generally, a supplied set S of at most t excluded indices gives a
dense action row 1^T-sum_(i in S)e_i^T using one summary and t raw reads.
Parsing S is part of the operation cost. Arbitrary dense operator rows are
not compactly describable by this family.

## 5. History-independent operator algebra

For the source-free family, T_B=I+U B C satisfies

    T_D T_B = I+U(B+D+D H B)C.                 (10)

Thus the current composed operator, when needed, has a k-by-d bounded normal
form. Its composition is generally noncommutative. The special case H=0
gives additive composition and recovers the compatible square-zero endpoint.
The action-coordinate representation stores only the current k-vector p,
not this operator matrix or a chain of previous transforms. Arbitrary point
updates remain local because they enter r directly. Attempting to store
only x=T_B r and applying the inverse to each point update can instead make
those point updates dense, and fails completely for singular T_B.

## 6. What is new in this continuation, and what is not claimed

The research advance is the joint, explicit accounting: common action image,
bounded correction freedom, exact source-free and probe-assisted residual
information, recursively factored feedback, and all four operational
supports. It gives concrete dense-state families after the prior defect
traversal counterexample. It does not certify a new general linear-algebra,
lazy-propagation or incremental-view-maintenance technique.

Primary-source comparison performed in this continuation:

* Kara, Nikolic, Olteanu and Zhang, *F-IVM: Analytics over Relational
  Databases under Updates*, arXiv:2303.08583v2, Sections 6 and 8.4,
  https://arxiv.org/html/2303.08583v2 . Factorized delta inputs and keeping
  low-rank intermediate changes are established mechanisms. The examined
  sections do not certify novelty of the anchored-residual/support claims.
* Budiu et al., *DBSP: Automatic Incremental View Maintenance for Rich
  Query Languages*, PVLDB 16(7), 2023, Theorems 3.3-3.4,
  https://www.vldb.org/pvldb/vol16/p1601-budiu.pdf . Linear and bilinear
  increment rules are prior art; the mixed-term issue is already explicit
  there. No proof-kernel execution is claimed in this continuation.
* AtCoder Library, official Lazy Segtree documentation,
  https://atcoder.github.io/ac-library/production/document_en/lazysegtree.html .
  Bounded composable actions and charging nonconstant oracle costs are
  established practice. Our crossing-partition feedback example is not a
  claim to invent lazy propagation.
* Natarajan Ramamoorthy and Rashtchian, *Equivalence of Systematic Linear
  Data Structures and Matrix Rigidity*, ITCS 2020, Sections 1.1-1.2,
  https://drops.dagstuhl.de/storage/00lipics/lipics-vol151-itcs2020/LIPIcs.ITCS.2020.35/LIPIcs.ITCS.2020.35.pdf .
  Small linear summaries with small residual query support are prior art.
  C19 already cites and develops that mechanism. The sum-excluding-one
  example is a simple instance, not a new general decomposition theorem.

Broader priority checking and an independent review are necessary before
claiming an original general algorithm. A theorem can remain useful if a
component later proves to be known. No native object, concurrency, TTL or
durability guarantee is implied by the scalar algebra alone.
