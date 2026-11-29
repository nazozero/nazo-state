# One-write representations: unavoidable multiplicity and rigid update directions

Research date: 2026-11-29, Asia/Shanghai. Issue #24 continuation after source checkpoint
C15, 544862f8652e6e9621567d6999e9c80831fbe036. This is a new theory document;
it does not modify or rerun the frozen Rust witnesses or the higher-dimensional
checker. Status: complete proof draft submitted for independent review. The
research remains active.

## 1. Results and their scope

The projective-direction count in [SPARSE-COMPATIBILITY.md](SPARSE-COMPATIBILITY.md)
proves that supporting \(M\) distinct projective update directions with one
changed field cell needs at least \(M\) cells. Here that endpoint is developed
in three ways.

First, at least \(Q^M\) physical representations must be reachable, even when
the implementation has more than \(M\) cells. Consequently, if the logical
state has \(r<M\) field dimensions, no deterministic representation having
exactly one physical state per logical state can support all the updates with
one changed cell. This is a bound on representation multiplicity, not a
requirement to retain an event log or to grow memory with history.

Second, equality forces the representation to be a graph covering by a
Hamming graph. If every four or fewer distinct update directions are linearly
independent, this covering must use one fixed logical direction per physical
coordinate, up to a coordinate permutation and independent permutations of the
field symbols. This rules out state-dependent mixing of directions at that
endpoint. Without the independence hypothesis the assertion is false, including
over fields with more than two elements.

Third, the rigidity gives an exact query bound. Every nonzero coefficient of
an affine query on these fixed directions needs a physical-cell read. The
two-dimensional face/vertex construction therefore attains the dynamic-cell
read bound for both raw edge coordinates and translated correlations, when
backgrounds are fixed and the variable representation is at the one-write
endpoint. This is a restricted endpoint theorem, not a universal update/query
tradeoff or a lower bound for a machine word of unrestricted width.

The induced-edge inequality, Hamming coverings, syndrome graphs and binary
covering rigidity have substantial prior literature. Section 11 identifies
the inspected primary sources. The deductions here make their implications
for the declared state/update/query model explicit; they are not claims that
these mathematical subjects or tools are new.

## 2. Exact state model

Let \(Q\) be a prime power, \(V=\mathbb F_Q^r\), and let nonzero vectors
\(g_1,\ldots,g_M\) span \(V\), with distinct one-dimensional spans. Every
update

\[
z\longmapsto z+\delta g_i,\qquad 1\le i\le M,\quad
\delta\in\mathbb F_Q^\ast
\tag{1}
\]

is allowed from every logical state. The observations distinguish all points
of \(V\). Set

\[
S=\bigcup_{i=1}^M\mathbb F_Q^\ast g_i,\qquad
\Gamma=\operatorname{Cay}(V,S),\qquad
|S|=M(Q-1).
\tag{2}
\]

The physical state consists of \(m\) cells with \(Q\) values each. Let
\(A\subseteq\mathbb F_Q^m\) be the nonempty set reachable from a specified
initial physical state under arbitrary allowed finite update sequences, and
let \(f:A\to V\) be the exact decoder. The protocol is closed on \(A\): for
every \(a\in A\) and every update in (1), a correct successor in \(A\) differs
from \(a\) in at most one coordinate. Reads and computation are unrestricted.
Write addresses may depend on all the current state. Several members of \(A\)
may decode to the same logical state; neither linearity nor a canonical
encoding is assumed.

All persistent information that varies with the state must be represented by
these cells. In particular, there is no free mutable tag, address, selector,
current-state copy, update transcript or external clock from which a later
query can recover omitted information. Transient computation during one
operation is allowed but does not survive as an uncounted input to the decoder.
The results also apply to zero-error nondeterministic choices if \(A\) includes
every possible reachable outcome.

