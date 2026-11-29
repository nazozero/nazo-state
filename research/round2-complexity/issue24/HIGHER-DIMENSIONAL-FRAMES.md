# Higher-dimensional compatible frames and the cost of sparse defects

Research date: 2026-11-29, Asia/Shanghai. Continuation of Issue #24 after the
source freeze `544862f8652e6e9621567d6999e9c80831fbe036` (C15). This document
adds parameterized proofs; it does not change the frozen two-dimensional Rust
witness or repeat its tests. Status: new proof draft for independent review.
The research remains active.

## 1. What is being generalized

`SPARSE-COMPATIBILITY.md` gives exact original-coordinate and all-translation
bilinear queries using a two-dimensional boundary/coboundary frame. The same
construction exists in every fixed dimension. More substantially, the exact
one-write space bound grows beyond a constant amount of redundancy: in three
dimensions the varying logical state has `3N-3` field dimensions, while every
one-field-cell update representation needs at least `4N` cells. A matching
frame exists. The excess `N+3` cells is necessary in this precise locality model.

A second result separates a small defect description from a sparse explicit
representative. Two nonzero divergence charges can force a long edge support.
A third result shows where a cheap implicit path can move that cost: a specific
canonical-path change requires a long update to an explicit face frame. Neither
result is a universal lower bound on implicit or nonlinear data structures.

