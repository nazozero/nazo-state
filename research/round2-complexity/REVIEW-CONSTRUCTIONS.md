# Independent review of the constructive transfer and optimal decoding lemmas

Date: 2026-11-29. Reviewer: the internal numerical-validation researcher,
separate from both document authors. The review reads only this investigation;
no other concurrent round-two candidate is included. No experiment, solver,
exhaustive search or new program was executed for this review.

**Disposition: the self-contained mathematical deductions are accepted within
their explicit models.** They are constructive research results with useful
next questions. They do not depend on favorable prototype timings or a
complete engineering implementation. No originality or broad storage lower
bound is certified here.

## Reviewed documents

| Path relative to this directory | SHA256 |
| --- | --- |
| `CONSTRUCTION-TRANSFER.md` | `ccb6e3e7e6617aa9c0f4cf3ac8918304be1313f743a036d84b57f627d049a620` |
| `GRAPHIC-DECODING.md` | `6ccf1b48afe8c7b5388fd330a59298141067b1cdbcab0bf1e795e05d37b1aac1` |

This review independently verifies the local proofs, witnesses, scope and cost
interpretation. It does not independently rebuild the cited large Lean
closure or recertify every external manuscript theorem. The external-source
inspection/version record remains `sources/transfer-followup.json` and the
citations in the construction document. A source theorem about a static pair
is not imported as a dynamic-update theorem.

## 1. Shared-product sensitivity and coordinate reduction

Write h(x,y)=M((E x) odot (F0 y)) over a field. With y fixed, the function is
linear in x, with matrix K_y=M diag(F0 y) E. Distributivity therefore gives
the exact increment K_y u. For a nonzero coordinate delta, scalar
multiplication cannot turn a nonzero field element into zero; the number of
changed original box coordinates is exactly the nonzero count of that column.
This statement includes cancellations after M. It does not count all
syntactic leaf incidences as obligatory stores.

The two-factor expansion has exactly three terms: the increment in the first
factor, the increment in the second, and their bilinear cross term. The stated
one-leaf zero-to-one example correctly proves that the cross term cannot
generally be dropped. A later construction making it vanish on particular
update subspaces would have to prove a genuine algebraic restriction. That is
a productive next discriminator rather than a tuning problem.

For allowed x increments in im(B), the set of possible box changes is the
subspace V=im(K_y B). Any invertible coordinate change preserves its dimension
r. If all changes touch a fixed set of s coordinates, the transformed V is
contained in the span of those s axes, so s>=r. Conversely, a basis of V
extended to the whole hint space gives an invertible transform sending V onto
the first r axes. Both the upper and lower arguments are correct, including
r=0 and a rank-deficient B.

The lower bound concerns the **union of potentially changing coordinates in
one fixed invertible representation**, not maximum per-operation fanout over
all representations or CPU time. An expanded representation, noninvertible
quotient with changed observables, phase change, or additional side
information requires a different model. The document makes this distinction.
Transforming decoder rows can make queries dense, and finding coefficients
for u in im(B) can cost work; both are explicitly charged.

For the witness h=(x1+x2,x1+x3,x2+x3), an increment (a,a,0) gives
(0,a,a) over GF(2). The proposed z=(h1,h2,h2+h3) is an invertible map of the
three ambient hint coordinates and changes only z2. Reconstructing h3 as
z2+z3 is exact. The witness proves that fanout in the *original* box basis is
not an invariant obstruction. It promises no concurrent publication scheme
or simultaneous reduction in all query costs.

## 2. Residual quotient and information accounting

For R=A G B of rank r over GF(q), choose independent rows C spanning row(R).
Every row of R is a linear combination of those rows, so R=L C. The retained
state s=C a supports exact updates by C delta and queries by L[j,:]s. Rank(C)
is r, so it realizes q^r states; rank(R)=r also gives q^r different answer
vectors. Any two parameters with distinct answer vectors must be encoded
differently. Thus every exact fixed-width deterministic encoding in the stated
no-extra-residual-information model needs at least ceil(r log2(q)) bits.
Nonlinear decoding does not change that count.

The sufficiency statement uses r field symbols. For non-power-of-two symbol
representations this should not be confused with r times a separately rounded
bit count; the document's lower bound is correctly rounded only after taking
log2 of all q^r states. GF(q) already implies that q is a prime power.
Variable lengths or addresses could otherwise encode information, and the
model correctly includes such metadata in its bounded state count.

