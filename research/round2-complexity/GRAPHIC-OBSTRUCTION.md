# Graphic formulation and the H=5 obstruction

Status: **proved within the stated finite model by a complete branching
certificate and two independent replays**. The producer, graph-traversal
verifier, and standalone GF(2)-rank verifier were published before execution
at checkpoint `6e52febc2fc798e75fd3d7aa7ccc5819796b4321`. All 96 cases were
completed and both verifiers passed. The older Z3 UNSAT is neither a proof
premise nor an input to these programs. This is not a Lean formalization.

**Finite theorem.** For k=3,d=1 and fixed scalar GF(2) hints with at most two
nonzeros per column, H=5 is impossible. Therefore H>=6; the existing six-group
parity construction has column weight one and attains H=6. Allowing a second
hint update does not reduce the minimum hint count in this finite model.

## 1. A general bridge characterization

Let independent bits x be indexed by a finite set E. Store H fixed scalar linear
hints y=Gx over GF(2), retain all raw x, and give query s access to y and only
raw x_t for t outside its forbidden set B_s, where s belongs to B_s. There is
no additional value-dependent state, free transcript, input restriction or
error probability. A decoder may be nonlinear and adaptive.

Recovery is possible precisely when column g_s is not in the span of the
other forbidden columns {g_t:t in B_s, t != s}. To see necessity, a dependence
with coefficient 1 at s supplies two indistinguishable inputs differing at s.
For sufficiency, a linear functional separating g_s from that span supplies
an exact decoder; cancel its coefficients at allowed raw positions. Thus
unrestricted decoding does not bypass this linear indistinguishability
condition.

Assume columns have weight at most two. A zero column is immediately impossible.
Adjoin a graph vertex 0 to the H row vertices. A column with its only 1 in row
u is edge 0u; a column with 1s in rows u,v is edge uv. Distinct data slots may
be parallel edges. The resulting matrix is an incidence matrix over GF(2)
with the ground row removed.

The incidence columns of a set of graph edges span the column of uv exactly
when u and v are connected by those edges. A path proves one direction by
cancelling internal vertices. For the reverse direction, summing incidence
coordinates over the component containing u is 1 on uv and 0 on every internal
edge. Removing the ground row does not invalidate the argument: all full
incidence columns have even coordinate parity, so restoring the missing row
is a linear function of the retained coordinates.

**Bridge characterization.** Query s is recoverable iff its edge is a bridge
in the multigraph containing precisely the forbidden labels B_s. Parallel
edges are retained as distinct labels: a forbidden parallel edge is already
a path and prevents recovery. Equivalently, no graph cycle containing s can
have all its other labels forbidden to s.

