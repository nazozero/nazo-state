# Future-observable quotients and persistent compatible coordinates

Date: 2026-11-29, Asia/Shanghai. Parent checkpoint:
`2b4febf6b64767eca4e4682d3c9323e07433247f` (C13). Issue #24, within the
independent #19 investigation. Only this investigation and public prior art
were read. The old 228-case screen and its certificates were not rerun.

**Status:** self-contained proof draft; independent review and bounded checks
are tracked separately. These are algebraic component results, not a native
state-store implementation or a hardware comparison. No fieldwide originality
claim is certified. The observability closure in Section 2 is established
systems/automata mathematics; finite differences are established incremental
view-maintenance mathematics. The useful continuation here is their exact
application to the residual representation, the persistent-coordinate theorem
in Section 4, and the tight finite-field classification in Section 5.

## 1. The missing condition in a current-query quotient

For a fixed matrix R, retaining Cx with row(C)=row(R) gives the minimal linear
state for the answers Rx. That does **not** show that Cx can be updated after
an allowed transformation of x. A difference invisible now may become visible
later. This distinction is relevant even when the immediate query matrix has
rank one, all updates are permutations, and the computation is exact.

For example, let x be an arbitrary vector in F^n, query x_1, and permit the
cyclic rotation (x_1,...,x_n) -> (x_2,...,x_n,x_1). The present answer has one
field coordinate, but successive legal rotations expose every initial
coordinate. A permanently sufficient source-free state requires n independent
field coordinates. This does not force a rotation to move n values: an offset
can implement its representation. It is an information obstruction to
discarding the other coordinates, not a time lower bound for rotation.

Three questions must therefore be separated:

1. Which current distinctions can any legal future observation reveal?
2. Can the resulting quotient be updated without another copy of the state?
3. Can those quotient updates and queries be performed locally?

The first two have exact algebraic answers below. The third depends on sparse
bases, coefficient access, and raw-state rescue costs. See
`BOUNDARIES-AND-PRIOR-ART.md` for the exact systematic-read criterion and its
planning complexity; low missing rank alone does not imply cheap rescue.

## 2. A finite contract of affine updates

### 2.1 Model

Let F be a field. A public finite directed graph describes allowed operation
modes. At mode p the logical algebraic state is x in F^(n_p), and the immediate
observations are the rows of a fixed matrix R_p. An edge e:p->q performs

    x' = T_e x + B_e a + b_e,

where T_e has size n_q by n_p, the input a is supplied by the operation, and
the matrices and constant b_e are fixed public data. Zero input is allowed.
The mode graph is a declared operation contract, not a prediction of which
requests the user will make. All x in the stated space are admissible initial
states at the mode for the counting theorem. Restricting reachability may
change the count and requires a separate argument.

The contract can describe a reset, a change of query family, or a change in
dimension. It does not silently include state-dependent guards. If whether an
edge is legal reveals a state-dependent predicate, that observation must also
be modeled. Exogenous mode identifiers are public; value-dependent routing,
addresses or mode choices are part of an implementation's counted state.

Two states at the same mode are future-equivalent if every legal finite
continuation with the same supplied inputs yields the same observations.
Queries may be interleaved at all modes. This definition also covers a client
choosing later commands from earlier answers: equal answer prefixes force
the same choices until a distinguishing answer appears.

### 2.2 The closure and its exact quotient

For each p, define W_p as the span of every observation row pulled backward
along a legal future path starting at p. The empty path includes row(R_p).
For e_1,...,e_k ending at q, such a row is

    r T_(e_k) ... T_(e_1),   r in row(R_q).

Equivalently, the family (W_p) is the least solution of

    W_p = row(R_p) + sum_(e:p->q) W_q T_e.                 (1)

It can be found by starting with row(R_p) and repeatedly adjoining the
right-hand side. Every proper increase raises the sum of dimensions by at
least one, which is bounded by sum_p n_p. An iteration with no increases is a
fixed point; induction on path length proves that it contains precisely all
finite-path pullbacks. This proves termination without enumerating all paths.
It does not promise inexpensive Gaussian elimination or sparse bases.

