# Continuation stage report: evidence, mathematical results and open constructions

Research date: 2026-11-29, Asia/Shanghai. Parent: Issue #19. Branch:
`research/round2-complexity-20261129`. Recovered remote checkpoint:
`1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`.

The reviewed mathematical package is published at C12
`4bd1e1be346cce039443e428b448e7965cb57653`. This report and the consolidated
recovery entry form the following synthesis checkpoint. Issue #19 records its
actual commit identity; no document needs to embed its own future Git hash.

This continuation completed the retained numerical audit and the sparse
five-hint obstruction, then developed constructive mathematical extensions.
The research task remains open. No production source was changed and no
main-branch merge was made. Only this investigation and published external
sources were read; other concurrent candidates were not inspected.

## 1. Scientific status

| Output | Stage and evidence | What remains open |
| --- | --- | --- |
| 228-case numerical audit | Complete independent arithmetic reconstruction of every retained sample and model count | Isolated object-destruction time was never recorded; formal hardware metrics remain unavailable |
| Exact H=6 optimum for k=3,d=1, column weight<=2 | Reviewed reduction plus complete finite certificate, independently replayed by graph traversal and binary rank | Unrestricted five-hint encodings, vector/nonlinear hints and other forbidden systems |
| General bridge criterion | Self-contained proof for every finite forbidden-set system with weight-one/two columns | Representation selection beyond graphic matroids |
| Optimal charged decoding | Exact weighted-cut formula, including adaptive nonlinear decoding lower bound, and polynomial planner for fixed graphic hints | Jointly optimizing stored representation, updates and query plans |
| Decoding beyond graphic columns | Exact parameterized algorithm using at most 2^(t+1) minimum cuts, with t the rows touched by wider columns | Better structural parameters, complete executable planner certificates and representation choice |
| Residual quotient and invariant coordinates | Constructive rank/sufficient-statistic proofs, explicit counterexamples and accounting | Simultaneously sparse update/query factors and cheap basis transitions |
| Vanishing bilinear interaction | Exact subspace criterion, parameterized overlapping-update construction and finite optimality-certificate method | Sparse compatible bases for actual shared-box families and concrete metadata applications |
| Incidence projection obstruction | Self-contained proof for every odd k>=3,d=1, even with all allowed raw reads | Different fitting matrices and general five-hint existence |

These are mathematical and evidence milestones. They are not a general
state-engine speedup or a completed originality review. Established incidence
codes, graphic matroids, minimum cuts, matrix spaces and linear-circuit
connections are explicitly credited. The scoped deductions remain useful
research inputs without claiming those underlying subjects as inventions.

`CONTRACT.md` now separates mathematical discovery, theory, prototype, mature
algorithm and engine integration. Slow first prototypes, finite scope or a
missing immediate application do not reject a direction. The original final
semantic and performance standards still apply when an engine claim is made.

## 2. The original experiment has been independently accounted for

The screen itself remains the one run built from C5
`3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`, with its recorded Rust 1.100.0 /
Edition 2024 provenance. No timing case was rerun. The independent checker
was published at C8 `f369a076f23ef8396a2f23d820f7a4a55403f396` before execution;
its results were published at C9 `9e9218e4aafda32785ddb52b88fa99170d72d7bd`.

| Verification | Complete result |
| --- | ---: |
| Result rows and sample records | 228 each |
| Raw latency samples decoded, hashed and classified | 933,888 |
| Unique reconstructed traces | 36 |
| Unique reconstructed operations | 4,718,592 |
| Operations represented across all retained runs | 29,884,416 |
| Read/write distributions | 456 |
| Nonnull quantile/max values verified | 1,710 |
| Correct null quantile fields for empty classes | 570 |
| Parameter/variant summaries retaining all three repetitions | 76 |

All source identities, sampling positions, read/final digests, operation
counts, hint RMW counts, pending scans and active/sampled flush counts agree.
This establishes consistency of the evidence. A digest is not a collision-free
record of every historical return value, and a recorded time cannot be
retroactively observed again by arithmetic checking.

The cost ledger separates executed support preparation, constructor,
queries, raw updates, hint maintenance, support-index traversal, log work,
final drain, and whole-child observations. GroupParity's constructor consumes
Shape, so its preparation is charged. Every executable invocation also keeps
a common Shape alive; zero required runtime Shape bytes in one row is not
zero process allocation.