Known fixed parameters may be conditioned on. For a fixed-background phase,
backgrounds and their immutable tables have separately charged storage and
preprocessing; they cannot encode which future update sequence occurred.
All lower bounds below count the variable cells in this conditioned model.
When native updates make the backgrounds variable, they belong to the counted
state, as in Section 6.

Because the \(g_i\) span and all amplitudes are allowed, every logical state
can be reached from the initial one. Thus \(f\) is surjective. Every physical
state has at least \(M(Q-1)\) distinct neighbors inside the induced Hamming
graph \(H(m,Q)[A]\): different requested logical successors require different
physical successors.

## 3. The induced-edge bound, with a self-contained proof

For any nonempty \(A\subseteq\mathbb F_Q^m\), write \(d_A(a)\) for the number
of other elements of \(A\) differing from \(a\) in exactly one coordinate.
The following is the standard logarithmic induced-edge bound for a Hamming
graph, in a form useful here:

\[
\frac{1}{|A|}\sum_{a\in A} d_A(a)
\ \le\ (Q-1)\log_Q|A|.
\tag{3}
\]

An entropy proof also identifies exactly what equality permits.

Let \(X=(X_1,\ldots,X_m)\) be uniform on \(A\). Given the coordinates
\(X_{-i}\) other than \(i\), let \(k_i(X_{-i})\) be the number of allowed
values in that coordinate fiber. The conditional distribution of \(X_i\)
is uniform on the fiber, so

\[
H_Q(X_i\mid X_{-i})=\mathbb E[\log_Q k_i(X_{-i})],
\qquad
d_A(X)=\sum_i(k_i(X_{-i})-1).
\tag{4}
\]

Here entropies are measured in base \(Q\). Concavity of the logarithm on
\([1,Q]\), compared with its chord between the endpoints, gives

\[
k-1\le (Q-1)\log_Q k,\qquad 1\le k\le Q.
\tag{5}
\]

Conditioning on all the other coordinates cannot increase entropy relative
to conditioning on just earlier coordinates. The chain rule therefore gives

\[
\begin{aligned}
\mathbb E[d_A(X)]
&\le (Q-1)\sum_i H_Q(X_i\mid X_{-i})\\
&\le (Q-1)\sum_i H_Q(X_i\mid X_1,\ldots,X_{i-1})\\
&=(Q-1)H_Q(X)=(Q-1)\log_Q|A|.
\end{aligned}
\tag{6}
\]

This proves (3). In particular, the direction of the second inequality is
essential: the sum of the entropies conditioned on all other coordinates is
at most the joint entropy.

**Equality in (3).** Equality holds exactly when \(A\) is a coordinate face:
some coordinates are fixed and each remaining coordinate ranges independently
over all of \(\mathbb F_Q\).

To prove necessity, equality in (6) forces equality in every nonnegative
conditional-entropy difference. The first difference states that \(X_1\) is
independent of all the other coordinates. After removing \(X_1\), the next
states that \(X_2\) is independent of the remaining coordinates. Induction
makes all coordinates mutually independent. Consequently, the support \(A\)
is a product of marginal supports. Strict concavity in (5) makes each marginal
support size either \(1\) or \(Q\); for \(Q=2\) these are already the only
possibilities. Thus the product is a coordinate face. Conversely, a face with
\(s\) free coordinates has \(Q^s\) elements and internal degree \(s(Q-1)\)
at every vertex, so it attains (3).

This proof is included to make all assumptions and the equality case
checkable. It does not present (3) as a new isoperimetric inequality.

## 4. Minimum reachable information, for any number of slots

**Theorem 1.** Every representation in Section 2 satisfies

\[
|A|\ge Q^M,\qquad m\ge M.
\tag{7}
\]

The first inequality is stronger than the slot count when \(m>M\).

**Proof.** At each \(a\in A\), correctness of the \(M(Q-1)\) distinct
nonzero updates gives \(d_A(a)\ge M(Q-1)\). Applying (3) yields
\(M(Q-1)\le(Q-1)\log_Q|A|\), proving the first claim. The second follows
from \(|A|\le Q^m\). QED.

