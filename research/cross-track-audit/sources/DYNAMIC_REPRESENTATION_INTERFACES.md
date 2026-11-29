# Four precise interfaces between the research tracks and outside mathematics

Date: 2026-11-29 UTC. Scope: independent audit #21, using only frozen
research checkpoints. The outside theories below are established prior art;
the proposed storage mappings and research questions are hypotheses. The
three-cycle obstruction already occurs in #18. Its generalization here is
not evidence that no original researcher anticipated it.

## 1. A representation family is an adversarial safety game

Let `L` be logical states and `P` complete physical states, including every
selector, auxiliary word, pending move, epoch, and recovery descriptor.
Fix a decoder `D:P->L`. For each legal logical action `a` at `D(p)`, let
`T(p,a)` be the set of permitted physical endpoints implementing that action
within an explicitly stated cost budget. Intermediate observations and crash
states must already have been verified when admitting an edge to `T`.
They cannot be silently hidden by this abstraction.

For a fixed finite model, define

    W0 = all observationally valid physical states
    W(t+1) = {p in Wt: for every legal a, T(p,a) intersects Wt}.

The descending sequence stabilizes at the greatest fixed point `W`. A
physical state supports every finite sequence of legal actions exactly when
it belongs to `W`. Proof: membership gives a successor in `W` for each
action, so induction supplies an indefinitely usable strategy. If a state
is removed in round `t+1`, an adversarial action forces every permitted
successor into a state removed by round `t`; induction supplies a finite
failure trace. This is ordinary finite safety-game reasoning. For explicit
finite states and edges, elimination is polynomial in that representation;
enumerating all physical states may itself be exponential or worse.

Static coverage `D(P)=L` is weaker. Even verifying that every logical edge
has some physical realization is insufficient. Take `D(A)=D(B)=0`,
`D(C)=1`, with a logical flip in both directions, and only physical edges
`A->C` and `C->B`. All logical states and both logical edges are represented.
Nevertheless elimination removes `B`, then `C`, then `A`: every starting
state eventually fails. Adding `B->C` makes all three states viable.
`verify_representation_interfaces.py` checks this example independently.

This gives #16's finite decoder constructions, #18's algebraic fibers,
#3's movement budgets, and #17's lifecycle coverage one common language.
It also isolates a shared hidden quantifier: `for every next operation,
there exists a successor of the current representation`, not `for every
operation, there exists some representation somewhere`. If a construction
needs an external promise about future inputs, put that promise in the
environment model; refusing an otherwise legal input changes the problem.

Primary precedent: Alur, Henzinger, Kupferman and Vardi, *Alternating
Refinement Relations*, CONCUR 1998, introduction and Theorem 3. The paper
explicitly separates environment and implementation choices and computes
alternating simulation by a greatest fixed point. The primary introduction
and Theorem 3 were inspected:
<https://www.cs.huji.ac.il/~ornak/publications/concur98.pdf>.

**Executable research task.** For each small finite decoder already
enumerated in #16, produce (a) a closed winning family and a complete
successor table, or (b) a finite adversarial trace with deletion ranks.
Charge all decoder-selection bits. Vary the allowed movement radius and
one auxiliary staging cell. Acceptance at this stage is a finite
combinatorial result; a scalable algorithm is a later question. A negative
result rules out only the stated state space, decoder, and move budget.

## 2. Algebraic generators must generate legal paths, not only differences

For nonnegative integer states satisfying `Ax=b`, a lattice basis of
`ker_Z(A)` expresses every difference algebraically but need not connect
the nonnegative fiber by feasible intermediate states. A Markov basis is
designed for the stronger connectivity property. Diaconis and Sturmfels,
*Algebraic Algorithms for Sampling from Conditional Distributions*, Annals
of Statistics 26 (1998), Theorem 3.1, identify that property with generators
of the associated toric ideal. The existence of a finite basis is not a
small-support, short-diameter, fast-mixing, or cheap-construction guarantee.
Primary paper pp.375–376 inspected by OCR after the PDF text layer proved
empty: <https://www.math.ucdavis.edu/~deloera/MISC/LA-BIBLIO/trunk/Diaconis/Diaconis8.pdf>.

The direct storage mapping uses binary assignment variables `x[i,j]`:
one record per slot, one slot per record, and forbidden cells fixed to zero.
Row and column sums are preserved by an alternating cycle. In the complete
assignment graph, two-record exchanges suffice. Once decoder constraints
delete cells, that conclusion can fail.

For any `n>=3`, permit record `i` only in slot `i` or `(i+1) mod n`.
There are exactly two perfect matchings: identity and the full rotation.
If any record chooses its successor slot, that slot's original occupant
must also choose its successor, and the implication goes around the entire
cycle. Thus every nonidentity legal endpoint changes all `n` records;
there is no legal two-record exchange. This proves an unbounded obstruction
family, rather than only one failed three-record implementation. Exhaustive
checks for `3<=n<=8` are saved in `representation-interfaces.json`.

The obstruction does not prohibit staging holes, temporary indirection,
alternative decoders, or observationally atomic multi-record moves. Each
of these changes the physical-state graph. It identifies the resource a
positive construction must supply: additional feasible intermediate states,
larger moves, or a way for readers to tolerate hidden intermediate states.

**Executable research task.** Build assignment matrices for the exact
allowed decoder cells from #16/#18, enumerate support-minimal moves for
small instances, and measure both their support and shortest feasible-path
length. Test whether a fixed number of staging states bounds either
quantity. Include crashes and publication in a second-stage safety game;
an algebraically feasible endpoint is not yet a concurrent transition.

## 3. Fixed block structure provides a positive route around long cycles

