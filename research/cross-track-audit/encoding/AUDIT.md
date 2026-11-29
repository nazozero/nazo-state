# Independent scientific audit: implicit encoding, finite closure, and algebraic repair

## 1. Assessment

The frozen #3, #16, and #18 tracks contain valid, mutually useful mathematical
results. They do not establish a new general state-store algorithm or an engine
speedup. Their strongest transferable knowledge is a set of **model-specific
representation and transition constraints**, plus small positive constructions.
The proper continuation is to change precisely identified assumptions and prove
what changes, rather than declare the whole direction impossible or repeat the
same searches.

This audit independently recovered the #3 K4 witness, checked #16's final
analytic rank proof and its finite geometry, recomputed #18's interpolation
updates from independent linear solves, reconstructed original numerical
evidence, and replayed nine Rust certificates. It also derived a positive
cross-track result: at minimum affine rank, a fixed two-probe binary decoder
covering every distinct-label permutation has a cycle obstruction; allowing
three probes permits a bounded-degree tree with logarithmic repair. A second
review validates the parent's exact minimum-cut decoder reduction from #18 to
the frozen #19 model. These are new connections within this research, with no
claim of global priority.

The original two-ended tree prototype has a four-vertex temporary residual.
That is a useful counterexample. A separate ordered prototype now realizes the
single-prefix two-vertex residual with explicitly charged temporary path
storage. Neither prototype supplies concurrent publication or durability.

## 2. Fixed evidence and reproducibility boundary

Only the following immutable research trees supplied the primary evidence:

| Issue | Exact Git commit | Research subtree |
|---|---|---|
| #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | `research/data-layout/` |
| #16 | `01e9e2854fe21bc0289307db580907ab8b51921b` | `research/round2-math-foundations/` |
| #18 | `ab9326a93272ba72ffbbf5184d9ee17a2ba768be` | `research/number-theory-algebra/` |

Shared baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
The parent's #19 connection uses only
`1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`, which is unfinished evidence.
No live #19 branch, Issue, or research process was changed.

`input-manifest.json` gives hashes of the proof-critical source documents,
programs, and raw files. The Git SHA fixes the complete context; a document
digest binds the exact text reviewed. The scope of each verification method is
kept separate:

| Method | This audit's evidence | What it establishes |
|---|---|---|
| Mathematical proof review | Derivations below; final rank proof; new proofs | Validity under the explicit model, subject to ordinary human review |
| New independent finite implementation | `verify_frozen.py`, `verify_encoding.py`, `verify_adaptive_decoder.py` | Finite cases using separately written logic, without candidate imports |
| Same-source certificate replay | `replay_certificates.py` | Exact outputs reproduced with the required compiler; not a second independent proof |
| New independent RUP reason replay | Same script's `verify_rup_reasons` | Each of 145 added clauses is redundant in the original rank CNF |
| Raw numerical reconstruction | `frozen-verification.json` | Checked arithmetic, checksums, aggregation, and stated scope of original observations |
| New Rust construction | Two independent source files and separate receipts | Safe sequential finite prototypes, symbol/probe counts, and specified intermediate invariants |

All new Rust compilation used the actual Rust **1.100.0** binary, commit
`0ef1bc386059596dada8fb65b50425aab2ea637a`, with **Edition 2024**.
Manifests preserve real argv and paths separately from portable rustup commands.
No hardware benchmark matrix was rerun. No Lean/Isabelle proof-kernel
formalization or full native Varisat proof replay was performed in this audit.

## 3. #3: what physical arrangement can and cannot encode

### 3.1 The deletion argument is stronger than a metadata count

The half-capacity theorem in `ORIGIN_MOVEMENT.md` allows arbitrary computation
and a query scanning every slot. Its obstruction is **continuation closure**,
not a claim that physical arrangement contains no information.

For a fixed residue `q`, let `A_h(q)` be the slots where a canonical singleton
correctly represents home `h`. Exact read-only decoding makes `A_0(q)` and
`A_1(q)` disjoint. If deletion never moves a survivor and erases deleted bytes
canonically, every occupied slot in every reachable multi-record state must
already be in the survivor's singleton set: delete everything else to expose
it. This remains true for a decoder that uses all other records as context.