The state dimension depends on distinct observable residual effects, not the
number of events that produced them. This supports the claim that one can
eliminate event-count-dependent scans in principle. It does not show that both
C columns and L rows are sparse. Coefficient storage, basis construction,
update support and query support remain necessary terms. The field-arithmetic
cost is also separate from a binary word-lane implementation.

For an expanded query ell a, exact recoverability from C a is equivalent to
ell belonging to row(C). The standard pairing between row vectors and column
vectors is nondegenerate even in characteristic two, so an ell outside
row(C) has a witness v in ker(C) with ell v nonzero. Then a and a+v cannot
be distinguished by the retained state. The stated parity example is correct.
This is an iff for the subsystem with no other residual copy; it is not a
restriction imposed on all engine APIs.

## 3. What really can remove a final maintenance pass

If s=C a is the permanent exact representation of all required observations,
there is no accumulated repair debt merely because updates continue. A final
flush back into an obsolete representation is not mathematically mandatory.
That observation correctly escapes an artificial obligation of the literal
append-only prototype.

If the endpoint contract additionally requests all original hints, the
observation family has changed and must be included in the representation
problem. Memory destruction, safe native lifetimes and durable effects are
independent obligations. The document keeps them in the operational ledger.
This is the correct separation between removable representational work and
observable semantic work; current timing cannot settle it.

The logical-state count binom(U,n) times 2^(n(b+t)) is also correctly conditional
on independent payload/deadline choices that later observations distinguish.
For an observation model identifying expired deadlines or constraining them,
the count would change. The text explicitly states the condition and excludes
native identity, retained versions and allocator state from that simple model.
It does not infer practical compressibility of arbitrary values.

## 4. Weighted-cut decoder theorem

For a fixed linear graphic representation, a hint subset W yields the XOR of
data edges crossing its cut. Feasibility requires exactly the target among
forbidden raw labels to cross. Every other crossing label is allowed and must
be cancelled by reading its raw cell. Thus the displayed vertex-plus-edge
cost supplies a valid fixed decoder for every feasible W, including parallel
edges and zero-cost reads.

The adaptive/nonlinear lower bound is also sound. Fix an actual terminating
transcript. If the target unit vector is outside the span of the observed hint
rows and observed raw unit vectors, a common-kernel vector changes the target
while preserving every observed cell. On the perturbed input an adaptive
algorithm follows the same sequence: induction on its observations keeps
all internal branches and selected addresses identical. It then gives the
same answer to two different required outputs, contradicting exactness.

A row-span expression of the target selects a subset of the actually read
hint rows and requires every allowed crossing raw cell among the cells
actually read. Nonnegative weights make the selected subset's cost no greater
than the actual transcript cost. This proves the same lower bound for every
transcript, not just for the worst input, and a fixed cut decoder attains it.
Negative read weights, nonlinear *stored hints*, free value-dependent
transcripts, batch/cache-line reads and data-dependent weights would require
new premises. The theorem correctly excludes them. The u64 extension is
valid by restricting independent inputs to one bit for necessity and applying
the cut XOR bitwise for sufficiency.

The randomized sentence is appropriately scoped to fixed randomness that is
correct for every input; it does not claim correctness for arbitrary bad
random choices. Deterministic exact decoding suffices for the main theorem.

## 5. Minimum-cut construction and costs

Contracting all forbidden non-target edges makes every feasible W a union of
components. If the target endpoints coalesce, no separating cut exists.
Otherwise the target components must have opposite assignments, while the
ground component is unselected. Testing both orientations when ground is a
third component covers all choices; with ground at an endpoint the only
permitted orientation is correctly selected.

The component unary cost sums the nonground hint weights. The directed arc
C->sink charges it exactly when C is selected. An allowed raw edge contributes
its weight exactly when its endpoints separate; two opposing arcs model that
undirected cut cost once, not twice. Parallel capacities may be combined for
optimization but the corresponding read labels must all be retained in the
resulting plan.

For finite nonnegative capacities, M=1+sum(a)+sum(b) exceeds every unforced cut
cost. A feasible assignment of forced sides exists after incompatible
coincidences are rejected, so an optimum never pays a forcing arc. Source-to-
component arcs force selected components; component-to-sink arcs force
unselected ones. The orientation and ground bookkeeping are correct. A
rational/integer implementation needs exact arithmetic, as the text notes.

The requested cost-model clarification was incorporated into Section 4 and
is present at the reviewed hash: the O(H+|E|) graph-build bound assumes that G
is already provided as sparse endpoint lists and the query's allowed/forbidden
partition is accessible. Reading a dense H-by-|E|
bit matrix and finding its nonzeros is extra preprocessing and can take
Omega(H|E|/w) word inspections. This does not affect the cut theorem. With the
sparse graph as input, the stated component, arc and plan-size costs are
correct; the cost of one or two chosen minimum-cut algorithms must still be
added with their capacity-bit model.

