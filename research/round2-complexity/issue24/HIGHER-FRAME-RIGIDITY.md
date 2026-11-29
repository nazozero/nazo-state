# Rigidity and exact query reads for every cubical dimension

Date: 2026-11-29, Asia/Shanghai. Issue #24 continuation.
This proof addendum extends
[ONE-WRITE-EQUALITY.md](ONE-WRITE-EQUALITY.md) using the operators and ranks
in [HIGHER-DIMENSIONAL-FRAMES.md](HIGHER-DIMENSIONAL-FRAMES.md).
It introduces no new experiment and does not alter either reviewed source.
Status: proof draft for independent review.

## 1. The missing hypothesis has a local certificate

Let \(d\ge2\), \(L\ge3\), \(N=L^d\), and
\(G=(\mathbb Z/L\mathbb Z)^d\). Edge \(e_i(z)\) goes from \(z\) to
\(z+e_i\). A face \(F_{ij}(z)\), with \(i<j\), has oriented boundary

\[
e_i(z)+e_j(z+e_i)-e_i(z+e_j)-e_j(z).
\tag{1}
\]

Write \(B=\partial_2\) and \(C=\partial_1^T\), over an arbitrary field.
The one-write rigidity theorem needs every four or fewer distinct generator
columns to be linearly independent. Here this follows from support overlap,
without calculating ranks, enumerating cycles or assuming that the
characteristic does not divide \(L\).

**Lemma 1.** Two different faces have at most one edge in common.

**Proof.** Edge coordinates include their axis labels, so faces with disjoint
axis pairs share no edge.

If the faces have exactly one common axis, call it \(i\), their edges in that
axis have base-position sets

\[
\{z,z+e_j\},\qquad \{w,w+e_k\},\qquad j\ne k.
\]

Sharing two edges would make these two-element sets equal, forcing
\(e_j=\pm e_k\) in \(G\). This is impossible for different coordinate axes.
Other edge axes cannot match, so the faces share at most one edge.

It remains to consider the same axis pair \(i,j\). Let \(h=w-z\).
In axis \(i\), their base sets, after translating by \(-z\), are
\(\{0,e_j\}\) and \(\{h,h+e_j\}\). Equality of these sets would require
\(h=0\), or \(h=e_j\) together with \(2e_j=0\). The latter is excluded by
\(L\ge3\). Thus distinct faces share at most one axis-\(i\) edge, and the
same applies in axis \(j\).

A shared axis-\(i\) edge with \(h\ne0\) requires \(h=\pm e_j\); a shared
axis-\(j\) edge requires \(h=\pm e_i\). These cannot both hold. The total
overlap is at most one edge. This covers \(L=3\), including its wraparound
faces. QED.

**Lemma 2.** Every set of at most four distinct columns of \(B\) is
linearly independent over every field.

**Proof.** Suppose a nonzero relation uses at most four face columns, and
choose a face with nonzero coefficient. Its four boundary edges are distinct,
and its coefficient on each is nonzero, including in characteristic two.
For the relation to vanish, each of those four edge coordinates must occur
in another face appearing in the relation. By Lemma 1 each other face can
cover at most one of the four edges. At most three other faces cannot cover
all four. One coordinate remains nonzero, a contradiction. QED.

The argument proves only the short-dependency exclusion that is needed.
It does not claim that the smallest possible face relation has size five
or six, nor use the presence of a six-face cube relation as evidence that
smaller relations are absent.

For \(C\), the edge graph is connected and
\((Cb)_i(z)=b(z+e_i)-b(z)\). Therefore \(\ker C\) consists exactly of constant
vertex vectors. A nonzero dependence among its columns must use all \(N\)
vertices. Since \(N\ge9\), every set of at most four vertex columns is also
independent.

Place the face columns in the \(x\) factor and the vertex columns in the
independently observed \(y\) factor. A relation between these two families
separates into a relation in each factor. Hence every set of at most four
columns of the combined generator family is independent.

This support-counting certificate is elementary. It supplies a hypothesis
for the previously attributed Hamming-covering rigidity tool; it is not
presented as a new general classification of cubical complexes.

## 2. The one-write endpoint is rigid in every dimension

Fix backgrounds \(X,Y\), and consider the varying logical state

\[
x=X+B a,\qquad y=Y+C b.
\tag{2}
\]

All original edge coordinates of both factors remain observable. The
generators are one face increment in \(x\) and one vertex increment in
\(y\), with every nonzero field amplitude allowed. Over \(\mathbb F_Q\),
the verified counts are

\[
M=\left(\binom d2+1\right)N,\qquad
r=\operatorname{rank}B+\operatorname{rank}C=dN-d.
\tag{3}
\]

The direct sum here is across the two logical factors. There is no
assumption that the corresponding subspaces inside a single edge space
form a direct sum, which would need extra care in small characteristic.

By Lemma 2 and the vertex argument, all hypotheses of Theorem 3 in
ONE-WRITE-EQUALITY are satisfied. Consequently every exact one-cell-update
representation using the minimum \(M\) variable field cells has a decoder

\[
f(u)=z_\ast+\sum_{j=1}^M g_{\sigma(j)}\phi_j(u_j),
\tag{4}
\]

where \(\sigma\) is fixed and each \(\phi_j\) is a field-symbol permutation
fixing zero. The directions cannot be mixed according to the current
state. For \(Q>2\), this does not force the symbol permutations to be
field-linear.

The same statement holds for any number of slots whose reachable set
has the minimum cardinality \(Q^M\): its variable part is an \(M\)-coordinate
face. Each logical state has exactly

\[
Q^{M-r}
=Q^{\binom{d-1}{2}N+d}
\tag{5}
\]

