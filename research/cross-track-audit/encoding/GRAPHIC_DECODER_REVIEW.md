# Independent adversarial review of the graphic decoder reduction

## Verdict and exact review target

The feasibility characterization, minimum-cut optimization, and deterministic
adaptive worst-case optimality proof in `../complexity/GRAPHIC_DECODER.md` are
correct under their stated independent-input, fixed-encoding, separately
addressable-cell model. No counterexample was found. This is a constructive
connection between frozen #18's component kernel and frozen #19's sparse
retrieval problem. It does not settle existence of an encoding matrix meeting
all queries, including #19's open `H=5` question.

Reviewed document SHA-256:
`37dfd40fe69be946e166682549e3e5feb7822cb83e37a94744d065a95ffcec67`.
The parent derivation was reviewed independently after completing the #18
source/proof audit. The initial review hash above precedes the lifecycle
reviewer's implementation-cost correction. The corrected document reviewed
subsequently has SHA-256
`fc22b88f4b2484b788d8edb391441139091e29ca65d0d8993f6a1cee580b1e92`.
Its sparse graph algorithm can use `O(V E^2)` Edmonds–Karp, while the actual
dense finite verifier scans `O(V^2)` entries per BFS and has conservative bound
`O(V^3 E+V^2)`; its contraction implementation also has separately charged
linear component-label searches. This correction does not affect the proof
of cut equivalence or adaptive optimality. This review did not independently
rebuild the parent's cut prototype. The reviewer did not read or modify any live #19 research.

## 1. Why the graph is exact

For a binary matrix with column weight at most two, introduce one fixed-zero
ground vertex and identify a singleton column with its edge to ground. Then
`q*g_t` is precisely the disagreement of the two endpoint potentials. Forbidden
raw coordinates require agreement; their connected components therefore are
exactly the degrees of freedom of the homogeneous system. This includes
parallel edges, singleton columns, and isolated hint vertices.

Consequently the target has a recovery equation exactly when its endpoint
components differ. A zero target column fails immediately. A parallel forbidden
edge makes the target endpoints connected and also fails. The bridge statement
must use the multigraph, as the parent correctly does: treating parallel copies
as one simple edge would give a false bridge result.

The necessity statement does not rely on assuming a linear decoder. If the
target coordinate functional is outside the span of all available cell
functionals, their common kernel contains a vector whose target coordinate is
one. The zero input and this vector are indistinguishable even after reading
every available cell. Exact recovery is impossible.

## 2. Why the objective really equals the charged support

Fix a feasible `q`. The only raw coordinates with an uncancelled coefficient
are the target and allowed edges crossing the potential cut. Thus the recovery
equation uses exactly the selected hints and the selected crossing raw cells.
Every forbidden coefficient vanishes. There is no hidden read of an unavailable
raw cell.

After forbidden-component contraction, a component assigned one selects all
its hint rows. Its unary cost is therefore the sum of those cell costs, even if
one might prefer selecting only some of the component's hints: doing that would
violate a forbidden-edge equation. Parallel allowed raw cells retain distinct
coordinates and their costs add. Internal allowed edges have coefficient zero
and may be removed.

For one legal orientation, a component on the source side incurs its unary
arc to the sink. An allowed edge crossing the cut incurs its edge capacity.
The two directed arcs encoding an undirected edge contribute exactly one arc
to a directed source/sink cut, not two. Pin capacity strictly greater than the
sum of all selectable costs ensures no optimum breaks a pin. If all costs are
zero, a positive pin capacity still works. When one target endpoint is the
ground component, the orientation placing it at one must be skipped; the other
orientation suffices. These details establish a bijection between admissible
cuts and feasible decoder supports with identical objective values.

Fixed nonnegative costs are sufficient; strict positivity is unnecessary.
The model introduction's phrase “positive integer” is narrower than the later
proved nonnegative variant, not a mathematical gap. Rational nonnegative costs
also work after scaling for an integer flow implementation; arbitrary real
costs require a numerical model that is not claimed here.

## 3. The adaptive lower bound survives adversarial review

On the all-zero input, an exact deterministic algorithm follows a definite
finite transcript. Let `R` be the queried linear cell rows. If the target were
not in `span(R)`, there would exist a raw input in `ker(R)` with target one.
Inductively the same response is received at every query of the zero transcript,
so the algorithm chooses the same next query and stops with the same answer.
This contradicts correctness on one of the two inputs.