The proof correctly completes possibly partial sets into a binary partition,
rather than incorrectly counting three-way assignments as `2^m`. There are
`2^m-2` nontrivial labeled partitions. With `m=2g` and

`U > g(2^(2g)-2)`,

`g+1` distinct residues share a completed partition. Choosing its smaller home
side forces those records into at most `g` slots. The guaranteed capacity is
therefore at most `g`; a static half split attains it. This is tight for the
capacity at the stated sufficient universe size, not a tight universe threshold.

The assumptions do real work. A tombstone, mutable placement seed, retained
origin bit, survivor motion, noncanonical deletion, or different physical
interpretation prevents the same singleton reduction. It is invalid to extend
this theorem to one-move contextual decoding by merely relabeling its variables.

### 3.2 Two different finite obstructions and a genuine positive construction

`theory/FINITE_K4.md` proves a much smaller-universe **full-capacity** obstruction.
If `m-1` old exact keys can avoid both homes of one residue, the final hole can
receive either home while leaving identical visible bytes. Thus zero movement
cannot guarantee full capacity whenever `2(U-1) >= m-1`.
This does not imply a half-capacity bound at those smaller universes.

The K4 construction maps the two homes of each of three residues to opposite
edges in K4. A record is stored at one endpoint of its edge. At occupancy three,
a star is required to leave its center empty. That additional dynamic invariant
is essential: merely having a matching for each logical set would not prove
one-move closure from every selected state. The triangle/path/star case analysis
handles insertions and deletions, preserving the entire opaque record's exact
identity.

The new independent checker reads the saved witness, never imports its generator,
and checks visible-state uniqueness, all logical keysets, and every requested
successor. It verifies:

- 151 selected states and all 57 subsets of at most four of the six exact keys;
- 846 state/request pairs;
- minimum required survivor moves: 690 cases need zero, 156 need exactly one.

This is a real finite zero-versus-one-movement separation. It is not invalidated
by #16's later negative theorem, whose universe contains at least four distinct
residues and whose model has an additional rank-equivariance condition.

A separate local-decoder impossibility is also correct. If each record's home
is decoded only from its residue and absolute slot, choose one physical slot
and, for each of `m` distinct residues, a home that excludes it. Those `m`
records cannot fit in the other `m-1` slots, regardless of allowed movement.
The escape is contextual decoding or a changed representation, not simply a
more clever search for locally allowed endpoints.

### 3.3 Code and performance implications

The packed/fullword pages, quotient grouping, bitmap rank, and fixed sorted
directory are implementations of established techniques. The audited page
methods preserve the sequential u64 component contract. The generic rank map
owns native `V` and moves it under exclusive mutation; its sorted-vector suffix
movement remains `O(m)` in a group, and rebuilding entails
`O(n + sum_i m_i log m_i)` work. It does not provide a worst-case bounded page
update for arbitrary inputs.

The primary-plus-overflow implementation does not refill primary holes from
overflow. Two histories reaching the same logical map can therefore retain
different structural state and footprint. That is a concrete implementation
property, not a universal space lower bound for hybrid dictionaries.

All **1,368** original timing rows were inspected arithmetically: 1,200 main
dictionary rows, 60 read-confirmation rows, and 108 engine-control rows. Recorded
expected checksums, per-operation arithmetic, summary medians/ranges, and engine
throughput invariants agree. This check did not independently regenerate the
entire #3 operation stream, unlike the separate #18 digest reconstruction.

At the large recorded case of 8,388,608 keys, the fullword paired page's dependent
read median is 202.505 ns versus hashbrown's 295.883 ns, while independent reads
are 47.518 ns versus 35.262 ns. The opposite directions matter: the evidence
does not support a blanket “faster dictionary” statement. The recorded five-seed
pattern supports a conditional observation, but matched eight-slot and
initialization controls are absent and unavailable PMU data cannot identify
the cause. Packed and fullword page layouts both occupy 64 bytes; an instruction
cost of unpacking is not a mathematical lower bound on compressed layouts.

## 4. #16: finite closure, analytic impossibility, and useful negative evidence

### 4.1 The finite model keeps the correct quantifiers

