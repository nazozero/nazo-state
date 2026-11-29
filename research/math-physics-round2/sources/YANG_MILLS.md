# Yang–Mills and multiscale methods: source and transfer audit

Research cutoff: **2026-11-29, Asia/Shanghai**. This audit used public mathematical sources only. It did not read any other concurrent Nazo-State round-two candidate, issue, branch, or working directory. It is a supporting literature audit, not a proof of an original storage algorithm.

## 1. Evidence status at the cutoff

The complete Clay Yang–Mills existence-and-mass-gap problem remains listed **Unsolved** by Clay. There is substantial new 2026 existence work, including publicly available Lean sources and an expert group's positive initial assessment of one submission. These are different facts. A construction without a positive mass gap does not solve the full prize problem. [S1, S2]

The most consequential freshness correction is that the informal manuscripts **are now public**. Older November explanations saying that no informal manuscript has been released are stale: on November 25 the committee released the remaining materials, explicitly without endorsing the unassessed material. [S3, S4, S5]

| Item | Exact setting and claim inspected | Status and excluded inference |
|---|---|---|
| OpenAI October pure YM construction | Four-dimensional Wilson lattice origin; compact matrix gauge group with nonabelian simple real Lie algebra; fixed-volume ultraviolet convergence followed by extracted infinite-volume subsequences; selected phase reconstructs a relativistic theory | Public Lean source; initial human-authored/group-approved assessment reports successful formal checks. No positive mass gap, unique infinite-volume limit, or unique phase across extractions. [S2, S6] |
| OpenAI November pure YM submission | Existence plus a separate matching endpoint against a submitted perturbative reference, at each finite order | Public source; later analyses explicitly identified as AI-generated drafts under supervision. Not evidence that an infinite perturbation series converges; not proof of a gap. [S7, S8] |
| Alpöge–Sussman submission, received November 15 | Listed by the working group | Working-group assessment still marked work in progress on November 25; no theorem from it was used here. [S8] |
| Chevyrev–Shen, 3D stochastic YM–Higgs | Uniqueness of the mass renormalization yielding gauge-covariant local dynamics on the 3-torus | Published 2026 partial theorem. This is a counterterm uniqueness theorem, not the four-dimensional quantum mass-gap theorem. [S9] |
| Chevyrev–Shen, 2D YM Langevin | Trivial principal bundle on the 2-torus, connected compact structure group; invariant measure and universality of stated discretizations | Published in 2026, with an earlier 2023 preprint. Dimensional and bundle restrictions matter. [S10] |
| Cao–Nissim–Sheffield, lattice area law | Finite lattice tori in dimension at least two, stated gauge groups, strong coupling; volume-uniform rectangular-loop estimate | Original 2025 paper inspected. It does not supply the continuum weak-coupling limit. [S11] |
| Chevyrev–Qu–Shen, 3D abelian Langevin scaling | U(1), weak-coupling scaling, DeTurck gauge, stochastic heat-equation limit | Search located arXiv 2608.27828 and author/abstract metadata; the original full text could not be retrieved in this audit. Treat detailed theorem conditions as **not audited**, and do not use it as a premise. [S12] |

No formal Lean implementation was found for the Chevyrev–Shen or Cao–Nissim–Sheffield papers in the searches performed. This reports search coverage, not a proof that none exists.

## 2. Actual Lean inspection and verification boundary

The inspected October source is fixed at commit:

`3456e5e75cf8d4cd558955a5c7638fba2d68f464`

Repository: <https://github.com/yang-mills-group/OpenAI-YM-20261028>

The toolchain file specifies **Lean 4.32.0**. `lake-manifest.json` pins Mathlib to `81a5d257c8e410db227a6665ed08f64fea08e997` and eight other dependencies. The working group's reproduction document distinguishes the submission toolchain from the Comparator's Lean 4.34.0 toolchain and its 4.32.0 exporter. [S13, S14]

Files read directly through the GitHub connector:

- `Solution.lean`, `ChallengeSpec.lean`, `PublicWilson.lean`.
- `VerifyJoint.lean`, `verification/Usage.lean`, `verification/CompactCheck.lean`, `comparator.json`.
- `lean-toolchain`, `lake-manifest.json`.
- `YM/RG/Block.lean`, `YM/RG/Activities.lean`.
- `YM/Next/STATIONARY/Level/Transition.lean`.
- `YM/Cells/Certificate.lean`, `YM/OPE/Orbits/Kernel.lean`.