Therefore some linear combination of the zero-path cells recovers the target.
Its support cost is at most the zero-path cost; deleting repeated probes cannot
increase cost because costs are nonnegative. The minimum cut costs no more than
that support. Conversely the minimum-cut decoder is a fixed exact algorithm
whose cost is identical on every input. These two inequalities prove equality
between optimal cut cost and optimal deterministic adaptive worst-case cost.

The argument is about the worst case. It gives neither an average-input
optimality result nor a bounded-error randomized result. It also does not
identify a lower bound for CPU instructions or for a cache-line read that
returns several modeled cells at once.

## 4. Independent finite check of the adaptive claim

`verify_adaptive_decoder.py` implements an exact decision-tree optimizer over
the full raw input space. A DP state is `(remaining inputs, unused cells)`.
Every informative next cell is considered; its cost is added to the larger of
the optimal costs of its two outcome subproblems. A leaf is legal only if the
target bit is constant. This checker contains no graph contraction, minimum
cut, or shared candidate code.

It independently compares that optimum with direct enumeration of all hint
vectors `q`. Every column of weight at most two is enumerated, including zero
nontarget columns and all parallel arrangements. Every subset of other raw
coordinates is allowed in turn. The target is coordinate zero; column
permutation makes this representative of all targets.

| Hint cells H | Raw bits L | Cost configurations checked |
|---:|---:|---:|
| 1 | 1, 2, 3, 4 | 170 |
| 2 | 1, 2, 3, 4 | 3,510 |
| 3 | 1, 2, 3 | 2,532 |
| Total | | 6,212 |

Half of these configurations use unit costs. Half use a fixed nonuniform pattern
including zero-cost cells. All 6,212 optimal values agree; 4,400 configurations
are recoverable. This is evidence for the proof, not a replacement for its
quantification over arbitrary size.

The separate controls reject a zero target and a forbidden parallel target,
charge an allowed parallel raw read, and deliberately violate the independent
input premise. In that last control the promise is `x_0=x_1`. A zero target
column becomes recoverable by reading the allowed `x_1`, even though no full
domain linear identity exists. This is a boundary counterexample, not a failure
of the stated theorem.

Output: `adaptive-decoder-verification.json`.
Checker SHA-256:
`f2c21ee0c416b7249773790e217745cc1c0ffabb613167f674fec9edac7b6a8c`.
Output SHA-256:
`b8be7ff9c449cf57f400623ed31c16e27136facd3d407704da93a38ee6707dfd`.
Executed from the repository root:
`python research/cross-track-audit/encoding/verify_adaptive_decoder.py`.

## 5. Boundaries that matter for cross-track use

1. **Independent payload versus constrained locator states.** The all-zero
   kernel proof cannot be transplanted directly into the permutation-orbit
   setting of `PERMUTATION_TWO_PROBE.md`. There, not every raw vector is legal.
   The separate affine-span argument is needed, and it establishes a different
   restricted linear theorem. Confusing these two domains would overstate the
   new cross-track result.
2. **Encoded updates versus complete update cost.** A raw coordinate update
   changes its own cell and at most two hints. Obtaining the old raw value, or
   receiving its XOR delta as an input, remains a necessary accounting choice.
   The parent says “changes” and does not claim these are all reads. Any later
   benchmark should keep changed cells and total reads distinct.
3. **Value-dependent side information.** Cached transcripts, per-instance
   selectors, a changing `G`, or other stored summaries would change the model
   and must be counted. A stored decoder mask is value-independent but still
   consumes space. Its use does not alter the proof's input domain.
4. **Layout and publication.** Fixed masks do not supply arbitrary-key routing,
   a coherent view of updated hints, crash recovery, or a zero-copy payload
   representation. These are follow-up questions, not grounds to dismiss this
   exact finite construction.
5. **Matrix search remains distinct.** Optimal decoding for one supplied `G`
   can accelerate evaluating candidates. It does not by itself reduce the
   globally quantified search over all encodings to one minimum cut.

## 6. Scientific status

Accept as a proved model-specific reduction with independent finite support.
The sparse-incidence, connected-component, and minimum-cut ingredients are
classical. Literature priority for the exact storage-query formulation has not
been established. The legitimate advance within this research is the explicit
bridge from #18's repair kernel to #19's fixed-matrix decoder optimization,
including its adaptive worst-case optimum and complete support accounting.

The next discriminating task is to use the reduction as a *verified evaluator*
inside a candidate-matrix search, preserve all graph witnesses and failure
certificates, and separately prove the semantics of any extra stored selectors.
