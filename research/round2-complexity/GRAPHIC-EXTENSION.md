# Exact decoding with a bounded set of nongraphic row coordinates

Status: self-contained parameterized construction, independently accepted at
C12 in `REVIEW-DECODING.md`. No implementation, finite search or timing experiment has run for
this construction. It extends [GRAPHIC-DECODING.md](GRAPHIC-DECODING.md),
rather than treating the weight-two boundary as the end of the investigation.
No novelty claim is made for conditioning or minimum cut themselves.

## 1. Model and parameter

Retain the independent scalar GF(2) inputs, fixed linear hints y=Gx, allowed
raw set A_s, forbidden set B_s (including s), nonnegative hint-read weights
 a_v and raw-read weights b_j, and no free prior transcript from the companion
model. Now G is an arbitrary fixed H-by-|E| binary matrix: some columns may
have more than two nonzeros. Its sparse support lists are part of the input.

Let J be the set of **wide** columns whose weight exceeds two. Define

    T = union_{j in J} support(g_j),    t = |T|.

T consists of stored hint-row coordinates; it never includes the graph's
auxiliary ground vertex. The remaining nonzero columns have weight one or
two and retain their graphic representation. Zero columns contribute to no
hint and may be ignored when they are not the target; if g_s=0 the query is
impossible under the stated input model.

**Theorem.** For a fixed query s, its exact minimum charged cell-read cost
can be computed using at most 2^(t+1) ordinary minimum-cut calls, together
with the charged sparse-input and parity work described below. If the target
itself is wide, at most 2^t calls suffice. A returned fixed linear read plan
is optimal even against exact nonlinear adaptive decoders in this model.

This parameter is the number of rows touched by wide columns in the **given
hint basis**. It is not the number of wide columns, their linear rank, or the
rank of G. One single all-ones wide column has rank one but touches H rows,
so this bound can still be exponential in H. Finding a more favorable basis
is a separate problem, and a basis change can make formerly sparse columns
wide or change all hint-read costs and update supports.

## 2. Exact objective before conditioning

For any decoder coefficient vector q in GF(2)^H, define

    p_j(q) = q^T g_j,
    C_s(q) = sum_{v:q_v=1} a_v
             + sum_{j in A_s:p_j(q)=1} b_j.

The feasible vectors are precisely those satisfying

    p_s(q)=1,   p_j(q)=0 for j in B_s minus {s}.             (1)

For such a q, reading its selected hint rows and the allowed raw cells whose
coefficients are one recovers x_s by XOR cancellation. Conversely, fix a
terminating transcript of an exact adaptive decoder. If the target unit
vector is outside the span of its read hint rows and read raw unit vectors,
a kernel perturbation leaves its entire transcript unchanged while changing
x_s. Thus some feasible q uses a subset of the cells actually read. With
nonnegative weights the transcript costs at least C_s(q). This is the same
indistinguishability argument as in the graphic theorem and does not require
sparse G or a linear query implementation.

Therefore the true optimum equals min C_s(q) subject to (1). The task is to
solve this optimization using the sparse structure, rather than enumerating
all H coefficient bits.

## 3. Condition on wide-column coordinates

Enumerate every alpha in GF(2)^T, assigning q restricted to T. For a wide
column j, all its support lies in T, so its parity

    p_j(alpha) = XOR_{v in support(g_j)} alpha_v

is now a fixed scalar. Each assignment has three kinds of consequences.

- If a forbidden wide column j other than the target has parity one, reject
  the assignment. That coefficient cannot be cancelled by a permitted raw
  read.
- If the target s is wide, require its parity to be one. Reject parity-zero
  assignments even when every remaining graph constraint is feasible.
- For each allowed wide column with parity one, charge its raw read. Their
  total is the constant K(alpha)=sum_{j in J intersect A_s:p_j(alpha)=1} b_j.

Do not charge the target as an allowed raw read. Do not charge the hint rows
in T as part of this constant: their costs remain in the ordinary hint-row
objective, so no hint is omitted or counted twice. Allowed wide columns
with parity zero require no raw read in this decoder.