**Theorem 1 (exact future quotient).** Let E_p have independent rows spanning
W_p, with r_p rows. Then:

* x and x' at p are future-equivalent exactly when E_p x = E_p x'.
* The state z=E_p x has closed affine transitions. For every edge there is a
  matrix K_e satisfying E_q T_e = K_e E_p, and

      z' = K_e z + E_q B_e a + E_q b_e.                  (2)

  Immediate queries are R_p x=D_p z for a fixed D_p.
* Over a finite field F_q, any exact deterministic bounded representation
  with no additional state-dependent source requires at least
  ceil(r_p log2(q)) bits at mode p. This lower bound allows nonlinear
  encodings and decoders, and counts all value-dependent metadata.

**Proof.** The difference between executions receiving equal inputs evolves
by multiplication by the T_e matrices, since the affine terms cancel.
Consequently every future answer difference is a pullback row applied to
x-x'. It vanishes for every path exactly when x-x' annihilates W_p, proving
the first claim. Equation (1) places every row of E_q T_e in row(E_p), proving
the existence of K_e and the update formula. Likewise row(R_p) is contained
in row(E_p). Finally E_p is surjective onto F_q^(r_p), yielding q^(r_p)
different future-behavior classes. Two such classes cannot have the same
exact encoded state. This gives the count. The argument does not require
all those future observations to be requested in one execution. It requires
the state to answer whichever distinguishing continuation is selected.

This is a finite-field, mode-indexed formulation of observability reduction,
with a direct information-counting conclusion. It is not a newly discovered
automaton-minimization principle; see Section 8.

### 2.3 What a compact state does and does not buy

Matrices E_p, K_e, D_p and E_q B_e are real preprocessing and storage costs.
Even r_p small can leave K_e or D_p dense. For supplied sparse input a,
computing (E_q B_e)a pays the touched coefficient supports, and computing
K_e z pays its actual circuit or matrix-vector work. The rank proof supplies
neither a cheap coefficient oracle nor a fast planner for the best basis.

A local positive case is a pre-certified transition with
K_e=I+uv^T and sparse u,v. It can update a stored z by computing v^T z once,
then adding u(v^T z), touching at most supp(v) reads and supp(u) changed
coordinates, in addition to the supplied-input term. This is the ordinary
rank-one formula, not a new algorithm. It demonstrates the exact certificate
needed to turn a quotient transition into a local operation. Low rank without
sparse supports is insufficient.

A reset illustrates why source-free compression can still support later
larger query families. If a transition is x'=a, then T_e=0. Arbitrarily rich
queries after the reset pull back to zero before it. Old distinctions can be
discarded while the new input supplies the newly observable information.
Reading that input and installing its new state remain charged. Native
destructors, existing readers, and durable obligations are not algebraic
observations erased by this example.

## 3. Bilinear observations have a finite exact future signature

Let x in F^n, y in F^m, and

    h_l(x,y)=x^T A_l y,   l=1,...,H.

During the declared phase, allowed updates are every pair

    x <- x+B a,   y <- y+C b,                             (3)

where B and C have independent columns, with U=im(B), V=im(C). Inputs a,b
are arbitrary and independent, including zero. An operation may query any
h_l. There is no public raw-value query in this quotient-only model. If raw
values are observable, they must remain represented separately or be added
to the observation contract.

Define the two arrays of first-order observations

    P_l(y)=B^T A_l y,       Q_l(x)=x^T A_l C.             (4)

Their concatenations may be linearly compressed by taking independent rows
of the corresponding linear maps; the full arrays are convenient notation.

**Theorem 2 (one-step completeness for additive bilinear behavior).** Two
initial pairs (x,y) and (x',y') have identical observations under every future
sequence of (3) iff the following signature agrees:

    S(x,y)=( (h_l)_l, (P_l)_l, (Q_l)_l ).                (5)

This signature has an exact update rule. In addition to

    delta h_l = a^T P_l + Q_l b + a^T B^T A_l C b,

the derivative arrays update as

    P_l <- P_l + B^T A_l C b,
    Q_l <- Q_l + a^T B^T A_l C.                         (6)