The minimum-cut relation removes an exponential decoder-plan enumeration for
this fixed representation. It does not minimize G jointly, remove raw reads,
reduce update fanout, make plan storage free or settle dynamic reconfiguration.
These distinctions are preserved in the document and are useful foundations
for the next step.

## 6. Accepted research input and next discriminators

The accepted results are: exact bilinear sensitivity with cancellations;
minimum ever-changing coordinate dimension under an invertible phase-fixed
basis; exact residual-state rank/count and query-expansion criterion; and
optimal charged decoding of a fixed graphic hint matrix via weighted cut.
All are scoped mathematical tools. None is rejected for absent full-engine
integration or current prototype performance, and none establishes a new
general lower bound or an originality claim merely by recombining prior art.

The next substantive questions are whether the thin-product structure admits
simultaneously sparse update/observation factors, when cross terms vanish on
nontrivial update subspaces, how observable families can change without losing
future answers, and whether representation/decoder plans can be optimized
jointly beyond the graphic class. An explicit positive factorization, a
mathematical obstruction or a complete independently replayable certificate
would discriminate these questions. Retuning an already measured loop would
not answer them.


## 7. Additional review: unrestricted normalization and constructive extensions

The same independent reviewer examined the following further documents without
executing any program. The conclusions below concern mathematical existence,
identities and certificate soundness. No new timing or solver report is used.

| Additional inspected document | SHA256 |
| --- | --- |
| `NONSPARSE-NORMALIZATION.md` | `b3561c2419e9281fe23daed8b5cf3d558c5f8beca565847640531d2c083a4951` |
| `CONSTRUCTION-EXTENSIONS.md` | `da24f4d9eb0d438e09eb719c6c2e424968a35505814ac3eafec56bd1a9bc5403` |

### 7.1 Simultaneous primal and dual basis

For the four anchors, exact recovery gives functionals q_r with q_r(g_t)=delta_rt.
This implies both the four columns and the four functionals are independent.
Q consequently has rank four on the five-dimensional ambient hint space;
ker(Q) has dimension one. If z is its nonzero member, applying Q to a linear
relation among the four columns and z first eliminates all four column
coefficients and then the z coefficient. M is therefore invertible even if
the full original hint encoding has rank only four.

The transformed column matrix M^-1 G and transformed query rows q_r M have
the displayed simultaneous standard form. No assumption that the executable
decoder was originally linear is required; its separating functional exists
by the already reviewed exact-observation criterion.

The twelve middle columns are forbidden to exactly their two corresponding
anchors, so they have zeros in those two **anchor coordinates** and seven
nonzero choices for their three free coordinates. The four remaining columns
have 31 nonzero choices. Four fixed columns plus these domains and all twenty
span-separation tests are necessary and sufficient, not a one-sided relaxation.
The simple product count is 7^12*31^4. Adding forbidden columns only grows a
span, so the proposed partial-assignment failure rule is monotone.

The labels r,s run from 2 through 5, while the first four physical coordinates
are positions 1 through 4. The source now explicitly uses corresponding anchor
coordinates at zero-based positions r-2,s-2, with the fifth coordinate free.
I inspected and accepted this clarification and the added warning that the
normalization does not preserve update fanout, query supports or weighted
hint-read cost. These were indexing/scope clarifications, not missing
conditions in the mathematical domain argument.

This normalization preserves information, hint count and recoverability. It
does **not** preserve column weight, query support or weights attached to
individual physical hint cells. It therefore cannot normalize a bounded-
sparsity or weighted optimization problem without a separate invariance proof.
The unrestricted finite existence problem has no such extra budget, so the
normalization is sound there. No search result is claimed.

### 7.2 Nongraphic consequence of the accepted certificate

If a successful unrestricted five-hint matrix had a graphic column matroid,
its independent/dependent column sets could be represented by labeled graph
edges. Recoverability of each target depends only on the corresponding
closure relation, so this replacement preserves every query condition.
Zero-column loops cannot occur in a valid code.

A graph of rank at most five can be made connected by identifying one vertex
from each nontrivial component; isolated vertices are immaterial. This one-
vertex join creates no new simple cycles across components, so the edge
matroid is unchanged. The resulting number of vertices is rank+1, at most
six. A reduced binary incidence matrix then gives at most five hint rows and
column weights at most two; pad zero rows if necessary. This contradicts the
complete graphic certificate.

