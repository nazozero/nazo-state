# A current-state construction from square-zero cyclic differences

Date: 2026-11-29. Status: mathematical construction and source-freeze draft;
independent review and new executable evidence are tracked separately.
Parent: #24 / #19, C13 `2b4febf6b64767eca4e4682d3c9323e07433247f`.

This develops an infinite family with globally coupled observations, sparse
compatible updates, an exact general-update path and no event log. It is a
construction to investigate, not a claim of a new general convolution
algorithm or of superior engine performance. Its characteristic-two ring
identities, polynomial ideals and sparse polynomial evaluation are prior art.
The specific dynamic representation/cost combination is independently derived
here; fieldwide originality has not been established.

## 1. Model and the square-zero direction

Let F be any field of characteristic two, and let q >= 1 be an arbitrary
integer, not necessarily a power of two. The two logical arrays x,y have
length 2q. All their original point values and every coefficient of their
cyclic convolution are observable:

    h_k = sum_{j=0}^{2q-1} x_j y_{(k-j) mod 2q}.

Work in A = F[z]/(z^(2q)-1), and write the two halves as

    x = x0 + z^q x1,        y = y0 + z^q y1,
    sx = x0 + x1,           sy = y0 + y1,
    epsilon = 1 + z^q.

All half polynomials have degree < q. Since epsilon^2=1+z^(2q)=0 in A,

    x = sx + epsilon x1,    y = sy + epsilon y1.                 (1)

Both factors may change throughout a history. In particular, changing both
positions i and i+q in one factor by the same a adds epsilon a z^i.
The update spaces U=V=epsilon A have dimension q, have a basis of
two-coordinate columns, and obey U V=0. This is exact cancellation between
overlapping changes, not disjoint-address independence.

For every output k the associated bilinear matrix A_k is a permutation
matrix. In particular A_0 is invertible, so any pair of universally
compatible update subspaces for **all** output coefficients satisfies
dim U + dim V <= 2q, by ordinary nondegenerate orthogonality under A_0.
The displayed U,V attain 2q with both sides nonzero. This is a matching
dimension certificate within the declared model. It does not prove minimum
query cost or apply to arbitrary individual update pairs.

Unlike p independent two-value summary blocks, each h_k couples positions
from the entire array. The structure is one cyclic product with all its
coefficients observable.

## 2. Exact output decomposition, including the carry term

Let B = sx sy be the **ordinary**, untruncated polynomial product, of
degree at most 2q-2. Let

    r = (x1 sy + sx y1) mod (z^q-1).

Multiplication of (1) gives

    h = B + epsilon r,
    h_k = B_k + r_{k mod q},        0 <= k < 2q.                (2)

**Proof.** The high-high term is epsilon^2 x1 y1=0. Also
epsilon(z^q-1)=0, so either cross term may be reduced modulo z^q-1
after multiplication by epsilon. The base product B must remain ordinary:
its high coefficients are real contributions to the high half of h.
Equation (2) follows because epsilon r has the same coefficients in both
halves. This proves the identity for all input arrays, not only arrays with
sparse sx or sy.

**Retained failed simplification.** It is incorrect to replace B by the
cyclic-q product and copy that value into both halves. At q=2,
sx=sy=z and x1=y1=0, the true product is z^2. Its lower coefficient 0
is zero and upper coefficient 2 is one. The folded base product is 1,
which loses the carry. In particular, the vector-space split (1) must not
be silently treated as a split algebra R[epsilon]/epsilon^2 with the
degree-<q representatives forming a subalgebra.

## 3. A dynamic representation preserving every raw value

Store the q values of x1, the q values of y1, and sparse maps containing
the nonzero coefficients of sx and sy. Their current support sizes are
Sx and Sy. Zero coefficients are removed immediately. No h or r array,
event buffer, historical support, or previous version is stored.

The original values are recovered exactly by

    x_i = x1_i + sx_i,       x_{i+q}=x1_i,
    y_i = y1_i + sy_i,       y_{i+q}=y1_i.

An absent sparse entry means zero. Thus no identity needed by later raw
queries or arbitrary future updates has been discarded. The logical
state map is invertible; sparse encoding, not a false full-rank quotient,
accounts for any space reduction.

### 3.1 Every ordinary update is supported

For an arbitrary change (u0,u1) to the two positions i,i+q of x:

    x1_i <- x1_i + u1,
    sx_i <- sx_i + u0 + u1.                                  (3)

The y rule is identical. A single low-half change has u1=0; a single
high-half change has u0=0. If u0=u1, the sparse map is not touched.
Hence paired updates use one changed scalar coordinate, and an arbitrary
point update uses at most one high coordinate and one sparse-map entry.
The public general path never rejects an update for falling outside U or V.

