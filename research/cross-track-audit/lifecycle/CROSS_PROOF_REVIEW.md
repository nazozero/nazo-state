# Adversarial cross-review of the new algebraic connections

Date: 2026-11-29 UTC. Reviewer: lifecycle/concurrency audit. Parent: Issue #21.
This review examines the other reviewers' new proofs and actual source, rather
than treating their reported finite checks as independent confirmation. No
original research branch, Issue, or live #19 work was changed. Source identities
at execution are recorded in `cross-proof-checks.json`.

## 1. Findings and decisions

| Candidate | Independent verdict | Necessary qualification or correction |
|---|---|---|
| `encoding/PERMUTATION_TWO_PROBE.md` | The cycle-rigidity and exact worst-swap support proofs hold in the stated affine binary model. | The rank minimum is a fixed-affine-representation minimum; it is not an unrestricted information-theoretic storage optimum. |
| `encoding/EXCHANGE_TREES.md` | The exchange-orbit span, tree encoder, three-probe bound and path-support claims hold. | Fixed row identities and a fixed label sum are part of the model; their realization for arbitrary keys is additional work. |
| `encoding/tree_locator.rs` | Its completed sequential swaps implement the incidence proof. | The write order is two-ended, not a single continuous prefix. A five-vertex counterexample has four residual vertices. |
| Two-ended residual | New positive refinement: the existing write order always has at most four residual vertices. | A constant-size algebraic correction exists without storing the full path. No coherent concurrent publication protocol follows. |
| `complexity/GRAPHIC_DECODER.md` | Fixed-code cut equivalence and exact deterministic adaptive worst-case optimality hold. | The original document assigned the standard sparse Edmonds–Karp bound to a dense verifier. Root corrected that implementation-cost statement after this review. |
| `sources/MARKED_GRAVER_RECOURSE.md` | The marked-summand corollary follows from conformal Graver decomposition and fixed-block stabilization. | Bounds must be unchanged and matrices/templates fixed. It bounds changed blocks, not their discovery, payload bytes, or concurrent publication. |

No reviewed positive theorem needs to be withdrawn. The ordering counterexample
changes the residual support and the design alternatives, not final-state
correctness. The minimum-cut implementation correction changes an advertised
prototype complexity, not feasibility, optimality or polynomial solvability.

## 2. Two-probe rigidity: challenged assumptions and proof

Let all permutations of `n>=3` distinct elements of `GF(2^w)` be represented as
`x=b+A z`, with fixed binary `A`, fixed `b`, rank `n-1` and output-row support at
most two. Necessarily `n<=2^w`; the premise is otherwise empty. Distinct labels
are used to obtain a nonzero, invertible difference for every transposition.
The span argument is over the field, not an assertion that every zero-sum
vector is itself a permutation.

Every permutation difference has zero sum. For each pair of coordinates, a
transposition produces `delta(e_i+e_j)` with `delta!=0`; dividing by delta shows
that these differences span the entire zero-sum hyperplane. Rank `n-1` then
forces `im(A)` to be that hyperplane. Binary row reduction has the same pivots
over `GF(2)` and its field extensions, so the binary left kernel consists of
zero and the all-one vector. Every proper subset of output rows is independent.

The review specifically tried to break the graph step with redundant columns,
disconnected components, repeated rows, or a ground-free component. The unique
row dependency excludes a zero row and, for `n>=3`, repeated rows. Converting a
singleton row to an edge to ground and a doubleton row to an ordinary edge gives
a simple graph in which all edges form an even subgraph and no proper nonempty
edge subset is even. Any cycle would already be an even subset. Therefore the
entire active graph is one simple cycle. Isolated unused coordinates do not
alter repairs; ground may either belong to the cycle or remain isolated.

Deleting the two swapped output edges partitions that cycle into two vertex
arcs. Zero output differences on unchanged edges force equal repair values
within each arc, and the two arc constants differ by delta. In the grounded
case one constant is zero, so swapping the two edges adjacent to ground changes
all `n-1` active symbols. In the ungrounded case a gauge choice can make either
arc zero but cannot make both zero, giving minimum support `min(a,n-a)` and
worst support `floor(n/2)`. These are support counts, not cache-line or physical
store counts. Packing, richer coefficients, dynamic representations and extra
value-dependent metadata are outside this theorem.

