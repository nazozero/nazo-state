# Charged sparse decoding is a weighted graph cut

Status: self-contained mathematical derivation, independently accepted at C12.
See `REVIEW-DECODING.md`; the reviewed proof text is unchanged.
This is a reusable relation for a restricted linear metadata problem. It is
not a claim of a new minimum-cut algorithm or a complete storage engine.

## 1. Exact model

Let independent bits x_t be indexed by a finite set E. A fixed H-by-|E|
matrix G over GF(2) stores scalar hints y=Gx. Every nonzero column has weight
one or two. The H hint cells and |E| raw cells are separately readable. A
query s must return x_s exactly, may read hint cells, and may read only raw
cells t in A_s. In particular s is not in A_s. Write B_s=E minus A_s for
forbidden raw cells. Addresses, G and the sets A_s are fixed independently of
x; there is no other value-dependent state or free transcript from earlier
queries. Computation is free only for the cell-read objective considered here.

A hint-cell read v has nonnegative weight a_v; an allowed raw-cell read t has
nonnegative weight b_t. Weights are additive, independent of data and known
when constructing the decoder. Count a cell only once when it is reused from
a query's local registers. Zero weights are allowed; negative weights are not.
The unweighted special case counts actual scalar cells read. These weights
do not purport to model data-dependent cache state, SIMD bundles, overlapping
cache lines or parallel latency without an additional model.

