# Independent review: four unavailable raws and exact local decoding

Issue #27; reviewer task restricted to the newly proposed exponent family,
its capacity bound, and its exact local decoder. No active outside research
branch or original H=5/Johnson-triple search was read or run. This is a
mathematical review plus an independently implemented modular-rank check,
not a proof-assistant formalization or a performance experiment.

## Verdict

The reviewed claims hold with the scopes stated below. I found no
counterexample. The explicit gain formula has four-column independence;
the nonlinear fixed-footprint capacity bound and its H>=5 equality structure
are correct; the necessary linear alphabet bound is correct. The stronger
query result proposed during review also holds: the smallest successful
forbidden tree component is **globally optimal in hint/raw data-cell probes
for every H>=3** for this exponent family. The H=5 case requires its own
five-cycle argument; excluding only balanced triangles and four-cycles
would not by itself close that case.

## 1. Exponent identities and independence

For labels `1<=u<v<=H`, let

\[
g_{uv}=e_u-a_{uv}e_v,\quad
a_{uv}=\alpha^{w(u,v)},\quad w(u,v)=uv,
\quad \operatorname{ord}(\alpha)=M>3H^2.
\]

Direct expansion gives, for `a<b<c`,

\[
w(a,b)+w(b,c)-w(a,c)=ab+c(b-a)>0.
\]

The three four-cycles on `a<b<c<d`, up to reversal, have exponents

\[
\begin{aligned}
a-b-c-d-a &: ab+bc+d(c-a),\\
a-b-d-c-a &: (b-c)(a+d),\\
a-c-b-d-a &: (a-b)(c-d).
\end{aligned}
\]

The first is positive, the second negative and the third positive. Their
absolute values are strictly below `3H²`: each of the first expression's
three positive terms is below H²; the second has magnitude below 2H² and
the third below H². The triangle exponent is below 2H². Therefore none
vanishes modulo M.

