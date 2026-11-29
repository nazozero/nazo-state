# Independent review of the minimum-space two-write theorem

Date: 2026-11-29, Asia/Shanghai. Reviewer: the sparse-compatibility research
agent, independent of the author of TWO-WRITE-RIGIDITY.md.

Reviewed source:

    research/round2-complexity/issue24/TWO-WRITE-RIGIDITY.md
    SHA256 c3fe2cf03d64490461f6ca9db80f836293c738c21fec3d68261afd1a98a46043

Disposition: **accepted as a parameterized theorem in the stated binary,
minimum-dimensional linear-encoder model**. No mathematical correction is
required. The review used direct proof analysis and inspection of the cited
primary papers. No source checker, old experiment, prototype or timing was
run.

## 1. State, update and observation scope

The result fixes a linear encoder with \(n=a+b-1\) bit cells, allows all raw
point toggles, requires all original residue-class folds, and forbids
uncounted value-dependent state or source access. At most two changed stored
bits means column weight at most two for this fixed encoder. It does not
mean that an arbitrary dynamic algorithm has only two instructions, nor
does it cover a changing nonlinear encoder.

The query algorithm may be nonlinear and may choose later probe addresses
from earlier returned bits. Its exactness, together with full row rank of
the encoder, is sufficient for the query lower bound. The author's final
wording explicitly excludes *free value-dependent address metadata* while
retaining adaptive probes, resolving a possible textual ambiguity without
changing the theorem or proof.

The theorem is a strict improvement over comparing a few proposed layouts:
it covers all encoders in the declared matrix class. It makes no statement
about all two-write data structures.

## 2. Minimum dimension and column identities

Query recoverability implies \(\ker C\subseteq\ker F\), even if the decoder
is nonlinear: two raw inputs with the same stored vector must have equal
requested observations. Equal ranks then force equal kernels and equal row
spaces. This step is valid over the stated finite-dimensional vector spaces.

Coprimality of \(a,b\), together with \(q\) being a positive multiple of
\(ab\), ensures that all \(ab\) residue pairs occur. One period supplies
exactly the edge columns of \(K_{a,b}\), and further periods repeat them.
The proof needs this complete pair coverage; it does not infer independence
of the folds from coprimality without the coverage assumption.

Kernel equality forces matching repetitions in \(C\). It also excludes a
zero column and excludes an equality between columns associated with
different residue pairs. Keeping one representative of each repeated column
preserves rank and preserves the restricted kernel/row-space identities.
The reduction to \(C_0\) is therefore justified, including for \(q>ab\).

## 3. The graph represented by a two-sparse encoder

Every nonzero binary column of weight at most two is exactly the reduced
incidence column of an edge on the \(n\) cell vertices and one added vertex.
This use of characteristic two is essential: there are no unaccounted edge
weights or gains. Distinct columns exclude parallel edges; nonzero columns
exclude loops.

Adding the omitted vertex row does not change matrix rank, because that row
is the sum of the other rows. The full incidence matrix of a graph on
\(n+1\) vertices has rank \(n+1-c\), where \(c\) is its number of connected
components. Rank \(n\) therefore proves that the constructed graph \(H\) is
connected, including the added vertex. The argument does not silently assume
connectivity merely from the incidence interpretation.

In a binary incidence matrix, minimal nonzero kernel supports are the simple
cycles. Its row space consists of cuts, whose minimal nonempty supports are
bonds. Equal kernel and row space thus transfer both the cycle edge sets
and the bonds, with edge labels preserved.

## 4. The specialized star-recognition argument

For any original vertex \(u\), its star \(S\) is a bond because deleting
\(u\) leaves a connected complete bipartite graph. The stronger property
needed next is also present: since \(a,b\ge3\), both parts of \(G-u\) have
at least two vertices, so any two surviving edges lie on a common
four-cycle. This includes pairs sharing one endpoint.

Deleting the corresponding bond \(S\) from connected \(H\) leaves exactly
two connected components. If each component had an edge, those two edges
could not lie on a common surviving cycle. Equality of the labeled cycle
families contradicts this. Hence one component is a single vertex, and
\(S\) is that vertex's star.

There are \(a+b\) distinct original stars and exactly \(a+b\) vertices in
\(H\). Different stars cannot be assigned to the same vertex. The resulting
bijection preserves each labeled edge's two endpoints. This proves precisely
the isomorphism required by the storage argument; no unchecked general
Whitney theorem is needed as a black box.

The requirement on the surviving graph is stronger than ordinary
connectedness. The proof would fail for some smaller part sizes, and the
document explicitly preserves that limitation.

## 5. Full-parity query and its tightness

One original query is the star of the added vertex whose row is omitted
from \(C_0\). The binary sum of all full incidence rows is zero, so that
query is the sum of all \(n\) stored rows. Restoring repeated raw columns
preserves this row identity.

Rank \(n\) makes every stored bit vector attainable. If an exact adaptive
query omits one coordinate on any input, toggling that coordinate gives
another attainable input with the identical read transcript and opposite
parity. Therefore every execution path of that query must read all \(n\)
cells. This argument permits nonlinear decoding and does not depend on
a fixed probe order.

Keeping all folds except one attains the theorem's maximum query cost while
preserving column weight at most two. Keeping all folds uses one additional
cell and gives one-probe answers. Its stored vectors have one linear
dependency, which is allowed and explicitly counted. The claimed sharp
comparison between \(n\) and \(n+1\) cells is correct.

## 6. Counterexample and scope of the hypotheses

For \(a=2,b=3\), the four proposed rows
\(s_j=u_j+v_j\) and \(Z=u_0+v_1+v_2\) are independent: \(Z\) cannot be a
combination of the three rows that have equal coefficients on each pair
\((u_j,v_j)\). Every raw toggle has weight at most two. Direct expansion
gives \(L_0=Z+s_1+s_2\) and \(L_1=Z+s_0\), so all queries require at most
three bits. This is a valid algebraic counterexample to deleting the
part-size hypotheses, and it is not an executed experiment.

Noncoprime periods produce several complete bipartite components rather
than the single \(K_{a,b}\) used here. Neither the rank formula nor the
global all-\(n\)-parity conclusion is silently extended to that case.

The review accepts the proof under all stated hypotheses. It does not
certify that each hypothesis is logically necessary in every other
formulation; for example, complete residue-pair coverage is what the
multiple-of-\(ab\) condition supplies to this proof.

## 7. Primary-source check

I independently opened [Donald K. Wagner, *On theorems of Whitney and Tutte*,
Discrete Mathematics 57 (1985), 147--154](https://page.math.tu-berlin.de/~felsner/Lehre/SemMatS/Literatur/Wagner%3AWhitney%2BTutte.pdf).
Section 2, statement (2.2) and its proof on printed p. 148 recognize the
stars of a three-connected graph from its cycle matroid. This supports the
document's attribution of the rigidity tool to classical graph theory.

I also opened [Fomin and Golovach, *Kernelization of Whitney Switches*,
ESA 2020](https://drops.dagstuhl.de/storage/00lipics/lipics-vol173-esa2020/LIPIcs.ESA.2020.48/LIPIcs.ESA.2020.48.pdf).
The passage on p. 48:2 before Theorem 1 states the edge-label-preserving
isomorphism consequence for a three-connected graph. The source's
parameterized algorithm and later results are not used or audited here.

The novel scope asserted by the research document is the explicit update
and query implication for its periodic-state model. The review does not
certify fieldwide originality of that implication, and no novelty is claimed
for Whitney rigidity itself.