`FINITE_MODEL.md` and `prototype/src/origin.rs` select a family of visible
representations with unique decoding. Every selected state and every legal
request must have an admissible selected successor. They do not incorrectly
demand one canonical physical layout per logical map. Movement counts surviving
**exact keys**, including their homes; changing normalized ranks after insertion
does not count as moving records.

This is the central distinction shared with #3's K4 invariant: a collection of
static encodings is insufficient. A representation family must be closed under
adversarial update requests with a controller choosing an allowed successor.
The greatest-fixed-point/safety-game interpretation supplies a standard abstract
interface for future synthesis, not a newly invented game theory result.

The guarded native-proof route binds the input CNF and rejects extra assumed
clauses. Completed positive witnesses are checked independently of the solver.
The attempted unrestricted `(m=4,U=4,d=1)` runs remain **undecided**: one hit a
32 MiB proof-output cap and another reached a 300-second witness-search budget.
The rank and rank-cuts runs also ended at output caps. Neither output size,
partial proof prefix, nor elapsed time is evidence for UNSAT.

This audit did not rebuild the dependency-bearing native solver/proof checker.
It independently replayed all **145** saved RUP cuts, following **35,161** unit
reasons from the original 31,579-clause formula, without treating earlier cuts
as assumptions. Three corruptions of assumptions/reasons/conflicts were rejected.
That establishes cut redundancy, not the entire formula's unsatisfiability.

Both positive SAT anchors were also checked from their complete saved states by
the separate new `verify_anchor_witnesses.py`: `(4,2,0)` has 16 states and 64
requests, all requiring zero moves; `(4,3,1)` has 128 states and 698 requests,
of which 264 require zero and 434 require one move. The three negative anchors
have independent elementary arguments: with two slots and two distinct residues,
four home words cannot fit into two visible full permutations; the four-slot
three-residue zero-move case is the unique-hole obstruction above. These arguments
independently support the negative classifications without pretending to replay
their native Varisat proof files. Neither positive witness is an optimality
certificate for selected-state count.

### 4.2 The final analytic theorem is valid within its exact scope

The reviewed `RANK_THEOREM.md` has SHA-256
`56029b285e6d8e9b123101035628aa03b49919a9f8041cee81d62b03d1d6522a`.
It proves impossibility of a four-slot, one-survivor-move representation family
with **uniform rank equivariance** over a residue universe containing at least
four distinct residues. Increasing relabelings must identify families across
different used residue subsets. That is stronger than merely using comparisons
in a program, or respecting the only increasing permutation of one fixed
alphabet. The latter requirement could be vacuous.

The proof's actual chain is:

1. Injective three-coordinate layouts have severely limited common one-move
   centers: distance one gives exactly two, distance two at most one, distance
   three none.
2. A homogeneous home word requires at least two full layouts and two partial
   layouts. A two-layout full family has exactly one of three adjacent-swap
   cores, after physical relabeling.
3. If a homogeneous partial family has a common center, all compatible full
   layouts lie in a two-element set. A larger homogeneous family therefore
   forces each neighboring one-opposite-bit home word to have multiplicity two.
4. Disjoint decoding permits only 24 full permutations. A nonminimal homogeneous
   family costs at least `11+8+6=25`, so both homogeneous families must be minimal.
5. The edge-core case forces additional mixed/balanced multiplicity and exceeds
   capacity. Both cores must be middle cores.
6. Mixed-word requirements exhaust the remaining full layouts. The unique
   alternating home words then have at most one compatible layout in a place
   requiring at least two, a contradiction.

The proof does not use failed SAT runs as premises. It permits multiple layouts
until uniqueness follows from counting. I found no invalid rank relabeling,
opaque-payload reinterpretation, or hidden assumption of canonical placement.
The new independent coordinate checker verifies all 276 distinct partial pairs,
the three normalized homogeneous cores, the common-center star restriction,
and all 576 alternating full pairs; exactly 24 pass the two-center conditions
and all have the asserted terminal capacity obstruction. This supports, but
does not replace, the manuscript's parameterized reasoning.

Two recovery details should remain visible. The manuscript's provenance list
names `EDGE_CORE_ELIMINATION_REVIEW.md`, whereas the frozen file is
`EDGE_CORE_REVIEW.md`; use the latter path. Earlier manuscripts without the
“at least four distinct residues” qualification are superseded. The corrected
final theorem does not refute the six-key K4 construction or unrestricted
numeric-residue-dependent decoding.

