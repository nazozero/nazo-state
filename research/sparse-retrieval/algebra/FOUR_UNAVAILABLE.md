# Four unavailable coordinates: capacity halves and the field must grow

Issue #27 continuation after the uniform three-unavailable construction.
This document treats independent equal-width raw symbols, fixed hint
dependencies of size at most two, and exact retrieval of every target while
any three other raws may be unavailable. All hints remain available.

The capacity inequality is a specialization of classical restricted Hall
double-counting, not a claim of a new extremal bound. The contribution here
is the exact retrieval interpretation, an implicit polynomial-exponent gain
construction attaining it, and the field-size/representation consequences.

## 1. Nonlinear capacity bound

Let `E:A^L -> A^H` be an arbitrary deterministic encoder over a finite
alphabet A of size at least two, with one globally fixed dependency footprint `S_i`, `|S_i|<=2`,
for every raw coordinate. Equal-size raw and hint cells, independent raw
inputs, fixed cell addresses and absence of extra value-dependent state are
essential. Theorem E's injectivity proof now applies to every `|T|<=4`:

\[
\left|\bigcup_{i\in T}S_i\right|\ge |T|.
\]

In particular each three-element set of hint positions contains at most
three complete footprints. Let s be the number of singleton footprints.
Counting incidences of footprints with containing three-element sets gives,
for H>=3,

\[
s\binom{H-1}{2}+(L-s)(H-2)\le3\binom H3.
\]

After division by H-2,

\[
\boxed{L\le\binom H2-\frac{s(H-3)}2.}
\]

An integer floor is understood on the right. In particular `L<=binom(H,2)`.
This is half the sharp three-unavailable capacity `H(H-1)`. The drop is a
necessary information/dependency effect, not a failure of the uniform gain
choice, and applies to nonlinear hint functions in the stated model.

The exact counting framework predates this task:

- Bhattacharya, Ruj and Roy, *Combinatorial Batch Codes: A Lower Bound and
  Optimal Constructions*, arXiv:1102.4951v1 (2011), Section 2, HC1/HC2 and
  equation (2.1): <https://arxiv.org/pdf/1102.4951>.
- Bujtás and Tuza, *Relaxations of Hall's Condition: Optimal batch codes
  with multiple queries* (2012), Theorems 3 and 5:
  <https://doiserbia.nb.rs/ft.aspx?id=1452-86301100024B>.

Their combinatorial batch-code interpretation differs from the encoded-hint
model here. The restricted Hall inequality is reused after proving the
information-theoretic dependency reduction; it does not automatically supply
field coefficients or a query algorithm.

## 2. An explicit gain formula attains the bound

Number hint vertices `1,...,H`. Choose a finite field K and an element alpha
of multiplicative order M satisfying

\[
M>3H^2.
\]

For every `1<=u<v<=H`, create one raw coordinate with column

\[
g_{uv}=e_u-a_{uv}e_v,\qquad
a_{uv}=\alpha^{w(u,v)},\qquad w(u,v)=uv.
\]

The formula has `L=binom(H,2)` columns and no per-edge coefficient table.
Characteristic two changes minus to plus. A primitive alpha in a field with
`|K|-1>3H^2` suffices. This is a sufficient bound, not a minimal alphabet.

**Theorem F.** Every set of at most four columns of this matrix is independent.
Therefore every target is retrievable with any three other raws unavailable,
and the nonlinear fixed-dependency capacity bound is attained.

**Proof.** For a simple graph's signed gain matrix, a cycle is dependent
exactly when its oriented gain product is one. Leaf elimination reduces any
set of at most four edges to a forest, a triangle or a four-cycle. Thus it
suffices to exclude balanced triangles and four-cycles.

For sorted vertices `a<b<c`, the oriented triangle exponent is

\[
w(a,b)+w(b,c)-w(a,c)=ab+c(b-a)>0.
\]

For sorted `a<b<c<d`, the three undirected four-cycles, up to orientation,
give the following exponents:

| Cycle | Signed exponent |
|---|---|
| a-b-c-d-a | `ab+bc+d(c-a)>0` |
| a-b-d-c-a | `(b-c)(a+d)<0` |
| a-c-b-d-a | `(a-b)(c-d)>0` |

Every displayed integer is nonzero and has absolute value strictly less than
`3H^2`. Since M exceeds that bound, none is zero modulo M. No relevant cycle
is balanced. There are no parallel pairs or singleton columns, and the
leaf/cycle classification exhausts all at-most-four-edge supports. ∎

