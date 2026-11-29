# Independent audit of the mathematical sources and missed transfer interfaces

Date: **2026-11-29 UTC**. Parent research issue: #21. This sub-audit reads
frozen #16/#17/#18/#19 source notes and selected original papers, formal
endpoints, and independently authored assessments. It supplements the other
children's proof/code audits of both research rounds. It has not rebuilt any
large Lean development or independently re-proved every cited deep theorem.
It never treats unfinished #19 as a completed result.

## 1. Finding

The frozen second-round literature work is already substantial. It would be
incorrect to say that the original researchers ignored the 2026 breakthroughs,
mistook every headline for an algorithm, or never considered representation
cost. They explicitly examined fixed request graphs, auxiliary geometric
objects, support versus coefficients, nonlinear/finite-field pitfalls,
construction costs, compiler endpoints, and concurrency boundaries.

The more consequential gap is a missing **common formal interface** between
the domains. A conserved algebraic relation, a finite static decoder, a short
certificate, an online admissible transition, and an efficiently discoverable
move are different mathematical objects. Each original track encountered
parts of that distinction. Combining them yields concrete questions, and in
one fixed-template model yields a proved marked-request recourse corollary.
That contribution is an application of established mathematics; no worldwide
originality claim is made.

The recommended interfaces are developed in
`DYNAMIC_REPRESENTATION_INTERFACES.md`, `MARKED_GRAVER_RECOURSE.md`, and
`CHAIN_PARTITION_PRIOR_ART.md`. They have explicit models, proof obligations,
finite witnesses, and negative controls. They do not require the disputed or
not-yet-reproduced parts of the 2026 submissions to be true.

## 2. Evidence categories must remain distinct

For a formalized claim this audit records separately:

1. The informal mathematical claim and its hypotheses.
2. The actual formal endpoint, quantifier order, model and imported premises.
3. Whether a published verifier checked the endpoint against an independently
   specified statement, rather than only compiling a file.
4. Whether this audit itself reproduced that check.
5. What executable construction and finite cost accounting follow.

A source file containing proof declarations is evidence of an artifact,
not our local successful kernel run. A `#print axioms` line is an instruction,
not an observed axiom report. A challenge file's `sorry` may be a deliberate
target placeholder, so it does not by itself refute its separate solution.
Conversely, a perfectly checked conditional theorem does not supply a missing
numerical witness. The failure log and file hashes are retained in
`SOURCE_PROVENANCE.json`; mutable `main` URLs are identified as file-level
observations rather than complete pinned dependency closures.

## 3. Current status of the high-profile sources

### RH and Dirichlet GRH

The Lean FRO/Mathlib joint statement of November 21 explicitly certifies
both Mathlib's RH statement and the proof, including independent inert-export
checks. Sutherland's separate November 27 record reports complete checks of
the shorter `grh-lean` revision `72fead10`, including comparator and multiple
kernels. The memory-limited readable-edition run was stopped; the same
edition passed on a larger machine. It is inaccurate to call that stop a
mathematical rejection.

Primary records read:
<https://leanprover-community.github.io/blog/posts/riemann-hypothesis/> and
<https://math.mit.edu/~drew/shortgrh/>. This audit additionally read
`grh/src/Main.lean` and the main inequality file at that revision, not the
whole import closure. The scope includes RH and the stated Dirichlet
L-function zero results; it is not a blanket theorem for all automorphic
L-functions. No local formal rebuild was performed.

The inspected reduction compares upper and lower bounds on one
index-corrected covolume and cancels shared main terms. That is a real proof
mechanism worth studying. It does not specify a small integer construction
or fast dictionary. The scales and existential basis selection in the code
cannot be erased when claiming an algorithm.

### ETH, exact counting and GIR

The inspected final Lean source states one fixed primitive machine/program
for each fixed clause-width bound, before quantifying formula size and input.
It includes exact counting, SAT decision, a square-root-log-scale runtime,
and polynomial visited tape space at every prefix. This is materially more
specific than an oracle whose construction depends on the input. However,
reading that endpoint does not replay its imported proof or establish every
sharper bound in the accompanying manuscript.