Since \(f\) is onto \(Q^r\) logical states, the average number of physical
representations per logical state obeys

\[
\frac{1}{Q^r}\sum_{z\in V}|f^{-1}(z)|
=\frac{|A|}{Q^r}\ge Q^{M-r}.
\tag{8}
\]

This is an arithmetic-average assertion; without equality it does not say
every fiber has the same size. If \(X\) is uniform on \(A\) and \(Z=f(X)\),
the corresponding conditional entropy satisfies

\[
H_Q(X\mid Z)=\log_Q|A|-H_Q(Z)\ge M-r.
\tag{9}
\]

This distribution is a proof device, not an assumption that real update
histories produce uniform physical states.

**Corollary 1.1: canonical representations.** If each logical state has
exactly one reachable physical representation, then \(M\le r\). Since the
generators span \(V\), this means \(M=r\), so the generator directions are a
basis. In particular, when \(M>r\), adding arbitrary numbers of redundant
slots does not make a canonical one-write representation possible.

**Corollary 1.2: equality in reachable information.** If \(|A|=Q^M\), then
\(A\) is a coordinate face with exactly \(M\) free coordinates. Extra slots
are constant on the reachable set. Its decoder, restricted to those free
coordinates, has the covering structure proved in Section 5.

Indeed, the degree lower bound and (3) are then equalities, and the equality
classification in Section 3 applies.

**Attainment.** Store \(M\) coefficients \(a_i\), with
\(f(a)=z_0+\sum_i g_i a_i\). Update (1) changes \(a_i\) only. Starting from
any initial coefficient vector, all \(Q^M\) coefficient vectors are reachable.
The kernel of the rank-\(r\) matrix with columns \(g_i\) has dimension \(M-r\),
so each logical state has exactly \(Q^{M-r}\) representations. Repeated
updates combine in the coefficients. There is no sequence-length-dependent
list or deferred replay.

The necessary additional information is therefore a bounded consequence of
the one-write locality requirement. It is not information that queries need
to distinguish, and it is not evidence that arbitrary historical details
must survive. Erasing it while keeping the exact same one-write contract is
what the theorem forbids.

More generally, no vector-space structure is needed for the counting step:
if every logical state has at least \(D\) distinguishable permitted
successors, any exact one-cell representation has
\(\log_Q|A|\ge D/(Q-1)\). Applying this observation to a finite-state
transaction graph still requires counting every mutable control state and
declaring the operation granularity. It supplies no native-value,
concurrency or recovery proof.

## 5. Saturation is a Hamming covering

**Theorem 2.** If \(m=M\), every physical word is reachable and

\[
f:H(M,Q)\longrightarrow\Gamma
\tag{10}
\]

is a surjective locally bijective graph homomorphism. Every logical fiber
has exactly \(Q^{M-r}\) physical words. More generally, the same conclusion
holds on the \(M\) free coordinates whenever \(|A|=Q^M\).

**Proof.** Fix a reachable word \(a\). It has exactly \(M(Q-1)\) Hamming
neighbors in the full physical space and must realize exactly that many
distinct logical successors. All those physical neighbors must therefore be
reachable, must decode to logical neighbors, and must decode to different
ones. Since the Hamming graph is connected, closure under all its edges
implies \(A=\mathbb F_Q^M\). At every vertex the decoder gives a bijection
between its neighbor set and the target neighbor set. This is precisely
a graph covering, and it includes surjectivity.

