# The next finite question: remove the graphic restriction

Status: mathematical normalization derived; **no new search has run**. This
preserves a concrete expansion beyond the proved column-weight<=2 obstruction.
It is not an assertion that H=5 is feasible or impossible in the larger model.

## 1. Why this is a distinct question

The certificate in [GRAPHIC-OBSTRUCTION.md](GRAPHIC-OBSTRUCTION.md) rules out
H=5 only when every column has at most two nonzeros, equivalently when the
stored linear hints have a graphic representation on at most six vertices.
The result does not decide arbitrary five-row binary encodings. Removing the
sparsity constraint can reduce storage while increasing update fanout; that
tradeoff is mathematically meaningful before an engine application is known.

Retain the twenty independent scalar inputs indexed by three-element subsets
of {0,1,2,3,4,5}. Query s may read all hints and raw x_t only when
|s intersect t|<=1. Hints remain fixed and linear over GF(2); exact decoders
may otherwise be arbitrary. There is no new side state, transcript or input
restriction. This changes only the allowed column weight.

## 2. Simultaneous primal/dual normalization

Let A_r={0,1,r}, r=2,3,4,5. A successful representation has columns g_A_r and
linear decoding functionals q_A_r with

    q_A_r(g_A_t) = 1 if r=t, otherwise 0.

The existence of these functionals follows from the same indistinguishability
criterion used in the bridge proof; it does not assume a linear query
implementation. Consequently the four anchor columns are independent and
the four functionals are independent.

Let Q be the 4-by-5 matrix of those functionals. Its kernel has dimension one.
Choose its nonzero vector z. The matrix

    M = [ g_A_2 | g_A_3 | g_A_4 | g_A_5 | z ]

is invertible. Indeed, applying Q to a zero linear combination of these five
columns forces the first four coefficients to zero, after which the last is
zero because z is nonzero. Change hint coordinates to G'=M^(-1)G. Then

    g'_A_2=e_1, g'_A_3=e_2, g'_A_4=e_3, g'_A_5=e_4,
    q'_A_r = q_A_r M = (corresponding standard coordinate, 0).

This basis change preserves information and the existence of exact decoders.
It need not preserve update fanout, individual query supports, or weighted
per-hint read cost. In particular it does not preserve column weight, which
is why it is valid for the present unrestricted existence question and cannot
be used to prune a weight-two or weight-three search.

## 3. One normalized finite instance

For each middle triple B_{i;rs}={i,r,s}, i in {0,1} and r,s in {2,3,4,5},
both anchor queries A_r and A_s forbid it. Hence its normalized column has
zero in the two corresponding anchor coordinates: zero-based positions r-2
and s-2 among the first four coordinates. (The fifth coordinate is the free
coordinate.) Its other two anchor coordinates and fifth coordinate are
unrestricted, except that the column cannot be zero.

Thus an unrestricted H=5 existence question reduces to:

| Labels | Count | Normalized column domain |
| --- | ---: | --- |
| A_r={0,1,r} | 4 | four fixed standard basis vectors |
| B_{i;rs}={i,r,s} | 12 | seven nonzero vectors with anchor positions r-2,s-2 zero (zero-based); fifth coordinate free |
| C contained in {2,3,4,5} | 4 | all 31 nonzero five-bit vectors |

For every target s, require

    g_s not in span{g_t : t!=s and |s intersect t|=2}.

Any successful original encoding gives a normalized assignment of this form;
any assignment passing all twenty span conditions yields exact decoders in
the original finite access model. This is an equivalence, not merely a
necessary relaxation. The unpruned domain product is 7^12 * 31^4, but a future
search can reject a partial assignment as soon as an assigned target falls
in the span of its already assigned forbidden neighbors. Such a failure is
monotone under adding columns. A complete certificate must still justify all
branch coverage and any further symmetry reduction.

No executable solver has yet been prepared or run for this expansion. Before
execution, publish source, an independent certificate checker, the exact
limits, failure handling and recovery instructions. A solver UNSAT or timeout
alone cannot settle the question. A SAT witness must be independently checked
on all basis inputs, including the allowed raw cancellation coefficients.

## 4. A stronger structural consequence of the existing certificate

If an unrestricted H=5 witness exists, its binary column matroid must be
**nongraphic**. This follows without classifying all binary matroids.

Suppose instead its dependence structure were that of some graph. Its rank
is at most five. Discard isolated graph vertices and identify one vertex
from each connected component; this does not change which edge sets form
cycles and yields a connected graph with at most rank+1<=6 vertices. Its
reduced binary incidence representation has at most five rows and column
weight at most two. Recoverability depends only on whether a target column
is spanned by the forbidden neighbors, so it is unchanged by this graphic
representation. Padding with zero rows would contradict the accepted H=5
certificate.

Consequently a successful five-hint code would provide a sharply identified
reason why the graphic approach failed: it would require a nongraphic binary
dependence structure. No hint-basis change could make all its columns have
weight at most two while preserving the same information. This is a
representation obstruction, stronger than observing that one chosen basis
has dense columns. It does not specify the attainable minimum maximum column
weight, average fanout, or charged query cost.

## 5. Required outputs of a follow-up investigation

A positive result should retain the complete normalized matrix, independent
query coefficients, all scalar read supports, support-list space and update
fanout before and after useful basis changes. A negative result should retain
a complete certificate or an inspectable mathematical proof. Either outcome
should distinguish fixed linear scalar encodings from vector/block coding,
nonlinear stored hints, correlated data, adaptive representations and dynamic
side state.

The result would be a local mathematical advance for this investigation even
if direct indexed reads remain cheaper in the unrestricted ordinary-array
model. Generalization across Johnson parameters, forbidden-set systems and
nongraphic matroids is a separate research objective. Native-object lifetime,
coherent publication, exact TTL and durability need additional constructions
before any full-engine interpretation.