Noam Mazor and Rafael Pass's independent ECCC TR26-347, published November
27, presents another ETH-refutation argument through a request graph fixed
in advance. The primary landing page was inspected; its complete new proof
was not independently re-proved in this sub-audit:
<https://eccc.weizmann.ac.il/report/2026/347/>.

Frozen #19 already extracts and independently checks a finite XOR retrieval
identity, prices hint construction, reads, updates and lazy maintenance, and
does not claim a general engine. The needed new work is not another headline
summary. It is the decoder-design interface now given by the root's
`complexity/GRAPHIC_DECODER.md`: a fixed column-weight-two hint matrix permits
exact optimal recovery by component contraction and minimum cuts. See the
separate primary-source and proof review in
`GRAPHIC_DECODER_PRIOR_ART.md`. This optimization of a fixed encoding neither
solves the outer encoding search nor certifies #19's pending UNSAT result.

### Arithmetic complexity, tensor geometry and sunflowers

The actual scope file `lean/docs/379.md` separates exact algebraic classes,
finite-dimensional statements, and unformalized quantitative extensions.
Its VP/VNP statement concerns formal polynomial families; it is not the
Boolean P versus NP problem. The integer-multiplication lower statement
uses its explicitly defined **Weak ETH**: no deterministic 3-SAT algorithm
in `2^{O(v^(1-eta))} L^{O(1)}` for any fixed `0<eta<1`. This is a different
assumption from excluding all `2^{o(v)}` algorithms. Even an algorithm
on a scale such as `2^{O(v/sqrt(log v))}` would not by itself contradict that Weak
ETH premise. Neither hypothesis may be substituted mechanically for the other.

The sunflower statement has the quantifier pattern “for each fixed petal
count, some constant,” not a ready small constant or an efficient enumerator
for each storage bucket. The geometry of shared tensor indices does suggest
charging shared summaries once rather than once per use. Frozen #16/#19
already considered this principle. Turning it into a concrete machine-word
representation still requires a proved encoding and actual addressing cost.
This audit read the primary scope file, not every constituent formal theorem:
<https://github.com/openai/math/blob/main/lean/docs/379.md>.
Frozen #19 separately flags a still-unreconciled version/scope difference
between the newer matrix-exponent endpoint and the manuscript's dual and
rectangular statements. This sub-audit does not resolve that dependency
history merely by reading the newer scope file or by recording file blobs.

### Linear programming and local-move diameter

`lean/docs/380.md` distinguishes a fixed **rational** RAM program and
polynomial rational bit-length bounds from a broader informal real-arithmetic
claim. Sparse Farkas support is not a bound on coefficient size or the time
to discover the support. The same source separately states a family with
large constrained-move diameter:
<https://github.com/openai/math/blob/main/lean/docs/380.md>.

The root source notes knew the LP/diameter results. The underdeveloped
transfer is the diameter proof's **recursive construction mechanism**:
repeated crossings, shared clocks, slack substitutions, and disjoint charging
intervals. This audit read the original introduction/framework TeX and the
formal `OAI/Geometry/Hirsch/Main.lean` endpoint, recording exact blob hashes.
It did not build the full formalization. A proposed reduction from storage
must preserve the move set and metric; absent such a reduction, no storage
lower bound follows from the polytope theorem. Small decoder gadgets can
nevertheless test the shared-selector idea independently of that theorem.

### Hodge and BSD

Van Hoften and Sempliner's primary CM-Hodge paper has a concrete reduction:
separate labelled codimension-two pieces, use four auxiliary CM factors,
and obtain a nonzero pairing from a surface construction. The authors supply
a human-written variant proof with disclosed model assistance; they explicitly
do not claim to have audited all details of the original OpenAI argument.
That is substantial independent mathematical engagement, not a line-by-line
endorsement of the original or a proof of general Hodge. Introduction,
reduction and comparison sections were read:
<https://hexagonmath.org/pdf/2610.00259v2>.