### 4.3 The positive S4 subsystem should not be discarded

`PERMUTATION_RELAXATION.md` builds a 48-state full/three-record-face subsystem
using the `S4/V4` structure: 16 full layouts, 32 partial faces, and 128 primitive
transitions. Same-source Rust replay reproduced its output exactly. It disproves
a simplistic parity obstruction to that subsystem. It leaves lower occupancy
layers, repeated residues, and full dynamic closure unresolved. A negative
rank-equivariant theorem cannot silently remove this non-rank-equivariant escape.

The Ramsey-signature extension is explicitly already planned in frozen
`RESUME.md`; it must not be credited as a new discovery of this audit. Coloring
finite residue subsets by their decoder signatures is a plausible route to a
homogeneous rank subsystem. Its infinite-universe consequence and any enormous
finite Ramsey threshold need separate proof and interpretation. Neither would
automatically settle a practical machine-word universe or the open `U=4` case.

### 4.4 Moment and allocator screens: distinguish information failure from mechanism failure

The moment review proves, with `T=sum_i(d_i-h)>0`, `R=sum_i(d_i-h)^2`, and
`m=n-1`, that `T^2 > mR` certifies every deadline is live. If some centered
deadline is nonpositive, Cauchy–Schwarz on the other coordinates gives
`R >= T^2/m`, a contradiction. The integer refinement replaces `T^2/m` with
the minimum square sum `G_m(T)` of a balanced integer `m`-tuple. Parity forces
the integer and real acceptance decisions to coincide for `n<=8`; at `n=9`,
six ones and three twos provide a strict refinement witness.

The pair `(3,3,6)` and `(2,5,5)` at threshold two has identical
`(n,S,Q)=(3,12,54)` but different expiry status. This rigorously refutes a
complete decision procedure using only those moments. It does not refute a
sound sufficient certificate with fallback, different summaries, or a new
representation. Integer overflow and consistency of the summarized record set
remain transfer conditions. The 24,300-vector original audit was reproduced
byte-for-byte; its real inequality is established prior mathematics.

The allocator audit's finite decomposition result is also real: up to eight
items of sizes 8 through 11 can be partitioned into blocks of at most three
items using at most two distinct totals. All 495 profiles were replayed.
However, fewer totals need not minimize a reserve accounting objective.
For sizes `{a,a+1,(a+2)^2,(a+3)^4}`, `a>=4`, the best two-type representative
reserve is `5a+9`, exceeding the singleton four-type reserve `4a+6`.
At `a=3` the asserted universal symbolic pattern fails (`17<24`), an important
domain qualification. These are claims about the stated block partition and
representative-cost functional, not a theorem that arenas cannot save memory.
An online repair rule, lifetimes, slack, and routing remain open research.

## 5. #18: algebraic exactness and the geometry of repair

### 5.1 The interpolation updates are correct and constructive

For distinct representative residues `S`, let
`P(X)=product_(x in S)(X-x)` and let `Q` interpolate their physical labels.
The add-root identity is

`Q_new = Q + ((label-Q(x))/P(x)) P`,

using the **old** `P`, followed by `P_new=(X-x)P`. Removing a root uses
`D=P/(X-x)` and `Q_new=Q mod D`; changing a representative uses the cardinal
polynomial `D/D(x)`. The denominators are nonzero because the coefficient domain
is a field and the roots are distinct. For canonical degrees these operations
use `O(m)` field operations and coefficient changes, not constant time for
unbounded occupancy.

The independent F17 checker constructs interpolants by Vandermonde Gaussian
elimination, then checks the saved formulas against a fresh solve after each
mutation. It covers 4,948 root/label states, 13,923 additions, 13,923 removals,
1,734 representative changes, and 84,116 tuning coefficients. Thus it does not
merely compare the implementation to a copied version of its own formula.

For `H_c=Q+cP`, each absent residue maps bijectively through the field as `c`
varies. Therefore `sum_c F(c)=(251-m)m`, and some coefficient gives
`F(c)<=m-1` for `1<=m<=8`. This count concerns **representative labels**, not all
occupied slots. A representative mask is part of the concrete invariant.
Exact misses still require complete-key checks; duplicate residues require
nonrepresentative traversal, and an expired representative must not suppress a
different live colliding key. The supplied stable prehash belongs to the audited
component interface and does not solve arbitrary-key hashing for free.

