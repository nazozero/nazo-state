# Shared observations: vector potentials, exact batch cost and a hardness boundary

Status: complete scoped derivation, awaiting final independent review at this
checkpoint. This extends the fixed-parent single-target representation, not
the live research in #19/#22/#23/#24. The underlying linear-span and multiway-cut
tools are classical; worldwide priority for this retrieval formulation is not
established.

## 1. Model

There are L independent bits x, H hint cells y=Gx over GF(2), nonnegative
integer hint/raw probe costs, and a fixed binary G with each column nonzero
and of weight at most two. A requested **batch** T=(t_1,...,t_k) consists of
distinct raw coordinates. All target raws and a disjoint fixed set F of other
raws are inaccessible; A is the remaining set. The decoder returns all k
target values. Each observed cell is charged once across the batch; arithmetic
is free only in the stated cell-probe objective. No unpaid transcript,
value-dependent selector or input promise exists.

As in the parent theorem, hint vertices are 1,...,H and ground is 0. A column
with a singleton support is an edge to ground; a doubleton is an edge between
hint vertices. Parallel columns remain distinct independent raw cells.

## 2. Vector-potential theorem

Assign p_v in GF(2)^k to every vertex, p_0=0. Require

    p_u XOR p_v = e_j    for target edge t_j={u,v};
    p_u XOR p_v = 0      for every forbidden other edge in F.

Here e_j is the j-th coordinate vector of the output space. Define

    C(p) = sum_{v=1}^H h_v [p_v != 0]
           + sum_{a={u,v} in A} c_a [p_u != p_v].

**Theorem B1.** The minimum C(p), or infinity if no feasible p exists, equals
the exact deterministic adaptive worst-case cost of answering the entire
batch. Bitwise lifting gives the same cell-count statement for XOR words.

**Proof, construction.** Let the columns of Q in GF(2)^(k by H) be p_v.
Then QG has column e_j on t_j, zero on F, and p_u XOR p_v on an allowed raw
edge. Hence

    x_T = sum_v p_v y_v + sum_{a={u,v} in A} (p_u XOR p_v) x_a.

Only nonzero vector coefficients require observations, precisely C(p).
Every read is shared among all outputs in which its coefficient is nonzero.

**Proof, necessity including adaptivity.** Run an exact deterministic adaptive
decoder on the all-zero raw input. Let R be the linear functionals of its
observed cells. If any target coordinate is outside span(R), a raw vector in
ker(R) changes that target. Induction on the zero transcript gives identical
queries and observations on the two inputs, a contradiction. Thus all target
functionals lie in span(R); choose one representation of each, collecting
their hint coefficients in Q. Inaccessible coefficients must vanish, target
coefficients form I_k, and any used hint/raw is among the observed cells. With
nonnegative costs C(p) is no larger than the zero-transcript cost. Construction
attains that bound. Repeated probes, arbitrary computation and sequentially
reconstructed targets do not invalidate the argument.

This proves worst-case deterministic cost, not randomized expected cost or CPU
work. It also does not cover nonlinear encodings or constrained raw domains.

## 3. Feasibility and the remaining degrees of freedom

Contract every F-component, retaining ground's component. The target edges
must form a forest in this quotient multigraph (a loop or parallel target
pair is a cycle).

**Theorem B2.** The entire batch is recoverable exactly when this target
quotient is a forest.

If a target cycle exists, summing its edge equations gives zero on the left
and a nonempty sum of distinct basis vectors on the right, impossible. If it
is a forest, choose an offset a_C for each target-tree component C and label
its vertices by the XOR of target basis labels on the path from a chosen
root, plus a_C. Choose the offset of ground's tree so p_0=0. These labels
satisfy every constraint. Isolated quotient vertices are one-vertex trees.

If the F-quotient has c vertices and k targets, a feasible instance has c-k
target-tree components. Exactly k(c-k-1) binary offset degrees of freedom
remain. This is a representation count, not an efficient optimizer: allowed
raw edges can couple those components.