**Final maintenance is charged; destruction is not recoverable.** The old
driver timed `drain()` but not `drop(store)` or Shape destruction. Thus the
reported measured subtotals are not complete destruction-inclusive lifecycle
times; `full_lifecycle_ns` is null. Whole-child wall/CPU also includes trace
generation, oracle, warmup, checks and I/O, and cannot isolate teardown.
This gap is preserved explicitly without inventing a number or rerunning the
matrix merely to fill a table.

For k=3,d=1, 95% requested reads, repetition 0, 6,572 writes eventually cause
26,288 hint RMWs in eager, lazy8 and lazy64. The two lazy versions additionally
examine 558,451 and 4,049,259 pending entries. These are facts about the
literal saved representation. A canonical residual can remove event-history
dependence, so they are not a theorem requiring every future method to scan
that history.

Complete summaries, tails, setup/drain examples, capacity definitions and
raw-data links are in [NUMERICAL-VALIDATION.md](NUMERICAL-VALIDATION.md) and
[the compact audit result](evidence/numerical-validation.json). Hardware
cycles/instructions/cache misses remain missing. Physical reservation and
topology were not established; no formal performance result is reported.

## 3. H=5 now has a certificate, not just a solver report

For twenty independent values indexed by the triples of six coordinates,
query S may read raw T only when their intersection has at most one element.
With fixed binary linear hints and column weight at most two, the exact
minimum hint count is six.

The proof translates each nonzero column into an edge on H+1 vertices. A
target is recoverable exactly when its edge is a bridge in its forbidden
subgraph. Four pairwise forbidden anchors must form a four-edge forest on
six vertices. Six forest types and sixteen decoder-cut choices per forest
cover every representation at H=5.

The complete certificate excludes all 96 cases, retaining 9,047 nodes and
2,582 leaves. Both a graph-traversal verifier and a separately written
GF(2)-rank verifier replayed every branch. The latter independently checked
all 1,365 four-edge subsets and found exactly 1,080 forests in the six types.
Source was published at C10 `6e52febc2fc798e75fd3d7aa7ccc5819796b4321`;
results at C11 `8652f7a74b7f9f5b44deab745af2a163c7eb514b`.

Six groups suffice by assigning S the color sum(S) mod 6. Thus allowing a
second hint update does not save a hint **in this finite model**. This is
not a proof against denser columns or all linear encodings. No Lean kernel
was run; the evidence is a reviewed reduction and a fully retained,
independently replayed finite certificate. The old Z3 record remains separate.

The next question has a useful structural form. Any unrestricted five-hint
code would have to be nongraphic. A simultaneous primal/dual normalization
fixes four anchor columns, gives each of twelve middle columns seven choices,
and gives each of four remaining columns 31 choices. This is an equivalent
finite problem, not a search result. See
[NONSPARSE-NORMALIZATION.md](NONSPARSE-NORMALIZATION.md).

## 4. What the counterexamples and constructions now enable

### Exact decoding plans with all reads charged

For a fixed graphic representation, let W select hint rows, delta(W) be its
cut, B_s the forbidden raw labels, a_v hint read weights and b_t allowed raw
read weights. The exact optimum is

    min over delta(W) intersect B_s = {s}, ground not in W:
        sum(v in W) a_v + sum(allowed t in delta(W)) b_t.

Every exact adaptive transcript must contain a linear combination producing
the target; otherwise a kernel perturbation gives an indistinguishable input
with a different answer. This proves a lower bound even for nonlinear query
computation. A cut decoder attains it. Contracting other forbidden edges and
adding unary hint costs yields at most two ordinary minimum-cut calls.

This removes exponential decoder-plan enumeration for a specified class of
representations. It does not claim a new min-cut algorithm, zero maintenance,
or free raw side information. Sparse input parsing, plan construction,
stored address lists and their amortization are counted in
[GRAPHIC-DECODING.md](GRAPHIC-DECODING.md).

This extends beyond the graphic case. Let T contain every row touched by a
column of weight greater than two, and let t=|T|. Enumerating the selected
hint bits on T fixes all exceptional column parities. Each branch checks
forbidden parities, requires a wide target to be odd, and charges allowed
wide raw cells. The remaining forced graphic cut gives the exact optimum
with at most 2^(t+1) cut calls, or 2^t for a wide target. Selected hints are
charged once. The proof again covers exact adaptive nonlinear decoding.