This is a bounded source audit, **not a local rebuild of the full formalization**. No claim is made to have read every mathematical dependency or verified the million-line development independently.

### What the endpoint actually quantifies

The inspected challenge chooses one Wilson family for a gauge group, before a requested increasing volume sequence. For each requested sequence it obtains a refined subsequence and a hierarchy satisfying four properties: Wilson convergence, reconstruction, OPE, and a stated nonfree trace test. The convergence definition takes the full mesh limit at suitable fixed volume and only then the selected volume limit. The test functions avoid collision diagonals. `noncomputable section` is explicit. [S6]

The quantifier order and actual witness identity matter: an implementation cannot prove each invariant for a different state and then claim that one state satisfies all of them. Conversely, an existential compactness proof with classical choice does not establish an efficient computable selection procedure or its resource cost. That latter observation is a logical limitation, not criticism of the mathematical existence theorem.

### Axioms and `sorry` audit

`VerifyJoint.lean` traverses endpoint dependencies, permits only `propext`, `Classical.choice`, and `Quot.sound`, rejects project axioms and unsafe/partial project dependencies, compares the public challenge declarations, and replays reachable project declarations against the imported pinned external environment. [S15]

The working group's recorded checks include deliberate reference `sorry` placeholders and negative controls. A textual search finding `sorry` is consequently not by itself evidence that the solution endpoint is admitted. Conversely, successful text search for absence is not a kernel proof. The relevant question is whether the endpoint's reachable proof uses `sorryAx` or an unapproved axiom. [S14]

The group reports a clean October project build, later adapter builds and Comparator runs; some later replay stages reuse the verified October build cache. The recorded mode used the default Lean kernel without an additional external kernel and without Linux/Landrun adversarial-compilation isolation. Those limitations must remain attached to the verification claim. [S16]

The group's November 25 statement says the original public target was initially too weak to identify the constructed theory as Yang–Mills and that stronger independently formulated tests passed. It also says earlier work was inadequately credited. Formal validity, correspondence to the announced mathematical target, and scientific attribution are separate audits. [S3]

## 3. Mathematical mechanisms inspected in source

### 3.1 Fixed dependency footprints

`WilsonRegularity.localSupport` uses a fixed finite stencil per insertion, valid at every lattice spacing and volume. Changing links outside that stencil cannot change the observable. The stencil is not inferred from empirical correlation length. [S6]

**Discrete transfer condition:** for a state function `f`, exhibit an exact dependency set `D(f)` and prove that equality on `D(f)` implies equality of `f`. This is useful for validating a local update path. It does not prove `D(f)` is small, and it does not eliminate dependencies introduced by a transaction, a shared allocator, or a persistence order.

### 3.2 Coarse graining retains normalization and all branches

`YM/RG/Block.lean` constructs a nonnegative, measurable blocking density. It proves tag probabilities sum to one and that the integrated coarse kernel has total mass one, including the branches used for rough configurations. It does not silently discard inconvenient configurations. [S17]

**Discrete transfer condition:** if storage transitions are represented by a compressed/coarse state, every concrete state and update must still have a defined transition, including resize overflow, hash collision, renewed deadlines, and aborts. Exact KV semantics require either lossless reconstruction for all observable queries or a sound certificate for every skipped action. A probability-preserving kernel alone supplies neither.

### 3.3 Exact inventories and complete footprints

`YM/RG/Activities.lean` distinguishes the physical support, the inventory that must be covered, and extra predicates inspecting configurations. Admissible forced activities have disjoint supports and their inventories cover the flagged set exactly. Absolute summability is required rather than comparing an unconstrained formal sum. [S18]

**Discrete transfer condition:** retired versions can be accounted for by disjoint inventories assigned to cleanup owners. Every retire event must be represented exactly once, and an owner may delete a record only after proving that its current generation is the inventoried generation. This gives a useful specification and detects missing/double ownership. The ordinary exactly-once/ownership principle is established prior art; merely calling it a forced-activity inventory is not an algorithmic invention.

### 3.4 Explicit multiscale budgets

`YM/Next/STATIONARY/Level/Transition.lean` contains explicit inequalities that reserve part of the next budget for inherited cost and part for fresh error, with choices ordered before later demands. The inspected `cap_invoice` lemma is elementary real algebra once its quantitative premises are supplied. [S19]

**Discrete transfer condition:** choose an actual resource measure—cache-line transfers, bytes retired, or work units—and prove the budget recurrence for every operation. A name such as energy or dissipation adds no information. Deriving the recurrence from the concrete algorithm is the difficult part. A compactness argument or existence of a sufficiently large scale may provide no acceptable finite machine constant.