Introduce graph vertices 0,1,...,H, with 0 the omitted incidence row. A
weight-one column in row u becomes edge 0u; a weight-two column in rows u,v
becomes edge uv. Edges retain their data-slot labels and may be parallel.
Zero columns can be ignored when decoding other slots; if g_s=0, query s is
impossible. The graph representation and bridge characterization are proved
in [GRAPHIC-OBSTRUCTION.md](GRAPHIC-OBSTRUCTION.md). The underlying relation
between binary matrices with at most two nonzeros per column and graphic
matroids is established prior art: see Jim Geelen, *Some open problems on
excluding a uniform matroid*, Advances in Applied Mathematics 41 (2008)
628–637, [§6, p.633](https://www.math.uwaterloo.ca/~jfgeelen/Publications/uniform.pdf).

## 2. Exact minimum-read theorem

For a vertex subset W with 0 not in W, let delta(W) be the multiset of edge
labels with precisely one endpoint in W. Define

    c_s(W) = sum_{v in W} a_v
             + sum_{t in A_s and t in delta(W)} b_t.

Call W feasible if s is in delta(W) and no t in B_s minus {s} belongs to
delta(W). Equivalently, delta(W) intersect B_s = {s}.

**Theorem.** The minimum worst-case charged cell-read cost of exact decoding
is

    C_s = min_{W feasible, 0 not in W} c_s(W),

with C_s=+infinity if no feasible W exists. More strongly, every terminating
transcript of an exact deterministic decoder has read cost at least C_s,
even when the decoder is nonlinear and adaptively chooses its next cell.
A fixed linear decoder attains C_s on every input. The statement concerns
fixed linear stored hints; it does not constrain nonlinear stored encodings.

### Upper bound

Read the hints whose row vertices are in W and XOR them. Every edge internal
to W contributes twice and every external edge contributes zero. The result
is the XOR of x_t over delta(W). By feasibility, its only forbidden raw word
is x_s. Read and XOR every allowed raw word in that cut, thereby cancelling
all other contributions. This returns x_s and has exactly the displayed cost.
Parallel edges are distinct independent raw cells, so every crossing allowed
edge is read and charged. An edge on both ends of the same contracted
component never crosses and is not charged.

### Lower bound, including adaptive nonlinear decoding

Fix any input x and a terminating execution transcript. Let R be the hint
rows actually read and D be the allowed raw cells actually read. The observed
information is the linear map comprising rows G_v, v in R, and unit vectors
e_t, t in D. If e_s is not in their row span, finite-dimensional linear
algebra supplies a vector z in their common kernel with z_s=1. Inputs x and
x+z give identical values at every cell in this transcript. An adaptive
algorithm therefore follows the same transcript on both inputs, including
its addresses and branches, and returns the same value although x_s differs.
This contradicts exactness.

Consequently there are coefficients q_v, supported in R, and p_t, supported
in D, such that

    e_s = sum_v q_v G_v + sum_t p_t e_t.

Since the field is GF(2), q selects a vertex subset W of nonground rows. At
s the incidence sum crosses the target edge; at every other forbidden t it
is zero; and at each allowed t its nonzero coefficient requires p_t=1.
Therefore W is feasible, every hint in W was read, and every allowed raw
edge crossing its cut was read. Nonnegative weights give

    actual transcript cost >= c_s(W) >= C_s.

This argument needs no assumption that the decoder itself computes a linear
function internally. It also applies to any zero-error randomized execution
that must be correct for all inputs under its fixed choices of randomness.
The deterministic conclusion alone suffices for the theorem.

For independent u64 XOR words, apply the argument to a single bit coordinate
for necessity; the same cut decoder works bitwise for all 64 coordinates.
The scalar-word read objective is unchanged. This does not construct a Rust
reference to a general non-Clone native value.

## 3. Polynomial construction by minimum cut

The optimization over 2^H vertex subsets has the following exact graph-cut
formulation; enumerating all subsets is unnecessary.

1. Form the graph of forbidden edges B_s minus {s}, and contract every
   connected component. If both endpoints of e_s contract to the same
   component, there is no feasible decoder. This is exactly the forbidden
   path obstruction.
2. For each component C, set a(C)=sum_{v in C, v != 0} a_v. These unary costs
   charge every stored row in the selected component. Its ground-containing
   component must remain unselected.
3. For every allowed raw edge t whose endpoints lie in different components,
   add an undirected edge of capacity b_t between those components. Parallel
   capacities may be summed for optimization, but the final decoder must
   retain and charge all corresponding raw labels.
4. Force the two components of e_s onto opposite sides of the cut. Test both
   orientations if the ground component is neither endpoint. If the ground
   component is one endpoint, only the orientation with that component on
   the unselected side is feasible.
5. In each orientation introduce source p (selected side) and sink q
   (unselected side). Add an arc C -> q of capacity a(C). Force the ground
   component to q, force the selected target component to p, and force the
   other target component to q. Each undirected raw edge is represented by
   two opposing arcs of capacity b_t, so precisely one contributes when its
   endpoints are separated.

For finite nonnegative weights, forcing can be implemented by arcs of
capacity M=1+sum_v a_v+sum_{t in A_s} b_t, which exceeds the cost of any
unforced cut. A source-to-component arc of capacity M forces that component
to the source side; a component-to-sink arc of capacity M forces it to the
sink side. Thus an optimal finite feasible cut cannot violate a forced side.
One can equivalently identify forced vertices with their terminals and
avoid large capacities. If two forced opposite terminals coincide, reject
that orientation before optimization.

The capacity of any admissible source-side set is exactly c_s(W), so the
smaller feasible minimum cut of the two orientations equals C_s. This uses
the standard minimum-cut problem; no new flow algorithm is asserted.
Rational or integer weights need exact arithmetic or a justified numerical
error bound. A floating-point optimizer returning an approximate cut value
alone is not an exact certificate of the theorem.

## 4. What the relation eliminates and what remains charged

The formulation eliminates an exponential **decoder-plan search** for this
specific graph-based hint representation. It also prevents an apparent
improvement obtained by counting only hints while treating raw side
information as free. It does not make the minimum cut's raw reads disappear.

For one fixed query s, the following construction bounds assume G is already
supplied as sparse edge-endpoint lists and A_s is directly accessible. Parsing
a dense H-by-|E| matrix or constructing the allowed-set representation is
additional charged preprocessing. Building components and the weighted graph takes
O(H+|E|) graph storage and O((H+|E|) alpha(H+1)) time with ordinary disjoint-set
union; a traversal can instead form the components in O(H+|E|). Add up to two
calls to a chosen minimum-cut algorithm on at most H+3 vertices and
O(H+|E|) arcs, with that algorithm's actual capacity-bit and arithmetic costs.
Extracting and storing the read plan costs O(H+|E|) inspection time and one
address entry per selected hint/raw cell. These costs precede execution and
must be amortized over a declared number of uses. A plan for every s costs
the sum of all planning work and all stored plan lengths, unless a separate
shared representation is proved.

A nonzero XOR update to x_t still changes its raw cell and one or two hint
cells. Counting one hint update means a read-modify-write, not one total CPU
operation. An assignment without a supplied delta additionally needs the old
value or an equivalent way to compute that delta. The cut transformation does
not reduce update fanout; it optimizes the charged reads for an already chosen
representation. Changing G, changing graph vertices, resizing the address
space or changing A_s may invalidate plans and requires fresh accounting.

The exact lower bound is an information cost within this fixed representation.
The polynomial planning relation is an algorithmic consequence of the graph
structure. Choices such as storing every plan as a separate Vec, using a
particular routing table or rebuilding all plans after one modification are
implementation decisions and are not lower bounds established here.

## 5. A small worked example

Take H=2 and three independent raw cells a,b,c, represented by the triangle
with edge labels a=01, b=12, c=02. The stored hints are

    h1 = a XOR b,    h2 = b XOR c.

Query a, allow raw b and c, give each hint read unit cost, and assign raw
read costs b_b=100 and b_c=1. There are only two feasible nonground vertex
subsets crossing edge a:

| Cut subset W | Decoder | Charged cost |
| --- | --- | ---: |
| {1} | h1 XOR b | 1+100=101 |
| {1,2} | h1 XOR h2 XOR c | 1+1+1=3 |

The cut using both hints is cheaper despite reading more hints. Its raw
side-information cost is lower; counting only the number of hints would
choose the wrong plan. The per-transcript lower bound proves that cost three
is optimal under these fixed weights and cells, not merely best among two
handwritten implementations.

If b becomes forbidden while c stays allowed, only W={1,2} remains feasible.
If both b and c are forbidden, their path 0-2-1 connects the endpoints of a.
There is no feasible cut and no exact decoder from these two hints alone:
flipping all three independent bits leaves h1 and h2 unchanged while flipping
a. This is an explicit indistinguishability counterexample, not a claim about
CPU timing or a newly invented minimum-cut algorithm.

## 6. Why this is useful foundational output

This relation gives three concrete mathematical tools even if a current
fixed-slot timing candidate is slow:

- A short invalidity witness: a forbidden path, which no decoder optimization
  or nonlinear query computation can overcome in this fixed linear model.
- An exact optimal read plan: a weighted cut with every hint and raw read
  charged, together with a conventional cut optimality certificate if a
  certified minimum-cut implementation is used.
- A boundary for generalization: columns of weight three need a different
  representation; correlated values, nonlinear stored hints, block coding or
  additional maintained state alter the indistinguishability argument's
  premises and must be studied separately.

For a generic engine, one plausible use is a fixed scalar metadata layer with
explicit side-information restrictions and stable handles. Whether such a
layer is useful requires a real operation that benefits from it; coding does
not remove arbitrary-key routing, deadlines, native-object identity, lifetime
management, coherent publication or synchronous durability. A metadata
application can preserve Zero-Copy for the original payload by leaving that
payload in place, but this alone does not prove the metadata path is faster.

The next mathematical question is to optimize the **representation G and the
cut family together**, including dynamic update weights, total plan memory
and query distributions. This theorem solves only the decoder problem for a
fixed graphic representation. A further question is whether a useful larger
class (for example a bounded modification of a graphic representation) still
admits polynomial certified planning with materially better space/read/update
tradeoffs. These are positive research directions rather than conclusions
that finite models or current prototypes lack value.
