# Independent review of the graphic reduction and certificate sources

Date: 2026-11-29. Reviewer: the internal numerical-validation researcher,
separate from the graphic certificate producer and the standalone rank checker
authors. Only this investigation's sources were read; no other concurrent
round-two candidate was inspected. This is an independent source/proof review,
not Lean kernel checking or a general-engine approval.

**Disposition: accepted finite obstruction after two complete replay paths.**
The reduction and source audit below preceded execution. After source
publication, the retained BFS and standalone GF(2) rank results both report
successful replay of all **96 cases, 9,047 nodes and 2,582 leaves**. The rank
review also covers all 1,365 four-edge subsets: 1,080 forests in exactly the
six reviewed types. I inspected the completed outputs and their source and
certificate hashes; I did not rerun either checker.

The exact restricted optimum is therefore **H=6** for column weight at most
two in the stated k=3,d=1 scalar GF(2) model. The old solver result is not a
premise. This is a finite computer-assisted proof with transparent code and
complete retained branching trees, not a Lean kernel formalization.

## Historical preflight source identities

| Path relative to this directory | SHA256 |
| --- | --- |
| `GRAPHIC-OBSTRUCTION.md` | `aff5b7fab10eae36310e52318c3f948bc66884b6f0666a70d2ec107f00fbf7a6` |
| `scripts/check_graphic_obstruction.py` | `c160b5ddc02bda1cb8c959ed211d987999f0210e859c3358c580912100b2e4c7` |
| `scripts/review_graphic_certificate.py` | `b1dc74ea62bf87a37c2c98ca6690a3ae826337a64b27969567331d81ad867c74` |

The preflight source review did not rely on Z3's previous UNSAT report and
preceded execution. Metadata checks suggested in Section 5 were then added
before publication; their final source identities and replay evidence are:

| Artifact | SHA256 |
| --- | --- |
| Final producer/BFS source | `61e50568186814a356b4c242ef1779d9e40bb1b181d3b024fe312907f97c491a` |
| Final standalone rank source | `deefe9e14d2759620c3475234c940b29862661970c4ce1ee8344e3a1871017f6` |
| `evidence/graphic-obstruction.json` | `b2c130cf0d592993e8956036ffaf6c1937f36b9322915937ef7f54ce02dab693` |
| `evidence/graphic-obstruction-review.json` | `b4ce5f79539132730e1e5b5221fc8ac64ad050025f645899b5d97183807fb526` |
| `evidence/graphic-obstruction-rank-review.json` | `3168a847655af98d7fed9929903d2171641e6af019b0323916dafc1ed0847d51` |

The six labeled forest counts are 30, 360, 360, 60, 180 and 90 in
representative order. Their sum is 1,080. Every proof leaf is a recomputed
empty extension domain; no unvisited branch or timeout supports the result.

## 1. Decoding and the graphic equivalence

For a target s, write N_s for its other forbidden slots. If g_s belongs to
span(g_t : t in N_s), a binary dependence with coefficient 1 at s supplies a
nonzero change of the independent input supported inside the forbidden set.
That change leaves every hint and every allowed raw slot unchanged but flips
the required result. It defeats adaptive or nonlinear exact decoding as well.

Conversely, if g_s is outside that span, finite-dimensional linear algebra
supplies a functional that annihilates the span and is 1 on g_s. Applying it
to the hints and cancelling all allowed-slot coefficients yields x_s. The
proof is therefore an iff with the quantifiers stated in the model; it is
not merely a necessary condition for linear decoders.

Every nonzero binary column of weight at most two is the reduced incidence
column of a unique edge of K_(H+1). Zero columns cannot recover their own
independent input. An incidence column uv is in the span of a group of edge
columns iff u,v lie in the same component of that group. Summing columns on
a path proves the forward construction; a separating component cut proves
that disconnected endpoints cannot be in the span. For a multigraph, a
parallel forbidden edge is already a one-edge path. The code retains that
fact even when its adjacency representation stores only one copy of a pair.
Thus every target edge must be a bridge in its own forbidden-edge subgraph.

## 2. Completeness of the 96 cases

The four triples 012,013,014,015 form a forbidden clique. Their four nonzero
columns must be linearly independent: any dependence uses a cycle whose edge
cannot be separated from its other forbidden clique members. Therefore they
are four distinct graph edges forming a forest on six vertices. A six-vertex
four-edge forest has two components, counting isolated vertices.

The only component size pairs are 1+5, 2+4 and 3+3. A four-vertex tree is
uniquely a path or a star; a five-vertex tree is uniquely a path, a star, or
the degree pattern 3,2,1,1,1. The two internal vertices in the last case must
be adjacent, so the degree pattern has no additional tree isomorphism type.
This establishes exactly 3+2+1=6 forest types. The six source representatives
match those types. The rank review's exhaustive four-edge enumeration is a
separate executable check of this small classification, not a replacement
for the symmetry argument.

There are two independent relabeling operations. Any permutation of six graph
vertices acts on the six-dimensional even-parity incidence subspace. Deleting
one coordinate identifies that subspace bijectively with GF(2)^5; permuting
vertices and deleting the chosen ground again therefore induces an invertible
linear map of the five hint coordinates. It permutes the complete set of
weight-one/two columns, including when the old ground moves. This is a valid
special basis change, not permission to use arbitrary row operations while
claiming sparsity unchanged. Separately, permuting triple coordinates 2,3,4,5
permutes the four anchor labels arbitrarily and preserves all Johnson
adjacencies. Together these operations justify each ordered representative.

