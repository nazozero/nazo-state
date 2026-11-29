# Residual quotients, retrieval codes, and dependency frontiers: physical-cost audit

Date: 2026-11-29 (Asia/Shanghai). Independent subreview for Issue #32.
This review reads immutable source checkpoints, revisits their mathematical
scope, and derives physical-cost discriminators. Historical measurements are
not rerun or relabeled as current hardware evidence. The review preserves
promising restricted constructions while rejecting unsupported transfers of
their bounds between incompatible models.

## 1. Checkpoints and coverage

GitHub Issue bodies and all returned comments for #19, #24, #27 and #29 were
read. The source tree for each checkpoint was enumerated. The proof/prototype
paths below were inspected directly. Synthesis reports and evidence receipts
were used to identify what was actually executed; no claim is made to have
independently replayed every historical experiment or a formal proof kernel.
The companion reviews cover the other primary branches (#2/#3/#16/#17/#25/#26/#28).

| Round / task | Fixed source checkpoint | Directly inspected evidence and purpose |
|---|---|---|
| First, #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` | `research/independent-state-model/HORIZON_LIMIT.md`, `COST_BUDGET.md`, Issue status: exact later-horizon ambiguity, richer-summary counterexample, historical stronger-control failure |
| First, #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | `research/spacetime/model.md`, `factorization.md`, Issue status: independent cuts, shared future lease updates, concurrent upward-repair failure |
| Second, #18 | `ab9326a93272ba72ffbbf5184d9ee17a2ba768be` | `research/number-theory-algebra/RESULTS.md`, `SPARSE_REPAIR.md`, `SLOT_LABEL_SPAN.md`, `ENGINE_COMPARISON_GATE.md`: insertion support, physical bit packing, exact key/native-value comparison boundary |
| Second, #19 | `6a6953abc6a8b16599e3af9fb6bd069d6e64a429` | `research/round2-complexity/FIRST_ROUND.md`, `MODEL.md`, `STAGE-REPORT.md`, `RECOVERY-AUDIT.md`, `NUMERICAL-VALIDATION.md`: inherited claims and explicit accounting corrections |
| Third, #24 continuation | `6a6953abc6a8b16599e3af9fb6bd069d6e64a429` | `research/round2-complexity/issue24/`: future observability, periodic quotient/transitions, active coefficients, multiple periods, two-write rigidity, higher-frame rigidity; `prototype/src/{cyclic,periodic,hodge}.rs`; `evidence/{checks,extensions}.json` |
| Third, #27 | `ca70bb978bfed51b37d5b40d297453f15a1aa377` | `research/sparse-retrieval/REPORT.zh_CN.md`, `BATCH_THEOREM.md`, `algebra/{UNIFORM_THEORY,FOUR_UNAVAILABLE}.md`, corresponding Rust sources, `graph/{WHITNEY_SWITCH,FOUR_ERASURE_REVIEW}.md`, `graph/whitney_switch.rs`, prior-art review and four-unavailable receipt |
| Third, #29 | `286d1a54f1ae5d2bee0e42585e72e1dbc4adb9a0` | `research/dependency-frontier/REPORT.zh_CN.md`, `certificates/{THRESHOLDS,SPARSE_RECOVERY}.md`, `pair_clock.rs`, `frozen_cuts.rs`, `math/PAIR_CLOCK_REVIEW.md`, `sources/{PRIOR_ART,ADAPTIVE_CLOCKS}.md`, `operation-counts.json` |
| Cross-connection, #25 | `35379f847c97405391c0cd38ada2b287a19476a8` | `research/local-residual-publication/theory/{FIXED_GROUP_CELL,LOCAL_SEAL}.md`: independent review of the proposed block-weighted kernel choice, without taking over the publication review |

The #27 current checkpoint is **C4 consolidation**, following executed C3
`a5ccabfc5bf47a3533d309b6cd93ec7a1557d35c`. #24's post-C17 theory documents
are proof-only, not additional executed Rust functionality. The distinction
matters when choosing an experiment source.

Pinned report entry points:

- [#19/#24 stage](https://github.com/nazozero/nazo-state/blob/6a6953abc6a8b16599e3af9fb6bd069d6e64a429/research/round2-complexity/issue24/STAGE-REPORT.md)
- [#27 report](https://github.com/nazozero/nazo-state/blob/ca70bb978bfed51b37d5b40d297453f15a1aa377/research/sparse-retrieval/REPORT.zh_CN.md)
- [#29 report](https://github.com/nazozero/nazo-state/blob/286d1a54f1ae5d2bee0e42585e72e1dbc4adb9a0/research/dependency-frontier/REPORT.zh_CN.md)

## 2. Which results remove physical work, and under what assumptions?

### 2.1 #19: compact residuals remove obsolete history, not automatically traffic

The sufficient-state factorization R=L C can replace an event list by C a when
the full legal future query/update language permits it. This removes explicit
history replay. A residual rank is an information count; its coordinates may
still require many inputs, dense arithmetic, or an expensive changing basis.
For fixed C,D, the precise raw-read condition is

```
row(D) <= row(C) + span{e_i : i is read}.
```

The fixed-raw full-domain proof permits adaptive nonlinear decoding, but it is
not a lower bound for a different physical permutation or promised domain.
The simple parity example has rank deficit one and requires all n raw reads.
This is a useful obstruction to “one missing dimension means one cache miss.”

The historical 228-row screen remains **exploratory**: exclusive physical
resources and PMU access were not established. `RECOVERY-AUDIT.md` finds that
timing ends after `drain`, before isolated destruction and allocator release.
The executable also constructs `Shape` even for cases not needing it as retained
algorithm state. Preserve constructor, executed support preparation, active
work, drain, unknown isolated teardown and whole-process time separately.
Capacity-derived bytes are neither RSS/PSS nor allocation counts. Reusing the
old timings without these distinctions would repeat a known accounting error.

### 2.2 #24 periodic quotient: a real structured fast regime, with a visible exit cost

At fixed d dividing q and fixed background coefficients, the periodic component
has rank d, one-fold-cell update influence and one-fold-cell coefficient access.
The complete representation still owns the high arrays and current defect maps.
For defect support sizes Dx,Dy, its full coefficient query charges:

- one aggregate read;
- Dx+Dy high-array reads;
- Dx+Dy+min(Dx,Dy) support visits;
- at most min(Dx,Dy) balanced-map lookups.

The Rust witness uses `BTreeMap<usize,u64>` for current nonzero defects. That is
an implementation choice, but pointer traversal, node occupancy, allocation,
branching, and indirect array accesses are real costs in the present prototype.
The absence of an event-history factor is genuine. A large current defect set
can still make a query expensive; replacing history length by support size
does not imply uniformly constant work.

`ACTIVE-COEFFICIENTS.md` identifies a more promising mathematical/physical
connection: keep the exact future mixture span P=span(t,W), not only the present
mixed fold. For unrestricted two coefficients, retaining separate folds X,Y
uses 2d symbols; a supplied logical bulk update then changes a coefficient
parameter instead of recomputing d current mixtures. This can remove actual
stores. It is proved, but **not implemented in the C17 Rust witness**.

Its input contract matters. A supplied compact bulk operation and a large
explicit list of unrelated point updates have different parsing/recognition
costs. Changing the background as a representation repair while keeping the
logical raw state unchanged requires compensating defects; it is not the cheap
bulk operation. Dense raw arrays and arbitrary point-update fallbacks stay
charged, preserving semantics.

For a period change d to e, g=gcd(d,e), the exact aggregate migration can need
`v*q*(1-g/e)` raw reads despite only `e-g` missing dimensions. Defect-template
rewrites can be additional. This is a clear way to turn a measured migration
spike into a mathematical question: can a different jointly maintained
aggregate/defect representation avoid the proved traffic of this particular
materialization, while preserving both old and new future observations?

### 2.3 #24 compatible frames: fewer updates can cost more reads and redundancy

The chain identity gives `B^T T_s C=0`, so supplied face/vertex generators
change one potential. That removes explicit updates to every derived edge and
mixed term in the declared compatible orbit. It has real write-reduction
potential. Raw values now decode from several potentials and a background;
translated correlations read the nonzero derivative templates.

The checked `TorusFrame` uses dense potential vectors and five sparse maps.
`add_native_x` iterates the opposite current background to maintain background
correlations; `add_native_y` does the symmetric work. The arbitrary raw-update
fallback is correct but not a constant-work generator update. The generic
prime modulus is a supplied precondition; the prototype checks `P>=2`, not
primality. All performance adapters must instantiate the documented primes.

The one-write information bound counts scalar cells, and the high-dimensional
frame can require substantial gauge redundancy. A minimum-dimensional linear
state and one **physical block** per update require a different criterion.
[Theorem B2](../theory-block-observability.md) supplies it. It turns cache-line
size into an explicit condition on circuit-connected generator spans; it does
not simply replace “word” by “line” in the old counting bound.

### 2.4 #27 sparse retrieval: the location and reason for unavailability are essential

The retained constructions support independent equal-width algebraic raws,
with the queried raw inaccessible and all hints readable. Three/four unavailable
raw guarantees do not protect arbitrary erased cells among `(x,Gx)`: one raw
delta changes that raw and only two hints, so complete-storage distance is at
most three. An ordinary directly accessible state value remains a one-read
control. A synthetic ban on reading it is not an equivalent dictionary win.

The uniform GF(256) family has L=H(H−1), two hint updates per raw delta and no
persistent edge-coefficient table. The four-unavailable product-exponent family
has L=H(H−1)/2 and needs a growing alphabet in the general construction. Its
current `F257` Rust witness supports H=3..9; the recorded finite batch is H=3..6.
These two domains must not be conflated.

Source-level costs in the latter witness include integer square root to recover
endpoints, exponentiation to reconstruct gains, inversion while forming local
potentials, temporary `Vec`s, support generation of order H, and sorting that
support. Actual `Plan::read` borrows the selected data. A low probe count does
not remove plan construction. A precomputed plan is a legitimate separate case
only if its build, storage and invalidation are recorded.

The exact smallest-component theorem is useful beyond evaluating a generic
min-cut: it eliminates generic search for that declared family. Its optimum
still counts scalar probes. Co-located cells change the objective to support
union over physical lines, and the exact counterexample in
[B1/§2](../theory-block-observability.md) reverses the scalar optimum.

Whitney switching reduces a complete target-family worst-probe bound 6 to 4
while changing two hints and orientation metadata. Its current code scans edge
descriptors and charges `|I|+2` hint reads. The proof concerns sequential values
before/after the switch; it supplies neither an atomic concurrent switch nor
a guarantee that the two saved probes avoid cache lines. Retain the result as
a representation-evolution candidate and measure its discovery/preparation work.

Batch vector potentials can strictly improve on the union of separately optimal
scalar supports. For a cycle with a consecutive missing path, the exact k+1
shared reads have a direct O(k) construction. General two-target planning already
contains three-terminal cut in the stated model. That is a reason to search for
new structured online families, not to insert a global optimizer in a hot path.

### 2.5 #29 pair clocks: the strongest immediate non-primary experimental candidate

The pair-clock refinement removes explicit historical color materialization
entirely for its declared API. Insertions read the supplied d parents, append
one two-word stamp, and update constant control. Old stamps never change.
Generated-certificate membership, union and intersection use constant word
operations. This eliminates real old-tail iteration and auxiliary writes,
rather than only reducing encoded bits.

At the recorded N=65,536 long-tail insertion, Dense can create 65,534 auxiliary
color rows, Run creates 2 records, and Pair creates 0. These are structural
counts. They are not a latency ratio, and the stronger Run comparator matters.
Pair's 16-byte stamp was measured for that x86_64 Rust build; alignment and real
line addresses still need collection in a new harness.

The exact scope is up-growing width≤2, immutable old edges, complete supplied
parent handles, stable nonreused IDs, and generated certificates. Arbitrary raw
coordinate pairs can invent dependencies. Numeric equality/order of arbitrary
generated certificates is not semantic ideal equality/inclusion. Wider or
changing posets cannot silently use the same two coordinates.

The current append `Vec` may allocate and copy. A concurrency adapter must also
prove stable storage and publication; immutable stamps alone do not make an
unsafely reallocating array readable. Random parent placement may dominate
through cold accesses despite O(d+1) word operations. These are measurable
representation costs, distinct from the removed tail work.

Complete-prefix control replay is proved. Sparse non-prefix recoverable ideals
are explicitly unresolved. A durable numeric certificate cannot manufacture
missing predecessor effects. Exact TTL, native value lifetime, sync-before-
publication and multiwriter admission are separate obligations.

The two-clock existence is not by itself a new bound: the source audit credits
adaptive covers/online realizers and the known width-two adaptive value two.
The useful contribution to test is the index-free implementation and its exact
historical-certificate contract, not a renamed vector clock.

## 3. Compatibility matrix: transfer the invariant, not the headline

| Proposed connection | What is compatible | What must not be transferred | Required discriminator |
|---|---|---|---|
| #24 residual quotient ↔ #25 local seal | Both expose affine fibers/kernel freedom; choosing among representations may reduce physical support | Less future information does not prove visibility or native lifetime; #25 still needs fixed complete rows, fresh generations, single writer and a common final-cell cover | Verify exact residual `Aq`, final-cell support coverage, all intermediate states, then compare whole-line supports and preparation work |
| #24 quotient ↔ #27 decoding | Both use linear observation spans and exact zero-transcript indistinguishability | #27 requires independent raws and an explicit forbidden-read domain; quotient-only state and retained native raw arrays differ | Apply the full observation matrix and charged physical blocks from B1; keep direct-readable control |
| #24 active coefficients ↔ #5 shared lifetimes | Future update-language invariants justify sharing; present equality alone is insufficient | Independent per-key TTL/updates cannot become one shared parameter without overrides/splits | Supply legal future operations and retain all distinguishable information; charge transitions |
| #27 retrieval ↔ #25 atomic collection | A fixed exact read support may serve as a candidate row after a new proof | An alternative spanning set is not automatically a coherent concurrent snapshot or a complete seal-observing footprint | Reprove visibility for that exact support, generation validation and final-cell discovery |
| #27 independent raws ↔ #26 permutation representation | Both can be evaluated with real address/read traces | Full-product raw lower bounds do not apply to a promised permutation family; a permutation promise does not make arbitrary independent payloads algebraic | State the reachable domain and identity invariant before invoking rank/coding lower bounds |
| #28 integer local moves ↔ finite-field residuals | Constraint preservation and nullspace freedom suggest analogous support optimization | Integer bounds, exact payload identity and reachable moves do not follow from a modular XOR equality; feasible endpoints do not imply atomic intermediate states | Preserve full identity and integer inequalities, construct a legal move, then prove publication separately |
| #29 immutable stamps ↔ #25 sealed data | Stable stamped handles can describe the metadata of a prepared update | Width two is not arbitrary multiwriter concurrency; a causal certificate is not commit/durability proof | Derive the real dependency poset and admission width, stable storage, recovery and stamp/data publication ordering |
| #24 one-cell bounds ↔ physical cache lines | Fixed layout lets one ask exact block-locality questions | One scalar change is not one coherence transfer; many scalar probes may share a line | Use B1 for reads and B2 for canonical updates; inspect addresses, packing, instructions and measured counters |

No pair in this table is a validated complete engine composition. The table
identifies proof obligations that preserve the promise of each mathematical
result while preventing an invalid combination of its assumptions.

## 4. Minimal next experiments that answer mathematical questions

These are executable-specification recommendations for the common harness,
not claims that all were run in this subreview. Root owns the physical resource
admission and the actual experiment matrix.

| Candidate | Smallest semantic experiment | Cost split | Result that changes the theory |
|---|---|---|---|
| #24 periodic defects | Same exact cyclic product, arbitrary raw point updates, fixed d; vary current defect support while holding prior update count independently | Constructor, point/pair update, query, map allocation, high-array line support, teardown | If cost tracks support but sparse pointer work dominates, seek a closed block-sparse current-defect representation; do not infer a new unavoidable logarithm from BTreeMap |
| #24 future coefficients | Implement the proved two-fold subsystem beside current-mixture recomputation with the same compact bulk API | Extra retained bytes, coefficient update, one/two-fold reads, general point fallback, schema migration | Establish whether a larger exact future signature eliminates enough stores to beat its extra reads; investigate joint aggregate/defect bases |
| #27 fixed support | Measure actual plan+read, prepared-plan read, and direct readable raw as separately labeled contracts | Coefficient reconstruction, support allocation/sort, reads, update fanout, invalidation | A line-support reversal motivates a new structured code family optimal for blocks, not a reweighted old scalar optimum |
| #27 cycle batch | Same k missing adjacent raws, compare independent requests and declared shared batch | k outputs, reused observation support, serial XOR dependency, address arithmetic | If the O(k) serial chain limits cycles, seek an exact parallel-prefix factorization and charge extra work/space; the read lower bound need not be the critical path lower bound |
| #29 historical certificates | Dense/Run/Pair same width-two traces, full parents and same queries; long-tail, alternating, random older parents | Insert, membership, join/meet, allocations/Vec growth, retained bytes, teardown | If Run already removes most cost, study the remaining representation advantage honestly; if random-parent traffic dominates, seek a placement theorem while preserving stable IDs |

For any native integration, use full variable-length keys and owned non-Clone
values, preserving exact-key membership and borrowed identity. The scalar
algebra may encode handles/metadata while payloads remain owned elsewhere;
handle routing, generation safety and the additional read are part of the new
representation. XORing arbitrary Rust object bytes is not a legal native-value
encoding. No result here changes that contract.

For TTL, use exact logical deadlines and separately charge clock reads,
renewals, shortening, expiration discovery, cleanup and outstanding borrows.
The inherited #4/#5 proofs already rule out two tempting shortcuts: an old
horizon count cannot certify every later horizon, and a scalar CAS repair can
miss a writer whose lowering update leaves the old conservative value unchanged.
Neither is fixed by calling the scalar a residual or a frontier.

## 5. New bounded evidence and mathematical findings in this subreview

[theory-block-observability.md](../theory-block-observability.md) proves:

1. An exact multirow physical-block observability criterion, including adaptive
   nonlinear decoding, with a compact exhaustive evaluator for small cases.
2. A strict scalar-optimum/line-optimum reversal, preserving the same query.
3. A canonical linear one-block-update direct-sum criterion, and a circuit
   obstruction for the K_(a,b) fold family. It identifies a real escape through
   redundant overlapping block image spaces, without claiming cheap discovery.
4. The precise connection and separation between #25's kernel parameter,
   #24's future quotient, and #27's scalar support optimization.

The script was frozen before the local execution and its exact SHA-256 is in
[block-observability.json](../evidence/block-observability.json). It completed:

- 24,516 row-span versus independent truth-table decisions on all 16 raw states;
- 52 complete adaptive decision-tree optimum comparisons across every physical
  partition of the five declared signals;
- four full GL(2,2)/GL(3,2) transform families, compared with independently
  enumerated direct-sum covers, plus K_(3,4)'s rank and 66 edge-pair witnesses;
- 617,238 direct affine-support/formula comparisons in 205,746 parameter cases,
  including final-seal co-location, fixed writes, mixed lines and zero terms.

The counts describe different domains and are not summed into one inflated
coverage number. The support checker does not replay #25's concurrency proof.
There are no timing or PMU values in this receipt. This subreview reran none of
the earlier timing matrices and changed none of the other researchers' branches.

## 6. Primary sources revisited and originality boundary

In addition to the fixed repository proofs, this review opened these original
sources and inspected the relevant definitions/sections:

- [Natarajan Ramamoorthy and Rashtchian, ITCS 2020](https://drops.dagstuhl.de/storage/00lipics/lipics-vol151-itcs2020/LIPIcs.ITCS.2020.35/LIPIcs.ITCS.2020.35.pdf):
  systematic linear data structures, linear redundancy and the annihilator
  method. The current block theorem is an explicit specialization of this
  reasoning and the already proved #24 general-measurement extension.
- [Mazumdar, Chandar and Wornell, JSAC 2014](https://mazumdar.ucsd.edu/papers/JSAC-final.pdf):
  Definition 1 and Proposition 1 associate update efficiency with generator
  support; the local-repair discussion concerns recovery support. Sparse
  update/retrieval tradeoffs are established prior art.
- [Abubaker, Akbudak and Aykanat, author manuscript 2018](https://www.cs.bilkent.edu.tr/~aykanat/lib/exe/fetch.php?media=tpds-nabil-2018.pdf):
  §§1 and 4 discuss shared spatial/temporal locality and line-based hypergraph
  modeling. The paper's fully associative/static SpMV model does not prove
  dynamic exact state publication or a PMU counter prediction.
- [Felsner, original 1994 technical-report record](https://www.inf.fu-berlin.de/inst/pubs/tr-b-94-21.abstract.html)
  states the classical irrevocable up-growing-chain bound. The #29 source
  audit separately reads the adaptive-cover conversion; this review preserves
  that attribution and does not claim that two adaptive clocks are new.

No paper-name analogy or unverified 2026 breakthrough is used as a premise.
The work here establishes scoped deductions and useful counterexamples.
It does not establish that any formula is globally novel, or that a complete
Nazo-State engine outperforms Valkey, Kevy, or a mature exact-key control.