### 3.5 Finite-order expansion is not exact storage

`YM/OPE/Orbits/Kernel.lean` keeps one coefficient reader for the common hierarchy and supplies controlled finite-order remainders. Its comments expressly exclude a claim of convergence as the truncation horizon tends to infinity. [S20]

**Transfer rejection:** truncating an expansion is incompatible with arbitrary exact key/value lookup unless the remainder is proved irrelevant to the precise query. Small norm error can still flip a compare-and-swap result, expiry boundary, or transaction predicate. A practical safe use would be selecting an optimization, with exact fallback, rather than replacing the semantic state by an approximation.

## 4. Additional partial results and their limits

### 4.1 3D gauge-covariant counterterm uniqueness

Chevyrev–Shen's original paper works with local-in-time singular stochastic dynamics on `T^3`, potentially up to finite-time blow-up. Its distinguishing argument constructs gauge-equivalent initial states and regularized Wilson-loop observables that detect a wrong counterterm through short-time estimates. It does not assume those short-time diagnostics establish global equilibrium or four-dimensional mass generation. [S9]

The transferable method is **construct a separating observable**, rather than trying to prove two complicated internal representations equal. For storage, a history returning the wrong CAS result, different transaction visibility, or wrong generation deletion separates the proposed implementation from the specification. This is a testing/proof technique, not a new storage representation.

### 4.2 2D dynamics and invariant measures

Chevyrev–Shen combine discrete regularity structures, gauge fixing, and invariant-measure arguments. The original paper explains why naive approximations breaking an exact symmetry are inadequate and proves universality for classes satisfying stated action assumptions. It is specifically a two-dimensional trivial-bundle result. [S10]

The useful lesson is to preserve the decisive invariant in every finite approximation. It does not justify benchmark equivalence from matching steady-state distributions: two storage engines may have the same marginal values yet return different histories or durability guarantees.

### 4.3 Strong-coupling lattice area law

Cao–Nissim–Sheffield prove a rectangular-loop area estimate with constants independent of lattice volume. A sufficient regime for their `U(N)` and `SU(N)` result is `d >= 2`, `N >= 2`, and `0 <= beta < 1/(8(d-1))`, with loop sides at most half the torus side. Their dynamical route uses boundary-conditioned slab models and a Bakry–Émery condition. This is a fixed lattice strong-coupling result, not the four-dimensional continuum limit. [S11]

**Transfer rejection:** a probabilistic contraction statement cannot be applied to arbitrary adversarial storage schedules. One must first derive the transition kernel, noise/workload model, influence constants and required boundary uniformity. A scheduler or hot key can violate these assumptions. Even a proven mixing bound does not bound an individual operation's worst-case waiting time.

## 5. Discrete candidate lemmas and falsification cases

The following are this audit's derivations. They are elementary, independently checkable research tools and **are not claimed as original algorithms**.

### L1. Exact coarse-state obstruction

Let `q : S -> C` be a state compression, and let `read_k : S -> V` be an exact query. If there exist states `s != t` with `q(s)=q(t)` but `read_k(s) != read_k(t)`, no function of `q(s)` alone implements that query exactly.

Proof: a deterministic query receiving the same compressed state must return the same answer in both cases, contradicting one required answer. Randomness cannot repair zero-error equality without extra information. Example: records `{a:1,b:0}` and `{a:0,b:1}` have the same count and sum but different `read_a`. Therefore coarse counts, mean field, smooth density, or conserved total cannot replace exact identities. Retaining residual data may fix correctness but restores the missing information and must be costed.

### L2. One-sided deadline certificates

For a finite partition tree, write `R(v)` for pending records below node `v`, with exact deadline `d(r)`. Maintain `L(v) <= min { d(r): r in R(v) }`, where the empty minimum is infinity. If `L(v)>now`, skipping `v` cannot miss an already due record.

Proof: for all `r` below `v`, `d(r)>=L(v)>now`. A deadline increase preserves the old lower bound. A decrease preserves it only when the new deadline remains above the certificate, otherwise the relevant ancestors must first be lowered or the publication protocol must exclude concurrent skipping. These are different update directions, so charging every renewal the same propagation cost may be avoidable.

**Counterexample:** parent certificate is 100; time is 50; an operation publishes a child deadline of 40 and lowers the parent only later. A collector between these actions sees 100 and skips due work. Per-field atomicity does not repair this history. Locking the common domain is sufficient but costs coordination; an alternative protocol needs a linearization proof. If logical reads already check exact deadlines, delayed physical cleanup may remain semantically permissible, but a claimed prompt-reclamation guarantee would still fail.