Every q belongs to exactly one alpha branch. This is an exact partition of
all possible decoders, not a relaxation or a sparsity assumption about q.

## 4. Residual graph problem

Build the graph on vertices 0,1,...,H from the nonzero columns outside J,
using 0 as ground and fixing q_0=0.

1. Contract every regular forbidden edge other than the target, if the
   target is regular. If the target is wide, contract every regular
   forbidden edge. These are exactly the edges whose coefficient must be
   zero under (1).
2. Translate every fixed row value alpha_v into a forced value for its
   contracted component. Reject the branch if one component receives both
   zero and one, or if a component forced to one contains the ground.
3. If s is regular, its two endpoint components must be different. Require
   them to take opposite values by considering both orientations, rejecting
   orientations conflicting with existing forced values. If they coincide,
   the query is impossible regardless of alpha. If s is wide, its target
   condition has already been checked in Section 3, and there is no residual
   target edge or target-orientation requirement.
4. For each component C, assign unary selection cost
   a(C)=sum_{v in C, v!=0} a_v. Add the arc C -> sink of capacity a(C), so
   every stored hint row selected in that component is charged, including
   the rows in T.
5. Each allowed regular edge joining two different components contributes
   an undirected capacity equal to its raw-read weight. Parallel capacities
   may be summed in the optimization graph, but retain all original raw
   labels when materializing the plan. Internal edges never cross and
   contribute no raw-read cost.
6. Force components prescribed value one to the source side and those
   prescribed zero, including the ground component, to the sink side. Solve
   the resulting ordinary minimum-cut problem. Add K(alpha) to its value.

Prescribed terminals can be identified with source and sink after checking
for contradictions. Alternatively use forcing arcs of capacity

    M = 1 + sum_v a_v + sum_{j in A_s} b_j,

which exceeds every finite admissible plan cost. For value one add an arc
source -> component; for value zero add component -> sink. Both cases are
separate from the unary component -> sink arc. Zero weights cause no problem;
negative weights would invalidate the ordinary nonnegative-capacity cut
construction and are excluded.

Take the minimum over all feasible branches and target orientations. If none
survives, the query is impossible. Recover q from the winning source side,
then read the indicated hints and all allowed regular/wide raw labels with
odd coefficient. The resulting decoder is completely specified.

## 5. Correctness and optimality

Fix a branch alpha and, for a regular target, one endpoint orientation.
A component value assignment satisfying the forced values is in bijection
with the q vectors extending alpha that satisfy all regular forbidden-edge
conditions and that target condition. The branch's wide parity tests are
precisely the remaining forbidden/target conditions. Thus the feasible cuts
encode exactly that branch's feasible q vectors.

For each such q, the cut's unary costs equal its selected hint costs, the
allowed regular crossing-edge capacities equal the corresponding raw-read
costs, and K(alpha) equals the allowed wide raw-read costs. The sum is
exactly C_s(q). No other data-dependent state or side information is supplied.

Ordinary minimum cut therefore returns the minimum C_s(q) for that branch.
All alpha assignments and both necessary target orientations are covered,
so the smallest returned value is the global minimum in Section 2. Its
fixed linear decoder attains that value, and the per-transcript span argument
rules out a cheaper exact adaptive nonlinear decoder.

The only exponential parameter in the number of cut calls is t: there are
2^t alpha assignments and at most two orientations each. A wide target uses
no endpoint orientation, hence the sharper 2^t bound. With J empty, t=0 and
this recovers the original graphic construction.

## 6. Counterexamples to omitted conditions

### Forgetting a wide target's parity invents a zero-read decoder

Let H=3 and let the only input be x_s with column (1,1,1). Then all three
hints equal x_s. There are no ordinary graph edges. If the wide-target test
is omitted, alpha=(0,0,0) appears to have cost zero, although it reveals no
information. The correct constraint alpha_1+alpha_2+alpha_3=1 yields minimum
cost one when hint weights are one.

### Ignoring allowed wide raw costs picks the wrong plan

Let the regular target column be g_s=(1,0,0) and the single allowed wide
column be g_a=(1,1,1). Then

    y1=x_s+x_a,   y2=x_a,   y3=x_a.