Thus any unrestricted H=5 witness must have a nongraphic binary column
matroid. The conclusion is stronger than observing density in a particular
basis, but it does not prove that such a witness exists or fix its attainable
fanout. No classification of all binary matroids is assumed.

### 7.3 Mixed-term cancellation and maximal partner

For summaries x^T A_l y and update bases u=B a, v=C b, the mixed term is
a^T B^T A_l C b. It vanishes for all a,b iff every entry of B^T A_l C is zero;
coefficient basis vectors prove necessity. This holds over every stated field
and for arbitrary old x,y. For fixed B, stacking B^T A_l gives Q_U, and its
kernel is the unique largest compatible right-update space. Rank-nullity
gives the claimed dimension. Constructing and checking a nullspace basis
provides an ordinary exact witness, without a solver truth value.

Distinct coordinate labels alone do not ensure cancellation for an off-
diagonal form; the x1*y2 example correctly demonstrates the distinction.
Correlated subspaces can instead cancel even when coordinate supports overlap.
Recognizing a certified transaction, converting its coefficients, and handling
all other transactions are explicitly separate obligations.

### 7.4 Dimension identity and finite paired certificate

For a fixed V, compatible U is exactly a subspace of A(V)^perp. The standard
coordinate pairing is nondegenerate over any field, so the largest possible
U has dimension n-dim A(V). Maximizing proves

`max(dim U+dim V)=n+max_V(dim V-dim A(V))`.

This direct proof is accepted independently of any recent noncommutative-rank
algorithm. In the square case, substituting the stated shrunk-subspace
characterization of ncrk gives 2n-ncrk. The objective includes zero subspaces;
its optimum alone does not guarantee positive freedom in both factors. The
explicit family below does attain positive freedom in both.

For a concrete Z=sum A_l tensor T_l, the subspace V' tensor F^d maps into
A(V') tensor F^d. Rank-nullity on that restriction gives kernel dimension at
least (dim V'-dim A(V'))d when positive, and the resulting global rank upper
bound remains valid when the expression is nonpositive. Therefore a concrete
rank lower certificate of (n-c)d bounds every competing shrinkage by c.
A matching V with shrinkage c proves the dimension optimum. A nonzero minor
of that size is sufficient for the needed rank lower bound; the supplied V
already imposes the matching upper bound. The document's exact-elimination
option also works. Existence of small blow-ups or fast discovery is not
silently imported into the proof.

For the two-coordinate example, A1=I and A2=swap preserve span((1,1)) over
GF(2). U=V=that line are orthogonal, W=V and c=0. Choosing d=1, T1=1,T2=0
gives Z=I2 and certifies the optimum dim U+dim V=2, attained with each
factor nonzero. The certificate and the witness agree.

The entire-product calibration is also correct: every row of every u spans
R; every column of every v must belong to R^perp. Thus U lies in N copies
of R and V in N copies of R^perp, giving dim U+dim V<=ND. Taking those full
spaces attains equality. This is a calibration for universal uv=0, not for
arbitrary selected summaries or the entire storage problem.

### 7.5 Positive cancellation and invariant-summary family

For the two summaries and updates (a,a),(b,b), both cross terms are ab+ab=0
in GF(2). Expanding the two first-order terms gives the same gamma in both
summaries. Consequently z1=h1 changes by gamma while z2=h1+h2 remains fixed.
The transform is invertible and h2 is recovered from z1+z2; z2 is not assumed
zero. Initialization, raw changes and classification remain charged.

The u64 expression is valid lane by lane with XOR and AND. The document
correctly avoids treating the resulting word algebra as a field for rank
arguments. Disjoint pairs give an exact parameterized family with p changing
and p invariant summaries for arbitrary old state, not a sampled phenomenon.

There is also an immediate matching certificate for this parameterized family:
its p identity-block summary matrices sum to I_(2p). With d=1, use T_l=1 for
those blocks and zero for the swap blocks. Then Z=I_(2p), while U=V spanned
by each pair's (1,1) has p+p dimensions and zero shrinkage. Thus 2p is the
optimal total compatible dimension for this fixed summary family, not merely
a feasible value. This observation was sent to the authors as a possible
explicit strengthening; no program or external theorem is required.

### 7.6 Six-incidence quotient and odd-k qualification