**Complexity boundary:** the invariant proves safe skipping, not output-sensitive cleanup. Repeated stale certificates can cause repeated scans; a bound must charge every stale visit to a certificate invalidation that is consumed, or bound it independently. Searching predecessors—lazy heaps, augmented search trees and kinetic certificates—is mandatory before claiming novelty.

### L3. Local checks do not imply serializability

Consider transactions `T1` reading `x` before writing `y`, `T2` reading `y` before writing `z`, and `T3` reading `z` before writing `x`. A schedule in which all three reads observe the initial state can satisfy pairwise local record invariants while its dependency graph has the cycle `T1 -> T2 -> T3 -> T1`.

A global claim therefore requires a theorem about complete dependency cycles or a protocol that excludes them by construction. Recasting edges as transport or cycles as holonomy does not make checking the obstruction free. A tree of local certificates alone omits non-tree conflict edges unless those edges are explicitly summarized and updated.

### L4. Work conservation and tail-delay limitation

In a discrete service model, backlog satisfies `B(t+1) >= max(0, B(t)+A(t)-S(t))`, where `A` is required arriving work and `S` is completed work. If, over a horizon `T`, arrivals exceed initial free capacity plus completed work by `D`, at least `D` units remain pending. Migration, retries, reclamation and durability barriers also consume service; moving them out of the foreground does not erase them.

Consequently no multiscale stability argument proves bounded delays under arbitrary offered load. If a hot key requires a serial semantic order, spatial partitioning does not create independent service capacity for that order. To claim an improvement one must reduce required work, increase physically available service, or exploit an explicitly weaker/commutative operation contract. Queueing assumptions and finite-hardware counters should be recorded alongside any probabilistic tail bound.

### Most useful experimental directions

1. Validate exact dependency footprints and generation inventories in a small discrete model before optimizing them.
2. Test L2 with deadline extensions, shortening, mass expiry, delete/reinsert, and a paused collector. Measure updates and stale scans separately; compare lazy and eager certificates under adversarial sequences.
3. For resize/reclamation budgeting, retain a literal nonnegative work ledger. Test burst inputs at and above service capacity instead of only average-rate stationary workloads.
4. Demand one common execution witness for lookup, expiry, transactions and persistence. Separate witnesses can conceal inconsistent publication orders.

No storage speedup follows from the physics sources alone. L2 is concrete enough for a falsifiable prototype, while L1, L3 and L4 rule out attractive but invalid shortcuts.

## 6. Source ledger

URLs were opened or source files retrieved on 2026-11-29 unless explicitly marked metadata-only. The source summaries above are intentionally bounded; full proof reading is not claimed for long documents.

