# Uniform two-gain construction: no per-edge coefficient metadata

Authoritative continuation of `THEORY.md`; the greedy construction and its
original receipt are frozen at
`6fb2acf21248360c284dba0eadea093d696608c7`. The earlier alphabet-size and
coefficient-table costs are superseded here. The sharp capacity theorem,
three-hint construction, and four-erasure counterexample remain valid.

## 1. One fixed alphabet works for every H

Let `S={a,b}` be two distinct nonzero elements of a characteristic-two field
with

\[
S\cap S S=\varnothing,\qquad SS=\{a^2,ab,b^2\}.
\]

For every ordered pair `u<v`, use the two columns

\[
g_{uv,0}=e_u+a e_v,\qquad g_{uv,1}=e_u+b e_v.
\]

**Uniform construction theorem.** For every integer `H>=3`, these
`H(H-1)` columns have every subset of size at most three independent. Thus
they attain the field-independent sharp capacity bound of Theorem A with
exactly two hint changes per nonzero raw delta, and support every target with
any two other raw coordinates unavailable.

**Proof.** The only new obligation compared with Theorem B is triangle
independence. In any sorted triangle `u<v<w`, dependence is exactly

\[
a_{uw}=a_{uv}a_{vw}.
\]

The left side is in `S`; the right side is in `SS`, so equality is impossible.
Two parallel columns are independent because `a!=b`; leaf elimination treats
all other three-column supports. The earlier upper bound proves optimal
capacity within fixed linear encodings of column weight at most two. ∎

Two concrete choices:

| Field | Polynomial basis | S | SS |
|---|---|---|---|
| GF(8) | `t^3+t+1` | `{t,t^3}` = integer encodings `{2,3}` | `{t^2,t^4,t^6}` = `{4,6,5}` |
| GF(256) | `t^8+t^4+t^3+t+1` (`0x11b`) | `{t,t^3}` = `{2,8}` | `{4,16,64}` |

The Rust prototype uses GF(256) bytes throughout, including the XOR-only
comparison. It requires no primitive-element assertion: the five explicit
field products in the table establish the needed disjointness. The field and
the two coefficients are fixed for all H. Consequently the asymptotic capacity
ratio `H(H-1)/floor((H+1)^2/4) -> 4` now holds on one fixed alphabet.

Gain matrices, nonbinary cycle codes and avoiding balanced cycles are prior
art; see the primary references in `THEORY.md`. The fixed product-free
two-element choice and its consequences are the present constructive
derivation. No worldwide novelty or priority is asserted.

### Smallest alphabet for attaining the full capacity

**Proposition.** For every H>=3, GF(8) is the smallest characteristic-two
field on which a weight-at-most-two matrix can attain `H(H-1)` columns while
every triple is independent. Among all finite fields, GF(5) is smallest.

**Proof.** Equality in Theorem A forces no singleton columns and exactly two
nonproportional columns on every row pair. Normalize these columns as
`e_u-a e_v`; each pair therefore has a two-element set of nonzero gains.
GF(2) has only one nonzero element. GF(3) and GF(4) have multiplicative groups
of sizes two and three. In a group of order at most three, the product of any
two two-element subsets is the whole group: for each g, the subsets A and
`g B^{-1}` intersect by cardinality. Hence for any three rows, the gain set
on the third pair intersects the product of the other two gain sets, creating
a dependent triangle. GF(5) escapes: gains `{2,3}` have products `{1,4}`,
disjoint from themselves; use the signed columns `e_u-a e_v`. GF(8) escapes
by the explicit characteristic-two choice above. ∎

The proposition concerns attainment of the *full sharp capacity*. Smaller
fields still permit useful lower-capacity encodings; it is not a claim that
three-erasure retrieval in general requires GF(5) or GF(8).

### The capacity bound also constrains nonlinear fixed-dependency encoders

Let A be any finite alphabet of size Q>=2. Let a deterministic encoding
`E:A^L -> A^H` use H equal-size hint cells. For each raw coordinate i assume
a fixed set `S_i` of at most two hint positions, with this global condition:
for every pair of raw inputs differing only at i, all hint cells outside
`S_i` are identical. The hints can otherwise be arbitrary nonlinear functions.
All raw inputs are independent, cell addresses are fixed, and no additional
value-dependent metadata or retained transcript is available.

**Theorem E.** If every target can be recovered exactly with any two other
raw coordinates unavailable, then all `S_i` are nonempty and, writing s for
the number of singleton footprints,

\[
L\le H(H-1)-s(H-2)\le H(H-1),\qquad H\ge3.
\]

**Proof.** Choose any set T of t<=3 raw coordinates and fix all other values.
Each member of T is recoverable from the same complete observation consisting
of all hints and the fixed outside raws. Running those exact decoders gives
joint recovery, so the restricted encoding must be injective on Q^t choices.
Hints outside `union_{i in T} S_i` stay constant: change the coordinates of T
one at a time; every intermediate raw input is legal in the product domain.
Only `|union S_i|` hint symbols vary. Pigeonhole counting therefore gives

\[
\left|\bigcup_{i\in T}S_i\right|\ge |T| \quad (|T|\le3).
\]