The actual F251 nonlinear fixture was recomputed:
`Q=[1,43,209]`, `F(0)=3`, `F(1)=6`, first minimizing `c=13`, checksum 744.
This confirms that tuning has real algebraic freedom. It does not turn its
uniform-residue conditional probability into an adversarial-key guarantee.

### 5.2 Negative witnesses delimit the mathematics without killing it

The frozen counterexamples are valid:

- In `Z/8Z`, roots 1 and 3 also yield a zero product at 5. Wrapping arithmetic
  cannot inherit a field root test or inverse argument.
- A triangular two-sparse linear decoder can require every stored coordinate
  to change for one logical update. Row sparsity is not inverse sparsity.
- Three keys with cyclic two-slot choices have two legal perfect placements
  but no legal two-key exchange. Chordless longer alternating cycles extend
  the obstruction. Equal margins and static feasibility do not imply local
  transition connectivity.
- `X^251-X` vanishes throughout F251 despite being a nonzero formal polynomial.
  Characteristic-zero codimension language alone is not a finite-field
  probability bound.
- Clearing or promoting a representative before coherently publishing its
  locator can cause an exact false miss for a key present throughout the
  operation. Full-key equality is not a publication protocol.

The first two distinguish mathematical domain/representation costs from an
immature implementation. The matching example suggests longer exchanges or
temporary slack as constructive directions. The publication example demands a
separate invariant. None establishes that algebraic locators as a whole fail.

### 5.3 C7 and C8 are sharp restricted theorems

In C7, a fixed invertible square binary decoder with row weight at most two is
the grounded incidence system of a tree. Removing one edge yields a unique
far-side component indicator, exactly its inverse column. The worst materialized
update equals the largest branch size after deleting ground. Consequently a
uniform `t`-change bound is equivalent to a row/column permutation into grounded
tree blocks of size at most `t`. The three-probe square-zero shear and rectangular
stored-center star are explicit counterexamples to broadening that conclusion.

C8 changes the question to appending a new equation while preserving all old
values. Old-value-preserving changes lie in the kernel, whose vectors are
constant on each ungrounded component and zero on ground. A residual-one edge
joining free components of sizes `a,b` forces exactly `min(a,b)` coordinate
changes; grounding a free component forces its entire size; an internal edge
is infeasible. Residual zero costs zero. This nullspace proof is exact and also
works for word XOR deltas.

Insert-only minimum-component repair has total bound
`(M/2) log2 M + M`, attained at powers of two by balanced merges followed by
grounding. It is not a fully dynamic bound: deletion can split a component and
destroy the monotone charging argument. A stale component offset would change
the decoded representation and needs its own charged lookup mechanism.

Original exhaustive Rust outputs were rebuilt exactly: C7 covers 57,501 row
sets, 18,248 invertible matrices, and 107,877 inverse-column checks; C8 covers
87,541 row sets, 40,231 independent systems, and 1,646,644 residual cases.
These are same-source replays plus independent review of the underlying proof,
not newly independent exhaustive implementations of those two certificates.

### 5.4 Slot-label span closes a false escape and opens a better question

For `n` distinct field labels, all permutation differences span the sum-zero
hyperplane: exchanging unequal labels at positions `i,j` produces a nonzero
multiple of `e_i-e_j`. Hence a fixed affine decoder covering every permutation
has rank at least `n-1`. A fixed linear decoder needs rank `n` if the total label
sum is nonzero. The proof never divides by `n`, so characteristic two and
characteristic dividing `n` are covered.

The fixed-label affine offset must be stored or fixed in the algorithm; it
cannot become a free mutable word when membership changes. The eight F8 label
example saves three logical bits (24 to 21), while both occupy three bytes.
All eight outputs are valid labels, so there is no invalid-output region for
an absence filter. This span theorem is about an auxiliary decoder covering a
particular orbit, not an unconditional extra-index-space lower bound: a full
key array can be scanned with zero auxiliary locator bits.

## 6. Original numerical evidence: verified observations, limited causality