### Fixed offset accounting

The affine offset is essential when the fixed label sum is nonzero. Permutation
differences eliminate it, which is why it cannot invalidate the repair proof.
This does not make an arbitrary offset array free in an implementation. The
model explicitly grants fixed `b`; charging its accesses only increases actual
cost. In the tree prototype, `SUM` is a compile-time constant and only the root
has that fixed affine term. It is not an unreported mutable per-record cell.
Changing the label universe or exchange-component membership may change its
sum, and then the representation must explicitly account for maintaining or
deriving that information. A fixed universe of slot labels could avoid that
particular cost, but an exact arbitrary-key reduction still needs a proof.

Saving one field symbol is a result within this fixed affine symbol model.
It is not a proof that `(n-1)w` bits is an optimal encoding of the `n!` label
permutations, or a claim that packing yields a machine-byte saving.

## 3. Keep the three incidence orientations distinct

| Construction | Matrix rows | Matrix columns | Graph vertices | Graph edges |
|---|---|---|---|---|
| Two-probe rigidity, `A` | Logical outputs | Stored symbols | Stored symbols plus ground | Output rows |
| Tree locator, `B` | Logical outputs | Stored edge symbols | Logical outputs | Stored columns |
| Fixed retrieval code, `G` | Hint cells | Independent raw inputs | Hint rows plus ground | Raw-input columns |

The first graph is a circuit because of a unique dependency among its output
rows. The second is a tree because its stored columns have rank `n-1` and each
touches two outputs. The third may have arbitrary components, cycles and
parallel edges. These are related potential/boundary equations, but exchanging
row and column roles without changing the query and update costs would be an
invalid transfer of either lower bound.

The exchange-orbit result also survives review: adjacent swaps in any connected
component generate every coordinate permutation in that component, while no
swap crosses components. The affine span is consequently the direct sum of
component zero-sum spaces, of dimension `n-c`. A purported smaller internal
orbit must stop being closed under at least one of the admitted exchanges.
This is a constructive research discriminator, not permission to omit legal
public dictionary operations.

## 4. Actual tree source: endpoint correctness and partial-state evidence

`tree_locator.rs` stores exactly one field symbol for each nonroot parent edge.
Its parent function is `0` for vertices 1,2,3 and `(v-2)/2` afterwards. Parent
indices are strictly smaller. The root has at most three children and every
other vertex has at most two children plus its parent, so reads use at most
three edge symbols. Postorder accumulation computes the XOR over each child
subtree. The root offset supplies the fixed total sum. This matches the full
vertex-edge incidence matrix, including its affine term.

The swap loop climbs whichever current endpoint has the larger numeric ID.
Both endpoints remain on their original branches toward their lowest common
ancestor. Once one reaches that ancestor its ID is below the still-descending
other endpoint, so it cannot climb beyond the ancestor. Every path edge is
written exactly once; final support is their distance. The fixed tree is
balanced, giving logarithmic depth, while parent addressing uses arithmetic
rather than mutable topology metadata. External key-to-row lookup is not
implemented by this reasoning.

### A real four-boundary state in the unchanged implementation

The smallest example found in increasing `n` is `n=5`, `swap(2,4)`. The path is
`2—0—1—4`, but the code writes `(4,1)`, then `(2,0)`, then `(1,0)`. After the
first two writes the changed edge set has boundary `{0,1,2,4}`.

Use distinct labels `[1,2,4,8,15]` with fixed sum zero. The swap delta is 11.
After those two writes the decoded vector is `[10,9,15,8,4]`. Vertices 0 and 1
were not logically changed by this swap yet contain ghost labels. Even a reader
given a perfectly consistent intermediate snapshot cannot linearize those
unchanged-label reads. This is stronger than a weak-memory objection.

This finding does not refute `PATH_BOUNDARY_CERTIFICATES.md`, whose two-vertex
claim explicitly assumes a continuous prefix from one end. It refutes applying
that specific claim to the old Rust write order. The encoding reviewer preserved
the original source and created a separate ordered implementation as a positive
control, with its temporary path storage charged. This review does not count
the other reviewer's new test receipt as an independent reproduction.