The cyclic-gain representation and cycle independence criterion are classical
gain-graph/LDPC-code ingredients, attributed in `THEORY.md`. The present
specialization is a direct derivation for this bounded-availability task.
Product-exponent arrays are already used in Fossorier, *Quasi-Cyclic
Low-Density Parity-Check Codes From Circulant Permutation Matrices* (2004),
Section III.B.2, DOI <https://doi.org/10.1109/TIT.2004.831841>. That QC-LDPC
model is not the same as this exact raw/hint retrieval model; the product
ingredient itself is not claimed as novel. A worldwide novelty search for
the complete retrieval construction has not been completed.
The full paper was read at
<https://www.josephboutros.org/ldpc_vs_turbo/ldpc_Fossorier_ITaug04.pdf>;
its printed page 1790 also warns that the unrestricted product-array Tanner
girth is at most six. That statement does not contradict the different
ordered, pair-supported gain-matrix construction proved above.

The first derived exponent was `w(u,v)=v(u+v)` with order `M>6H^2`.
An independent simplification removed the unnecessary `v^2` term; the
three factorizations above show why the smaller formula and stronger bound
remain valid. The original formula is retained here as derivation history,
not as an additional unreported experiment.

### Why this replaces, rather than conceals, a search

A preceding existence argument chose one gain per pair greedily, excluding
products on every prior path of length two or three. It needed at most
`(H-2)+(H-2)(H-3)=(H-2)^2` excluded gains per edge, but discovering those
constraints took `O(H^2)` work per edge and storing arbitrary gains needed
`Theta(H^2 log|K|)` bits. The explicit exponent formula removes that search
and table. It currently pays a larger sufficient field constant and modular
exponentiation. Neither search time nor arithmetic is declared free.

## 3. Equality forces complete simple support when H>=5

**Theorem G.** For H>=5, if the capacity `L=binom(H,2)` is attained by any
nonlinear fixed-dependency encoder in this model, every footprint is a pair
and every hint pair occurs exactly once.

**Proof.** The singleton penalty forces s=0. Equality in the sum of all
three-position subset bounds then forces each subset `{i,j,k}` to contain
exactly three footprints. Write `m_ij` for pair multiplicity and
`d_ij=m_ij-1`. Every triangle satisfies

\[
d_{ij}+d_{ik}+d_{jk}=0.
\]

On four distinct vertices these equations imply that opposite edges have
equal d (subtract pairs of triangle equations, then divide an integer equality
by two). For H>=5, two adjacent edges have some edge disjoint from both;
therefore all d are equal. A triangle equation gives three times that common
integer equal to zero. Thus every d is zero. ∎

The dimension condition matters. At H=4, opposite pair multiplicities
`m_12=m_34=2`, `m_13=m_24=1`, `m_14=m_23=0` satisfy every three-vertex count
with L=6 but are not the complete simple graph. This is a footprint-level
counterexample to extending the uniqueness argument to H=4; it is not by
itself a supplied encoding on that footprint.

## 4. A necessary alphabet growth for linear attainment

**Theorem H.** At H>=5, a field-linear weight-at-most-two encoding attaining
`L=binom(H,2)` with four-unavailable recovery requires `|K|>=H`.

**Proof.** By Theorem G there is one nonzero pair-supported column on every
hint pair; scale it to `e_u-a_uv e_v` with nonzero gains. Fix distinct endpoints
u,v. The direct edge and each of the H-2 two-edge paths through a different
intermediate vertex determine H-1 nonzero gain ratios from u to v.
The direct gain must differ from every path gain, or a triangle is balanced.
Two different path gains must differ, or their union is a balanced four-cycle.
Consequently K* has at least H-1 distinct elements: `|K|-1>=H-1`. ∎

This proves a genuine distinction from three-unavailable full capacity, which
the uniform family attains over fixed GF(8). At four-unavailable full capacity,
a fixed finite field cannot serve arbitrarily large H. The gap between the
necessary `|K|>=H` and the sufficient `|K|>3H^2+1` remains open here.
The necessity statement is field-linear; no corresponding nonlinear-alphabet
lower bound is claimed.

## 5. Local decoder and resource costs

The graph of at most three forbidden edges has either tree components of at
most four vertices or an unbalanced triangle, whose potentials are forced to
zero. Try the free components containing the target endpoints, normalize a
successful potential to target coefficient one, and select a smallest one.
At least one succeeds by the four-column independence theorem.

If its size is m<=4, its internal zero edges are precisely the m-1 tree edges:
an additional one would close a forbidden balanced cycle of length at most
four. Hence the constructed unit-probe cost is exactly

\[
C_m=mH-\frac{m(m+1)}2.
\]