This is a parameterized theoretical algorithm. No planner implementation or
flow certificate has been executed. The parameter is row support in the
given basis, not wide-column count or algebraic rank: one rank-one wide
column may touch all H rows. A basis change can alter the objective and
update supports. These qualifications and three counterexamples are in
[GRAPHIC-EXTENSION.md](GRAPHIC-EXTENSION.md).

### Update effects can be smaller than update histories

For correction answers R a, factor R=L C and retain s=C a. The needed
information has rank(R) field-symbol dimension, regardless of how many
events produced a. A fixed exact quotient needs no periodic restoration of
obsolete original coordinates. A new query row can be answered from s iff
it lies in row(C); otherwise two residuals with the same retained state can
give different answers. This identifies both an opportunity and its exact
information boundary.

Similarly, for shared boxes h(x,y)=M((E x) odot (F0 y)), actual single-factor
changes are K_y u with K_y=M diag(F0 y) E. Their support includes algebraic
cancellation, rather than every syntactic dependency. For updates in im(B),
an invertible coordinate change can restrict all varying coordinates to
rank(K_y B) axes. Sparse query decoding and basis conversion remain separate
costs. See [CONSTRUCTION-TRANSFER.md](CONSTRUCTION-TRANSFER.md).

### Two changing factors need not create interaction work

For summaries h_l=x^T A_l y and update subspaces im(B),im(C), the mixed term
vanishes for all updates exactly when B^T A_l C=0 for every l. For fixed B,
the largest compatible right space is the kernel of stacked B^T A_l.

The paired GF(2) family h1=x1*y1+x2*y2, h2=x1*y2+x2*y1 permits
u=(a,a), v=(b,b). Both mixed terms are ab+ab=0; both old summaries change by
the same gamma. Storing z1=h1, z2=h1+h2 leaves z2 invariant and changes only
z1, while preserving both original queries. General updates retain the full
formula as an exact fallback; membership tests, raw changes, extra query
reads and coherent publication are charged. The construction extends to any
number of independent pairs. It is a parameterized mathematical example,
not a measured engine optimization.

The p-pair construction permits p dimensions of updates in each factor and
retains p invariant summaries. Its total compatible dimension 2p is optimal
for that fixed family: the identity-block summary matrices sum to I_(2p),
giving a concrete matching tensor-rank witness. Thus both the constructive
benefit and this particular boundary have exact evidence.

Compatible dimension is linked exactly to matrix-space shrinkage; supplied
subspace and tensor blow-up rank witnesses can certify an optimum without
trusting a solver. The recent folded-Vandermonde noncommutative-rank work
provides a prospective construction method, whose large matrices, field
requirements and serial work remain explicit. See
[CONSTRUCTION-EXTENSIONS.md](CONSTRUCTION-EXTENSIONS.md).

### A projection failure becomes a parameterized theorem

For odd k>=3,d=1, use the 2k incidence hints of all k-subsets of [2k]. A
query S cannot read itself or its distance-one neighbors. Any exact decoder
forces an induced hint coefficient q with q dot 1_S=1 and
q dot 1_(S-i+j)=0. Subtraction gives q_i+q_j=1 for every i in S,j outside S;
oddness then uniquely forces q=1_S. The k-subset incidence vectors span all
2k coordinates. Therefore preserving every query under a fixed projection P
requires rank(P)>=2k, even if all allowed raw cells may be read and decoding
is nonlinear or adaptive.

This strengthens a failed attempt to project the six-hint example into a
general projection-family obstruction. It leaves other row spaces, nonlinear
stored hints, block representations and the unrestricted five-hint problem
open. The general proof is recorded in
[REVIEW-CONSTRUCTIONS.md, Section 8](REVIEW-CONSTRUCTIONS.md).

## 5. Recent source constructions actually examined

| Source construction | Mechanism examined | Local research consequence |
| --- | --- | --- |
| Alman–Vassilevska Williams, arXiv:2610.06783v1, Sections 2.4 and 4 | Shared encodings and boxes; pruned tensor leaves; fixed-input query theorem | Derivative support, invariant coordinates, mixed-update obligations and sparse-factor questions |
| Kuszmaul–Liang–Zhou, SODA 2026 / arXiv:2510.19175v1, Sections 3–5 | History-independent recursive encoding, spillover and adapters | Canonical residual effect instead of event history; explicit table, translation, rebuilding and temporary-space costs |
| Chatterjee et al., ECCC TR26-100 revision 2, Sections 2 and 5 | Folded Vandermonde / Wronskian construction and matrix-space rank | Search for compatible update subspaces with finite algebraic certificates; no inferred dynamic or CPU guarantee |