Give all hint reads unit cost and the raw x_a read cost 100. Choosing
q=(1,0,0) requires y1 and x_a, costing 101. Choosing q=(1,1,0) reads y1,y2,
cancels x_a internally and costs two. A planner ignoring K(alpha) would
incorrectly charge the first plan only one. The theorem charges both correctly.

### A graphic bridge alone is insufficient after adding a wide column

Take target g_s=(1,0,0) and three other forbidden columns

    g_b=(0,1,0),   g_c=(0,0,1),   g_f=(1,1,1).

The ordinary graph target is a bridge relative to the ordinary forbidden
edges, but recovery is impossible. The regular conditions force q2=q3=0
and q1=1, while the forbidden wide column requires q1+q2+q3=0. No branch
satisfies all four conditions. Equivalently the four columns sum to zero,
so flipping all four raw inputs leaves all hints unchanged while flipping
the target. This demonstrates why adding a wide column is a real change to
the graphic obstruction, not something the old bridge test can silently ignore.

## 7. Charged construction, validation and maintenance

Let m=|E|, m_g be the number of nonzero regular columns and
N_w=sum_{j in J} weight(g_j). Reading sparse support lists, identifying T and
partitioning column types costs O(H+m+nnz(G)) preprocessing. If the input is
a dense matrix, reading and validating it costs O(Hm) instead; neither step
is free. Access to A_s/B_s must also be supplied or constructed and charged.

For one query, regular forbidden components and component costs can be built
once in O(H+m_g) graph work using a traversal. Each alpha branch needs at
most O(N_w) direct parity work and O(H+m_g) network/forcing bookkeeping,
plus at most two cut computations. With T_cut(V,A) denoting the actual cost
of a selected exact minimum-cut algorithm, a simple conservative bound is

    O(H+m+nnz(G))
      + O(2^t * (N_w + H + m_g
                    + T_cut(H+3, O(H+m_g)))).              (2)

The constant factor covers the two orientations. Capacity arithmetic and its
bit lengths belong inside T_cut and the bookkeeping cost. No polynomial-in-t
or hardware constant is claimed. Only one branch's graph and best plan need
be kept in memory; storing every branch or every query plan is unnecessary
for correctness. Materializing the winning plan still requires inspecting
row/column supports and retaining every chosen raw/hint address.

A finite optimality certificate may list all alpha assignments, a directly
checkable parity or forced-component contradiction for each rejected branch,
and a feasible maximum flow plus an equal-value cut for every feasible
orientation. These conventional flow/cut witnesses verify each subproblem;
complete branch coverage verifies the global optimum. No such executable
certificate has been produced in this stage, and a future implementation
must publish its source and independent verifier before claiming computed
optimality.

Updates still pay their actual column fanout. A wide column may require many
hint read-modify-writes; this decoder-planning transformation does not remove
that cost. Raw writes, delta formation, membership or routing data, matrix or
basis changes, rebuilt plans, concurrent publication and final disposal remain
separate obligations. The result supplies a mathematical planning algorithm,
not evidence of formal hardware performance.

## 8. Research consequence

The weight-two graphic theorem extends exactly to matrices whose departures
from graphic columns touch a small set of row coordinates. This identifies a
concrete tractable parameter and a possible way to introduce nongraphic
dependencies while retaining certified optimal decoder planning. It also
identifies its limitation: low algebraic rank of the exceptional part does
not make this row-support parameter small.

Next study whether useful five-hint or parameterized encodings admit a small
exceptional-row set while improving hint count or the read/update tradeoff.
A separate question is whether conditioning only on independent exceptional
parities can be combined with a different optimizer; this construction does
not solve minimum cut under arbitrary global parity constraints. Sparse
basis selection and stable dynamic representations must be investigated
rather than assumed.

A future metadata application could leave native payloads in place for
Zero-Copy and inspect only required metadata for Lazy Reading. That is an
application question beyond the proved scalar model; the mathematical
construction remains valid and useful as a research input before such an
application is identified.