The preceding candidate `w(u,v)=v(u+v)` with `M>6H²` was correct. Independent
prior-art review suggested the simpler product exponent; the extra square
term was unnecessary. This review and its executable receipt now verify the
product formula. The earlier identity is a superseded correct construction,
not a failed theorem. Product exponent matrices themselves are prior art:
Fossorier, *Quasi-Cyclic Low-Density Parity-Check Codes From Circulant
Permutation Matrices* (2004), §III.B.2, explicitly uses `p_{j,l}=jl mod p`
([primary paper](https://www.josephboutros.org/ldpc_vs_turbo/ldpc_Fossorier_ITaug04.pdf),
DOI `10.1109/TIT.2004.831841`). I inspected that section. Its QC Tanner-graph
construction is not an established equivalence to this complete-graph
scalar gain encoding or the exact retrieval optimum proved here; the
ingredient is credited without claiming a new product-exponent technique.

Here is the complete reduction to column independence, including the graph
scope. The supports form a **simple** graph, one column per unordered pair.
In a linear dependence, a leaf row forces the coefficient of its sole edge
to vanish. Repeatedly remove leaves. A simple connected component with two
independent cycles needs at least five edges; thus an edge subset of size at
most four leaves only a triangle or a four-cycle, or no edges. On a remaining
cycle, the square gain-incidence matrix is singular exactly when the
oriented product of its gains is one, by successively solving the vertex
equations. The displayed exponents exclude that. Disconnected components
separate into disjoint row supports. Hence every subset of at most four
columns is independent.

The simplicity condition matters: this leaf/cycle classification is not
automatically valid for a different family with parallel edges or singletons.
The exponent bound is a sufficient order bound, not a minimal alphabet result.

## 2. Nonlinear footprint capacity

Let independent raw symbols and hint cells have the same finite alphabet
size Q. There is no extra persistent value-dependent information. The encoder
may be nonlinear, but every raw coordinate has a globally fixed, nonempty
dependency footprint of size at most two among the H hint cells.

For every raw subset T of size at most four, exact recovery of each member
when all of T is unavailable implies that the hints depending on T jointly
distinguish all Q^|T| assignments, after fixing the other raws. Consequently
the union of those footprints has size at least |T|. This is valid for
adaptive decoders too: they cannot distinguish identical complete available
cell contents. It is not a statement about value-dependent footprints or
unequal-capacity cells.

Every three-hint set therefore contains at most three complete raw
footprints. If s footprints are singletons and L−s are pairs, summing over
the three-hint subsets gives, for H>=3,

\[
s\binom{H-1}{2}+(L-s)(H-2)\le3\binom H3,
\]

and hence

\[
L\le\binom H2-\frac{s(H-3)}2.
\]

An integer floor may be applied on the right. There are no zero footprints,
since even a single unavailable independent raw could not then be recovered.

For H>=5, equality `L=binom(H,2)` forces `s=0` and equality in every
three-hint count. If `w_ij` is pair multiplicity, every triangle has
`w_ij+w_ik+w_jk=3`. Fix i,j and let `d_k=w_ik−w_jk` for the other vertices.
Subtracting triangle equations gives `d_k+d_l=0` whenever k,l are distinct
outside i,j. There are at least three such vertices, so the three pairwise
equations force each d to zero over the integers. All pair multiplicities
are therefore equal, and a triangle forces the common value to one.

At H=4 this conclusion is false. Opposite pairs may have multiplicities
`(2,1,0)`, giving triangle sums three but nonuniform support. The checker
independently finds rational rank four for the six-variable H=4 triangle
system, and rank ten for the ten-variable H=5 system. These finite rank
checks support, rather than replace, the general argument above. The H=4
example is a footprint certificate, not an asserted realized nonlinear code.

## 3. Necessary field size at capacity

For a field-linear capacity-attaining encoder with H>=5, the preceding
equality theorem forces one genuinely two-supported column on every pair.
Scale each column to a gain-incidence form. Fix vertices u,v. Its direct
gain and the effective gains of the H−2 distinct two-edge paths between
them are nonzero. Equality of a path gain and the direct gain balances a
triangle. Equality of two path gains balances the four-cycle formed by
their distinct intermediates. Both contradict four-column independence.
There must be H−1 distinct elements of the field's multiplicative group:

\[
|K|-1\ge H-1,\qquad |K|\ge H.
\]

This necessity is **linear over a field**, not a proved nonlinear alphabet
bound. It also does not give a constant-cost implementation of field
arithmetic or mean that different-size fields have equal physical cell cost.

## 4. Review of the stronger exact query theorem

Let F contain at most three forbidden nontarget raw edges. Its components
are trees on at most four vertices, isolated vertices, or an unbalanced
triangle. A tree component has one free scalar potential, nonzero at every
vertex when the scalar is nonzero. An unbalanced component has only zero
potential. At least one component containing a target endpoint permits
a nonzero target coefficient, by four-column independence. Let m be the
smallest size of such a successful free component. Then `m<=4`.

Selecting exactly that component yields a valid normalized decoder.
Its internal zero edges are exactly its m−1 tree edges: an additional zero
edge would close a balanced cycle of length at most four. It therefore costs

\[
C_m=mH-\frac{m(m+1)}2.
\tag{1}
\]

For an arbitrary feasible decoder, let k be its number of nonzero hint
potentials. Every active forbidden tree component is selected in full and
at least one is successful, so `k>=m`. Let Z be the number of zero-coefficient
raw edges whose endpoints are both among those k vertices. The exact cost is

\[
C(q)=kH-\frac{k(k-1)}2-Z-1.
\tag{2}
\]

All forbidden coefficients are zero and the target has nonzero coefficient,
so the final `−1` removes exactly the target raw. The zero-edge graph on the
nonzero potentials contains neither a triangle nor a four-cycle: multiplying
its potential ratios around any cycle would balance that cycle.

### The extremal zero-edge bound

Count ordered length-two paths in that graph. Nonadjacent ordered endpoint
pairs have at most one common neighbor; adjacent pairs have none. Therefore

\[
\sum_v d_v(d_v-1)\le k(k-1)-2Z,
\quad\text{so}\quad\sum_v d_v^2\le k(k-1).
\]

Cauchy–Schwarz gives

\[
Z\le\left\lfloor\frac{k\sqrt{k-1}}2\right\rfloor.
\tag{3}
\]

This bound applies only to zero edges between **nonzero** potential vertices.
Edges joining two zero-potential vertices are already excluded in deriving
(2); including them in Z would invalidate this argument.

### k<=4 and the small values of H

For k<=4 the zero graph is a forest, so `Z<=k−1` and (2) is at least
`C_k=kH−k(k+1)/2`. This sequence is nondecreasing for `k<=H`.
It proves the result for H=3 and H=4, and handles small supports for every H.

For H=5 there is an additional issue: a zero five-cycle would allow
`k=5,Z=5`, costing nine instead of the candidate `C_4=10`. For **this explicit
exponent family**, the 12 undirected Hamilton cycles on labels 1..5 have
signed exponents, in canonical order,

```
35, -1, 8, 12, 5, -23, 20, -17, 12, 12, 12, -9.
```

I regenerated this list without importing the construction implementation.
All are nonzero with magnitude at most 35, below `75<M`. Thus there is no
balanced five-cycle either. Every zero graph on these five vertices is a
forest, and `C_5=10=C_4`. This closes H=5 without incorrectly asserting that
all gain choices with no balanced three/four-cycle have the same property.

At H=6 the only remaining support sizes are k=5,6. Equation (3) gives
`Z<=5,6`, respectively. Substitution in (2) gives 14 in either case,
equal to `C_4`.

### H>=7

For real k>=5 the bound

\[
f(k)=kH-\frac{k(k-1)}2-\frac{k\sqrt{k-1}}2-1
\]

is concave, since

\[
f''(k)=-1-\frac{3k-4}{8(k-1)^{3/2}}<0.
\]

Its minimum on `[5,H]` is at an endpoint. At five,
`f(5)=5H−16>=4H−10=C_4`. At H the needed inequality is

\[
H^2-7H+18\ge H\sqrt{H-1}.
\]

Its left side is positive for H>=7. With `t=H−7`, the difference of the
squares is exactly

\[
t^4+13t^3+65t^2+119t+30>0.
\]

Thus (2) is at least `C_4>=C_m` on all larger supports. Together with the
constructive support of size m, this proves **global optimum (1) for all
H>=3**. The parent all-zero-transcript proof extends to fixed linear field
observations, so deterministic adaptive worst-case cost has the same optimum.

This exactness is for uniform hint/raw **data-cell** costs. It does not price
coefficient generation, field multiplication, numeric raw-ID inversion,
availability input parsing or native-value ownership. Weighted nonuniform
probe costs need a different optimization argument.

## 5. Independent finite evidence

`verify_four_erasure_exponents.py` imports no graph-cut, gain-graph or
candidate implementation. Its fixed work is:

- verify that 257 is prime and that 3 has exact multiplicative order 256;
- construct the actual field columns and Gaussian-eliminate all 2,388
  column subsets of sizes one through four for H=3..6;
- check the H−1 distinct nonzero path gains for all 34 vertex pairs;
- expand 4,960 triangle and 107,880 four-cycle integer identities on labels
  up to 32, and independently enumerate all 12 relevant five-cycles;
- check 32,893 integer zero-graph cost bounds for H=3..256, including the
  exact H=6 floor and H=5 exception handling;
- check the equality-system ranks and retain the H=4 nonuniform footprint;
- retain failures from alpha=1 (balanced triangle, rank two) and a set of
  five columns on four rows (rank four), preventing an unsupported extension
  to five unavailable raws.

The results and complete H=4/H=6 matrix witnesses are in
`four-erasure-review.json`; it binds the independent source SHA-256.

```sh
python3 research/sparse-retrieval/graph/verify_four_erasure_exponents.py \
  --output /tmp/four-erasure-review-replay.json
```

The finite integer cost checks test an algebraic lower-bound expression,
not every scalar potential in a finite field. The general optimality proof
is the argument in §4. The rank checks are direct tests of all small column
sets, not a hidden exhaustive query or solver run. No worldwide novelty,
formal proof-kernel, hardware-performance or complete-engine claim is made.