All 4,480 #18 phase digests were independently regenerated from 40 distinct
value traces. The checker independently models reads, overwrites, and rotations,
then reconstructs 896 phase cells, 256 comparisons, 560 lifecycle sums,
112 lifecycle cells, and 32 lifecycle comparisons. Every recorded value and
derived number agrees.

C1 and C2 have zero phase-median wins against the strongest recorded control
for each phase in this diagnostic screen. Their lifecycle ratios against the
best single consistent control per case (scalar or SWAR in the saved matrix)
range respectively from 1.3987 to 6.5890 and 1.5799 to 10.9518. Each lifecycle sums eight actually timed phases: construction,
hit, miss, mixed, dependent hit, overwrite, rotate, and drop. Oracle/trace
generation and warmup remain outside that timed sum. It is an artificial
diagnostic workload, not the total lifecycle of a state-store request.

The source reveals concrete contingent costs: C2 retains overlapping locator
state and does `O(251m)` tuning work on relevant changes; evaluations and scalar
field arithmetic dominate this small-page representation. These observations
falsify a speed advantage for the measured prototypes. They do not establish a
lower bound against batched tuning, shared representations, deferred selection,
different finite fields, workload-dependent reuse, or another algebraic
construction. Physical CPU isolation was not established, and there is no
full-engine performance claim to validate.

## 7. New cross-track mathematics and its boundaries

### 7.1 Minimum-rank two-probe decoders have a complete cycle obstruction

Combine #18's full-permutation affine span with its binary sparse-graph method.
Let `x=b+Az`, rank `A=n-1`, binary coefficients, each query row supported on at
most two stored symbols, and require every permutation of `n>=3` distinct
labels. The only row dependence is the all-ones dependence. Graphifying the
rows makes the active graph a single `n`-cycle; a proper cycle would give a
second/proper dependence.

If the graph contains ground, exactly `n-1` active stored symbols remain and
one legal label swap forces all `n-1` symbols to change. If ground is outside
the active cycle, `n` symbols are stored with one gauge freedom; minimum swap
repair is the smaller arc, and the worst swap costs `floor(n/2)`. Unused extra
columns do not help. The complete proof and finite checker are in
`PERMUTATION_TWO_PROBE.md` and `verification.json`.

The finite checker enumerates 62,770 distinct row sets for `n=3..6`, validates
all surviving circuit cases, and brute-forces 8,163 pair repairs. Rank-n direct
storage and three-probe stars are explicit out-of-model controls. Binary
coefficients, fixed affine interpretation, all permutations, and symbol-level
charging are essential. This is not a lower bound for arbitrary state stores.

### 7.2 A third query probe permits logarithmic repair at the same affine rank

Transpose the viewpoint: use a tree's **full vertex-edge incidence** as the
decoder. There are `n` logical vertices and `n-1` stored edge symbols. A vertex
reads its incident edges plus a fixed affine offset. The image is precisely the
sum-zero hyperplane. A label swap adds its XOR delta to the unique connecting
path; internal vertices see two changes that cancel, and only endpoints change.

A balanced degree-three tree gives at most three probes per label and
`O(log n)` changed symbols for any swap. In the tree-incidence class, worst
repair equals diameter. The elementary bounded-degree ball-size bound gives
`Omega(log n)` diameter at bounded degree at least three, so this order is
optimal in that restricted class. The proof does not assert optimality over all
nonlinear or adaptive encodings.

This is a substantive positive consequence of joining two independently
developed results. It saves exactly one field symbol per connected fixed-label
component. It does not yet provide a key-to-vertex map, a changing-member code,
a smaller packed physical allocation, or a faster engine.

The safe Rust prototype verifies all 46,230 permutations for `n=3..8`,
1,246,962 swaps and their undo, and 20,050,854 label checks. Actual probes,
changes, retained Vec header, fixed offset, and compiler identities are recorded.
The Python tree uses a different shape and independent repair algebra; the Rust
oracle uses BFS distances, not the repair routine's climbing rule.

### 7.3 Update order exposes a publication opportunity, with a real counterexample