In particular there is no empty footprint, at most one singleton per row,
at most two pair footprints on a pair without singleton endpoints, at most
one with one singleton endpoint, and none with two singleton endpoints.
The same count as Theorem A gives the displayed bound. ∎

This extends the *scope* of the sharp capacity conclusion to arbitrary
nonlinear encodings with fixed dependencies. The scalar gain construction
attains it. It does not follow merely from observing at most two changed
hint cells on each individual update: the addresses may then depend on values,
and a single global `S_i` need not exist. Variable routing, unequal cell widths,
stateful layout selection or extra persistent state require new accounting.
The preceding smallest-field proposition still concerns field-linear
encodings; no minimal-alphabet theorem for nonlinear encodings is claimed.

**Classical source of the combinatorial inequality.** The union condition is
the `(k,t)=(3,1)` restricted Hall condition. Bujtás and Tuza, *Relaxations of
Hall's Condition: Optimal batch codes with multiple queries* (2012),
Definitions 1–2 and Theorems 3 and 5, give the corresponding set-system
framework and double-counting bound. Their Theorem 5 with `ell_1=s`,
`ell_2=L-s`, `m=H` is exactly
`s(H-1)+(L-s)<=2*binom(H,2)`. Thus the extremal inequality itself is a
classical specialization, not a new extremal-combinatorics claim. The
application here proves the nonlinear retrieval-to-dependency-set reduction
and provides a fixed-alphabet coded attainment with an exact probe theorem.
Primary full text, inspected for this attribution:
<https://doiserbia.nb.rs/ft.aspx?id=1452-86301100024B>.

## 2. Stable arithmetic identity and capacity growth

Assign the raw coordinate `(u,v,b)`, `0<=u<v<H`, `b in {0,1}`, the dense ID

\[
\operatorname{id}(u,v,b)=v(v-1)+2u+b.
\]

These IDs cover `0,...,H(H-1)-1`, and increasing H does not change an old ID.
The coefficient is determined by b alone. The graph, labels, and adjacency
need no stored per-edge metadata. The global description is H and two fixed
field constants. Arbitrary application key routing remains outside this
typed-coordinate model.

For a numeric ID, recover

\[
v=\left\lfloor\frac{1+\sqrt{1+4\operatorname{id}}}{2}\right\rfloor,
\quad u=\frac{\operatorname{id}-v(v-1)-b}{2},\quad b=\operatorname{id}\bmod2.
\]

The program uses integer `isqrt`; its word/bit arithmetic is explicitly
additional to the constant field-operation count for a typed query. There is
no free constant-time integer-square-root claim in an unbounded-bit model.

To grow from H to H+1, append `2H` zero-valued raw coordinates and one zero
hint. Existing raw values, hint values, IDs and coefficients remain valid.
Initializing those new cells is charged `Theta(H)` writes/space. Subsequent
nonzero initialization of each new coordinate changes exactly two hints.
This proves sequential closure for this capacity-growth operation. It does
not supply arbitrary insertion/deletion membership metadata or concurrent
publication.

## 3. A complete optimum theorem for almost every H

The original decoder tried the first successful target-endpoint component.
The upgraded decoder chooses the successful component of *smallest size* m.
Only the at most two forbidden edges are examined. There is always one with
`1<=m<=3`. After scaling its potential to target coefficient one, its probe
count is exactly

\[
C_m=m(2H-m-1)=
\begin{cases}
2H-2&m=1,\\
4H-6&m=2,\\
6H-12&m=3.
\end{cases}
\]

**Why this count is exact.** Within the selected component the forbidden
edges form a tree of `m-1` edges, all with coefficient zero. Two parallel
zero edges are impossible, and a triangle of zero edges is impossible.
For m<=3 no further zero edge can occur. Every edge leaving the component
has nonzero coefficient. Count the two columns per pair, exclude the target
raw read, and add m hint probes.

**Theorem D.** For `H=3` or `H>=5`, `C_m` is the minimum worst-case unit-probe
cost of any exact deterministic decoder, including nonlinear adaptive
decoders, for this fixed code and forbidden set. H=4 has a genuine exception.

**Proof of the linear lower bound.** Let q be any feasible normalized decoder,
and let k be the number of its nonzero hint coefficients. Its zero-coefficient
columns between selected vertices form a simple triangle-free graph:
two zero parallel columns force both endpoint potentials to zero, and three
zero triangle columns contradict triple independence. By Mantel's theorem,
their number Z is at most `floor(k^2/4)`. Every crossing column has a nonzero
coefficient. Therefore its exact cost is

\[
C(q)=2kH-k^2-Z-1
\ge f_H(k):=2kH-k^2-\lfloor k^2/4\rfloor-1.
\]

Homogeneous forbidden-edge equations force a nonzero potential to extend to
its entire balanced component. If a full q has nonzero target coefficient,
at least one of its target-endpoint component contributions is nonzero. That
component is individually successful, so k>=m. For k=1,2,3,
`f_H(k)=C_k`, which is nondecreasing for H>=3.