- **S1 — Clay Mathematics Institute, Yang–Mills & the Mass Gap.** Official problem status and target. <https://www.claymath.org/millennium/yang-mills-the-maths-gap/>; original Jaffe–Witten specification linked there.
- **S2 — Yang–Mills group, Validation of the OpenAI Yang–Mills construction, 2026-11-10, 35 pages.** Initial assessment, PDF first pages and verification scope inspected. Canonical <https://github.com/yang-mills-group/YM/blob/319ecd5274241200b27bb5b143a59133fd670ea6/docs/assessment-1.pdf>; readable mirror <https://alexisdpc.github.io/yang-mills/references/assessment-1-2026-11-10.pdf>. Group's published SHA-256: `8e658c00900bf723cbe90436eb1f78fca4f287e008a85c21fdceaf59e61db219` (not independently rehashed here).
- **S3 — Douglas, Gross, Jaffe, Klebanov, Nekrasov, Fourth Statement, 2026-11-25.** Two-page original institutional statement, read in full. <https://www.kitp.ucsb.edu/sites/default/files/4th-Statement-About-Quantum-YangMills-Theory_Nov-25.pdf>.
- **S4 — Original October informal manuscript.** Repository provenance inspected; 1,149-page PDF itself not retrieved by this audit's web fetch. <https://github.com/yang-mills-group/OpenAI-informal-20261027>.
- **S5 — November informal manuscript.** Repository provenance inspected; 1,147-page PDF itself not retrieved. <https://github.com/yang-mills-group/OpenAI-informal-20261115>. Published SHA-256 `1b010c933d7fa42ac693b6f3fba27ff1a7b9e32564d811ba5f66e10c814fac24` (not independently rehashed).
- **S6 — October formal specification.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/ChallengeSpec.lean>; <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/PublicWilson.lean>; <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/Solution.lean>.
- **S7 — November formal submission.** README inspected, not full dependency closure. <https://github.com/yang-mills-group/OpenAI-YM-20261104>.
- **S8 — Working-group status and assessment scope at pinned 2026-11-25 revision.** <https://github.com/yang-mills-group/YM/blob/319ecd5274241200b27bb5b143a59133fd670ea6/README.md>; <https://github.com/yang-mills-group/YM/blob/319ecd5274241200b27bb5b143a59133fd670ea6/docs/assessments/README.md>.
- **S9 — Ilya Chevyrev, Hao Shen, Uniqueness of Gauge Covariant Renormalisation of Stochastic 3D Yang–Mills–Higgs.** arXiv v2 January 21, 2026; ARMA 250, 11 (2026). Original PDF introduction, theorem discussion and proof plan inspected: <https://arxiv.org/pdf/2503.03060>; DOI <https://doi.org/10.1007/s00205-025-02163-3>.
- **S10 — Ilya Chevyrev, Hao Shen, Invariant Measure and Universality of the 2D Yang–Mills Langevin Dynamic.** arXiv 2302.12160v3 April 6, 2026; CPAM publication March 26, 2026. Original PDF introduction/methodology and scope inspected: <https://arxiv.org/pdf/2302.12160>; <https://doi.org/10.1002/cpa.70043>.
- **S11 — Sky Cao, Ron Nissim, Scott Sheffield, Dynamical approach to area law for lattice Yang–Mills.** arXiv 2509.04688v2, September 28, 2025; original PDF statement and argument structure inspected: <https://arxiv.org/pdf/2509.04688>. Definition 1.4 / Theorem 1.6 specify thresholds and finite-volume scope.
- **S12 — Ilya Chevyrev, Yahui Qu, Hao Shen, Scaling limit of the 3D abelian Yang–Mills Langevin dynamics.** arXiv 2608.27828v2, September 17, 2026. <https://arxiv.org/abs/2608.27828>. **Metadata/abstract discovery only; primary text fetch unavailable; excluded as a proved premise in this report.**
- **S13 — Pinned Lean dependency manifest.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/lake-manifest.json>; sibling `lean-toolchain`.
- **S14 — Group reproduction instructions and check scope.** <https://github.com/yang-mills-group/YM/blob/319ecd5274241200b27bb5b143a59133fd670ea6/submissions/openai-20261028/docs/rerun.md>; sibling `checks.md`.
- **S15 — Original endpoint audit code.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/VerifyJoint.lean>.
- **S16 — Group verification evidence index.** <https://github.com/yang-mills-group/YM/blob/319ecd5274241200b27bb5b143a59133fd670ea6/submissions/openai-20261028/evidence/README.md>.
- **S17 — Normalized blocking kernel.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/YM/RG/Block.lean>.
- **S18 — Activities and exact inventory coverage.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/YM/RG/Activities.lean>.
- **S19 — Transition budget.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/YM/Next/STATIONARY/Level/Transition.lean>.
- **S20 — Finite-horizon OPE scope.** <https://github.com/yang-mills-group/OpenAI-YM-20261028/blob/3456e5e75cf8d4cd558955a5c7638fba2d68f464/YM/OPE/Orbits/Kernel.lean>.
- **S21 — Armstrong/Gubinelli/Hairer informalization project.** Useful source-linked reading map and provenance discussion; AI-drafted portions and limitations are explicitly stated. <https://mgubi.org/yang-mills-informalization/index.html>; <https://mgubi.org/yang-mills-informalization/provenance.html>. Used to locate primary Lean files, not as a substitute for verifying their statements. November 17 status does not supersede the November 25 release.

## 7. Recovery notes and unfinished audit work

1. If redoing full formal verification, use exact pinned repositories and the group's integrity runner; do not update Lean/Mathlib silently. The group reports approximately three hours and about 52 GiB for one completed historical source/dependency tree. This is an estimate from its machine, not a promise for the research hardware. [S14]
2. Retrieve and inspect the primary November manuscript and the November matching statement before claiming its detailed mathematics has been audited. The public existence of a PDF is already verified; its full contents are not audited here.
3. Retrieve the primary text of arXiv 2608.27828 before using its detailed convergence assumptions.
4. For any storage prototype suggested by L2, run a separate prior-art search and prove concurrent publication, generation reuse, cleanup completeness and work bounds. This report does not establish novelty or performance.