Frozen #18 already extracts finite switching and records forbidden-placement
counterexamples. The additional algebraic tool is to ask whether proposed
switches generate the **legal nonnegative fiber**, using Markov/Graver
language, instead of only generating formal differences. The marked-request
corollary below supplies a positive restricted route as well as negative
controls. The withdrawn K3/split-Weil/Kuga–Satake arguments recorded by #18
remain excluded dependencies; a withdrawn proof is not evidence its conjectural
conclusion is false.

For BSD, “full p-power Selmer corank zero or one” must not be shortened to
“arbitrary rank” or just “Mordell–Weil rank zero or one.” Burungale's dated
primary expert discussion describes a proposed tame-deformation argument
still under analysis; its finite truncated rings and limiting operation have
different computational meanings. This audit read that discussion and does
not infer that no later validation exists:
<https://galoisrepresentations.org/2026/10/15/bsd-and-the-p-converse-guest-post-ashay-burungale/>.
The newer CM analytic-rank-one preprint was already identified in #18; this
sub-audit did not complete an independent proof audit of its 92 pages.

### Fluids and Yang–Mills

Clay's September Navier–Stokes announcement concerns the announced solution
under the official formulation; that administrative status is separate from
the exact forced/unforced theorem. The frozen #17 correctly distinguishes
forced Navier–Stokes, whole-space Euler, boundary Euler, and the November
unforced Navier–Stokes submission. The latter repository's actual challenge
retains `PeriodicSimilarityProfileExists`; its release notes identify missing
numerical-certificate/computation material. This audit directly read that
endpoint and repository statement. It cannot promote a conditional formal
framework to an independently reproduced unforced result:
<https://github.com/tristanbuckmaster/navier-stokes> and
<https://www.claymath.org/news/navier-stokes-announcement/>.

The Yang–Mills committee's November 25 statement reports that the initial
target had been too weak and that stronger tests passed. It also releases
remaining material without endorsement. The submission index distinguishes
the October human/group assessment from later AI-generated, human-supervised
analyses with limited human review. Both primary statements were read:
<https://www.kitp.ucsb.edu/sites/default/files/4th-Statement-About-Quantum-YangMills-Theory_Nov-25.pdf>
and <https://github.com/yang-mills-group/submissions/blob/main/README.md>.
An existence construction is not a positive mass-gap theorem. Frozen #17
already examines common witnesses, exact inventory coverage and multiscale
transition budgets. Those methods support careful certificate composition;
they do not imply a new concurrent algorithm without discrete invariants.

## 4. A real 2026 computational lead that remains incompletely audited

Ce Jin's allocator uses equal-sum disjoint bundles and prices bytes moved,
with worst-case expectation under an oblivious sequence. Its original
Section 6 explicitly separates this movement result from CPU construction.
It cites Chen–Mao–Zhang's SODA 2026 Theorem 1.6 for a construction cost of
`O-tilde(n+w^delta)`, worsening logarithmic factors to an exponent depending
on `1/delta`. Primary text inspected:
<https://arxiv.org/html/2602.15417v1>.

The SODA primary publisher record confirms the computational sunflower/
spreadness paper and its distinction between sparse and dense subset sums:
<https://epubs.siam.org/doi/abs/10.1137/1.9781611978971.132?download=true>.
The full PDF fetch failed in this audit. Therefore the exact theorem was
not imported as an independently checked algorithmic premise. Frozen #16
had already flagged this very gap, so it is **unfinished follow-up**, not a
newly discovered omission. It remains a good targeted task: extract a
bounded-size, witness-producing equal-sum construction and measure explicit
search work separately from byte movement. Short finite successes would be
valuable even before asymptotics or engine integration are favorable.

## 5. Results added by this source audit

### A. Marked request and bounded block changes