For a logical edge \(z\sim z'\), every word over \(z\) has one and only one
neighbor over \(z'\). The reverse edge has the same uniqueness, so these lifts
give a bijection \(f^{-1}(z)\leftrightarrow f^{-1}(z')\). Connectivity of
\(\Gamma\) makes all fiber sizes equal. Dividing \(Q^M\) by \(Q^r\) gives
\(Q^{M-r}\). The coordinate-face assertion follows by omitting the fixed
coordinates. QED.

At saturation the correct successor for each requested update is unique.
No invalid-codeword region remains available for uncounted modes or a
special rebuilding state. Conversely, any covering in (10) supplies a
one-write protocol: find the unique adjacent physical word decoding to the
requested logical successor. This is only an existence statement about
writes. Searching for that neighbor and decoding the state may be expensive.

The linear coefficient constructor is the familiar syndrome/group
homomorphism cover. The point established here is that an arbitrary exact
one-write representation at equality is forced into the same graph-covering
category, even if its decoder is nonlinear or has multiple representatives
per logical state.

## 6. Adding every native edge update: another exact endpoint

Use the \(d\)-dimensional torus in
[HIGHER-DIMENSIONAL-FRAMES.md](HIGHER-DIMENSIONAL-FRAMES.md):
\(d\ge2\), \(L\ge3\), \(N=L^d\), \(dN\) edges,
\(\binom d2N\) square faces, \(B=\partial_2\), and \(C=\partial_1^T\).
The logical state now ranges over all pairs
\((x,y)\in\mathbb F_Q^{dN}\oplus\mathbb F_Q^{dN}\). Allow all of the following,
with every nonzero amplitude:

1. One face boundary in \(x\).
2. One vertex coboundary in \(y\).
3. One original edge coordinate increment in either \(x\) or \(y\).

The face and vertex directions were proved projectively distinct in the
higher-dimensional document. A native coordinate direction has support one,
whereas a face has support four and a vertex coboundary has support \(2d\).
Thus no native direction coincides with a nonnative one in its factor.
Directions in different factors cannot coincide. The total is

\[
M_{\rm full}=\left(\binom d2+1+2d\right)N,\qquad
r_{\rm full}=2dN.
\tag{11}
\]

Theorem 1 therefore proves the exact one-write variable-cell minimum
\(m_{\min}=M_{\rm full}\), with minimum reachable multiplicity
\(Q^{M_{\rm full}-r_{\rm full}}\) on average.

For attainment store four arrays,

\[
x=X+B a,\qquad y=Y+C b,
\tag{12}
\]

where \(X,Y\) each have \(dN\) coordinates, \(a\) has \(\binom d2N\), and
\(b\) has \(N\). A native edge update changes one entry of \(X\) or \(Y\);
a face or vertex update changes one entry of \(a\) or \(b\). Initializing an
arbitrary dense state can set \(X=x,Y=y,a=b=0\), charging \(O(dN)\) input
reads and writes. Input consists of an explicit operation kind, location and
field amplitude. Classifying an arbitrary unstructured vector is not free.

Every raw \(x\) edge reads one \(X\) entry and \(2(d-1)\) face entries;
every raw \(y\) edge reads one \(Y\) entry and two vertex entries. Thus fixed
\(d\) gives bounded raw-coordinate probes. A translated correlation can
always be computed by scanning all \(dN\) original edges and decoding their
values, with \(O(d^2N)\) stored-cell probes and field operations, or \(O(N)\)
for fixed \(d\). Even when repeated reads are reused, the face array itself
has \(\binom d2N\) entries; there is no \(O(dN)\) general-\(d\) read claim.

The arrays \(p=B^TY,\ q=C^TX,\ c_s=X^TT_sY\) are now variable. Maintaining
them after native updates would use additional writes, so they are not
silently included in this one-total-write attainment. The fast sparse
correlation implementation from C15 uses its explicitly charged fallback
writes. Equation (12) proves a complete exact API endpoint with slower
correlations; it does not certify one-write maintenance of those caches.

## 7. Why saturation alone does not freeze the logical basis

### 7.1 Binary nonlinear covering

Let \(V=\mathbb F_2^3\) and take all seven nonzero vectors as generators.
Then the target Cayley graph is \(K_8\). Let \(G\) be the \(3\)-by-\(7\)
matrix of these columns. The linear map \(f_0(a)=Ga\) covers
\(H(7,2)\) onto \(K_8\).

Define the bijection

\[
\pi(v_1,v_2,v_3)=(v_1,v_2,v_3+v_1v_2).
\tag{13}
\]

It is its own inverse and is not affine. Since every permutation of the
vertices of a complete graph is a graph automorphism, \(f=\pi\circ f_0\)
is also a covering. To perform a desired nonzero logical increment \(s\),
compute
\(w=\pi^{-1}(\pi(Ga)+s)-Ga\). This nonzero vector is exactly one column
of \(G\); flipping its physical bit gives the requested result with one
write.

The coordinate associated to \((1,0,0)\) changes the logical state by
\((1,0,v_2)\), where \(v=Ga\). Its direction therefore varies with the
current state. This refutes an unconditional fixed-direction conclusion.
The displayed implementation may read many cells; only its write count is
claimed.

### 7.2 A physical \(Q\)-clique need not be one logical line

Over \(\mathbb F_3^2\), use the four projective directions
\((1,0),(0,1),(1,1),(1,2)\). The target graph is \(K_9\), and the linear
coefficient decoder covers it from \(H(4,3)\).

Let \(\pi\) swap \((0,0)\) and \((0,1)\), fixing all other target points.
Composing the decoder with \(\pi\) again gives a covering. The physical
coordinate line whose original image was

\[
\{(0,0),(1,0),(2,0)\}
\]

now has image

\[
\{(0,1),(1,0),(2,0)\}.
\tag{14}
\]

The two increments from \((0,1)\) are \((1,2)\) and \((2,2)\), which are
not scalar multiples over \(\mathbb F_3\). Thus the image is a clique but
not an affine generator line. A proof that identifies physical coordinates
with logical projective lines needs additional assumptions even for \(Q>2\).
Both examples use established covering operations; they are retained as
counterexamples to overstrong inferences.

## 8. Rigidity when there are no short linear dependencies

Assume now that every set of at most four distinct vectors from
\(g_1,\ldots,g_M\) is linearly independent. Equivalently, the kernel of the
column matrix \(G\) has no nonzero vector of Hamming weight at most four.
If the kernel is zero, interpret its minimum distance as infinite.

**Theorem 3.** Every covering in (10) has the form

\[
f(a)=z_\ast+\sum_{j=1}^M g_{\sigma(j)}\,\phi_j(a_j),
\tag{15}
\]

where \(\sigma\) is one fixed permutation of the \(M\) directions and each
\(\phi_j:\mathbb F_Q\to\mathbb F_Q\) is a bijection with \(\phi_j(0)=0\).
Conversely, every map of this form is a covering.

The symbol permutations need not be field-linear. Over \(\mathbb F_2\) they
are the identity once zero is fixed; over larger alphabets the conclusion is
separability and fixed directions, not full linearity.

### 8.1 Target triangles and coordinate cliques

Any triangle in the target lies in a single affine generator line. To see
this, subtract one vertex. If two outgoing edges have distinct directions
\(\alpha g_i,\beta g_j\), an edge between their endpoints would give
\(\beta g_j-\alpha g_i=\gamma g_k\), with nonzero amplitudes. If \(k\) is
one of \(i,j\), this contradicts independence of those two directions. If
it is different, it contradicts independence of three.

A physical coordinate line has \(Q\) mutually adjacent vertices. Their
images under a covering are distinct and mutually adjacent. For \(Q\ge3\),
the triangle property forces all these images into one affine generator
line; cardinality \(Q\) makes the image that entire line. For \(Q=2\), the
coordinate line is simply an edge, and the same conclusion is immediate.

At a physical vertex, different coordinates use different logical directions.
Otherwise two physical coordinate lines would both supply all \(Q-1\)
neighbors in the same logical line, contradicting local injectivity. Each
vertex therefore defines a permutation between coordinates and directions.
It remains to prove that the permutation cannot vary.

### 8.2 A square has matching opposite increments

Take a physical rectangle obtained by changing coordinates \(j\ne k\).
Call the base vertex \(a\), its two one-coordinate successors \(b,c\), and
the joint successor \(d\). Their four images are distinct: adjacent images
are distinct, the images of \(b,c\) are distinct by local injectivity at
\(a\), and the images of \(a,d\) are distinct by local injectivity at \(b\).
This argument does not assume that an arbitrary graph homomorphism preserves
an induced square.

Write

\[
\begin{aligned}
f(b)-f(a)&=\alpha g_i,&
f(c)-f(a)&=\beta g_\ell,\\
f(d)-f(b)&=\gamma g_u,&
f(d)-f(c)&=\eta g_v,
\end{aligned}
\tag{16}
\]

where all amplitudes are nonzero and \(i\ne\ell\). The closed square gives

\[
\alpha g_i+\gamma g_u-\beta g_\ell-\eta g_v=0.
\tag{17}
\]

Combine coefficients belonging to equal directions. Since any set of at most
four different directions is independent, the coefficient of each distinct
direction must vanish separately. The terms involving \(g_i,g_\ell\) must
therefore be paired with the other two. Pairing \(u=i,v=\ell\) would give
\(\gamma=-\alpha,\eta=-\beta\), hence \(f(d)=f(a)\), already excluded.
The only remaining possibility is

\[
u=\ell,\quad v=i,\quad \gamma=\beta,\quad\eta=\alpha.
\tag{18}
\]

Thus opposite physical edges have the same logical increment when oriented
in the same coordinate-change direction. No diagonal adjacency was silently
assumed absent. In fact, (18) and the three-direction independence also rule
out such adjacency here.

### 8.3 Propagate the direction and the amplitude

Moving along a coordinate's own line preserves its assigned direction.
Moving along another coordinate preserves it by (18). Since any two physical
words are connected by coordinate changes, the assignment is one global
permutation \(\sigma\).

For fixed old and new values of coordinate \(j\), (18) also shows that its
logical increment is independent of every other coordinate value. Let
\(z_\ast=f(0)\), and define \(\phi_j\) by

\[
f(u e_j)-f(0)=g_{\sigma(j)}\phi_j(u).
\tag{19}
\]

The coordinate line is bijective onto its logical line, so \(\phi_j\) is a
bijection and fixes zero. Changing the coordinates of \(0\) one by one and
using the independence of their increments proves (15). Conversely, in (15)
each physical coordinate supplies exactly all nonzero increments in its
assigned direction, and the distinct directions exhaust \(S\). The map is
onto because the directions span. It is therefore a covering. QED.

The proof is a short-relation form of established Hamming/cube-covering
rigidity. It is deliberately included rather than importing an unverified
general classification theorem for arbitrary alphabets.

## 9. Exact affine-query reads at the rigid endpoint

**Theorem 4.** Under Theorem 3, let an exact read-only query return
\(h(z)=c+\ell(z)\), where \(\ell:V\to\mathbb F_Q\) is linear. Every
deterministic adaptive query must read at least

\[
t_\ell=\big|\{i:\ell(g_i)\ne0\}\big|
\tag{20}
\]

physical coordinates, on every input state. This lower bound is attained in
the dynamic-cell probe count. The same assertion applies on the \(M\)
free coordinates when a larger memory has \(|A|=Q^M\).

**Proof.** Substitute (15):

\[
h(f(a))=c+\ell(z_\ast)+
\sum_j\ell(g_{\sigma(j)})\phi_j(a_j).
\tag{21}
\]

Suppose a completed query path has not read a coordinate \(j\) with a nonzero
coefficient. Change only \(a_j\) to a different symbol. All physical words
are legal and reachable. The algorithm follows the same adaptive read path,
sees the same values, and returns the same answer. But \(\phi_j\) is injective,
so (21)'s true answer changes. This is a contradiction. Reading precisely
the nonzero-coefficient coordinates and evaluating (21) attains the bound.
QED.

Any separately stored immutable coefficients, background constants,
address arithmetic and field operations retain their own costs. Equation
(20) concerns the necessary reads of variable physical cells; it does not
make the fixed query input or static tables free in an implementation ledger.
Independent per-cell symbol relabeling can change instruction cost but cannot
make one of these nonzero dependencies disappear.

### 9.1 Two-dimensional torus consequences

Fix \(L\ge3\), \(N=L^2\), and frozen backgrounds \(X,Y\). Let

\[
V=\operatorname{im}B\oplus\operatorname{im}C,\qquad
x=X+B a,\quad y=Y+C b.
\tag{22}
\]

The two components are independently observed factors, not an assertion of
an orthogonal direct sum inside a single edge space. The only linear relation
among the \(N\) face columns is the full-support constant relation; the same
is true of the \(N\) vertex columns. Hence every proper subset of either
family is independent. Since \(N\ge9\), every set of at most four columns
from the two-factor family is independent. We have

\[
M=2N,\qquad r=2N-2.
\tag{23}
\]

Therefore every exact one-write representation with \(2N\) variable field
cells, or with the minimum \(Q^{2N}\) reachable representations in any number
of slots, is a fixed face/vertex frame up to coordinate and symbol
permutations. It has exactly \(Q^2\) representations per logical state.

For every original edge coordinate, precisely two face columns contribute
to its \(x\) value or precisely two vertex columns to its \(y\) value.
Theorem 4 gives exactly two necessary variable-cell reads. The decoder in
SPARSE-COMPATIBILITY attains this bound.

Write \(p=B^TY,\ q=C^TX,\ c_s=X^TT_sY\). Compatibility gives, for every
translation \(s\),

\[
H_s=c_s+
\sum_t p_t\,a_{t-s}+
\sum_t q_t\,b_{t+s}.
\tag{24}
\]

On the affine state space (22), this bilinear observation is an affine
functional of the variable logical state because all mixed
\((B a)^TT_s(C b)\) terms vanish. The number of nonzero generator
coefficients is exactly

\[
\operatorname{nnz}(p)+\operatorname{nnz}(q)=s_p+s_q.
\tag{25}
\]

Thus every such optimal one-write representation needs at least \(s_p+s_q\)
variable-cell reads for each \(H_s\), including adaptive nonlinear
implementations of the representation. The sparse-template query meets this
bound. No dynamic direction-mixing change of basis at the same endpoint can
reduce it.

This leaves useful escape routes to investigate. Two or more writes, more
reachable information, a different observation family, a larger cell
alphabet, and structured restrictions on updates or backgrounds are outside
this endpoint. The native fallback and local frame transfers from C15 make
several writes and are entirely consistent with the result. The consecutive
difference representation already recorded in SPARSE-COMPATIBILITY uses the
information-minimal \(2N-2\) cells and at most two writes per generator, with
potentially long raw queries. Its existence shows why the one-write
qualification cannot be dropped.

## 10. Failures, maturity and next questions

The following attempted inferences are now explicitly disposed of.

1. **One representative with extra slots.** False when \(M>r\):
   reachable-set isoperimetry excludes it for every finite \(m\).
2. **Equality always implies a fixed linear basis.** False by (13)--(14).
   The valid rigidity theorem needs the stated short-dependency exclusion
   and permits independent nonlinear symbol permutations.
3. **A physical coordinate clique automatically identifies a projective
   direction.** False over \(\mathbb F_3\) in (14). The triangle argument is
   a necessary step in the positive proof.
4. **All native updates and all cached correlations can be one-write in
   (12).** Not established; the cache changes must be charged. The matching
   endpoint uses direct correlation queries.
5. **Representation multiplicity is retained history length.** False:
   coefficient accumulation has fixed size. The theorem concerns finite
   internal alternatives required by locality, not an unbounded transcript.
6. **These are word-RAM or engine lower bounds.** False: they use fixed
   \(Q\)-symbol cells, exact distinguishable states, and the declared update
   graph. Packing, concurrency, transactions on borrowed values and recovery
   need separately specified models.

No new computation is required to validate the universal proofs in this
document. Independent static review is the next gate; a later tiny exact
covering check may test indexing or examples if a concrete implementation
uses them. It must be a new frozen source, not a rerun of C15.

The next mathematical tasks are:

- Determine which higher-dimensional face/vertex families have no
  dependencies of size at most four, with proofs valid in small
  characteristic. The presence of a six-face cube relation alone does not
  prove that no smaller relation exists.
- Quantify the tradeoff after two writes become available, jointly with raw
  coordinate queries and correlation-template queries. The one-write
  endpoint does not resolve this frontier.
- Study reachable representations just above \(Q^M\): identify when extra
  bounded internal information can support useful state-dependent frames
  or cheaper sparse queries without storing update sequences.
- Extend a restricted update graph to declared transaction families, counting
  distinct observable successors and all mutable transaction metadata.
- Find constructive ways to adapt the permitted generator family or the
  observation quotient while preserving the user's required native
  semantics. Changing the model must be an explicit algorithmic step with
  a migration cost.

## 11. Primary sources and checked scope

1. J. H. Lindsey II, *Assignment of Numbers to Vertices*, American
   Mathematical Monthly 71(5), 508--516 (1964),
   [DOI](https://doi.org/10.1080/00029890.1964.11992272).
   The original full text was not accessible in this session. Its classical
   Hamming edge-isoperimetric result is attributed through the next inspected
   primary paper; the proof of (3) above is self-contained.
2. M. Cemil Azizoğlu and Ömer Eğecioğlu, *Extremal Sets Minimizing
   Dimension-Normalized Boundary in Hamming Graphs*, SIAM Journal on Discrete
   Mathematics 17(2), 219--236 (2003),
   [author PDF](https://sites.cs.ucsb.edu/~omer/DOWNLOADABLE/SIDMA_hamming04.pdf),
   [DOI](https://doi.org/10.1137/S0895480100375053).
   Inspected Section 1, printed pp. 219--222, including Theorem 1.2 and the
   explicit attribution of equal-factor Hamming extremality to Lindsey.
   This is prior art for the isoperimetric tool, not evidence that the
   state-protocol formulation here was studied in that paper.
3. Sergey Goryainov and Denis Krotov, *Completely regular codes in graphs
   covered by a Hamming graph*, arXiv:2411.09698v2, 2026-10-15,
   [PDF](https://arxiv.org/pdf/2411.09698v2).
   Inspected Definitions 2, 6 and 8, Lemmas 1 and 3, and Corollary 1:
   Hamming products, locally bijective coverings, the group-homomorphism
   constructor and scalar-closed connection sets as syndrome graphs.
   These establish the direct prior-art connection for (10), not a new
   covering constructor claimed by this investigation.
4. Joanna B. Fawcett, *Locally triangular graphs and normal quotients of the
   n-cube*, arXiv:1507.01503v1, 2015-07-06,
   [PDF](https://arxiv.org/pdf/1507.01503),
   [author erratum](https://jfawcett.com/erratum.pdf).
   Inspected the covering definition, Theorem 1.4 and Proposition 3.9,
   including its lifting argument, plus the erratum. They place the binary
   case of Section 8 in established cube-quotient rigidity theory. The
   erratum addresses Example 4.4 and a step concerning Theorem 1.1; neither
   is used above. The all-\(Q\) proof in Section 8 is supplied explicitly,
   and no fieldwide novelty claim is inferred from the bibliography.