The lifecycle auditor derived `A(delta*1_F)=delta*boundary(F)` for partial path
updates. A single contiguous prefix has just two boundary vertices. The original
Rust routine climbs from both ends and therefore does not maintain that prefix
invariant. Its smallest four-boundary example is `n=5`, swap `(2,4)`, after
changing edges `(4,1)` and `(2,0)` while `(1,0)` remains unchanged.

The independent `ordered_tree_locator.rs` preserves the original source and
instead discovers two ancestor paths before writing them in one continuous
order. It charges `d` parent steps, `d+2` initialized temporary indices, two
Vec headers, their actual capacities, and `d` encoded RMWs. For the same
1,246,962 swaps, all 2,875,920 prefix states satisfy exactly the two-boundary
formula; 42,414,276 label checks pass. The original four-boundary schedule is
retained as a negative control in the new receipt.

The lifecycle auditor then generalized the apparent failure into another positive
statement: for original endpoints `s,t` and current two-ended frontiers `a,b`,
the residual is `delta*(e_s+e_a+e_t+e_b)`, with support at most four. Thus the
original routine needs no path buffer and has a constant-size residual too.
The real tradeoff is at most four boundary vertices with `O(1)` scratch versus
at most two with `O(log n)` temporary paths. The negative control refutes only
the stronger two-boundary claim for the original schedule. It does not refute
constant-support pending evidence.

This establishes a sequential algebraic opportunity for a small pending
correction certificate. It does not make the certificate atomic with the edge
store. The lifecycle audit's metadata-first and edge-first gaps still produce
ghost values even under sequential consistency. A proven transition witness,
discovery method, reclamation rule, and overlap policy are open requirements.

### 7.4 Sparse retrieval and sparse repair use the same component potentials

The parent's `../complexity/GRAPHIC_DECODER.md` maps frozen #19's column-weight
two hint system to graph edges. Forbidden raw cells impose equal endpoint
potentials. Contract their components; query support is unary cost for selected
hint components plus capacity of allowed raw edges crossing a cut. Requiring
the target endpoints to differ gives at most two minimum-cut problems.

The result exactly optimizes a **fixed** encoding's decoder. The all-zero
transcript proves optimality even against exact deterministic adaptive decoders
on independent raw inputs. My separate exact decision-tree DP checks 6,212 small
instances/weight patterns, including zeros, with complete agreement. The full
adversarial review and model-breaking restricted-input counterexample are in
`GRAPHIC_DECODER_REVIEW.md`.

This is the component kernel of #18 C8 used in a dual role. It does not resolve
the global matrix search or certify #19's unfinished UNSAT result. In particular,
the independent-bit adaptive argument cannot be copied into the restricted
permutation domain without a new proof.

## 8. Hidden assumptions worth challenging next

**Reachable layouts need not be all permutations.** External dictionary semantics
do not require arbitrary physical permutations. With fixed allowed swap graph
and closure under every edge swap, each connected component generates every
within-component permutation, and the affine span has dimension `n-c` for
`c` components. This is a precise gain from real reachability restrictions.
One must then prove arbitrary logical insert/delete/replace operations can stay
inside those restrictions with charged recourse; silently banning logical
operations would violate the task's semantics.

**Rank and entropy are different constraints.** All `n!` permutations carry
`log2(n!)` bits of choice, yet their affine hull has dimension `n-1`. A rank lower
bound restricts fixed linear decoders, not nonlinear compression. Physical
permutation information, decoder parameters, cached routing, stale bytes, and
native keys belong in one information account. Counting only named metadata is
insufficient; counting the whole key/value dictionary as auxiliary index space
is also incorrect.

**Materialization timing is a design variable.** C7/C8 and the two-probe theorem
require the stored vector itself to satisfy the current interpretation after
each completed operation. Lazy offsets, corrected views, or immutable versions
change that premise. Their query discovery, publication, and reclamation costs
must be proved, but a bad eager implementation is not a theorem against them.

**Read support, changed symbols, native object motion, and physical writes are
different units.** A word-packed representation can update many bit coordinates
in one store. XOR-coding pointer-bearing Rust values is not a valid zero-copy
payload operation. Locator symbols can be manipulated while native values stay
separate; the resulting routing and borrow-lifetime proof remains necessary.

