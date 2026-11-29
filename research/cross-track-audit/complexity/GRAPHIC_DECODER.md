# Sparse retrieval decoders are component cuts: an exact optimization reduction

Status: new cross-track derivation within this research program; complete proof
below, independently cross-reviewed and finitely checked (see `graphic-manifest.json`,
`graphic-decoder-checks.json`, and the encoding/lifecycle reviews). No global priority
claim. This does **not** prove the pending #19 H=5 UNSAT claim.

## 1. The actual connection

Frozen #19 (`1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`, `SPARSE-SEARCH.md`)
asks for a binary hint matrix G whose columns have weight at most two. For each
requested raw coordinate s it needs q·G_s=1 and q·G_t=0 at every unavailable
other raw coordinate t. Its witness checker enumerates candidate q to optimize
read support. Frozen #18 (`ab9326a93272ba72ffbbf5184d9ee17a2ba768be`,
`SPARSE_REPAIR.md`) describes two-sparse binary systems by connected components
and shows that homogeneous solutions are constant on each component.

These are the same graph-potential equations in dual roles. They yield both a
transparent feasibility test and a polynomial construction of a minimum-probe
decoder for a **fixed** sparse G. This advances the decoder subproblem, not the
much harder search for a G that simultaneously meets every query requirement.

## 2. Exact model

There are L independent bits x_t, raw cells x_t, and H hint cells y=Gx over GF(2).
Each nonzero column g_t has one or two ones. For query s, a fixed set F_s of other
raw cells is forbidden; A_s consists of the allowed other cells. The target raw
cell is also forbidden. No extra persistent value-dependent metadata, previous
transcript, or restriction on x is available. Hints and allowed raw cells each
cost one probe. Decoding computation is free in this cell-probe model. Fixed nonnegative
integer per-cell costs are also allowed by the weighted variant below.

The decoder may choose which hints/raw cells to read, and may adapt to their
values. The result below gives the minimum worst-case probe count for exact
deterministic recovery from this fixed encoding. It is not a CPU-cycle count,
cache-line bound, nonlinear-encoding bound, or dynamic-key algorithm.

Represent each hint row as a graph vertex 1,...,H and add a fixed-zero ground
vertex 0. A singleton column e_i is edge {0,i}; a doubleton e_i+e_j is edge {i,j}.
Different independent raw cells may induce parallel edges. A zero column cannot
serve as a recoverable target under this model; zero nontarget columns have no
effect on the equations.

## 3. Feasibility theorem

Let K_s be the graph containing exactly the forbidden other edges F_s. Exact
recovery of x_s is possible iff the two endpoints of its edge lie in different
connected components of K_s.

Proof: set q_0=0. The equation q·g_t=0 means equality of q at t's endpoints.
Thus all forbidden equations hold iff q is constant on each connected component
of K_s. The target equation requires its endpoints to have different constants.
This is possible iff the components differ; assign one side 1 and the other 0,
respecting the ground component's fixed value. Such a q gives

    x_s = XOR_{i:q_i=1} y_i XOR XOR_{t in A_s:q·g_t=1} x_t.

Conversely, any exact decoder of this fixed linear information implies a linear
recovery equation: if the target coordinate functional is not in the span of
the observed hint/raw rows, a kernel vector produces two indistinguishable
inputs with different x_s. This argument does not assume the decoder itself is
linear. In graph terms, the target edge must be a bridge in the closed-neighbor
multigraph F_s ∪ {s}; a parallel forbidden copy already blocks recovery.

## 4. Minimum-probe decoder by two minimum cuts

Contract every component of K_s. Each contracted vertex C has unary weight
w_C equal to its number of original hint vertices (ground is not a hint).
Retain every allowed raw edge between contracted components with capacity one;
parallel edges add their capacities. Internal edges contribute zero and vanish.

For any component assignment q, its decoder's probe count is exactly

    cost(q) = sum_{C:q_C=1} w_C
              + number of allowed raw edges crossing between 0 and 1.