The original papers and relevant formal statement definitions were inspected.
External full Lean closures and all manuscript proofs were not rebuilt here.
Local identities and certificate implications are proved independently of
acceptance of the complete recent results. Source versions and inspected
sections are in `sources/transfer-followup.json` and
`sources/transfer-extensions.json`; prior mathematics/complexity audits remain
available without repeating their broad searches.

The six-incidence-hint transformation of the original seven hints is a
credited prior-art calibration: it changes H=7 to 6, hint fanout 4 to 3 and
query value reads 13 to 12. Its six-dimensional rank alone does not exclude
five-hint query recovery. The separately proved unique-decoder argument
above excludes proper projections of this family; it still does not exclude
a different five-hint code. This distinction separates redundant coordinates
from a proved obstacle in a declared representation family.

## 6. Preserved failures and next discriminators

| Observation or counterexample | What it establishes | Productive next question |
| --- | --- | --- |
| Original eager/lazy timings and eventual maintenance counts | Cost of those literal representations under exploratory conditions | Can a sufficient residual state remove event-history scanning? |
| Original solver-reported UNSAT | Historical solver observation only | Superseded for this model by the complete graph certificate; retain the original record |
| Complete H=5/weight<=2 obstruction | No encoding in the stated graphic class | Which nongraphic circuits can support a five-hint code? |
| Independent first-order deltas omit a mixed term | The naive simultaneous-update formula is false | Which update spaces force that mixed term to vanish? |
| Rank-reducing coordinates can make queries dense | Rank alone does not optimize locality | Can structure yield sparse update and observation bases together? |
| Incidence proper projections fail | Unique decoder coefficients need the whole incidence row space | Can a different fitting matrix change the space of recoverable coefficients? |
| New query outside row(C) cannot be recovered from C a | Information missing from that exact residual state | Which query-family transitions permit sufficient retained witnesses or cheap reconstruction? |

No row treats one failed representation as impossibility of its whole
research direction. Some new theorems are negative and still supply useful
structure for generalization.

## 7. Reliable inputs to later synthesis

Carry forward the full finite certificate, general bridge/cut relations,
explicit exact constructions, source/cost ledgers and independent reviews.
Carry forward the unresolved questions as well: nongraphic five-hint codes,
decoder planning beyond graphs, sparse quotient factors, compatible
update/observation bases and the cost of changing them.

A native-value engine application would most plausibly begin with a scalar
metadata obligation and stable payload handles. That is a proposed migration
path, not a demonstrated use case. The science can progress before such an
application is found. Later engineering claims still need native borrowing,
TTL, linearizability, transactions, panic staging and durable recovery, plus
the required resource-isolated experiments.

Three focused follow-up issues are open under the same parent investigation:

- [#22 — Nongraphic five-hint existence](https://github.com/nazozero/nazo-state/issues/22): normalized constructions, structural reductions and complete witnesses/certificates.
- [#23 — Exact charged decoding beyond graphics](https://github.com/nazozero/nazo-state/issues/23): better parameters, complete cut certificates and joint representation/query/update costs.
- [#24 — Sparse residual quotients and compatible bilinear updates](https://github.com/nazozero/nazo-state/issues/24): structured sparse bases, changing query families, basis-transition costs and metadata migration hypotheses.

Their current acceptance criteria are mathematical: a proved construction,
a precisely scoped obstruction, a useful generalization or an independently
checkable certificate. Prototype and final engine evidence have separate
gates. No new search or benchmark is scheduled merely by opening these
issues. All continue the current branch and research-isolation contract.

Independent reviews are in `REVIEW-GRAPHIC.md`, `REVIEW-DECODING.md`,
`REVIEW-CONSTRUCTIONS.md` and `REVIEW-CONSTRUCTION-EXTENSIONS.md`. Their
inspected hashes match the C10/C12 frozen proof drafts. The synthesis
checkpoint changes authoring-time pending labels to completed-review labels;
the mathematical proof text remains unchanged.

`RESUME.md` is the current entry point, `JOURNAL.md` records source/result
checkpoints, and the linked follow-up issues specify the next proof
discriminators. Issue #19 stays open. A session boundary does not complete
the foundational research program.