### Positive refinement: the old two-ended order needs at most four vertices

Let original endpoints be `s,t` and current endpoints be `a,b`. The written edge
set is the union of the completed branch segments `path(s,a)` and `path(t,b)`;
these are disjoint before completion. Over characteristic two its boundary is

    boundary(F) = e_s + e_a + e_t + e_b.

This identity follows by cancellation along each path. It can also be proved
stepwise: moving `a` over edge `(a,parent(a))` adds precisely the boundary
`e_a+e_parent(a)`, replacing the old frontier in the formula; the same holds for
`b`. Initially `a=s,b=t`, giving zero. At completion `a=b`, giving `e_s+e_t`.
Repeated vertex occurrences cancel, so support is always at most four. The
five-vertex trace above shows the bound is tight for this traversal.

If current stored edges are `z_F`, the old logical vector is exactly

    x_old = fixed_offset + B z_F
            + delta (e_s + e_a + e_t + e_b).

Therefore the existing traversal admits a mathematical correction described by
the five scalar fields `(s,t,a,b,delta)`. If identifiers and labels fit machine
words, its algebraic payload uses constant words and its sequential path walk
requires only constant temporary state. The single-ended alternative reduces
the residual to two vertices, represented by `(start,frontier,delta)`, while
the new simple implementation allocates temporary paths of logarithmic length.
Neither one is automatically superior: compare full metadata, path construction,
reader work and publication/lifetime cost before selecting a representation.

These are correction formulas at well-defined partial states, not protocols
for concurrently obtaining the matching state and certificate. Updating an edge
and its frontier in separate atomics has the publication gap already proved in
`PATH_BOUNDARY_CERTIFICATES.md`. Generations, pending-step witnesses, descriptor
lookup, overlap between writers, borrowing and reclamation remain to be proved.
A constant number of residual vertices does not make those obligations zero.

## 5. Fixed-code minimum cuts and the adaptive lower bound

The exact input hypothesis matters: all raw bits are independent, hints are
fixed linear forms `y=Gx`, and the target plus a fixed set of other raw cells
are unavailable. No previous transcript or uncharged value-dependent metadata
is supplied. A zero target column is unrecoverable; the finite Rust prototype
accepts only nonzero columns, consistently with its role.

For any XOR recovery equation let `q` select hint rows. An unavailable other
raw coordinate must have coefficient zero and the target coefficient must be
one. With column weight at most two, these requirements say that the potential
`q` is constant along forbidden edges and different across the target edge.
Thus target endpoints must lie in distinct forbidden-edge components. A
parallel forbidden edge is an immediate impossibility, not an exception.

Contracting those components leaves binary potentials. A selected component
costs the sum of its hint-cell costs, and each allowed raw edge whose endpoints
differ costs its raw-cell cost. Ground is fixed to zero. For each target
orientation, the proposed source/sink network charges those exact unary and
edge-crossing terms. Parallel raw cells contribute separately because they are
independent cells; merging their capacities adds their costs correctly. A pin
capacity above total finite costs prevents a minimum cut from violating an
orientation. If a target endpoint is in the ground component, the contradictory
orientation is skipped. The actual code implements these conditions.

### Why nonlinear adaptive decisions do not reduce worst-case cost here

Run an exact deterministic algorithm on the all-zero raw input. Let `S` be the
linear forms of the distinct cells it reads. If the target functional is not
in their span, elementary linear algebra supplies a vector `v` annihilated by
every form in `S` with `v_s=1`. On input `v`, each read on the zero transcript
returns zero; induction forces the same adaptive choice and final answer. That
contradicts exactness. The target is therefore a linear combination of `S`.

With fixed nonnegative cell costs, this combination's support costs no more
than the zero transcript, including if the original algorithm repeats reads.
Its hint part is some `q`, and its raw part must be exactly the permitted
coefficients left by `qG`. The cut optimum is consequently no greater than this
zero-path cost, which is no greater than the algorithm's worst case. The fixed
cut decoder attains that optimum on every input. This proves equality with
deterministic exact adaptive worst-case cost, not only with linear algorithms.
The same argument works for XOR words by putting `v` into one bit plane.