For fixed local/global integer constraint templates, introduce a single
0-to-1 request marker. Given any feasible post-state in the same coordinate
box, a conformal Graver decomposition has exactly one summand carrying that
unit marker. Applying that summand alone already performs the request.
N-fold bounded-type stabilization bounds its changed blocks independently
of the number of blocks. The complete proof, unchanged-box assumption,
identity limitations, and two negative controls are in
`MARKED_GRAVER_RECOURSE.md`.

This closes a specific logical gap between same-fiber paths and one admitted
update. It does not close efficient move selection, exact arbitrary-key
representation, concurrent publication or persistence. An all-input finite
two-type model was checked for 807 old/request/target cases; small evidence
is subordinate to the general proof, not its replacement. Classical N-fold
and sensitivity/proximity prior art prevent any casual global novelty claim.

### B. Static coverage versus indefinitely usable representations

A three-state witness has every logical state and every logical edge
represented, yet no physical state can handle indefinitely repeated requests.
The greatest fixed-point test exposes the missing adversarial quantifier.
This is established safety-game theory; its useful addition is a precise
acceptance test shared by finite implicit encoders, legal-move generators,
and lifecycle certificates. Exhaustive construction can return either a
closed family or a ranked finite failure trace.

### C. Static dependency width versus online frontier assignment

The ideal-count bound and Dilworth chain partition are established facts.
A four-event width-two, up-growing adversary nevertheless forces a third
irrevocable stream. The original Felsner construction also offers a positive
frontier technique using virtual assignments and antichain matchings.
This links #2/#17 dependency certificates to #3's reassignment/history cost.
It is a research question about online recourse and durable indirection,
not a claim that ordinary vector-clock dimension equals width.

### D. Prior-art gates for the two graph-based discoveries

The encoding child's two/three-probe permutation-orbit analysis and the
root's fixed-G optimal-decoder reduction use classical sparse linear algebra,
graphic structure, and graph cuts. Those ingredients were checked against
original data-structure/circuit and binary-energy papers. The precise new
repository interfaces may still merit originality investigation, but a
bounded negative search cannot establish scientific priority.

## 6. Ranked next research questions from the source side

| Priority | Concrete question | Early scientific acceptance | Later cost that must be exposed |
|---|---|---|---|
| 1 | Which exact implicit layouts have a closed low-recourse representation family? | Complete small-state game; counterstrategy or closed family; proof of one general family | Selector bits, search, moved bytes, observation and crash states |
| 2 | Can fixed-template marked Graver moves preserve exact identity with a small dynamic move index? | Exact reduction or impossibility witness; explicit finite move family | Matrix/template growth, selection probes, index maintenance, publication |
| 3 | What frontier-stream count is possible with bounded online reassignment? | Width-two recourse theorem or exhaustive adversary; durable descriptor model | Stable handles, old certificates, aliases, retention and recovery |
| 4 | Can shared selectors compress recursively composed gadgets without long legal paths? | Proven recurrence and independent shortest-path checks | Decoder information, construction size and legality of intermediate states |
| 5 | Can a constructive equal-sum bundle method separate search cost from movement cost at useful finite sizes? | Original CMZ theorem audit plus exact witness-producing finite prototype | Integer bit lengths, search work, adversary model, borrows and relocation |

This ordering combines ease of falsification and proximity to the actual
cross-track obstacles. It is not a rejection of RH/BSD/Hodge/PDE-inspired
basic work for lacking immediate performance. A candidate deep structure
should move upward when it supplies an explicit finite representation,
invariant, or constructive reduction with fewer unresolved interfaces.

## 7. Recovery

All new artifacts are under `research/cross-track-audit/sources/`. Run the
three standalone mathematical witness scripts; no original benchmark or
active researcher process is required. `SOURCE_PROVENANCE.json` lists
observed URLs, code blob hashes, examined portions and failures.
`NUMERIC_CHECKER_REVIEW.md` is a separate second review of the root's frozen
#19 arithmetic checker; it does not replace this source audit.