For H>=4 it is at most `4H-10`; H=3 has at most three hints and three probes.
Section 6 proves that the smallest-component choice is globally optimal for
this explicit exponent family, including exact deterministic adaptive decoders.

Using zero-based vertex indices `0<=u<v<H`, the stable raw ID is
`v(v-1)/2+u`; coefficients use labels u+1,v+1 in the exponent formula. Growing
H within the originally selected field-order budget appends H new raw
coordinates and one new hint without changing any existing ID or coefficient.
Appending zero raw values preserves all old hint values; the initialization
of new cells remains charged.

| Item | Charge |
|---|---|
| Raw / hint symbols | `binom(H,2)` / H |
| Coefficient description | Field representation, alpha and H; no edge table |
| Gain discovery | Explicit integer exponent plus `O(log H)` field multiplications by repeated squaring |
| Field width | `O(log H)` bits for a sufficient chosen family; finite-field representation and primitive-element setup are supplied/charged |
| Initial encoding | `O(H^2 log H)` field multiplication upper bound when every gain is recomputed |
| Delta update | One raw and two hint changes; the prototype reads and modifies all three, plus exponentiation; deriving a delta from a replacement value is separate work |
| Query support | At most four hint potentials, incident-edge enumeration `O(H)`; `O(H log H)` field multiplication upper bound for recomputed coefficients |
| Temporary query plan | Prototype materializes `O(H)` raw-support entries and sorts them with `O(H log H)` comparisons for certificates; unsorted mathematical discovery is `O(H)` visits and can stream with constant cursor/potential state |
| Numeric raw-ID inverse | Integer square root / word arithmetic, separately charged |
| Dynamic availability | At most three forbidden typed coordinates supplied; no recoding or persistent query tables |
| Capacity growth | H new raw cells plus one hint; old codes valid only while the original field-order condition holds |

CPU-time optimality, native arbitrary Rust payload representation, publication,
crash durability and complete state-engine performance remain outside this
scalar model.

## 6. Exact minimum probes from a girth bound

**Theorem I.** For every H>=3, the smallest successful forbidden-tree component
decoder attains the minimum worst-case unit-probe cost of any exact deterministic
decoder for this explicit code, even if decoding is nonlinear and adaptive.

Let q be a feasible normalized linear decoder with k nonzero hint potentials.
Its zero-coefficient edges on those vertices form a simple graph with no
triangles or four-cycles. Let Z be their number. Direct counting gives

\[
C(q)=kH-\frac{k(k-1)}2-Z-1.
\]

The `-1` excludes the target raw cell. For k<=4 the zero graph is a forest,
so `Z<=k-1` and `C(q)>=C_k=kH-k(k+1)/2`. Every feasible support includes an
individually successful target-endpoint component; thus k is at least the
smallest successful component size m. The numbers C_k are nondecreasing for
`k<=H`.

For larger k use a classical girth-five counting argument, included here.
For any vertex v, its neighbors and its distance-two vertices are all
distinct; otherwise there is a triangle or a four-cycle. Therefore

\[
\sum_{u\in N(v)}d(u)\le k-1.
\]

Sum over v to obtain `sum_v d(v)^2<=k(k-1)`. Cauchy--Schwarz then gives

\[
Z\le\left\lfloor\frac{k\sqrt{k-1}}2\right\rfloor.
\]

The resulting real lower bound

\[
f_H(k)=kH-\frac{k(k-1)}2-\frac{k\sqrt{k-1}}2-1
\]

is concave for k>=5, since
`f_H''(k)=-1-(3k-4)/(8(k-1)^(3/2))<0`. Its minimum on `[5,H]` is at an
endpoint. At k=5 it is `5H-16>=4H-10` for H>=6. At k=H, comparison with
`4H-10` reduces to

\[
H^2-7H+18\ge H\sqrt{H-1}.
\]

For H>=7 the left side is positive. Squaring and writing `t=H-7>=0`, the
difference is

\[
(H^2-7H+18)^2-H^2(H-1)
 =t^4+13t^3+65t^2+119t+30>0.
\]

For H=6 the integer bound directly gives costs at least 14 at k=5 and k=6,
equal to C_4. H=3,4 have no k>=5 cases.

### Complete H=5 certificate

The general girth-five argument leaves k=5 at H=5 open. In this particular
formula the zero graph has no five-cycle either. The 12 undirected Hamiltonian
cycles on labels 1,...,5 have these signed exponent sums:

| Cycle, returning to 1 | Exponent |
|---|---:|
| 1-2-3-4-5 | 35 |
| 1-2-3-5-4 | -1 |
| 1-2-4-3-5 | 8 |
| 1-2-4-5-3 | 12 |
| 1-2-5-3-4 | 5 |
| 1-2-5-4-3 | -23 |
| 1-3-2-4-5 | 20 |
| 1-3-2-5-4 | -17 |
| 1-3-4-2-5 | 12 |
| 1-3-5-2-4 | 12 |
| 1-4-2-3-5 | 12 |
| 1-4-3-2-5 | -9 |

Fixing first vertex 1 and selecting the orientation whose second vertex is
smaller than the last enumerates all `(5-1)!/2=12` possibilities. Each sum is
nonzero and has magnitude at most 35, below `3H^2=75<M`. Thus the five-vertex
zero graph is a forest, Z<=4, and a five-hint decoder costs at least
`25-10-4-1=10=C_4`. This completes all H.

The smallest successful component attains C_m, so the linear lower bound is
sharp. The independent-input all-zero transcript/kernel argument from
`UNIFORM_THEORY.md` applies over any field and promotes this to minimum
worst-case cost for all exact deterministic adaptive decoders. It does not
establish randomized expected-cost optimality.

The worst query therefore costs exactly `4H-10` for H>=4: choose three
forbidden edges forming a tree on four vertices and any internal target edge
outside that tree. Its only potentially successful endpoint component has
size four. At H=3, a two-edge forbidden tree with its remaining internal
target attains the worst cost three.

The reusable mathematical connection is that zero-coefficient edges in a
gain decoder form a graph of restricted girth; extremal edge counts then
bound total read support. This is distinct from searching for the optimal q
by a general solver. Avoiding balanced cycles alone must not be advertised
as arbitrary-r column independence: larger unbalanced bicyclic edge sets
can also be dependent.

## 7. Frozen finite check before execution

The new standalone Rust prototype uses prime field `F_257`, alpha=3. The
checker must establish primality of 257 and `3^128=-1 mod257`; since 256 is
a power of two, this certifies exact multiplicative order 256. The theorem's
bound then covers H=3..9, and the prototype accepts exactly that range before
performing size arithmetic. The frozen full query batch remains H=3..6.
Raw and hint cells have the same u16 representation; these are prime-field
symbols, not arbitrary 16-bit payloads.

All hints remain available throughout this model. The distance of `ker(G)`
controls erasures among raw coordinates when the syndrome is known. It is
different from the distance of the systematic stored code `(x,Gx)`: changing
one raw coordinate changes that raw and its two hints, so the latter has
distance at most three and does not correct four arbitrary stored-cell erasures.

Acceptance: all target/forbidden sets of size at most three for H=3..6
(8,518 query certificates), every column subset of size at most four by an
independent modular-rank checker, actual raw coefficients, and simple cycle
exponent identities. Include the H=4 footprint uniqueness counterexample,
the complete 12-entry H=5 cycle certificate, and a five-column/four-row
dependence boundary. Optimize all available-cell subsets only for H=3,4
to check the new exactness conclusion independently at small size. No large
search or timing matrix is requested. Budget: one core, 60 seconds; retain
only compact receipts and examples. Evidence status is recorded by the separate
receipt, not inferred merely from this plan.

## 8. Executed receipt

`four-receipt.json` records the simplified `w=uv` implementation and the
separate Python oracle. The frozen batch passed 8,518 actual recovery
certificates and 2,388 independently computed column-subset ranks. All 168
queries at H=3,4 also matched complete available-cell-subset optimization.
The 12 H=5 cycle values, equality-system ranks, and H=4 non-simple Hall
counterexample were independently regenerated by the checker.

| H | Raw coordinates | Maximum probes observed | Maximum selected hints |
|---:|---:|---:|---:|
| 3 | 3 | 3 | 3 |
| 4 | 6 | 6 | 4 |
| 5 | 10 | 10 | 4 |
| 6 | 15 | 14 | 4 |

The Rust program also checked 4,096 deterministic delta-update/availability
steps and growth without old coefficient or ID changes. Those checks are
same-source evidence, explicitly distinct from the independent rank and
coefficient oracle. The prototype's symbol storage is u16 with values only
in F_257; no arbitrary-u16-payload or hardware performance result is implied.

Reproduction:

```sh
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/sparse-retrieval/algebra/four_unavailable.rs -o /tmp/four-unavailable
python3 research/sparse-retrieval/algebra/verify_four_unavailable.py \
  /tmp/four-unavailable /tmp/four-receipt.json
```

The graph subdirectory's independent checker and receipt were also updated
to the final `w=uv` formula before C3 publication. It repeats the same 2,388
rank configurations with a separate implementation and checks further integer
identities; repeated configurations must not be added together as broader
instance coverage. The earlier `v(u+v)` derivation remains historical context,
not a second current batch.