This equivalence holds for every finite forbidden-set system, not only the
Johnson instance. It converts a sparse-linear storage question into exact
connectivity, gives a short counterexample certificate (a forbidden path),
and proves that neither arbitrary decoder computation nor nonlinear decoding
repairs such a path. This is an elementary graphic-matroid deduction, not a
claim of a new general data structure or a discovery of graphic matroids.
Prior art explicitly records this sparse binary/graphic relation: Jim Geelen,
*Some open problems on excluding a uniform matroid*, Advances in Applied
Mathematics 41 (2008) 628–637,
[§6, p.633](https://www.math.uwaterloo.ca/~jfgeelen/Publications/uniform.pdf).
The paper was inspected directly; the proof above is self-contained and does
not rely on its open conjectures.

## 2. The finite instance and the 96-case reduction

Here E consists of the twenty triples from {0,1,2,3,4,5}; B_s contains s and
its nine triples sharing two coordinates. H=5 means six graph vertices,
including the ground. Triple coordinates and graph vertices are distinct sets
with independent relabeling symmetries.

Fix A_r={0,1,r} for r=2,3,4,5. These four labels are pairwise forbidden. Their
four graph edges must be a forest: any cycle would violate the bridge
characterization for an edge on it. A forest on six vertices with four edges
has exactly two connected components, including isolated vertices.

There are precisely six unlabeled possibilities:

| Component sizes | Tree types | Count |
| --- | --- | ---: |
| 1+5 | five-vertex star, path, and the tree of degrees 3,2,1,1,1 | 3 |
| 2+4 | an edge plus a four-vertex star or path | 2 |
| 3+3 | two three-vertex paths | 1 |

The small tree classification can be checked from the degree sum 2(n-1): on
four vertices the only degree multisets are (3,1,1,1) and (2,2,1,1); on five
they are (4,1,1,1,1), (3,2,1,1,1), and (2,2,2,1,1), each giving one tree.
Relabel the graph vertices to put the forest into the chosen representative,
and permute triple coordinates 2,3,4,5 to put its four edge labels in the
representative order. Graph relabeling can change the chosen ground vertex;
it still produces at most two 1s per column and an equivalent hint system.
No representation is lost by these symmetries.

For each A_r, a successful decoder has a graph cut crossing A_r and none of
the other three A edges. Delete A_r from the anchor forest: there are three
components. Its two endpoint components must be on opposite sides; the
third component has two choices. Up to cut complement there are exactly two
cuts. Thus four anchor queries yield 2^4=16 choices per forest, or **96 cases**.
Every valid full representation occurs in at least one case; overlap is
harmless.

For a middle triple B_{i;rs}={i,r,s}, i in {0,1}, r,s in {2,3,4,5}, its edge
must lie inside both chosen cuts r and s, because B is forbidden to A_r and
A_s. The remaining four triples contained in {2,3,4,5} have no anchor-cut
restriction. These restrictions are necessary, not sufficient; every full
query is still checked by graph connectivity during the finite proof.

## 3. A complete certificate, not a solver truth value

`scripts/check_graphic_obstruction.py` contains separate producer and verifier
implementations. Both use only Python's standard library. The producer uses
six-vertex bitset closure tables; the verifier independently rebuilds triple
intersections and tests paths with ordinary set-based breadth-first traversal.
The verifier does not call the producer's domains, closure or pruning helpers.
They share the explicit six forest representatives and basic file encoding;
independent review must therefore check the mathematical reduction as well
as the implementation.

At each partial assignment, the producer chooses an unassigned triple. It
branches over **every** edge in K6 satisfying the case's fixed cuts and keeping
all currently assigned target edges recoverable. A rejected candidate has
a forbidden path; adding more edges cannot remove it, so rejection is sound.
At an empty domain the branch is impossible. No solution is discarded merely
for being slow, dense, noncanonical after the initial reduction, or similar
to a previously visited state.

The certificate retains the selected triple at **every node** of every case's
proof tree. Its child list is implicit but complete: the verifier recomputes
all legal candidate edges in ascending order and requires a child for each.
It rejects truncated trees, extra bytes, invalid branch variables, concealed
complete assignments, incorrect cuts, missing cases and incorrect counts.
The complete byte streams are losslessly zlib compressed in JSON, with lengths
and SHA256 digests. This is a complete finite branching certificate, not merely
a hash of an unretained search log or a solver UNSAT claim.

### Published source-freeze execution plan (completed)

The following commands were declared before execution and each ran once:

```sh
python3 research/round2-complexity/scripts/check_graphic_obstruction.py generate --seconds 120
python3 research/round2-complexity/scripts/check_graphic_obstruction.py verify
```

Generation preserves completed cases after each case. Time/node limits mean
`incomplete_no_conclusion`; only uncompleted cases may be resumed with
`--resume`, after publishing the partial checkpoint. A found witness must be
independently checked before acceptance. The verifier only accepts all 96
complete negative trees. No timing measurement of storage operations, PMU
access or exclusive-hardware claim is involved.

Retained files: `evidence/graphic-obstruction.json` contains the complete
proof trees; `evidence/graphic-obstruction-review.json` records independent
BFS replay; `evidence/graphic-obstruction-rank-review.json` records a second,
standalone GF(2)-rank replay by `scripts/review_graphic_certificate.py`.
No timeout, retry, witness, incomplete case or benchmark run occurred.

| Exact finite evidence | Result |
| --- | ---: |
| Forest/cut cases completed and replayed | 96 |
| Complete proof-tree nodes | 9,047 |
| Empty-domain leaves | 2,582 |
| Four-edge subsets independently examined for forest coverage | 1,365 |
| Acyclic four-edge subsets | 1,080 |
| Labeled forests by the six representative types | 30, 360, 360, 60, 180, 90 |
| Independent BFS replay | passed |
| Standalone binary-rank replay, ground vertex 5 | passed |

The producer uses bitset connectivity with ground vertex 0. The standalone
reviewer does not import it, obtains each recoverability decision by a rank
increment over GF(2), omits graph vertex 5 instead, and independently checks
all six forest types and all decoder cuts. It also reconstructs and traverses
every proof-tree branch. This verifies the finite certificate independently
of the original solver encoding and of the producer's pruning routine.

Source SHA256 of producer/BFS verifier:
`61e50568186814a356b4c242ef1779d9e40bb1b181d3b024fe312907f97c491a`.
Complete certificate SHA256:
`b2c130cf0d592993e8956036ffaf6c1937f36b9322915937ef7f54ce02dab693`.
Standalone rank-review evidence SHA256:
`3168a847655af98d7fed9929903d2171641e6af019b0323916dafc1ed0847d51`.
The JSON records preserve exact commands, source identity, Python version,
all case statistics and the complete compressed proof trees. Their runtime
fields describe proof-check execution, not storage-engine performance.

## 4. Consequences and productive next transformations

The bridge characterization is reusable beyond this instance. It separates
three different obstacles:

1. A forbidden path is an information obstruction in the stated fixed sparse
   model; reordering memory accesses or improving implementation cannot repair
   it.
2. A weight-three column is a hyperedge rather than a graph edge, so the graphic
   obstruction no longer applies. Studying the resulting binary matroid or
   hypergraph is a concrete model expansion, not a contradiction of the theorem.
3. Allowing extra state, nonlinear hint encodings, vector/block coding, changing
   the side-information sets, or amortizing dynamic maintenance changes the
   information supplied to queries. Each may escape a finite obstruction but
   needs its own charged preprocessing, maintenance and semantic argument.

The accepted H=5 negative certificate establishes H>=6 within the
column-weight<=2 model, since any smaller representation can be padded with
zero rows. Existing six-group parity gives H=6 with column weight one, so the
minimum is exactly six. Thus allowing a second hint update does not reduce
hint count in this particular finite system. This does not prove that two
updates never help, that column weight three cannot help, or that the finite
coding model exhausts state storage.

The companion [GRAPHIC-DECODING.md](GRAPHIC-DECODING.md) derives a positive
transformation: for a fixed graphic hint representation, the minimum charged
hint-plus-raw read cost is a weighted minimum cut. The finite obstruction and
the general decoder-planning relation answer different mathematical questions.

The mathematical local result can guide later cross-direction research even
without an engine speedup. The primary open generalization is to characterize
which forbidden-set systems admit low-rank graphic representations, and which
require nongraphic binary matroids. Separate that question from native-value
ownership, coherent publication, TTL and real hardware costs, which remain
outside this finite proof.