The feasibility criterion is equivalently: no target edge lies on any cycle
of F union T. It is a joint requirement. Checking each target with the other
targets incorrectly left accessible would use a different access model.

## 4. Two targets already contain three-terminal cut

Given an arbitrary weighted graph J with specified terminals r,a,b, make r
the ground vertex and all other vertices hints. For every edge of J create
an allowed raw cell with that weight. Add two target raw cells on edges
{r,a}, {r,b}; they are additional independent coordinates even if J already
has such an edge. Set every hint cost to zero and F empty.

The vector constraints pin p_r=00, p_a=10 and p_b=01. The objective is exactly
the weight of J edges joining different labels. Any vertex with the unused
fourth label 11 can be relabeled 00, all such vertices simultaneously, without
increasing the cost: no edge previously equal becomes unequal. Thus an optimum
uses the three terminal labels, and is exactly a minimum three-terminal cut.
Conversely any three-terminal partition yields a feasible batch decoder with
that cost. The transformation is polynomial and keeps column weight at most
two, with only two target coordinates.

**Corollary B3.** Exact joint-support optimization is NP-hard already for two
targets, although the single-target problem is at most two ordinary minimum
cuts. This is a cost-selection obstacle, not an impossibility of decoding,
constructing new encodings, or finding algorithms on structured families.

**All-unit-cost strengthening.** Start with the classical unweighted
three-terminal-cut problem. Let M=H+1. Replace every allowed edge of J by M
separate independent parallel raw coordinates, and give every hint and raw
cell cost one. Every feasible vector labeling then costs

    M * (number of crossed J edges) + (number of nonzero hint labels).

The second term lies in [0,H], strictly below M. Relabeling 11 to 00 cannot
increase either term. Therefore floor(OPT/M) is exactly the minimum
three-terminal cut. The O(H*|E(J)|) raw-coordinate expansion is polynomial.
Hardness thus also holds with unit probe costs, two targets, no other forbidden
raws, column weight at most two, and allowed parallel raw columns. Distinct
parallel raws are essential to this reduction and are never treated as a
single unpaid value. It does not by itself prove hardness for simple column
graphs with no repeated columns.

The imported complexity fact is Dahlhaus, Johnson, Papadimitriou, Seymour and
Yannakakis, *The Complexity of Multiterminal Cuts*, SIAM J. Comput. 23(4),
864–894 (1994), Theorem 3. Publisher DOI:
https://doi.org/10.1137/S0097539792225297 . The author's public full-text copy
was read at https://www.researchgate.net/publication/220617696_The_Complexity_of_Multiterminal_Cuts
(Theorem 3 and its stated arbitrary-graph scope). This work does not claim to
have newly proved that classical hardness theorem.

### A smallest checked strict failure of separately optimal scalar plans

Take H=3 and columns G=[3,5,2,4], interpreting each integer as a hint-bit mask.
The targets are x_0,x_1; x_2,x_3 are allowed; all costs are one:

    y_0 = x_0 XOR x_1
    y_1 = x_0 XOR x_2
    y_2 = x_1 XOR x_3.

The unique cost-two scalar optima are x_0=y_1 XOR x_2 and x_1=y_2 XOR x_3.
Their union costs four, even if repeated cells would be shared. Jointly read
{y_0,y_2,x_3}: reconstruct x_1 and then x_0, for cost three. Independent full
q-matrix enumeration and adaptive decision-tree DP certify that three is
optimal. Thus the issue is not merely charging duplicate reads: minimizing
each scalar plan first can discard the supports required for a better union.

The independent bounded search exhausted H=2,L<=4 and H=3,L<=3 before finding
this H=3,L=4 witness. This is minimal within those enumerated ranges, not an
unqualified minimality theorem over every alphabet, cost model or encoding.

## 5. A structured family with exact shared cost

