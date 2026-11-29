# Two-write rigidity at the minimum periodic-state dimension

Date: 2026-11-29, Asia/Shanghai. Issue #24 / #19. Pure mathematical
continuation of the multiple-period quotient; no prototype, experiment or
historical check is run. The graph-rigidity tool is classical. The result
below is its explicit application to the update/query tradeoff of this
state representation, with a self-contained specialized proof.

## 1. Model and exact statement

Work over GF(2). Let a,b>=3 be coprime, and let q be a positive multiple of
ab. A raw vector x in GF(2)^q has two families of fold observations:

    L_i(x) = sum_(j mod a=i) x_j,       0<=i<a,
    R_k(x) = sum_(j mod b=k) x_j,       0<=k<b.         (1)

Let F be their stacked observation matrix. Its rank is

    n = a+b-1.                                       (2)

This follows because the intersection of the two partition row spaces is
the one-dimensional constant space, or from the connected incidence graph
used below. Every raw coordinate can be toggled, and every observation in
(1) can be requested. The representation stores exactly n fixed bit cells

    z = Cx,       C in GF(2)^(n by q), rank C=n.       (3)

All logical observations must be recoverable from z. No extra state depending
on x, free source reads, cached answers, free value-dependent address metadata
or changing decoder is supplied. Public, data-independent descriptions of C and the
queries are allowed. Query algorithms may be deterministic, adaptive and
nonlinear, but each probe returns one of these stored bits. A query does not
modify the representation. The encoder is linear; the decoder need not be.

For every raw toggle, at most two stored cells change. Equivalently every
column of C has Hamming weight at most two. This is a physical state-change
condition for the fixed representation, not a bound on an arbitrary
implementation's instruction count.

**Theorem 1.** Under these assumptions, one of the a+b requested folds is
the parity of all n stored cells. Every exact algorithm answering that fold
must probe all n cells on every input. This is attained by retaining all
folds except one. In particular, minimum linear space and two changed cells
per raw toggle force worst-case query cost a+b-1 in this model.

Keeping all a+b original folds instead uses one extra bit cell, still
changes two cells per raw toggle, and answers every fold with one probe.
Thus one explicitly counted redundant cell changes this worst-case query
cost from a+b-1 to one for this parameterized family. The conclusion does
not cover larger cell alphabets, nonlinear encoders, additional raw access,
or more than two changed cells per update.

## 2. Proof by identifying the graph's vertex stars

### Step 1: exact minimum dimension fixes the kernel

If Cx=Cx', query correctness gives Fx=Fx'. Thus ker C is contained in
ker F. The two matrices have the same rank n, so their kernels, and hence
their row spaces, are equal. This argument does not assume a linear decoder.

An input position j has observation column e_(j mod a)+e_(j mod b), with
the two units in distinct row blocks. The Chinese remainder theorem makes
the ab distinct residue pairs occur, once per block of length ab. These
columns are exactly the unoriented binary incidence columns of the complete
bipartite graph G=K_(a,b), with left vertices the L queries and right vertices
the R queries. All remaining columns repeat those ab patterns.

Equal columns of F are equal columns of C by kernel equality. No column of
C is zero, and no two columns for different residue pairs are equal: either
would create a kernel relation absent from F. Retain one representative
per residue pair. Their n-by-ab matrix C0 still has rank n, and it has the
same kernel and row space as G's binary incidence matrix. Repetitions can
be restored after the proof without changing any row identity.

### Step 2: every such two-sparse basis is a graph representation

Create a graph H on the n cell vertices plus one extra vertex o. A weight-one
column e_i of C0 is the edge oi; a weight-two column e_i+e_j is the edge ij.
Nonzero distinct columns ensure that H has neither loops nor parallel edges.
Its edges carry the same labels as G. Adding the deleted row at o gives
the full binary incidence matrix of H, so C0 is its reduced incidence matrix.

H is connected. Indeed the kernel of the transpose of a full binary
incidence matrix consists of vertex labelings constant on each connected
component. Therefore a graph with v vertices and c components has incidence
rank v-c. Here v=n+1 and the rank is n, so c=1; there are no isolated vertices.

Kernel equality means G and H have the same simple-cycle edge sets: in a
binary graph incidence matrix, an inclusion-minimal nonzero kernel support
is exactly a simple cycle. Row-space equality means they have the same cuts.
In particular they have the same **bonds**, the inclusion-minimal nonempty
cut edge sets. These facts can also be seen directly: even degrees describe
cycles and their disjoint unions, while summing vertex rows describes a cut.