For triples on six coordinates, each datum appears in three complementary
sets and three incidence sets. Therefore XOR_i h_i=h0 and, for z_i=h0+h_i,
XOR_i z_i=h0. These relations recover both representations from each other.
Summing z_i over a query triple gives coefficient |S intersection T| mod2,
which is one at Johnson distances zero and two, and zero at one and three.
Cancelling exactly the nine distance-two raw slots gives the stated decoder.
The counts 7->6 stored hints, 4->3 hint updates and 13->12 query value words
are correct for these representations. They do not include raw updates or
support addresses as free operations.

If a linear combination of the six incidence rows is zero on every triple,
comparing two triples with a common pair forces any two row coefficients to
be equal. A triple then forces that common coefficient to zero in GF(2).
The six rows have rank six. This proves that preserving this entire hint
information cannot reduce it further; it does not exclude a different five-
hint fitting matrix with different side-information use.

The same parity conversion for d=1 applies to odd k>=3. The lower bound k>=3
is needed because the original model requires d<k; k=1 is not an allowed
instance. That requested qualification is present in the inspected document.
For odd k, even Johnson-distance coefficients survive and the original
(k+1)-hint truncated expression becomes k incidence hints, leaving the same
far-data correction. The even-k conclusion is correctly not asserted.

**Additional review conclusion:** all substantive deductions above are
accepted in their stated models. Index labels and the odd-k domain must stay
explicit. The prior-art attribution remains appropriate; no claim of a novel
noncommutative-rank theorem, new incidence code, new general storage bound or
hardware improvement follows from this review.


## 8. Final addendum: projection barrier for every odd k>=3

The added six-incidence projection proof in `CONSTRUCTION-EXTENSIONS.md` was
independently checked and accepted. Its neighbor equations uniquely force
q=1_S for a target triple. Its row-space argument consequently rules out any
proper fixed linear projection of these six hints, even with all allowed raw
side information and arbitrary exact decoding. This is stronger than merely
preserving the entire original hint vector by a rank argument.

The same proof has the following parameterized form, derived independently
in this review and checked by the root researcher. Let k>=3 be odd, d=1, and
let I be the 2k-row incidence encoding of all k-subsets of [2k]. Query S
cannot read its own raw cell or a Johnson-distance-one raw cell, but may read
all farther raw cells. Suppose hints are replaced by P I x for a fixed
linear matrix P over GF(2).

An exact decoder, including a nonlinear adaptive one, supplies a linear
recovery equation by the observed-information kernel argument. Its induced
coefficient vector q on the original incidence rows must satisfy

`q dot 1_S = 1`,

`q dot 1_(S minus {i} plus {j}) = 0` for i in S and j outside S.

Subtracting, equivalently XORing, each neighbor equation with the target gives
`q_i+q_j=1` for every such pair. Therefore q has one constant value alpha
inside S and another beta outside, with alpha+beta=1. The target equation is
k alpha=1, so oddness forces alpha=1 and beta=0. Thus **q=1_S is unique**.

These k-subset incidence vectors span GF(2)^(2k). To verify this, let a be
orthogonal to every one. For any distinct i,j choose k-1 common coordinates
outside {i,j}, possible because 2k-2>=k-1. Comparing the two corresponding
k-subsets gives a_i=a_j. All coordinates equal a common value, and the sum
on an odd-sized subset forces that value to zero. The orthogonal complement
is zero, proving the span assertion.

But the induced q of a projected-hint recovery equation belongs to row(P).
Every 1_S would have to belong to that row space, hence `rank(P)>=2k`.
No proper rank reduction of this incidence family preserves all exact queries,
even when every allowed raw datum may be reread. The statement includes
initial hints formed from arbitrary independent inputs; it introduces no
restrictions on their values or on decoder computation.

This result is deliberately a **projection-family** barrier. It does not
exclude a different fitting matrix with a different row space, nonlinear
stored hints, vector/block encodings, added state or altered forbidden sets.
It does not settle the unrestricted five-hint existence problem at k=3.
The odd-k and d<k qualifications are necessary to the claimed family.

### Latest inspected identities after the precision fixes

- `NONSPARSE-NORMALIZATION.md`: `e58cd70f7cc5e2ea19864f3f881566453f86c01bbbe487a51e7d43ac813d450e`.
- `CONSTRUCTION-EXTENSIONS.md`: `37bf8647597c163b8b8e7e2de542dae8a330d6b8f452d9a60dbabf81d19eb3a1`.

All local proofs in Sections 7-8 were checked without executing a search or
benchmark. The p-pair optimum 2p in Section 7.5 and this odd-k projection barrier
are exact parameterized deductions, not empirical extrapolations or claims
of new general complexity theorems.