**Prior art.** Cubical chain complexes, torus homology, discrete divergence/curl,
path flows and elementary Hamming-neighborhood counts are established tools.
[Hatcher, *Algebraic Topology*, Section 3.B, printed pp. 273--275](https://pi.math.cornell.edu/~hatcher/AT/ATch3.4.pdf)
defines the tensor-product chain boundary and proves its Kunneth theorem. We
inspected that definition and Theorem 3B.5; the rank calculation below instead
gives an explicit decomposition for this finite family, with no general
Kunneth theorem required as a black box. The exact direct constructor, charged
state model and representation-specific barriers below are deductions in this
investigation, not a claim to have invented algebraic topology or shortest
paths. None relies on a recent unverified manuscript or on a numerical solver.

## 2. Model and oriented operators

Let `d>=2`, `L>=3`, `G=(Z/LZ)^d`, `N=L^d`, over an arbitrary field `F`.
There are `N` vertices, `dN` oriented edges, and `binom(d,2)N` oriented square
faces. Edge `e_i(z)` goes from `z` to `z+e_i`. Face `(i,j,z)`, with `i<j`, has
boundary

```
e_i(z) + e_j(z+e_i) - e_i(z+e_j) - e_j(z).            (1)
```

Let `D=partial_1` be edge incidence, let `B=partial_2` map face coefficients
to their boundaries, and set `C=D^T`. Explicitly,

```
(D X)(z) = sum_i [X_i(z-e_i)-X_i(z)],
(C b)_i(z) = b(z+e_i)-b(z).
```

For `a=(a_ij(z))`, the edge-coordinate decoder is

```
(B a)_i(z)
 = sum_(j>i) [a_ij(z)-a_ij(z-e_j)]
 + sum_(j<i) [a_ji(z-e_j)-a_ji(z)].                   (2)
```

Every individual face column of `B` has four nonzero entries and every vertex
column of `C` has `2d`. In characteristic two a minus sign equals a plus sign;
all named edges are still distinct because `L>=3`, so none disappears. Summing
(1)'s signed endpoints gives `D B=0`, hence `B^T C=0`.

For translations `(T_s w)_i(z)=w_i(z+s)`, all these operators commute with
translation, with its appropriate action on vertices, edges or faces. Thus

```
B^T T_s C = 0,                 for every s in G.     (3)
```

The observations include every original scalar edge coordinate of both factors
`x,y in F^(dN)`, and every `H_s=x^T T_s y`. The compatible family permits
arbitrary independent increments `x+=B u`, `y+=C v`. Input as one face/vertex
generator is explicit; native deltas retain the exact fallback costs already
stated for C15, with the dimension-dependent support counts below.

## 3. Rank proof valid in every characteristic

We prove

```
rank D = N-1,
rank B = (d-1)N-d+1,
dim(im B direct-sum im C) = dN-d.                    (4)
```

The direct sum in the last line means the two independent factors of the
logical state, not an assertion that the two spaces inside one edge space have
trivial intersection. In small characteristic they need not have the geometric
orthogonal decomposition familiar over the real numbers.

### 3.1 Split the one-dimensional circle explicitly

For a length-`L` circle, use vertices `v_0,...,v_(L-1)` and edges
`e_0,...,e_(L-1)`, with `partial e_i=v_(i+1)-v_i`, modulo `L`. Define

```
z = e_0+...+e_(L-1),
f_i = e_0+...+e_(i-1),        1<=i<L,
w_i = v_i-v_0,               1<=i<L.
```

The vertex list `v_0,w_1,...,w_(L-1)` and edge list
`z,f_1,...,f_(L-1)` are bases over every field. For vertices this is immediate
by their individual nonzero coordinates. For edges the `f_i` form a triangular
basis of the first `L-1` edges and `z` has coefficient one on the remaining
edge. Their differentials are

```
partial z=0,              partial f_i=w_i.
```

Thus the circle chain complex is the direct sum of a zero-differential complex
`H` with one basis vector in degree zero (`v_0`) and one in degree one (`z`),
and `L-1` two-term complexes `K_i: f_i -> w_i`, each map being the identity in
these bases. No division by `L` occurs.

Each `K_i` is explicitly contractible: define `s(w_i)=f_i`, `s(f_i)=0`; then
`partial s+s partial=I`.

### 3.2 Tensor the split complexes

The cubical complex on `G` is the tensor product of `d` such circle complexes.
For homogeneous tensor factors, the boundary is

```
partial(c_1 tensor ... tensor c_d)
 = sum_i (-1)^(deg c_1+...+deg c_(i-1))
       c_1 tensor ... tensor partial c_i tensor ... tensor c_d.    (5)
```

This agrees with the oriented edge and square formulas above. Expanding the
direct sums splits the product complex into components. A component involving
at least one `K_i` has zero homology: move one such factor to the front with the
usual graded tensor sign, and use `S=s tensor I`. Direct substitution into (5)
gives `partial S+S partial=I`; the terms differentiating later factors cancel
because `s` raises degree by one. In characteristic two their sum is also zero.
A cycle `u` in that component is therefore the boundary `partial(S u)`.

Only `H tensor ... tensor H` contributes homology. Its boundary is zero and
its degree-`k` basis selects the degree-one vector in exactly `k` of the `d`
factors. Thus its degree-one dimension is exactly `d` (and in degree `k` it is
`binom(d,k)`). This is a complete finite chain proof, not merely an appeal to
an image of a torus or to a sampled rank.

### 3.3 Extract the ranks

The edge graph is connected, so `rank D=N-1`. One direct proof is that
`ker D^T` consists exactly of constant vertex functions, by equality along
every neighboring pair. Rank and transpose rank agree over any field.
Therefore

```
dim ker D = dN-(N-1) = (d-1)N+1.
```

By Section 3.2, `dim(ker D / im B)=d`. Since `D B=0`, subtracting gives
`rank B=(d-1)N-d+1`. Also `rank C=rank D=N-1`. Adding the independent factor
dimensions yields `dN-d`, proving (4).

The formula remains valid when the characteristic divides `L` or `N`. An
argument relying on an inverse Laplacian, a Fourier diagonalization without
field hypotheses, or division by `N` would not establish this scope; the basis
split above avoids all three.

## 4. Sparse decoding and all translated correlations

Retain

```
x=X+B a,                  y=Y+C b,
p=B^T Y,                  q=C^T X,
c_s=X^T T_s Y.
```

Here `a` has one coefficient for every square face and `b` one per vertex. By
(3), exactly as in the two-dimensional proof,

```
H_s = c_s
    + sum_(i<j) sum_(t in supp p_ij) p_ij(t) a_ij(t-s)
    + sum_(t in supp q) q(t) b(t+s).                  (6)
```

All original `x_i(z)` queries use a background lookup and `2(d-1)` potential
reads through (2). All original `y_i(z)` queries use a background lookup and
two potential reads. Each supplied face or vertex update changes one potential
cell. For fixed `d`, the native-coordinate access and generator costs are
constant with respect to `N` and update-history length.

Let `k_X,k_Y` be background nonzero counts. Then

```
nnz(p) <= min(binom(d,2)N, 2(d-1)k_Y),
nnz(q) <= min(N,2k_X),
nnz(c) <= min(N,k_X k_Y).                             (7)
```

Each edge belongs to two faces for each of the other `d-1` axes and has two
endpoints. Each pair of background edges of the same orientation contributes
to one translated correlation. These observations prove (7) directly.

A general `x`-edge delta touches two `q` entries and at most `k_Y` entries of
`c`; a general `y`-edge delta touches at most `2(d-1)` entries of `p` and at most
`k_X` entries of `c`. The mixed term for simultaneous native deltas is still
necessary and counted. All support dictionaries, exact coordinate keys,
preprocessing, allocations, input parsing and lookup work must be charged.
Bounded background supports give constant-sized correlation templates for
fixed `d`. Arbitrary fallback updates can make these supports large.

The local frame transformation also persists. For `a'=a-r`, `X'=X+B r` and
`b'=b-t`, `Y'=Y+C t`, both `p,q` stay fixed and

```
c'_s-c_s = r^T T_s p + q^T T_s t.                    (8)
```

For a single face `(i,j,z)`, only the support of `p_ij`, not all face types,
needs to be traversed to update `c`. For a single vertex only `supp(q)` is
needed. Background changes touch four or `2d` edges respectively. Every transfer
returns to the same representation schema; no accumulated basis-change log is
necessary. Finding useful transfers remains a separate problem.

## 5. Exact one-write memory and a growing redundancy gap

Let the frozen-background logical space be

```
V_log = im(B) direct-sum im(C),      dim V_log=dN-d.
```

Allowed elementary updates are all nonzero field multiples of each individual
face column in the first factor, and each individual vertex column in the
second. The number of distinct projective directions is

```
M = (binom(d,2)+1)N.                                 (9)
```

### 5.1 Why all these directions are distinct

Face columns with different axis pairs have different orientation supports.
For a fixed pair `(i,j)`, the two `i`-oriented edges in the face at `z` are
`{e_i(z),e_i(z+e_j)}`. Equality of this set with the one for a different `z'`
would require `z'=z+e_j` and `z'+e_j=z`, hence `2e_j=0`. That is impossible for
`L>=3`. Thus the support uniquely identifies the face, and two distinct face
columns cannot be nonzero scalar multiples.

Likewise, for any fixed edge axis, the star at vertex `z` contains edges based
at `{z-e_i,z}`. Equality with another star's same-axis support would force
`2e_i=0`. Therefore vertex columns give `N` distinct projective directions.
The two factors have disjoint block coordinates, so a nonzero face update in
one factor is never parallel to a nonzero vertex update in the other.

These support arguments remain valid in characteristic two. They explain both
the `L>=3` condition and why field signs do not create an accidental collapse.
The directions span `V_log` by the definitions of `im B` and `im C`.

### 5.2 Apply the exact projective-direction theorem

For a finite field `F_Q`, suppose all original scalar values are observable,
all persistent value-dependent metadata is counted, and every update changes
at most one of `m` fixed `Q`-valued cells. Arbitrary update computation, adaptive
write addresses, nonlinear decoding and multiple representations of one
logical state are permitted, as in C15's precise model.

From any fixed physical state there are `M(Q-1)` different logical successors
but at most `m(Q-1)` one-cell physical successors. Consequently `m>=M`. The
face/vertex coefficient frame has exactly `M` varying cells and realizes every
one of those updates by one scalar write. Thus

```
m_min(one write) = (binom(d,2)+1)N,
information dimension = dN-d,
necessary excess = binom(d-1,2)N+d.                 (10)
```

The lower bound is independent of how queries are implemented. The matching
frame additionally has the local original-coordinate and sparse-background
correlation decoders in Section 4.

| Dimension | Logical field dimension | Exact one-write varying cells | Necessary excess |
| --- | ---: | ---: | ---: |
| 2 | `2N-2` | `2N` | `2` |
| 3 | `3N-3` | `4N` | `N+3` |
| 4 | `4N-4` | `7N` | `3N+4` |
| 5 | `5N-5` | `11N` | `6N+5` |

The unobservable gauge dimensions are therefore not automatically removable
while keeping the one-write requirement. This is a precise mathematical cost,
not an artifact of a poor Gaussian-elimination implementation. It does **not**
mean the same redundancy is necessary with two writes, larger word alphabets,
weaker queries, implicit addresses, or a different operation contract.

Nor is this an unconditional space win in every dimension. The raw pair has
`2dN` coordinates; at `d>=5`, this one-write frame can exceed that count before
background and coefficient metadata are included. The family demonstrates a
cost relation and a constructive endpoint, not a claim that higher dimension
is an engineering improvement.

## 6. Two charges can force a long explicit support

Let `D` be the incidence matrix of any connected undirected graph after giving
its edges arbitrary orientations. Fix distinct vertices `s,t` and nonzero
`alpha in F`. Consider exact representatives satisfying

```
D X = alpha*(e_t-e_s).                               (11)
```

**Theorem 2.** The minimum number of nonzero edge coordinates in any such `X`
is exactly the graph distance `dist(s,t)`.

**Proof.** Form the undirected graph of nonzero coordinates of `X`. The
connected component containing `s` must contain `t`: otherwise sum `D X` over
that component. Every internal edge cancels its endpoint contributions and
there is no nonzero crossing edge, so the sum is zero, contradicting the
nonzero charge `-alpha` there. The component therefore contains an `s`-to-`t`
path, with at least `dist(s,t)` edges. Conversely, place signed amplitude
`alpha` along a shortest path and zero on all other edges. Its incidence is
exactly (11), attaining that support. QED.

This is elementary graph-flow conservation, not a new shortest-path algorithm.
Its role here is to refute the inference that a small defect dimension or a
small number of charges implies a small explicit background. On the torus,
choose vertices separated by `floor(L/2)` along one axis. The defect has two
nonzero coordinates and lies in a one-dimensional family as `alpha` varies,
but every explicit edge representative has `Omega(L)` nonzero coordinates.
Thus neither rank one nor two charged locations bounds the representation's
support by a constant.

This does not prove an information lower bound of `Omega(L)` words: a chosen
canonical path can be represented by endpoints and routing rules. Nor does it
prove a cell-probe bound for reading a path membership predicate. Implicit
paths are a valid direction to explore. The next question is what happens to
the rest of the exact state when that implicit path changes.

## 7. An implicit-path change can require a long explicit frame repair

Return to the two-dimensional torus, and stay inside a nonwrapping rectangle.
Let `0<=u<=L-2`, `1<=v<=L-1`. Fix source `(0,0)`. Define a canonical positive
path `P(u,v)` that goes horizontally to `(u,0)` and then vertically to `(u,v)`.
It is describable by `(u,v)` even when its explicit support is long.

Start with `x=P(u,v)+B a`. Apply the ordinary native update that adds one
horizontal edge `E=e_x(u,v)`. The new divergence moves the endpoint to
`(u+1,v)`. If we insist that the new background be the newly chosen canonical
path `P(u+1,v)`, preserving every original `x` coordinate requires

```
B(a'-a) = P(u,v)+E-P(u+1,v).                         (12)
```

Let `R` be the column of `v` square faces with lower-left corners `(u,j)`,
`0<=j<v`. Telescoping their boundaries gives

```
B 1_R = bottom edge + right vertical path
        - top edge - left vertical path.
```

Therefore the right side of (12) is exactly `-B 1_R`. Section 2 of C15 proved
`ker B=span{1}` in two dimensions, so every possible repair in an explicit
face-potential array has the form

```
a'-a = -1_R + c*1,             c in F.               (13)
```

For a nonzero update amplitude `alpha`, replace `1_R` by `alpha*1_R`. If
`c=0`, exactly `v` cells change; if `c=alpha`, exactly `N-v` change; all other
choices change all `N`. Hence the minimum is `min(v,N-v)=v` under the displayed
bounds. Choosing `v` proportional to `L` yields an exact `Omega(L)` changed-cell
bound for this specified canonical-path / explicit-face-frame representation.
The argument includes all gauge choices, not just one anchored coordinate
convention, and works in characteristic two as well.

The native update itself changed one original edge. The long repair was
introduced by the chosen representation's insistence on the canonical route.
The theorem does not show that every representation must do such a repair. A
lazy rectangle/strip representation, a different reference path system, or a
new joint coordinate system may move or reduce the cost. Conventional range
update structures already handle some such operations; renaming them would
not constitute an original algorithm. The research opportunity is to obtain
new exact state/query relationships or a sharper joint bound when both sparse
native observations and translated bilinear observations are retained.

There is also a semantic distinction. If only divergence charges were ever
observable, replacing one route by another could be harmless. Here all raw
edge values are observable, so the circulation in (12) is needed information,
not historical debris. The counterexample directly links future observation
scope to the cost of changing the state description.

## 8. New discriminators and validation scope

These proofs establish three different facts:

- Fixed-field one-write locality can force many more persistent cells than
  information dimension, with an explicit matching frame.
- A one-dimensional defect family can have inherently long **explicit**
  support, despite a short implicit description.
- A particular short implicit description can force a long exact repair in
  another chosen explicit coordinate system.

They do not settle the optimal tradeoff when updates, queries and migration
can all choose a new representation. In particular, a fast replacement for the
explicit face array in (13) remains a constructive question, not a rejected
research route.

Suggested next bounded independent checks, after a separate source freeze:

1. Assemble `D,B` directly from oriented cells for `(d,L)=(2,3),(2,4),(3,3)`
   over `F_2,F_3,F_5`; verify `D B=0`, ranks in (4), and distinct projective
   columns. Include a characteristic dividing `L` case explicitly.
2. Compare formula (6) against all native edge products for a deterministic
   sample of backgrounds and potentials in dimension three.
3. Check the canonical-path/strip identity (12) in two dimensions and enumerate
   every field constant in (13), verifying the exact minimum changed-cell
   count. This checks signs and gauges, not the existence of arbitrary better
   representations.

The general theorems stand on their proofs; finite arithmetic provides an
independent implementation/sign check. No experiment in this file has yet been
run, no formal hardware evidence is claimed, and no old matrix needs repeating.
The next checkpoint must retain any discovered exception and its precise scope.