For H>=5, the discrete differences of `f_H(k)` strictly decrease with k.
Thus its minimum on `4<=k<=H` is attained at k=4 or k=H. The endpoint values
are

\[
f_H(4)=8H-21\ge6H-12,\qquad
f_H(H)=H^2-\lfloor H^2/4\rfloor-1\ge6H-12.
\]

The second inequality is equality at H=5 and increases thereafter; the first
has gap `2H-9>=1`. Hence no k>=4 beats `C_3`, and no k>=m beats `C_m`.
For H=3 there are no k>=4. The component decoder attains the lower bound. ∎

**Extension to arbitrary deterministic adaptive decoding.** On the all-zero
input, the observed field-linear cell rows must span the target functional,
otherwise a common-kernel vector changes the target while preserving every
response along that transcript. Some fixed linear recovery combination uses
no more cells than that path. Thus the minimum linear-support cost lower
bounds worst-case deterministic adaptive cost, and our fixed decoder attains
it. This is the same independent-input argument as the frozen parent's
binary theorem, applied over a field; it does not assume the adaptive
decoder computes linearly. It gives no randomized expected-cost result.

The theorem supplies an exact closed-form optimum for a new specified code
family without invoking the parent's minimum-cut implementation. For H=3 or
H>=5 its minimax optimum is `6H-12`, attained by a two-edge forbidden path
and an internal target. At H=4 the same number is only the local decoder's
guarantee. It is not a general nonbinary minimum-cut reduction.

## 4. Four-hint counterexample that must be retained

At H=4 use forbidden coordinates `(0,1,0)` and `(1,2,0)` (IDs 0 and 4),
and target `(0,2,1)` (ID 3). The unnormalized component potential is

\[
q=(4,2,1,0),\qquad qg_s=12.
\]

It has three hints and nine raw reads, costing 12. In GF(256), `2^{-1}=141`.
The potential

\[
q'=(4,2,1,141)
\]

also has target coefficient 12, and vanishes additionally on `(0,3,1)` and
`(2,3,0)`. Divide both potentials by 12 to normalize. The latter has four
hints and seven raw reads, costing 11. Its four zero edges form the balanced
four-cycle `0-1-2-3-0`. Since `f_4(4)=11` and supports of size at most three
cannot beat 12 for this forbidden component, 11 is exact.

Thus the statement “a three-hint optimum exists for every H” is false.
The implemented local decoder keeps its three-hint/12-probe bound at H=4;
it is not described as exact there. The counterexample is useful structure:
extra hint reads can reduce enough raw reads to improve the total.

## 5. Resulting costs and evidence budget

| Item | Uniform family |
|---|---|
| Raw / hint storage | `H(H-1)` / H field symbols |
| Coefficient / graph metadata | H plus two fixed field constants; no per-edge table |
| Initial encoding | `Theta(H^2)` field operations and raw reads |
| Delta update | Two hint changes plus one raw change |
| Decoder setup | Constant field operations for at most two forbidden edges; numeric-ID inverse cost separately charged |
| Data-cell query cost | `m(2H-m-1)`, at most `6H-12` |
| Exactness | Minimum deterministic adaptive worst-case cost for H=3 or H>=5; explicit H=4 exception |
| Support discovery | `O(H)` word/field operations by arithmetic incident enumeration |
| Temporary plan | Prototype materializes and sorts `O(H)` support entries for certificates; streaming needs O(1) cursor/potential state |
| Availability changes | No data/hint/coefficient changes and no persistent plans |
| Capacity growth | Append `2H` zero raws and one zero hint; no old recoding or renumbering |

The prototype's sorted certificate is verification work: sorting introduces
`O(H log H)` comparison work, not part of the unsorted support-discovery
bound. Similarly, its exhaustive batch and repeated full-encoding assertions
are validation costs, not claimed per-operation performance.

Before executing the upgrade batch: freeze the uniform source and separate
oracle, then repeat exactly the H=3..8 target/forbidden enumeration, all
one-/two-/three-column ranks, and the same three negative controls. Add the
explicit H=4 11-versus-12 certificate, verify the zero-graph counting inequality
independently, and retain the fixed-field product identity. Bound: one core,
120 seconds. The prior 140,300 certificates are historical evidence and must
not be added to the new batch as if they were extra coverage of the same code.

No hardware timing, proof-kernel formalization, arbitrary native payload,
concurrent publication, durability or engine-speed claim is made.

### Exact packed-word lift

An arbitrary 64-bit raw word may be represented as eight independent GF(256)
lanes, applying each fixed gain separately to every byte. Store each hint as
one 64-bit word with the same lane layout. This preserves all bit patterns,
two hint-word changes per nonzero raw-word delta, and the same number of
word-cell probes. Field operations are now eight lane operations unless a
separately measured implementation provides a cheaper realization.

For the lower bound, restrict inputs to words with one varying lane and all
other lanes zero. Each word probe then reveals only one field value, so any
exact adaptive word decoder would induce the already bounded scalar decoder.
Thus the exact query optimum transfers for H=3 or H>=5. This is an exact
fixed-size bit-vector result; it does not encode arbitrary Rust values with
ownership, borrowing, destructor or non-Clone semantics.