reachable representations at this endpoint. This is the locality
redundancy established by the earlier entropy theorem, not retained event
history. The direct coefficient arrays attain it.

## 3. Exact raw-coordinate and translated-correlation reads

An axis-\(i\) raw \(x\) edge is incident to two faces in each plane
containing axis \(i\). They are distinct for \(L\ge3\), so exactly
\(2(d-1)\) face generator columns have a nonzero coefficient at that edge.
Exactly two vertex columns contribute to a raw \(y\) edge.

The affine-query theorem from ONE-WRITE-EQUALITY therefore gives, on every
input and allowing adaptive probes,

\[
t_{\rm raw,x}\ge2(d-1),\qquad
t_{\rm raw,y}\ge2.
\tag{6}
\]

The edge decoder already constructed from the local potentials uses exactly
these numbers of variable-cell reads. For fixed \(d\) both are constant.
Frozen background lookups have their separately charged cost.

Let \(T_s\) be translation, and define the immutable phase coefficients

\[
p=B^TY,\qquad q=C^TX,\qquad c_s=X^TT_sY.
\]

Write \(p_{ij}(z)\) for a face coefficient. Since
\(B^TT_sC=0\), all translated correlations have the exact expression

\[
H_s=c_s+
\sum_{i<j,z}p_{ij}(z)\,a_{ij}(z-s)
+\sum_zq(z)\,b(z+s).
\tag{7}
\]

On the affine logical family (2), this is an affine functional. Translation
permutes each coefficient support, so its number of nonzero generator
coefficients is exactly

\[
t_{H_s}\ge \operatorname{nnz}(p)+\operatorname{nnz}(q)=s_p+s_q
\tag{8}
\]

for every \(s\). The sparse-template query achieves equality in the count
of variable-cell reads. The support sizes, static table reads, preprocessing
and index arithmetic remain charged as in the original construction.

Thus the sparse local constructor attains both kinds of query bound at the
minimum one-write endpoint in every dimension \(d\ge2\). Its storage need
not improve on raw storage when \(d\) grows; the dimension-dependent space
comparison in HIGHER-DIMENSIONAL-FRAMES remains in force.

## 4. The full native-update endpoint is also rigid

Now add every raw single-edge increment in both factors, keeping the face
updates in \(x\) and vertex updates in \(y\). As in Section 6 of
ONE-WRITE-EQUALITY, the logical state ranges over both full edge spaces:

\[
r_{\rm full}=2dN,\qquad
M_{\rm full}=\left(\binom d2+1+2d\right)N.
\tag{9}
\]

Every set of at most four directions in this expanded family is also
independent. Here is a support proof that includes all mixed cases.

The torus edge graph is simple when \(L\ge3\): a positive axis edge is the
only edge with its unordered endpoints. A second edge with the reversed
endpoints would require \(2e_i=0\), and an edge in another axis cannot have
the same endpoints. Hence two different vertex stars share at most one
edge. Each star has \(2d\ge4\) distinct nonzero entries.

Suppose a nonzero relation uses at most four expanded directions. If it
contains a face direction, pick that direction. It has four support entries;
another face overlaps at most one by Lemma 1, a raw coordinate overlaps
at most one, and directions in the other logical factor overlap none.
At most three other columns cannot cancel all four entries. If there is
no face but there is a vertex star, the same argument applies using its
at least four entries and the star-overlap property. If only native
coordinate columns remain, they are distinct coordinate units and are
independent. These cases exhaust the possible relation.

Thus Theorem 3 of ONE-WRITE-EQUALITY also classifies every expanded
representation with exactly \(M_{\rm full}\) variable field cells, or with
minimum reachable cardinality \(Q^{M_{\rm full}}\). It has a fixed
direction for every variable coordinate, up to the same symbol relabelings.
Its uniform representation multiplicity is

\[
Q^{M_{\rm full}-r_{\rm full}}
=Q^{(\binom d2+1)N}.
\tag{10}
\]

The raw-coordinate queries are linear on this full state space. A raw
\(x\) edge has one native coordinate coefficient and \(2(d-1)\) face
coefficients. A raw \(y\) edge has one native coefficient and two vertex
coefficients. Consequently,

\[
t_{\rm raw,x}\ge2d-1,\qquad t_{\rm raw,y}\ge3.
\tag{11}
\]

The arrays \(x=X+B a,\ y=Y+C b\) attain both bounds and use one cell
change for every explicitly labeled native, face or vertex increment.
Here \(X,Y\) vary and are included in the counted state.

The full-state correlation \(x^TT_sy\) is bilinear, not affine. Therefore
the affine-query argument yielding (8) is not applied to this expanded
model. Maintaining \(p,q,c\) after native changes still has the separately
charged additional writes described in the earlier documents; this
corollary makes no new one-write cache-maintenance assertion.

## 5. Scope and next work

All statements hold in every finite field, including characteristic two
and characteristics dividing \(L\) or \(N\). Lemma 2 itself holds over any
field. The finite-field restriction in the endpoint conclusions comes from
the \(Q\)-symbol memory model and its reachable-state counting.

The lower bounds concern the fixed generator family, full original-coordinate
observations and minimum one-write variable representation. They do not
exclude a useful frame change that makes several writes, a representation
with more reachable information, implicit larger words, or an explicitly
restricted update/query domain. In particular they do not turn the
representation-specific path repair obstruction into a universal theorem
about sparse defects.

This closes the short-dependency question listed in ONE-WRITE-EQUALITY
for these cubical families. The unresolved joint frontier is still the
cost of allowing more writes, changing frames, maintaining current defects
and querying native coordinates under fully charged state migration.
No finite verification or hardware measurement is claimed by this addendum.