**Static connectivity is weaker than one-update repair.** The matching-cycle
counterexample, K4's star invariant, and #16's safety closure all expose this
same gap. Even a Markov basis that connects every fiber does not bound the
number of legal primitive moves needed after one user operation, nor legalize
forbidden intermediate states.

## 9. Ranked follow-up tasks with development-stage acceptance criteria

These rankings concern the scientific subspace audited here. They do not rank
the other five tracks, which the parent audit handles separately. Score vectors
are judgments on a 1–5 scale, where larger means more favorable; cost is described
separately rather than hidden in an aggregate number.

| Priority | Concrete question | Originality potential | Proof checkability | Eventual performance potential | Implementability | Research cost |
|---:|---|---:|---:|---:|---:|---|
| 1 | Can an ordered path residual be published with a small exact transition witness and local discovery? | 4 | 4 | 4 | 3 | Medium; concurrency and overlap are the main risks |
| 2 | Can component/cut evaluation produce useful new sparse encodings for #19's frozen query constraints? | 3 | 5 | 3 | 4 | Low to medium for evaluator; global construction may be high |
| 3 | Does unrestricted numeric-residue-dependent `(4,4,1)` contextual encoding exist? | 4 | 5 for a finite witness | 2 initially | 3 | Medium; avoid repeated uninformed solver runs |
| 4 | What fixed or changing-member orbit restrictions preserve dictionary semantics while reducing affine rank/repair? | 5 | 3 | 4 | 2 | High; representation and routing must be co-designed |
| 5 | Can polynomial selectors be maintained/shared/lazily chosen without their current full tuning cost? | 3 | 4 | 3 | 3 | Medium; first locate a discriminating reuse regime |
| 6 | What online allocator invariant preserves finite grouping gains through births and deaths? | 3 | 4 | 3 | 2 | Medium to high; absent a real variable-length component this stays foundational |
| 7 | Complete the already planned Ramsey-signature extension and sharpen the finite universe threshold | 3 | 4 | 1 near term | 2 | Low to medium for existence; high for useful quantitative bounds |

For task 1, mathematical acceptance is an invariant covering every split edge/
certificate transition and overlapping operations, retaining the three-vertex
ghost and five-vertex two-ended examples. A finite-state history checker and a
safe scalar Rust prototype come next. A first slower prototype can still be a
valuable successful construction; native borrowing, TTL, transactions, and
durability are later distinct gates.

For task 2, freeze `G`, raw availability sets, cell costs, and exact query
semantics. Compare independently reconstructed cut decoders with exhaustive
enumeration at small sizes, then export each candidate and every failure
witness. A successful local decoder is not a successful all-query encoding.
Do not use #19's unfinished claim as a premise or edit that researcher's state.

For task 3, start from the saved S4 subsystem or a new safety-game abstraction.
A positive result needs a complete independently checked visible-state family
and every legal request, including repeated residues and lower occupancies.
A negative result needs a proof bound to the exact formula or a human analytic
argument, with no rank-equivariance added silently. Save failed constructions
as structured obstructions, not merely elapsed-time logs.

For task 4, first specify the allowed orbit and its generators. Prove the affine
span or a nonlinear representation bound, then prove operation closure. The
acceptance criterion is a new correct, charged representation with a potential
transfer path, not an immediate engine win. This is the highest-risk route and
should receive bounded exploratory allocations with recoverable counterexamples.

For task 5, keep complete-key misses, duplicate residues, representative changes,
and publication obligations explicit. Separate mathematical cost from scalar
field implementation. Show which expensive tuning event is avoided or shared
without discarding required semantics, then test that precise hypothesis.

For tasks 6 and 7, preserve foundational results even if no current page layout
benefits. A grouping theorem becomes a storage theorem only after an online
cost account; a huge-universe impossibility becomes relevant to word keys only
after a quantitative argument. The absence of an immediate path is a priority
decision, not a proof that the mathematics lacks future value.

## 10. Recovery entry

Start with this document, `RESULT_LEDGER.csv`, and `README.md`. Read the original
proofs by the immutable source SHAs above. Reproduce the small algebra/graph
checks before attempting any new synthesis or performance experiment. The
three new derivations and both tree prototypes are separately preserved; their
receipts do not overwrite the original research. The parent's Issue #21 and
research branch own integration and subsequent Issues.