This proof does not bound a restricted input family, a decoder given past
transcripts, a changing code, expected randomized cost, or CPU instruction
work. It does not settle the live researcher's search for a globally valid G,
including #19's unfinished H=5 question.

### Implementation-cost correction preserved

At Git checkpoint `043fe90a189ac4ec98475098ee2c586b26ee0b09`, the document
`complexity/GRAPHIC_DECODER.md` had SHA-256
`37dfd40fe69be946e166682549e3e5feb7822cb83e37a94744d065a95ffcec67`.
It assigned `O(V E^2)` to the verifier's Edmonds–Karp implementation while
mentioning only dense storage separately. Reading `graphic_decoder.rs` shows
that BFS scans every capacity entry in each reached vertex's row, so each BFS
costs `O(V^2)`, not `O(E)` on a sparse graph. With `a` augmentations, its direct
bound is `O(V^2(a+1))`, hence `O(V^3 E+V^2)` using the standard augmentation
bound. Its component-ID lookup also scans a vector linearly; it is not an
implementation of the theorem's possible linear-time DFS contraction.

Root accepted this finding and split the document's mathematical algorithm
bound from its finite implementation costs: a graph traversal can contract in
`O(H+|F|)` and standard sparse Edmonds–Karp can use `O(V E^2)`, whereas the
current verifier retains its conservative DSU/linear-lookup and dense-BFS
bounds. No verifier source or receipt was silently optimized or replaced. The
corrected document and unchanged source hashes appear in the saved independent
check receipt.

## 6. Marked Graver recourse: an independent reconstruction

The claimed statement is conditional on fixed integer local/global matrices,
fixed block dimension, a fixed finite request-template catalogue, unchanged
coordinate box bounds, and existence of at least one post-request state. The
matrices augmented by template columns are therefore also fixed as N varies.
The standard N-fold stabilization theorem may then supply a constant `g` for
the number of nonzero blocks of any augmented Graver element. The cited
classical result is a premise; this review does not claim a new stabilization
theorem or independently compute a general `g`.

For a current state `x` and any admitted post-state `y`, let the augmented
difference be `z=(y-x,e_(j,t))`. It lies in the augmented integer kernel even
though the data right-hand side changes, because the single marker accounts
for that change. Conformal Graver decomposition writes `z` as a sum of Graver
elements in its orthant. If the usual notation gives integer multiplicities,
expand each multiplicity into repeated summands before reasoning about markers.

Every other marker coordinate is zero in z, so conformality forces every
summand to be zero there. The distinguished coordinate totals exactly one;
its summands are nonnegative integers. Exactly one summand h has marker one,
and all others have marker zero. A coefficient greater than one on that marked
element is impossible. Marker values 0 or 1 follow from this integrality and
conformality; they are not a relaxation requiring a separate rounding step.

Each data coordinate of h lies between zero and the corresponding coordinate
of `y-x`, with the same sign. Consequently `x+h_data` lies coordinatewise
between x and y. Since both endpoints obey the same box, so does this point.
The augmented kernel equations for h impose precisely the requested local and
global right-hand-side changes. Thus h alone is already a post-state move;
one does not need to perform the unmarked summands first. It affects at most g
augmented blocks and hence at most g data blocks. This reasoning works from
every feasible current x once that request is admitted, rather than only from
a specially prepared old representative.

### Boundaries challenged

- **Changed boxes.** The interval argument fails if an operation also changes
  coordinate bounds. The saved negative example with zero request increments
  and a shrinking upper bound correctly exposes this failure. It does not
  prove that every changed-bound problem lacks bounded recourse; an explicit
  new augmentation might model some such operations.
- **Distinct key identities.** The chain in which key i may occupy only i or
  i+1 and an insertion pins the new key to zero really forces every old key to
  move. Exact identity/adjacency coupling grows with the problem and does not
  meet the fixed-matrix premise. Aggregating these keys into indistinguishable
  type counts would change the problem and cannot erase that counterexample.
- **Marker batches.** Several marker ones can be distributed across several
  summands. The unique-marked-summand step is for a single request; neither its
  intermediate admission semantics nor a per-batch bound follows unchanged.