**Proof of sufficiency.** Repeated additive updates collapse algebraically
to some total a,b. Expanding h_l(x+B a,y+C b) gives exactly the displayed
delta formula. Its state-dependent coefficients are (5); the mixed term is
known from the supplied inputs. Therefore equal signatures yield equal
future outputs. Equations (6) give a closed online implementation and an
inductive proof for arbitrarily interleaved queries.

**Proof of necessity.** The empty update distinguishes different current h.
If current h agrees but P_l differs, a left-only update with a coefficient
basis vector at a differing entry makes h_l differ. If Q_l differs, use the
corresponding right-only update. These are legal operations by hypothesis.
Thus no nonlinear encoding can merge distinct signatures while retaining
all future behavior.

The number of symbols written in (5) is not automatically its information
dimension. The h_l are nonlinear functions of the derivative observations
and hidden components, and their jointly feasible signatures can be a proper
subset of the apparent Cartesian product. Section 5 computes that subset
exactly for a general single-form family. Counting linearly independent
polynomial functions does not by itself count their jointly attainable values.

The theorem is valid without compatibility. A mixed term that is nonzero
does not create an unbounded history requirement: it creates a known
interaction and possibly changing derivative coordinates. Materializing and
maintaining higher-order differences is prior art, which is credited in
Section 8. The distinguishing-continuation proof identifies precisely which
of those derivative values this observation contract must retain.

## 4. Compatibility fixes the derivative basis for an entire orbit

Assume the previously proved compatibility condition

    B^T A_l C=0   for every l.                           (7)

Equations (6) show that P_l and Q_l are now **invariant throughout every
allowed history**, although both x and y may change indefinitely. Define
the H-by-(dim U+dim V) matrix

    K(x,y)[l,:] = [ P_l(y)^T | Q_l(x) ].                 (8)

It is constant on the entire affine orbit (x+U) times (y+V). Consequently

    h(x+B a,y+C b) = h(x,y)+K(x,y) [a;b].               (9)

**Theorem 3 (persistent compatible coordinates).** Let rho=rank K on one
such orbit. An invertible change of H summary coordinates, chosen once at
initialization, can make exactly rho coordinates ever vary on that orbit.
No basis changes are required merely because the opposite factor changes
through its allowed subspace. Fewer than rho ever-varying coordinates are
impossible under an invertible fixed representation of all H summaries.

**Proof.** Choose a basis for im K and extend it to a basis of F^H. Its
inverse T sends im K into the first rho coordinate axes. Equation (9)
shows that z=T h changes only there throughout the whole orbit. Since K
is invariant, T remains valid for every later legal update. Any fixed
invertible transform preserves rank K; if only s coordinates ever varied,
the transformed image would lie in an s-dimensional coordinate subspace,
forcing rho<=s.

This extends C12's fixed-opposite-factor rank lemma to a phase in which both
factors change. It identifies a removable source of basis maintenance; it
does not establish locality of T K or of the transformed query rows T^-1.
All invariant summary coordinates remain stored or reconstructible. Their
values must not be dropped merely because they no longer require writes.

If only accumulated corrections from a known initial summary are observed,
then im K has exactly rho independent field coordinates and the original
residual-quotient lemma applies. If the initial summary is arbitrary and
observable, its independent constant information remains part of the state.
Computing K, finding T, storing coefficients, classifying an ordinary raw
delta as B a or C b, and handling an update outside the phase are charged.
In particular, a T chosen from the initial derivative values is itself
value-dependent state; its stored coefficients cannot be counted as free
public data in an information or space claim.

### 4.1 Why history length disappears

Equation (9) depends on total update effect, not its decomposition into events.
The encoded correction can be updated in place after every event; a log scan,
periodic consolidation, and final log drain have no mathematical role in
this subsystem. The amount of *arithmetic* per event can still be large
because K or its factorization is dense. This is a locality problem, not a
history problem, and a slow first representation does not settle it.

### 4.2 Changing the update subspaces is a real operation