### Step 3: original query stars must be vertex stars in H

Fix any vertex u of G and let S be its incident-edge set. The graph G-u is
connected, so S is a bond. Moreover G-u is K_(a-1,b) or K_(a,b-1). Both sides
still have at least two vertices. Any two edges of such a complete bipartite
graph belong to a common four-cycle: disjoint edges complete a rectangle;
edges sharing one endpoint can use another vertex on that endpoint's side.

The same labeled set S is a bond in H. Deleting a bond from a connected graph
leaves exactly two connected components. To verify this fact directly,
write the bond as the cut of a vertex set. If either side had multiple
connected components, the cut of one component would be a proper nonempty
subcut, contradicting minimality.

All remaining edges of H-S have the same common-cycle property as G-S.
If both components of H-S contained an edge, choose one edge from each.
They could not lie on a common cycle in H-S, a contradiction. Thus one
component has no edges. Since that component is connected, it is a single
vertex. S is precisely the star of that vertex in H.

The a+b original stars are distinct, so they map to a+b distinct vertices
of H. H has exactly a+b vertices. This correspondence is therefore a
bijection, preserving every edge label and its two endpoints. It identifies
H with G. In particular, one original logical query is the star of o, the
vertex whose row was deleted from the stored incidence matrix.

### Step 4: the deleted star requires every stored bit

In characteristic two the sum of all full incidence rows is zero. Hence
the deleted row at o equals the sum of the n retained rows. Restoring any
repeated input columns preserves this equality. The corresponding original
fold is exactly

    z_1+z_2+...+z_n.                                 (4)

Since C has rank n, every bit vector z in GF(2)^n is attainable. On an
execution that omits a cell, flip that one bit of z. There is a raw state
realizing the modified vector. Every probed answer and hence the adaptive
execution stays unchanged, while (4) changes. Exactness therefore forces
all n probes on every input. Retaining all folds except one has update
fanout at most two and reconstructs the omitted fold by (4), attaining the
bound. This proves the theorem.

## 3. Why the size hypotheses matter

The proof uses a,b>=3 when deleting a vertex. It cannot replace the
common-cycle property by mere connectedness. There is a concrete failure
when a=2,b=3, q=6. Label the six CRT positions u_j,v_j for j=0,1,2, and store

    s_j=u_j+v_j,       Z=u_0+v_1+v_2.

These four bits have the minimum rank 2+3-1=4. Every raw toggle changes at
most two stored bits. The three right folds are the s_j, while

    L_0=Z+s_1+s_2,       L_1=Z+s_0.

All requested folds therefore need at most three probes, less than four.
This exact counterexample is derived algebraically, not by an executed
finite search. Coprimality also has a precise role: it gives one complete
bipartite graph. Noncoprime periods yield several components and require a
separate argument; the theorem does not silently cover that case.

## 4. Attribution and interpretation

The vertex-star recognition is a specialization of classical Whitney
rigidity for three-connected graphs. The primary research paper
[D. K. Wagner, *On theorems of Whitney and Tutte*, 1985](https://page.math.tu-berlin.de/~felsner/Lehre/SemMatS/Literatur/Wagner%3AWhitney%2BTutte.pdf),
Section 2, statement (2.2) and its proof, gives the same general recognition
principle using bonds and connectivity. The edge-label-preserving form is
also stated in
[Fomin and Golovach, ESA 2020](https://drops.dagstuhl.de/storage/00lipics/lipics-vol173-esa2020/LIPIcs.ESA.2020.48/LIPIcs.ESA.2020.48.pdf),
page 48:2 before Theorem 1. The proof here spells out the special K_(a,b)
case rather than treating that classical theorem as a new research claim.

The deduction for the present storage problem is sharper than a comparison
of three example layouts. It covers **every** minimum-dimensional linear
representation whose updates change at most two bit cells, while permitting
nonlinear adaptive queries. The obstruction is tied to that representation
model. It leaves open nonlinear minimal encodings, extra redundancy,
three-or-more-cell updates, implicit word representations and access to
retained raw state. These are concrete next construction choices, not costs
that the theorem declares universally unavoidable.

No execution evidence accompanies this proof-only result. Independent
review must record its own scope and source identity before publication.