Take a simple cycle with n>=3 raw edges, one parity hint at each vertex, and
T a consecutive path of k target edges, 1<=k<n. There are no other forbidden
raws; all cell costs are one. The hints have one global linear dependency.

**Theorem B4.** The exact joint cost is k+1. Independently decoding each
target while the other k-1 targets remain inaccessible has sum of optimal
individual costs

    S_k = sum_{j=1}^k (1 + min(j,k+1-j))
        = k + floor((k+1)^2 / 4).

The comparison S_k is the sum of separately charged requests with no sharing,
not the optimal union of scalar supports. Sequential erasure peeling and
reusing recovered symbols are established techniques; the new contribution
here is the exact charged specialization and its connection to B1, not a
claim to have invented peeling.

**Upper bound.** Read one raw just beyond a path endpoint and the k consecutive
hints encountered along the missing path. Recover each next raw by XOR. This
uses k+1 cells and O(k) arithmetic, one running word and caller-owned output.
No general cut or matrix search and no persistent decoder table is needed.

**Lower bound.** B1 permits a fixed-support optimum. At least k independent
observations are necessary. If exactly k cells sufficed, their row span would
equal the k-dimensional coordinate space supported on T, so each observed
row would have support entirely in T. No allowed raw has that property; only
the k-1 internal target-path vertex hints do. There are too few. Thus at least
k+1 cells are necessary. This also covers k=n-1.

For an individual target j, the other missing path edges force its two endpoint
components to contain j and k+1-j vertices. A valid nonempty proper vertex
support on a cycle crosses at least two edges, exactly one of which can be
the target; every other crossing is an allowed paid raw. Thus its cost is at
least 1+min(j,k+1-j), achieved by the smaller path component. Summation gives
the stated formula.

## 6. Removing the redundant cycle hint: a batch-sensitive price

Omit the hint at vertex g, treating g as ground. All raw edge values remain
independent. For the same target path, the exact joint cost is k+2 if both
conditions hold: g is strictly internal to the target path, and at least one
cycle vertex lies outside the path. In every other case it remains k+1.

If g is outside the path or at its endpoint, set an endpoint's potential to
zero; the path contributes k paid hints and the complement contributes one
raw crossing. If g is internal, the k other target-path vertices have distinct
nonzero potentials. Its two endpoint potentials are distinct and nonzero.
When the complement has an interior vertex, either every extra hint is zero,
forcing two paid raw crossings, or at least one extra hint is nonzero and at
least one raw crossing still remains. Both cost at least two beyond k, and
all-zero extra hints attain two. If the complement is a single raw edge,
there is just one crossing and no extra vertex, giving k+1.

The universal k+1 lower bound remains valid after omitting a hint. Hence the
additional lower bounds above are exact. This explains why the same redundant
row can give a large saving in independently served queries but only a one-cell
saving in a fully shared batch. The workload's allowed observation reuse is
part of the mathematical cost model.

## 7. Dynamic availability and costs not hidden in the theorem

Changing a raw access set does not alter x or y, so the encoding requires no
hint rewrites. It still requires a new feasibility/support plan unless a
proved structured formula applies. For the cycle path, an API supplied with
the path start and length derives support by arithmetic; identifying that path
from a general availability bitmap costs separate work. Saved observations
become invalid when contributing raw values change, unless an additional
charged coherence protocol is supplied.

Cycle construction stores n raw words and n hints (or n-1). Overwrite reads
the old raw to obtain delta unless delta is supplied, reads/modifies two hints
(one at an omitted endpoint), and writes the raw. Metadata for the implicit
cycle is O(1) apart from n; no arbitrary-key routing, dynamic key membership,
concurrent publication, native object ownership, TTL or durability is claimed.

Finite independent evidence is in verification/batch-receipt.json and
verification/BATCH_REVIEW.md. Evidence checks finite cases; the proofs above
carry the unrestricted quantifiers.