Suppose the same h_l remain the observations but future update spaces change
to U',V'. Let L_x be a matrix whose rows span all rows of A_l C transposed,
so L_x x determines every Q_l; let L_y span the rows of B^T A_l, so L_y y
determines every P_l. Define L'_x,L'_y for U',V'.

**Theorem 4 (source-free phase-transition criterion).** From exactly the old
signature (5), a state-independent algorithm can produce the new signature
for all x,y iff

    row(L'_x) subseteq row(L_x),
    row(L'_y) subseteq row(L_y).                         (10)

**Proof.** Containment reconstructs the new derivative coordinates by fixed
linear combinations; h is already present. Conversely, set y=0. Then all
h_l and L_y y vanish, while x is arbitrary. Recovering L'_x x from the old
signature is precisely recovering it from L_x x. The kernel/row-space
argument forces the first containment even for nonlinear reconstruction.
Setting x=0 proves the other containment. The argument works because the
criterion is uniform over the full initial-state spaces, not just a
favorable orbit or a particular nonzero y.

For a single nondegenerate inner product, this reduces to V' subseteq V and
U' subseteq U. Shrinking the future contract can forget derivative directions;
turning to a new independent direction cannot recover its old value without
a source. If such future phase changes were always allowed, the old future
contract should already have included their pullbacks. Keeping raw state
and acquiring missing values on demand is valid and pays the rescue cost;
silently expanding a source-free quotient is not.

## 5. A tight family: two changing factors, arbitrary bilinear rank

Consider a single form h=x^T A y over F_q, where A is n-by-m of rank k.
Allowed updates are U=im(B), V=im(C), with B^T A C=0. Define

    a=rank(B^T A),       b=rank(A C).                   (11)

These count effective update directions after removing the left and right
radicals of the form. They need not equal dim U or dim V: some allowed
updates may be forever unobservable in h. Compatibility implies a+b<=k.

**Theorem 5 (exact future-behavior count).** Over all initial x,y, the number
N of distinct future signatures for this contract is

    N = q^(a+b+1)                 if a+b<k,
    N = q^(k+1)-q+1               if a+b=k.             (12)

The second formula gives N=1 when k=a=b=0. Every exact deterministic
source-free encoding, including nonlinear encodings, needs ceil(log2 N)
bits. Conversely, storing independent derivative coordinates and h uses
a+b+1 field symbols (zero are needed for the identically zero form), supports
the complete declared history, and requires no growing auxiliary history.

**Proof.** Eliminate the radicals of A by invertible coordinate changes.
The remaining pairing is the ordinary nondegenerate dot product on F_q^k.
The effective U and V have dimensions a and b and are mutually orthogonal.
Choose dual bases that place U in a coordinate block I of size a, V in a
disjoint coordinate block J of size b, and leave a block K of size
k-a-b. This is possible because V is contained in U's annihilator. In
these coordinates the independent derivatives are

    alpha=y_I,    beta=x_J,

and the output is

    h=x_I dot alpha + beta dot y_J + x_K dot y_K.       (13)

Every pair (alpha,beta) is attainable. If K is nonempty, its last product
can be any prescribed field value, independently of alpha,beta; hence each
derivative pair has q possible h values. This yields q^(a+b+1). If K is
empty and alpha=beta=0, equation (13) forces h=0. For each of the remaining
q^k-1 derivative pairs, at least one coefficient of x_I or y_J is nonzero,
so its linear term ranges over every h in F_q. Thus the count is
1+(q^k-1)q. Theorem 2 shows that distinct such signatures are distinct
future behaviors and equal signatures are equivalent. The exact count
therefore proves both the lower bound and the adequacy of the stated
signature.

This is a parameterized exact result for arbitrary finite fields, dimensions,
rectangular forms and compatible update subspaces. It is not an inference
from a successful two-bit example.

### 5.1 The local update construction

In the dual coordinates of the proof, update coefficients u in F_q^a and
v in F_q^b perform

    h <- h + u dot alpha + beta dot v.                 (14)

Alpha and beta remain fixed. With sparse coefficient inputs, evaluation
requires at most nnz(u)+nnz(v) derivative-value reads and scalar products,
O(nnz(u)+nnz(v)) field additions into one accumulator, and at most one
h-coordinate write. A query of h
reads one coordinate. State is a+b+1 field symbols, independent of ambient
n,m and the number of preceding events. For a disjoint direct sum of p
such forms, operations on one named component access only that component;
the product of the corresponding N values is the exact behavior-class count.

This accounting is in field operations and field-cell accesses. It assumes
the update already carries coefficients in the declared bases. Converting
ordinary deltas, membership tests, allocating component identities and
maintaining raw native values are not free. No word-RAM constant-time claim
for arbitrary finite-field multiplication is implied. The construction is a
positive local algebraic component with two evolving factors, not a claim
that arbitrary native payloads can be compressed to these coordinates.

At k=2,a=b=1 in characteristic two, this classification specializes to the
earlier paired example: the signature (x1+x2,y1+y2,h1) has
q^3-q+1 possible values, and h2=h1+(x1+x2)(y1+y2). The old raw pair has
q^4 states. The extra count is a future-behavior classification of that
family, not a rerun or a claim to have newly invented its bilinear identity.

### 5.2 A sharp counterexample to retaining only the current h

Take A=I_k, U containing e_1, and any compatible V not containing e_1.
The states (x,y)=(0,0) and (0,e_1) both have current h=0. A legal left
update u=e_1 produces outputs 0 and 1. Thus the present one-symbol answer
is insufficient for the declared update API; one must retain its relevant
derivative information or read a separate source. The failure persists
regardless of how often h has previously been queried or updated.

## 6. An interface to the square-zero convolution construction

The root investigation's current characteristic-two construction uses the
ring A=F[z]/(z^(2q)-1), epsilon=1+z^q with epsilon^2=0, and invariant
residues s_x,s_y for paired updates. This section records an additional
algebraic discriminator; it does not claim sparse query decoding for the
resulting basis. In this section q is the polynomial block length, not
the finite-field cardinality used in Section 5.

Let m=z^q-1 and work in R=F[z]/(m). Within a phase of paired updates the
variable convolution coordinate has increments

    delta t = a s_y + s_x b  (mod m).                   (15)

Its image is the ideal (s_x,s_y) in R. Set

    d=gcd(s_x,s_y,m),  monic.

**Lemma 6 (exact residual dimension in the ring).** The image of (15) has
dimension q-deg(d), with basis

    d, z d, ..., z^(q-deg(d)-1) d   (mod m).            (16)

**Proof.** Bezout's identity in F[z] gives
(s_x,s_y,m)=(d). Passing to the quotient by m identifies the image of
(15) with the multiples of d modulo m. Multiplication by d induces an
isomorphism F[z]/(m/d) -> (d)/(m): it is surjective, and its kernel is
exactly multiples of m/d because F[z] has no zero divisors and d divides
m. The polynomial remainder basis of degree less than q-deg(d) proves
the claim. Repeated factors of m in characteristic two do not invalidate
the argument; square-freeness is not assumed.

This matches Theorem 3's rho by an explicit gcd certificate. When d=m
the residual image is zero; when d=1 it has full dimension q. Both s_x
and s_y, hence d and the chosen image space, are unchanged by paired
updates. This justifies a fixed residual basis throughout that entire
phase. It supplies an exact target for seeking sparse factors without
mistaking low rank for a fast encoding. Coefficient migration, computing
the gcd, and updating it after an ordinary non-paired mutation are charged.
If the raw factors must remain queryable, this lemma compresses only the
observable residual subsystem; it cannot erase their distinct values.

The ideal identity is standard commutative algebra. Its application here is
a concrete independently checkable dimension certificate linking the
compatible update orbit to the new representation. No novelty claim is
attached to Bezout's identity or principal ideals.

### 6.1 Arbitrary future point updates recover full factor identity

There is a stronger obstruction than the current-product rank suggests.
Suppose all cyclic-convolution coefficients remain observable and arbitrary
single-coordinate additive updates are allowed in either factor. Explicit
raw-factor queries are **not** required for the following statement.

**Theorem 7 (full future identity from convolution alone).** Two initial
factor pairs (x,y) and (x',y') are future-equivalent under this contract iff
x=x' and y=y'.

**Proof.** If their current products differ, some immediate coefficient
query distinguishes them. Otherwise their products are equal. Let e_0 be
the unit polynomial. The legal operation x<-x+e_0 changes the complete
product from h to h+y. Consequently, if y differs from y', the same
operation followed by a query of a differing coefficient distinguishes the
states. If instead x differs, use y<-y+e_0; the product becomes h+x. Thus
equal present answers plus equality under both possible continuations
forces both raw factors to agree. Sufficiency is immediate. Only one
coefficient query on the selected continuation is needed to distinguish a
particular unequal pair; the proof does not give the algorithm a free
external copy of the whole prior product.

This elementary consequence of bilinearity explains why the fully general
construction keeps the high halves. In the special class s_x=s_y=0,

    x=epsilon u,   y=epsilon v,       deg(u),deg(v)<q,

every current product is zero, yet over F_Q there are Q^(2q) future-distinct
factor pairs. Any exact bounded source-free state for this class requires
at least ceil(2q log2 Q) bits, even without raw-factor queries. The two dense
high halves contain exactly that many field values. Within this class, they
attain the minimum value-information count; an old event history carries
no additional necessary information. This is not a claim that map metadata
or a particular allocation layout is bit-optimal outside the class.

More generally, consider all current states with exactly S_x nonzero
coefficients in s_x and S_y in s_y. The high halves, the two support sets,
and every nonzero residue value vary independently. The raw-state mapping
is bijective, and Theorem 7 distinguishes every resulting state. Therefore
the state-count lower bound is the ceiling of

    2q log2 Q
      + log2 binom(q,S_x) + S_x log2(Q-1)
      + log2 binom(q,S_y) + S_y log2(Q-1).               (17)

Here Q is the finite-field size and q the block length. Fixed sizes S_x,S_y
are public in this count; if their encoding carries additional information,
it is counted too. The contract permits a future update to leave the
current sparse class. Restricting future operations to keep that class
would be a different counting problem. The polynomial unit argument also
works over any nontrivial commutative ring with identity; no field-rank
argument is needed for Theorem 7 itself.

### 6.2 A one-coordinate change can expose q residual directions

At s_x=s_y=0 the ideal in Lemma 6 has dimension zero. A single ordinary
low-half update setting s_x to a nonzero monomial, while s_y=0, makes
s_x a unit modulo z^q-1. The new ideal is all of R and has dimension q.
Thus there is no general bound on this residual-rank change by a constant
times the number of changed raw coordinates. A representation that insists
on immediately installing every minimal residual coordinate can face a
large transition. The fixed current-state split avoids requiring such an
eager transition and evaluates individual observations lazily. This is a
distinction between representation choices, not a lower bound forcing
every algorithm to perform q work on the raw update.

## 7. Verification plan and unresolved discriminators

The accompanying `scripts/verify_future_observability.py` is a small exact-arithmetic
checker. Freeze its source in a pushed checkpoint before execution. It is
not a benchmark, a replacement for these proofs, or a replay of the old
screen. Planned scope:

1. Over GF(2), all 2-by-2 single bilinear matrices and all pairs of subspaces;
   for compatible pairs, compare (12) to exact signature counts and compare
   signature equivalence with all one-step future observations.
2. The full nondegenerate k=3 family over GF(3), for every nonnegative
   a,b with a+b<=3, including zero derivatives and the full compatible
   boundary. Verify all initial states and all allowed additive updates.
3. Over GF(2), pairs of 2-by-2 forms and compatible subspaces; verify that
   each initial state's derivative matrix K remains identical after every
   allowed update and that the prediction (9) equals direct evaluation.
4. Check the rank-one rotation example and reset mode with the finite
   closure iteration. These expose an implementation that incorrectly uses
   only the current observation rank.
5. For block lengths 1 through 6, compare the gcd formula to direct ranks
   of all binary cyclic-product input maps (5,460 residue pairs). This
   includes repeated-root and non-power-of-two lengths.

The primary open tasks remain constructive:

* Find shared-box or ring families where the persistent K has a sparse
  input factor and sparse observation decoding simultaneously, including
  support discovery rather than a predeclared sparse oracle.
* Use the gcd image certificate to separate an actual residual-dimension
  obstruction from density in one polynomial basis. Prove or refute a
  sparse transition rule after a local change to s_x or s_y.
* For changing contracts, combine the exact phase criterion with a bounded
  raw-state rescue plan. A small rank change is not such a plan.
* Preserve raw key/payload identity where the engine contract exposes it.
  A future-observable metadata quotient is compatible with stable payload
  storage, but the resulting ownership, TTL, publication and durability
  obligations require their own proofs.

The new scoped conclusion is that history length and some basis-rebuilding
work can be eliminated by exact future semantics, while locality survives
only when the coefficient representation supplies it. Neither a dense basis
nor a presently expensive rescue plan disproves the mathematical direction.

## 8. Source inspection and attribution

All links below are primary manuscripts or author-hosted papers. The local
proofs above stand independently of accepting every theorem in those works.

* Mihaly Petreczky, Laurent Bako and Jan H. van Schuppen, *Realization theory
  of discrete-time linear switched systems*,
  [arXiv:1103.1343v2](https://arxiv.org/pdf/1103.1343v2), 2012-02-23.
  Inspected Definition 6, Theorem 4 and Procedure 3 (printed pages 5–7):
  indistinguishability under future input words, observation matrices, and
  quotient reduction. This establishes the prior-art status of Section 2's
  core observability mechanism. The paper's real-valued state model and
  realization objectives are distinct from our finite-field state-counting
  statement; its complete proof was not mechanically replayed here.
* Mihaly Petreczky, *Realization theory for linear and bilinear switched
  systems: A formal power series approach, Part I*, ESAIM COCV 17 (2011),
  [original paper](https://www.numdam.org/item/10.1051/cocv/2010014.pdf).
  Inspected Section 1, Definition 2.6, Theorem 3.2, and Appendix B's
  observability reduction. The introduction explicitly treats constrained
  switching and distinguishes its resulting realization objective from a
  minimum-dimensional realization under every formulation. We do not claim
  a new constrained-switching theory or import an unstated minimality result.
* Stefan Kiefer, *Notes on Equivalence and Minimization of Weighted
  Automata*, [arXiv:2009.01217v1](https://arxiv.org/pdf/2009.01217v1),
  2020-09-02. Inspected Sections 2–3, particularly Proposition 3.2 and
  Theorem 3.6: basis construction and conjugate minimization. The author
  explicitly presents established results. No new weighted-automaton
  algorithm is claimed here.
* Yanif Ahmad, Oliver Kennedy, Christoph Koch and Milos Nikolic,
  *DBToaster: Higher-order Delta Processing for Dynamic, Frequently Fresh
  Views*, PVLDB 5(10), 2012,
  [author-hosted paper](https://dbtoaster.github.io/papers/pvldb2012-dbtoaster.pdf).
  Inspected Sections 3–5, Theorem 1, Definition 1 and duplicate-view
  elimination. Recursive finite differences and mutually maintaining
  derivative views precede this investigation. Our exact equivalence and
  finite-state count are stated for the explicit bilinear contract, with no
  assertion that derivative materialization itself is original.
* Jan van den Brand, Vishal Kumar and Daniel J. Zhang, *Dynamic Rank, Basis,
  and Matching*, [arXiv:2605.09917v1](https://arxiv.org/html/2605.09917v1),
  2026-05-11. Inspected the introduction and the statement of Theorem 4.1,
  which distinguishes bounded-rank activation, updates, randomization and
  adaptivity. Maintaining matrix rank/basis is different from migrating the
  actual represented value E_p x. This source is context for future basis
  planning, not a premise of any proof or performance claim in this file.

No Lean formalization of these local statements is supplied. Bounded exact
arithmetic checks and an internal independent mathematical review should be
reported as such, without calling them a complete formal proof replay.