- **Amount and location.** A block count does not bound integer magnitude or
  payload bytes. The theorem does not find the blocks, maintain a move index,
  establish read visibility, preserve borrowed values, or provide persistence.
- **Parity transfer.** GF(2) constraints are not automatically integer
  equalities. Any carry/slack lift must preserve a fixed augmented block
  structure and exact decoder semantics before applying this corollary.

The independent checker includes a four-block example whose chosen y contains
both a marked two-block move and an unnecessary silent rearrangement. Both
summands are separately checked to be conformally minimal integer-kernel
elements. Applying only the marked summand satisfies the complete post-request
constraints and unchanged box. This specifically checks the direct-update
interpretation; it does not infer a general bound from a small example.

The source note cites De Loera–Hemmecke–Onn–Weismantel, *N-fold integer
programming*, DOI `10.1016/j.disopt.2006.06.006`, and the original stabilization
and lifting results. Prior-art and proposition numbering remain the source
reviewer's responsibility. The elementary marked interface is a useful new
connection in this repository, not established global mathematical priority.

## 7. Independent finite checks and recovery

Run `python research/cross-track-audit/lifecycle/check_cross_proofs.py` and
compare its JSON with `cross-proof-checks.json`. The checker imports no candidate
source or verifier and uses no benchmark. It records source SHA-256 identities.

- For `3<=n<=6`, `m in {n-1,n}`, it examines 62,770 distinct two-sparse row sets.
  The 587 sets satisfying zero-sum/rank premises are all the predicted cycles;
  exhaustive binary repair search checks 8,163 swap supports. The field-label
  permutation premise is proved analytically; these binary repair tests do not
  pretend that GF(2) contains n distinct labels when n>2.
- It records the minimal five-vertex four-boundary witness, then checks the
  positive two-frontier identity on every endpoint pair for `3<=n<=128`:
  349,503 pairs and 2,502,739 intermediate states, with maximum support four.
- For three independent raw bits, all nonzero one/two-sparse columns with
  `1<=H<=3`, every target and every forbidden subset, a separate exact decision-
  tree dynamic program matches exhaustive linear-decoder minimization. There
  are 2,928 instances in each of unit-cost and nonnegative weighted models,
  5,856 checks total, including parallel and grounded cases. This checks
  adaptive optimality without trusting the candidate min-cut implementation.
- The marked example checks conformal minimality by enumerating every proper
  nonzero conformal subvector, as well as the final box and request equations.

Root's larger candidate-specific finite receipts are separate evidence. These
checks neither replace the parameterized proofs nor claim coverage of native
Rust ownership, concurrent execution or crash states.

## Appendix: a transcript hitting-set lemma with a strict temporal boundary

This is a basic deterministic indistinguishability observation, not a new
general synchronization lower bound. It provides a common form for several
static information arguments in #4/#17 and the fixed-code cut proof.

Fix a completed reference memory state M0 and completed alternative states Mi
requiring different answers to the same query. Let Di be the set of observable
memory cells whose contents differ between M0 and Mi. Run any deterministic
exact query on M0 and let R be the cells it reads, including metadata and any
observable layout information. Then R must intersect every Di.

If it missed Di, the first read would see the same value on Mi. Inductively
every next address, response and branch would be the same, so the query would
give the same answer. This contradicts the different required answer. Thus R
is a hitting set. If the Di are pairwise disjoint there must be at least as
many distinct reads as alternatives. More generally if each cell belongs to
at most f of p difference sets, `|R|>=ceil(p/f)`.

The observed-cell model must include free side information, layout, addresses,
logs and preexisting transcript when they are observable. If those already
distinguish the states, a bound that ignores them is false. The cut proof is a
linear-algebraic strengthening: its alternative is chosen in the common kernel
of the actual zero-transcript observations, rather than from a fixed list.

This lemma compares completed static states. It does not model an acquire
operation's temporal synchronization, lock ownership, reader announcements,
pending writer states or reuse of a guard across many queries. It therefore
does **not** establish that every read needs an RMW, a fence, a version check,
or a new synchronization action. Such claims require a separate concurrent
execution model and an adversarial trace satisfying that model's memory and
progress rules. Constant residual support and constant block recourse reduce
spatial obligations; the publication-gap examples show why temporal validity
must still be proved independently.