Hemmecke, Onn and Weismantel, *A polynomial oracle-time algorithm for convex
integer minimization*, arXiv:0710.3003, later Mathematical Programming 126
(2011), define N-fold constraints with fixed integer matrices `A,B`:

    A x_i = b_i                    for each block i
    sum_i B x_i = b_0              shared additive constraints.

Their Section 2, Definition 7 and Lemma 8 use a bound `g(A,B)` on the number
of nonzero blocks in a Graver move, independent of the block count `N`.
The paper also distinguishes polynomially many greedy augmentation steps
from finding the necessary direction. Definition 1, Theorem 5, and Section
2 were read in the primary preprint:
<https://arxiv.org/pdf/0710.3003>.

Here is the exact implication useful for this audit. If two bounded
integer states `x,y` satisfy the same fixed-block constraints, their
difference is in the integer kernel. Decompose that difference into
sign-compatible Graver elements. Each partial sum lies coordinatewise
between `x` and `y`, so it respects the same box bounds. The resulting path
changes at most `g(A,B)` blocks per step. For binary blocks of fixed size
`d`, the number of nonzero unit moves is at most `||y-x||_1<=Nd`, since
each step reduces the remaining integer L1 distance. This is a standard
consequence of conformal decomposition, not a new general theorem.

This offers a constructive alternative to declaring all local-preserving
layouts impossible. Search for exact finite bucket signatures whose local
validity uses one fixed `A`, and whose shared invariants use one fixed `B`.
Then investigate whether their Graver bound is modest and their useful
moves have a direct combinatorial description. The hypothesis is sharply
falsifiable: if every record needs a distinct global identity constraint,
or the decoder makes `A/B` grow with `N`, the fixed-matrix theorem does not
apply. Replacing keys by counts without proving that the representation
still answers exact-key queries is an invalid reduction.

Several costs remain separate: encoding and finding the move, visiting its
blocks, actual bytes moved, descriptor updates, reader consistency, and
durable publication. A request that changes `b` is not a same-fiber move;
it requires its own augmented formulation or cross-fiber transition proof.
The subsequent `MARKED_GRAVER_RECOURSE.md` supplies exactly such a proof for
fixed request templates and an unchanged coordinate box, with explicit
identity and move-selection limitations.
Nor does a bound on total path length bound the latency of discovering a
particular next endpoint.

**Executable research task.** Begin with two or three finite record types,
bounded bucket occupancy, and exact type-preserving queries. Prove which
extra identity information is needed to lift a count-level construction to
arbitrary keys. Compute small Graver moves independently and look for a
uniform explicit family. A valid small family or a proof that identities
force growing coupling rank is valuable early-stage progress.

## 4. Cheap static certificates and cheap local evolution are independent

The November 24, 2026 superpolynomial polytope-diameter submission exposes
a particularly relevant proof mechanism. Its introduction and framework
sections build repeated expensive crossing gadgets while sharing clock
coordinates and using slack variables to avoid paying separately for all
copies. Disjoint parameter intervals charge repeated crossings without
double counting. The formal endpoint is noncomputable and has precise
quantifier order; this audit has not rebuilt its import closure.

Primary submission:
<https://github.com/openai/math/tree/main/preprints/Superpolynomial-graph-diameter-of-simple-polytopes-November-24-2026>.
Files inspected and exact blob hashes are in `SOURCE_PROVENANCE.json`.

The transferable question is not whether a storage layout literally forms
that polytope. It is whether auxiliary metadata acts as shared slack:
can many local obligations use one globally coherent certificate, and how
much must that certificate change under a request? Conversely, can a small
layout family admit a compact validity certificate but require many
permitted local moves? This is exactly the distinction exposed by the
cycle witness and the safety-game model above, now with a possible recursive
construction technique. Any storage lower bound still needs an explicit
encoding, preservation of legal operations, and a proved cost reduction.

**Executable research task.** Construct tiny recursively composed decoder
gadgets with a shared selector and compare (1) independent selector bits,
(2) shared selector bits, (3) one staging cell. Certify shortest path lengths
and all reader transcripts. Try to prove a recurrence relating certificate
size to worst-case recourse. A finite counterexample is admissible evidence;
the 2026 headline itself is not a storage theorem.

## A closely related established language for the encoding track

Brody and Larsen, *Adapt or Die: Polynomial Lower Bounds for Non-Adaptive
Dynamic Data Structures*, Section 1.3 and Lemma 3.3, explicitly connect
nonadaptive XOR/bit-flip data structures to depth-two linear circuits:
input-to-memory wires account for updates and memory-to-output wires for
queries. Dvir, Golovnev and Weinstein, *Static Data Structure Lower Bounds
Imply Rigidity*, Section 1.2/4.1, express linear retrieval as a sparse
matrix factorization. Both original texts were inspected:
<https://cs.au.dk/~larsen/papers/adaptordie.pdf> and
<https://golovnev.org/papers/ds.pdf>.

Consequently, the factorization language itself is prior art. The present
audit's possible contribution lies in specializing to a permutation orbit,
its conserved sum, minimal affine rank, two versus three probes, and the
support of permitted swaps. The older full-input-space, single-coordinate
update model is not identical. A bounded search located no paper stating
that exact threshold, but that negative search is not an originality
certificate. Adaptive addresses, nonlinear decoding, word packing,
redundancy, and different legal-update orbits remain distinct models.

## Reproduction and status

Run `python research/cross-track-audit/sources/verify_representation_interfaces.py`.
The saved output contains the elimination layers and all finite cycle
witnesses. No original benchmark or researcher process is executed.
All four interfaces are research inputs; none establishes an engine speedup.