The pair API declares its two addresses and deltas. For a caller supplying
an ordinary list of coordinate changes, parsing that list and combining
duplicate coordinates are input costs. There is no free dense-vector
membership oracle and no requirement to classify a whole transaction
before using (3). Sequential application is sufficient for this scalar
prototype; atomic publication to concurrent readers is a separate problem.

### 3.2 Lazy coefficient queries depend on current disagreement support

Set i=k mod q. Evaluate r_i from (2) as

    sum_{j in supp(sy)} sy_j x1_{(i-j) mod q}
      + sum_{j in supp(sx)} sx_j y1_{(i-j) mod q}.              (4)

For B_k, iterate the smaller of the two sparse supports, and look up the
other coefficient at k-j only if 0 <= k-j < q. This evaluates the
ordinary product coefficient and preserves the carry identified above.

With balanced search-tree sparse maps, the resulting deterministic bounds
are as follows. Field operations and index-word operations are separately
unit cost; q and addresses fit a machine word.

| Operation/resource | Bound in this representation |
| --- | --- |
| Stored scalar values | 2q+Sx+Sy; map keys, nodes and allocation overhead are additional |
| Construction from raw halves | 4q scalar input reads, O(q) additions, and sparse-map construction; the simple insertion implementation is O(q log(q+1)) |
| Original high-half query | one dense value read |
| Original low-half query | one dense read plus one sparse lookup, O(log(S+1)) time |
| Paired equal-delta update | at most one dense scalar RMW (one for nonzero delta); sparse support unchanged |
| Arbitrary point update | at most one dense RMW and one sparse-map update, O(log(S+1)) time |
| One h_k query | exactly Sx+Sy dense high-value reads; Sx+Sy+min(Sx,Sy) support visits; at most min(Sx,Sy) sparse lookups |
| Coefficient arithmetic | Sx+Sy plus at most min(Sx,Sy) field multiplications |
| Deferred mathematical cleanup | none: all stored values are current; actual map destruction/deallocation remains |

The query time is O(Sx+Sy+min(Sx,Sy) log(max(Sx,Sy)+1)); use the
constant one in zero-size/log boundary cases. No factor depends on the
number of previous updates. When Sx=Sy=0, every convolution output is zero
despite unrestricted dense high halves, and the query performs no value
reads. A sequence may leave this class through ordinary updates and return
to it; cancelled map entries are removed, so old disagreement leaves no debt.

This is a genuine locality statement for an unbounded parameter q. For
bounded Sx,Sy the representation has O(q) values and constant-cost paired
updates and coefficient queries, while x,y themselves can be dense.
It is not a uniform improvement over direct arrays. Generic updates can make
Sx=Sy=q; the algorithm remains exact, but its coefficient work and map
overhead can exceed a direct O(2q) coefficient dot product. Raw low-value
queries and ordinary point updates can also cost more than direct arrays.
These are costs of the chosen representation, not mathematical impossibility.

## 4. Exact residual dimension inside a compatible phase

There is a distinct metadata-only variant. If raw values remain in another
charged representation, or only convolution observations are requested,
freeze sx,sy and consider arbitrary paired changes to x1,y1. Let

    f=z^q-1,       d=gcd(sx,sy,f),       deg(d)=D.

The possible changes to r are the ideal generated by sx,sy in F[z]/f.
It has dimension q-D. Thus precisely q-D field symbols suffice for the
variable convolution residual, and over a finite field any deterministic
exact encoding with no extra value-dependent state needs at least
(q-D) log2(|F|) bits, rounded once at the end.

**Proof.** Bezout's identity in F[z] gives (sx,sy,f)=(d). Its image
modulo f is the ideal (d). The q-D polynomials
d,zd,...,z^(q-D-1)d are an independent basis of that ideal: their
degrees are <q, and a multiple of f of degree <q must be zero.
Conversely every residue in the ideal has such a representative, since
f is divisible by d. Every element is reached by allowed x1/y1 increments.
Multiplication by epsilon maps a degree-<q polynomial r injectively to
the repeated vector (r,r), so no further output information disappears.
Counting distinct residuals proves the finite-field lower bound.

This supplies a concrete polynomial certificate of the fixed derivative
rank, valid while **both factors** change. A unit among sx,sy gives full
residual rank q. If both vanish, d=f and the rank is zero. If q is a
power of two, f=(z+1)^q and D is the minimum of their (z+1)-valuations
and q. The general-q statement does not require this special factorization.

Rank minimization still does not prove sparse updates or sparse decoding
in the d,z d,... basis. Polynomial division, new gcd computation after a
general update, and conversion to a changed ideal must be charged. The
fully general raw-value construction in Section 3 avoids these changes by
using one fixed coordinate split, at the cost of retaining all raw state.