The ground component is pinned to zero. The target endpoint components must
differ. Solve each feasible orientation (u=1,v=0 and u=0,v=1) and take the
smaller cost. For one orientation, create an ordinary nonnegative-capacity
source/sink cut instance:

- Pin the 1 endpoint to the source and the 0 endpoint plus ground to the sink.
- Add an edge C→sink of capacity w_C for each component.
- Give each allowed raw edge its undirected capacity (two directed capacities).
- Use pin capacity greater than H+|A_s|; no legal cut costs more than that sum.

Every finite admissible cut corresponds to exactly one permissible component
assignment and its cut capacity equals cost(q). Conversely every permissible
assignment is such a cut. Taking a minimum cut therefore computes the exact
minimum cost among all linear decoders, without enumerating 2^H row vectors.
For weighted probes replace w_C by the sum of hint costs in C and each allowed
edge capacity by its raw-cell cost; choose pin capacity above their total.

### Adaptivity does not improve this worst-case optimum

Run any exact deterministic adaptive decoder on the all-zero input. All values
it reads are zero. If x_s is not in the span of just those queried cells, there
is an input in their common kernel with x_s=1. On that input every query and
response along the zero transcript is identical, contradicting exactness.
Thus a fixed linear combination of the zero-path queried cells recovers x_s,
with support cost no greater than that path's query cost. The minimum cut is no
larger than this, while its fixed decoder attains that bound on every input.
Consequently it also minimizes worst-case exact adaptive cost. The same proof
applies to fixed nonnegative per-cell costs. No randomized expected-cost claim
is made. Bitwise lifting to XOR words preserves the construction.

## 5. Costs and limits

A DFS implementation can contract components in O(H+|F_s|) graph work. The
cut has at most H+1 components, H unary arcs, and |A_s| raw-edge occurrences.
Any exact integer max-flow algorithm gives polynomial preprocessing; standard
sparse-adjacency Edmonds–Karp gives O(V E²) graph work.

The finite Rust verifier intentionally uses a simpler representation and must
not inherit that implementation bound. Its unranked union/find plus linear
component-label search admits the conservative bound O(H|F_s|+H²). Its dense
capacity matrix occupies O(V²) words, and each augmenting BFS scans O(V²)
entries. If a augmentations occur, this is O(V²(a+1)); the standard
Edmonds–Karp bound a=O(VE) yields O(V³E+V²). Capacities in this executable are
bounded integers that fit u64. This implementation-cost correction was found
in independent cross-review; the cut equivalence and polynomial theorem are
unchanged. It is a verification prototype, not an optimized query planner.

The actual query must still obtain the selected hints and all selected raw
cells. Keeping support lists for every query costs their total length;
keeping only q masks costs H bits per query but needs extra work to find raw
support. Neither representation is free.

Updating raw x_t changes popcount(g_t)≤2 hints plus its raw cell. Construction
of G, arbitrary-key→column routing, changing side-information sets, dynamic G,
coherent publication, TTL, native-value ownership, and durability are unsolved
additional obligations. A direct array remains the one-probe control when its
target raw read is permitted. This restricted-access reduction does not make
ordinary point lookup faster than a direct array.

For #19's exact H=5 question, G would map 20 triples to the 15 edges of K6. For
each triple its edge endpoints must remain disconnected by its nine Johnson
neighbors. The theorem gives a graph formulation and optimal decoders **if a
G is supplied**. No global enumeration, new SAT run, proof of nonexistence, or
independent verification of the old solver's UNSAT is claimed.

## 6. Discriminating checks

Independently compare cut optimization with complete decoder enumeration on all
small absent/forbidden/allowed edge assignments; include parallel-column costs,
grounded and ungrounded target orientations, connected-target impossibility,
and zero-cost/weighted controls if claimed. Audit the all-zero-transcript proof
separately from finite checks. Search graphic-matroid/index-coding/minimum-cut
prior art before any originality statement. This is a new exact connection in
the repository's research, not evidence that the underlying method is globally
unknown.