Each target anchor has a separating cut that crosses its edge and crosses
none of the other three anchor edges. Deleting that edge from the anchor
forest leaves three components. Its endpoint components must be separated;
the remaining component can be on either side. Modulo cut complement there
are exactly two choices. The four queries choose their functionals
independently, so the 16 joint choices per forest cover every full solution.
Overlapping cases do not threaten completeness.

A nonanchor triple sharing two coordinates with an anchor has to receive an
edge not crossing that anchor's selected cut. This exactly describes the
domain restrictions used by both verifiers. Any valid full matrix appears in
at least one of the 96 cases with all of these domain restrictions satisfied.

## 3. Producer pruning and full-tree replay

For an assigned target edge uv, the producer maintains the union of edges
assigned to its forbidden neighbors. If u,v are already connected, the
partial assignment is invalid. If they are not, adding one new forbidden
edge destroys separability exactly when that new edge joins their two
components. `producer_joining_edges` enumerates precisely those edges.
The candidate's own column must additionally be outside the span of its
already assigned forbidden neighbors. Combining these two tests checks all
currently assigned targets after every extension.

Discarding an extension with a forbidden path is sound: adding later assigned
edges cannot disconnect that path. Repeated labels sharing an edge cause no
problem; cached bitsets may discard multiplicity for connectivity, and the
saved old neighbor masks are restored after every recursive child. No
canonicalization of later assignments or unproved rank bound prunes a child.

The producer chooses a slot, then explores every legal edge in ascending
order. The tree stores one slot byte per node. The BFS verifier reconstructs
its own target intersections and domains, tries every candidate against every
currently assigned target using set-based graph traversal, and consumes one
entire child subtree per accepted edge. Empty candidate sets close leaves.
A fully assigned state raises an error rather than allowing a false negative
certificate. Truncation, extra bytes, assigned/out-of-range branch variables,
incorrect cut lists, case order and summary counts are rejected.

The reviewer checked that `producer_span` and the separate blocking test
correspond to this BFS legality condition. In particular, one new edge may
join two components through vertices unrelated to either endpoint, but it
only creates a new u-v path when it connects the u and v components directly;
there is only one added edge at that step. Future paths are tested at their
own later extension.

## 4. Standalone GF(2) rank replay

The root's `review_graphic_certificate.py` imports neither producer nor BFS
verifier. It removes incidence row **5**, rather than producer ground vertex
0, and tests every candidate via rank increment against each target's
forbidden columns. Changing the omitted row preserves every incidence
linear dependence. This is a useful independent check of the graph criterion
and of cached bitset/BFS implementation errors.

The integer Gaussian elimination retains a nonzero pivot of largest set bit
and XOR-eliminates that pivot from later vectors. Its pivot count is the
rank. `rank(neighbors + [target]) > rank(neighbors)` is precisely the required
independence. It checks the initial anchor assignment as well as every
extension. The replay reads the same full preorder certificate but derives
children by algebraic dependence rather than graph traversal, so an omitted
branch is detected even if the producer and BFS share a graph bug.

The separate forest audit enumerates all binom(15,4)=1,365 four-edge subsets.
It tests rank four and groups the surviving forests by component degree
sequences. These signatures distinguish the six types at this small size;
they would not generally be a sufficient isomorphism test for larger trees.
The program checks all six representative signatures and rejects any missing
signature. Its proof scope must retain the six-vertex bound.

## 5. Metadata improvement resolved before execution

The BFS verifier at the reviewed hash checks case count/order and actual tree
constraints, but does not explicitly reject a misleading `target` or `schema`
header. The standalone rank checker already requires the exact target.
The suggested `schema == 1`, `cases_expected == 96`, and exact target checks
were added to both readers before the execution freeze; I inspected the
resulting checks and their final hashes above.
This does not affect the mathematical completeness proof: both readers
construct the six-vertex problem independently of those header values.

Any such source edit must receive a new saved hash before execution. A
complete checker result with a mismatched requested scope must not be
presented as evidence for a different problem.

**C10 freeze addendum by root:** both readers now check schema, expected case
count and the exact target, as requested. No constraint or search logic changed.
The producer/BFS file SHA256 is
`61e50568186814a356b4c242ef1779d9e40bb1b181d3b024fe312907f97c491a`;
the standalone rank file SHA256 is
`deefe9e14d2759620c3475234c940b29862661970c4ce1ee8344e3a1871017f6`.
The obstruction document also gained its primary graphic-matroid attribution.
These are the post-review sources to publish before execution; the earlier
table records the source review itself and is not silently overwritten.

## 6. Accepted conclusion and precise boundary

The complete 96-case replays prove no H=5 fixed scalar GF(2) hint
matrix with column weight at most two meets these twenty exact recovery
requirements. Padding any smaller code with zero rows shows H cannot be
smaller either. A six-group weight-one upper bound is explicit: assign triple
S color sum(S) modulo 6. Adjacent triples exchange two distinct coordinates,
whose difference is nonzero modulo 6, so each color class is allowed for one
parity hint. Together these establish the exact restricted optimum H=6 for
column weight at most two.

This is a finite mathematical obstruction, independently checkable without
the original solver, and the general bridge characterization remains useful
for other forbidden-set systems. It says nothing negative
about weight-three columns, nongraphic binary matroids, vector or nonlinear
encodings, extra charged state, different access restrictions, or broader
state-storage constructions. It is not an originality determination or a
formal hardware performance result.