There is a sharp online separation. Start with sx=sy=0: the compatible-phase
residual rank is zero. One ordinary low-half update making sx=1 changes
d from f to 1, so the residual rank becomes q. Nevertheless (3) modifies
one sparse entry, and a subsequent coefficient query reads one high value
of y1. This does not contradict the rank bound: the high arrays, and thus
the q newly relevant distinctions, were retained throughout. An enormous
change in a phase's observable rank need not force a full materialization
when its information is already available in a different representation.

## 5. Direct relation to sufficient information and future updates

The two representations answer different questions and must not be merged
into a misleading space claim.

In fact raw-point queries are not necessary for the full future-information
lower bound. With all convolution outputs observable and arbitrary point
increments legal, compare a state's outputs before and after x_0+=1. Their
difference is exactly y. The analogous experiment y_0+=1 reveals x.
Consequently any distinct pair (x,y) has some distinguishing future, even
when its current h agrees. This is proved and counted in
`FUTURE-OBSERVABILITY.md`, Theorem 7. Within the sx=sy=0 class there are
|F|^(2q) future-distinguishable states, so the 2q retained high values attain
the exact scalar information dimension on that class. Keys and sparse-map
metadata still count for nonzero support classes.

- In a fixed compatible phase, sx,sy and the base B are invariants. The
  output residual has q-D dimensions. A repeated event history is irrelevant.
- When every raw point is observable and arbitrary future updates remain
  legal, the high halves cannot in general be discarded merely because the
  current product has rank zero. Section 3 retains them and supports these
  future distinctions exactly.
- A sparse current-state support is sufficient to evaluate (4), even if
  that support grew, shrank and cancelled many times. No old sparsity pattern
  or event history is needed.

For example, sx=sy=0 makes the current product identically zero. A later
single ordinary low-half update can make one of the hidden dense high
halves observable through a coefficient query. A zero-dimensional current
product summary is therefore not a valid replacement for the full state
under that expanded update language. `FUTURE-OBSERVABILITY.md` provides the
general criterion; `BOUNDARIES-AND-PRIOR-ART.md` distinguishes new rank from
the raw reads required to restore a discarded direction.

## 6. Prototype, field model and evidence plan

`prototype/src/cyclic.rs` implements the Section 3 representation with safe
Rust 1.100.0 / Edition 2024, BTreeMap supports and owned high arrays. Input
low halves are borrowed during construction; high arrays are moved into the
representation. Queries borrow the stored state and never materialize the
full convolution. No payload cloning, event log or unsafe code is needed.
The u64 XOR/AND arithmetic is 64 independent GF(2) lanes, not multiplication
in GF(2^64). Field-rank claims refer to each scalar lane.

The prototype supports fixed logical length with unbounded update histories;
it does not implement dynamic key allocation, TTL, transactions across
native objects, concurrent publication, reclamation or durability. These
remain later mathematical/engineering tasks, not criteria for rejecting the
present construction. Sizing a new array requires explicit reconstruction.

After publishing a reviewed source freeze, check all GF(2) states for
q=1,2,3; verify full coefficient equality against an independent direct
convolution; check all single-coordinate binary updates in those states;
then execute deterministic 64-lane histories with paired and unrestricted
updates for q=3,7,16,63,256. Retain compact counts, seed/source identity and
the carry counterexample. No hardware timing or old benchmark is required.

## 7. Prior-art boundary and next mathematical questions

The polynomial model of cyclic codes and repeated roots is classical.
Castagnoli, Massey, Schoeller and von Seemann, *On Repeated-Root Cyclic
Codes*, IEEE Transactions on Information Theory 37(2), 1991, pp.337-342:
<https://www.isiweb.ee.ethz.ch/archive/massey_pub/pdf/BI433.pdf>.
Inspected Sections I-II and the displayed repeated-power/Hamming-weight
identities in Section III. In particular, the polynomial generator/dimension
description and characteristic-p repeated factors are not discoveries here.
The elementary cyclic-convolution/split identities above are self-contained
and do not require any recent paper or Lean theorem as a premise.

DBSP's bilinear delta rule and dynamic linear-data-structure/circuit
correspondence are already credited in the parent construction reports.
The present task-specific cost theorem should be compared with dynamic
compressed convolution and representations of repeated data before any
substantive originality claim. A targeted search finding no identical
statement would not prove novelty.

Next discriminators:

1. Can the ideal rank q-D and sparse current disagreement be exploited
   simultaneously without expensive division or query densification?
2. Can one generalize the square-zero cover to higher nilpotence while
   charging all carries and retaining bounded point-query support?
3. Can exact native metadata obligations exhibit this characteristic-two
   symmetry without restricting their public semantics?
4. Can support changes use a representation with better worst-case
   locality than BTreeMap while retaining exact general updates? This is
   an implementation question, separate from the proved cancellation.

The program remains active. Neither this prototype nor its eventual finite
checks resolve those questions.
