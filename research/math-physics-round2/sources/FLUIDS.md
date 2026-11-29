# Fluid mathematics source audit for Nazo-State round 2

Audit date: 2026-11-29, Asia/Shanghai. Scope: fluid mathematics, formal proof evidence, and possible discrete-method transfers. This is an internal literature subtask of the independent mathematical-physics investigation. No other contemporaneous Nazo-State research candidate, branch, or issue was read. Nothing below asserts that a PDE theorem itself implies a faster storage algorithm.

## Evidence policy

Five different questions are recorded separately: what the paper claims; what the actual formal endpoint states; whether the source has admitted propositions; whether this session rebuilt it; and whether independent mathematical review establishes correspondence and acceptance. A checked conditional implication is not evidence that its premise has an actual witness. An unexecuted `#print axioms` command is not an observed axiom report. A small floating-point residual is not a certified existence proof. A bibliography entry labelled “preprint” is kept at that status.

This session read original statements and selected argument sections, inspected actual Lean endpoints and definitions, compared a reported paper/code discrepancy against both sources, and performed the source scans below. It did **not** re-prove the fluid theorems or run Lean builds. `command -v lean lake elan` found no installed executable on PATH. The mathematical results are therefore not dependencies of Nazo-State correctness; only proof techniques may be explored, with new discrete proofs required.

## 1. Current results and their precise scope

### F1. OpenAI: forced Navier–Stokes breakdown, September 2026

- Original paper: [Finite time blowup for Navier–Stokes](https://cdn.openai.com/pdf/32d9f210-8b73-45e0-91bc-82a30aef8a9a/navier-stokes.pdf), OpenAI, 2026-09-08, 166 pages.
- Claim inspected in Theorem 1.1: every positive viscosity; zero initial velocity on R³; smooth force compactly supported in space and time; velocity and pressure supported in a fixed compact set before time 1; uniformly bounded kinetic energy; unbounded velocity as time approaches 1. The claimed consequence is no global smooth bounded-energy solution for the same data/force. The periodic consequence is Corollary 10.6.
- This addresses forced alternatives C/D of Fefferman's formulation. It does not establish unforced Navier–Stokes blowup merely by removing the force.
- Methods read in the outline: a collapsing background, oscillatory momentum-flux corrections, cancellation of residual stress, compact mean corrections, and control across infinitely many scales. Finite residual control and support compatibility do substantive work; “energy transfer” alone is not the proof.
- Status here: published claim with public Lean source and independent correspondence criticism; not independently rebuilt in this session and not represented as an awarded Millennium solution.

### F2. OpenAI: unforced whole-space Euler breakdown, September 2026

- Original paper: [Finite time blowup for the Euler equation](https://cdn.openai.com/pdf/315b36cd-ec98-4023-8342-93345194ece1/euler.pdf), OpenAI, 2026-09-08, 57 pages.
- Theorem 1.1 claims a smooth compactly supported divergence-free initial velocity on R³, with a positive finite maximal smooth lifespan. The velocity gradient becomes unbounded and the time integral of the vorticity supremum diverges. The viscosity and external force are both absent.
- The proof outline constructs parent/child smooth Euler flows on nested time intervals using localized oscillations and correction fields. Successive amplification is accompanied by frequency selection, interaction bounds, and a limit construction.
- The actual endpoint inspected is `Euler.exists_compact_smooth_euler_singularity`; it includes compact support, nonzero data, `0 < Tstar ≤ 1`, Sobolev solution conditions, bounded energy, a maximal-lifespan equivalence, infinite C¹ limsup and divergent vorticity integral. This is a stronger and more explicit endpoint than merely “no global solution.”
- Status: source inspected, formal build not reproduced here. Do not conflate with boundary Euler results or periodic Euler results.

### F3. Alpöge–Buckmaster–Coiculescu: periodic unforced Euler, November 2026

- Original: [arXiv:2611.26772v1](https://arxiv.org/abs/2611.26772v1), Levent Alpöge, Tristan Buckmaster, Matei P. Coiculescu; submitted 2026-11-19, 55 pages. [HTML](https://arxiv.org/html/2611.26772v1).
- Theorem 1.1 claims smooth odd divergence-free initial data on T³ with finite-time breakdown. Velocity stays bounded; vorticity at the origin tends to infinity; velocity and its time derivative have smooth spatial limits on compact sets away from the origin. This is periodic geometry, not compactly supported data on R³.
- The actual construction uses localized Craik–Criminale waves, corrections of means and divergence, and quantitative control of interactions between scales. Exact cancellation of the individual wave's self-interaction does not cancel cross-interactions with other waves.
- Source: [EulerBlowupPublic](https://github.com/mcoiculescu/EulerBlowupPublic). The authors' formalization README explicitly says its two developments are not human-reviewed. A correspondence ledger maps 42 proof nodes. The periodic Beale–Kato–Majda criterion is not formalized; its relevant conclusion follows through another curl-lower-bound argument. Those exceptions matter when comparing proof texts.

### F4. Alpöge–Buckmaster: unforced Navier–Stokes, November 2026

- Original paper and source: [tristanbuckmaster/navier-stokes](https://github.com/tristanbuckmaster/navier-stokes), Levent Alpöge and Tristan Buckmaster, version 2026-11-20, 79 pages.
- PDF was downloaded and read locally after the web renderer failed; SHA-256 `4a01929b2f8a595637bbbe1dfef9724e5de768d31283d62415ce045e2ed69901`.
- The paper claims smooth compact data on R³ and smooth periodic data on T³ whose unforced solutions blow up. Theorem 1.1 is **conditional on a nonzero smooth backward discretely self-similar profile**, possibly with a linear isometry. Theorem 7.1 obtains a profile from a certificate; Corollary 7.2 remains conditional on that certificate. The claimed blowup rate is `(T-t)^(-1/4)` in homogeneous H¹.
- The actual `lean/Solution.lean` endpoints retain `PeriodicSimilarityProfileExists`, `CertificateHypothesis`, or `CellSystemCondition` as hypotheses. The repository supplies no concrete certificate data or interval verification computation. The paper promises certificate hash `3f7a335b84b6c7631742cacc5343dfcd11cf72f5221ff79b2b9268790b4b22c5`.
- Release notes say the patched 2026-11-20 Lean package was not rebuilt. Classify as a conditional formal framework plus an unverified numerical-witness claim at this audit, not an independently reproduced unforced solution.

### F5. Chen–Hou: smooth Euler with boundary and rigorous numerics

- [Part I, arXiv:2210.07191v4](https://arxiv.org/abs/2210.07191v4), Jiajie Chen and Thomas Y. Hou, revised 2026-08-16. [Part II, arXiv:2305.05660v3](https://arxiv.org/abs/2305.05660v3), same revision date. The numerical part appeared in *Multiscale Modeling & Simulation* 23(1), 25–130 (2025), [DOI 10.1137/23M1580395](https://doi.org/10.1137/23M1580395).
- Scope: smooth finite-energy data for 2D Boussinesq and axisymmetric 3D Euler in a domain with boundary; the cylindrical wall and symmetry are part of the statement. It does not prove the corresponding boundary-free case.
- Method: dynamically rescale near a candidate profile; combine weighted supremum and Hölder estimates; isolate a finite-rank correction to a leading operator; certify inequalities controlling the residual and nonlinear stability. Part I's 2026 revision adds explanations of local coercivity and analytic low-rank corrections.
- Additional original summary: [Chen–Hou, PNAS 2025](https://doi.org/10.1073/pnas.2500940122), which names independent referees. It supports treating this restricted result as published computer-assisted mathematics, while not confusing numerical assistance with a Lean kernel proof.

### F6. Hou–Wang–Yang: unforced weak nonuniqueness

- [arXiv:2509.25116v3](https://arxiv.org/abs/2509.25116v3), Thomas Y. Hou, Yixuan Wang, Changhe Yang; revised 2026-11-20. [Full text](https://arxiv.org/html/2509.25116v3).
- Theorem 1 concerns infinitely many suitable Leray–Hopf solutions on R³×[0,1] sharing compactly supported initial velocity smooth away from the origin and in every L^q for q<3. Solutions are smooth for positive times. The initial data are not everywhere smooth; this is not a proof of smooth-data blowup.
- The method certifies a forward self-similar profile and unstable eigenpair by splitting the linearized operator into coercive and compact terms, then approximating the compact component by finite rank with an explicit error bound.
- Public code: [HouGroup2026/3d-navier-stokes-nonuniqueness](https://github.com/HouGroup2026/3d-navier-stokes-nonuniqueness), commit `1e20aa460d161a20ac11737ef6b5bc03ccf3801f`. Actual `src/NS_Numerics.jl` selects `Interval{Float64}`; the `Float64` alternative is commented out. README pins Julia 1.12.6 and interval/Arb dependencies, with seven verification stages. This is Julia interval arithmetic, not Lean. Full reproduction was not run.

### F7. Wang et al.: numerical discovery of unstable singularities

- [Discovery of Unstable Singularities, arXiv:2509.14185v1](https://arxiv.org/abs/2509.14185v1), Yongji Wang et al., 2025-09-17. [Full text](https://arxiv.org/html/2509.14185v1).
- The paper discovers numerical candidate families for model fluid equations, including IPM and Euler with boundary, through specialized neural representations and high-precision Gauss–Newton refinement.
- Near machine precision is evidence of a high-quality candidate, not a rigorous existence theorem. The paper positions certification as a subsequent step. It supplies no justification for treating these examples as Navier–Stokes solutions or as a theorem about boundary-free Euler.
- Potentially useful workflow: separate discovery from certification, and test unstable cases deliberately. It does not supply a state-storage algorithm or an unconditional computational speedup.

## 2. Independent assessment and one reproduced correspondence discrepancy

### Official status

[Clay Mathematics Institute, Navier–Stokes announcement](https://www.claymath.org/news/navier-stokes-announcement/), 2026-09-11, acknowledges the announcement and describes the evaluation process as deliberately unhurried. That is distinct from a prize award or a completed mathematical audit. The [official problem page](https://www.claymath.org/millennium/navier-stokes-equation/) and its Fefferman statement remain the reference for which alternative is being claimed.

### Independent mathematical criticism

[Bastounis, Circelli and Hansen, arXiv:2610.08144v1](https://arxiv.org/abs/2610.08144v1), 2026-10-06, compares the OpenAI natural-language arguments to Lean. Its explicit scope is correspondence: it does not establish that the final formal statement is false. The audit should not turn this criticism into a retraction that the authors did not make.

One discrepancy was independently checked in this session:

1. The typeset OpenAI NS PDF, page 95 (zero-based page 94), equation (8.19), uses input derivatives through order m+4 to bound output order m. The actual page image was inspected to avoid an extraction error.
2. At pinned commit `f9e8bc5b38b6e212696e8a30e3e91517af887bbd`, actual source `NavierStokes/SmoothFamilyTorusInverse.lean`, theorem `norm_derivativeWord_inverse_le`, assumes jets through `w.length + 5`.
3. This confirms that these intermediate estimates are not identical. The additional hypothesis weakens this particular formal estimate. It does not, by itself, refute either endpoint theorem, nor prove that all possible alternative arguments fail.

### Expert reading of the November manuscripts

[Terence Tao, 2026-11-20](https://terrytao.wordpress.com/2026/11/20/unforced-euler-singularity-unforced-navier-stokes-singularity-and-the-generalized-riemann-hypothesis/) distinguishes how far the announced results have been mathematically digested. His discussion identifies a clear numerical-profile/perturbative strategy for NS while calling for a more professional written proof. The [2026-11-23 Euler exposition](https://terrytao.wordpress.com/2026/11/23/finite-time-singularity-formation-for-the-three-dimensional-euler-equations/) is explicitly a guest post by coauthor Coiculescu; it must not be described as an independent referee report by Tao.

## 3. Source-level formalization audit

| Project | Pinned commit / toolchain | What was actually inspected | Execution status |
|---|---|---|---|
| OpenAI NS/Euler | `f9e8bc5b38b6e212696e8a30e3e91517af887bbd`; Lean `v4.34.0-rc2`; Mathlib `85e3a25e006c35636f0e53b0e9296caca2685bc0` | `formalization.yaml`, lockfile, `Euler/Solution.lean`, `NavierStokes/ComparatorSolution.lean`, Comparator instructions, the inverse-estimate discrepancy | Source scan only; no local Lean/Comparator execution |
| Alpöge–Buckmaster NS | `ad53419de079eb8f95f60313473374624a348546`; Lean `v4.33.1` | Root/Lean README, `Challenge.lean`, `Solution.lean`, paper Theorems 1.1/7.1 and certificate discussion | No local build; authors disclose unreconstructed patched build and absent numerical certificate |
| Alpöge–Buckmaster–Coiculescu Euler | `fd3a1588967810b9abe42a1dcf46ee662d6434e2`; Lean `v4.34.0-rc2`; same Mathlib revision as OpenAI | Formalization README, actual periodic PDE definitions, maximality and blowup predicates in `TorusEuler/Statement.lean`; `MainTheorem.lean`; generated proof spine | Source scan only; authors' reported checks not independently rerun |

Both fetched proof-source repositories were scanned from the commits above, excluding statement-only challenge directories and draft archives. OpenAI's `Euler/` and `NavierStokes/` contain 2,655 Lean files / 640,857 lines. Lexical search for `sorry`, `admit`, `sorryAx`, or a leading `axiom` declaration found no matches. EulerBlowupPublic's `formalization/lean/TorusEuler/` contains 729 Lean files / 181,115 lines; its three matches are the English word “admit” inside comments, not proof holes. These are **lexical observations**, not a transitive kernel audit. Imported libraries, metaprogram behavior, and actual emitted proof terms require the pinned build and independent checker.

The OpenAI metadata reports only `propext`, `Classical.choice`, and `Quot.sound` for its main endpoints and labels alignment review `self-assessed`. This audit does not silently upgrade that report into a local observation. The NS challenge files deliberately use `sorry` for reference statements; this does not invalidate separate solutions, and deleting or counting those placeholders would not constitute a meaningful proof audit.

The source-scan manifest is available as the sibling file `fluids-source-scan.json`. Full original public-source checkouts and the downloaded PDF are temporary audit inputs; commit immutable URLs, hashes and the audit, not hundreds of thousands of copied source lines.

## 4. Transfer analysis: discrete statements needed before implementation

The following are our deductions about transferability, not conclusions asserted by the fluid papers. They use elementary discrete reasoning and do not assume any disputed PDE result.

### 4.1 Replace small analytic residuals with exact conservative certificates

In an exact store, a returned wrong value is not acceptable merely because an error norm is small. A usable translation is a state relation: an approximate maintenance summary must over-approximate the set of possible live obligations, while authoritative reads recheck exact key, generation, deadline and visibility. It may induce extra maintenance work, but never a false negative that permits a missed required action or a premature reclamation.

For a block of deadline-bearing records, a scalar lower bound L satisfying `L ≤ min(current live deadlines)` certifies that no record in the block is expired when `now < L`. Extending deadlines preserves the old bound without changing it. Shortening a deadline requires decreasing L or marking the summary dirty before publication. Deletion preserves the bound. Insertion requires the same downward adjustment. This simple order argument is exact; it does not require fluid dynamics. Concurrent publication still needs an ownership/ordering proof, and discovering this standard monotonicity is not an originality claim.

Counterexample: if a deadline is shortened from 100 to 5 while the advertised lower bound remains 100, a collector at time 10 may skip an expired record. Checking exact deadlines on reads protects lookup semantics but does not restore a promised reclamation bound. Both obligations must be stated separately.

### 4.2 Prove that local corrections compose, including cross-terms

Two safe local mechanisms do not automatically form one safe global mechanism. Suppose transaction A reads x and writes y while B reads y and writes x. Each local shard may be serializable while the combined history forms a cycle. Conservation of counts, an averaged load bound, or a stable local transition cannot rule this out. A transfer must define a dependency graph and prove that the chosen commit rule excludes the relevant cycles, or identify a valid global linearization/snapshot construction.

The exact-cancellation lesson from the waves is useful only in this limited sense: state precisely which self-interactions vanish, then bound or eliminate every remaining cross-interaction. Noncommuting state transitions cannot be silently treated as additive waves.

### 4.3 A finite exception space needs an independently bounded size

A leading local mechanism plus an exception mechanism is a plausible proof organization. For a discrete store it is useful only if the exception set, maintenance charge, or conflict boundary is bounded in terms of actual operations. An arbitrary workload can make every key hot or every transaction span every partition. Calling that set “finite rank” does not make it small: all finite machines have finite state.

One possible certificate is an explicit potential Φ≥0. If each foreground update increases Φ by at most a and each repair decreases Φ by at least b>0, without hidden increases elsewhere, at most `(Φ_initial + a U)/b` repairs can be charged to U updates. This is conventional potential-method reasoning, not a new theorem. A candidate innovation would need a new representation whose actual byte writes or coherence traffic admit a stronger bound.

### 4.4 Why energy bounds do not imply tail-latency bounds

An aggregate invariant permits concentration. In a sequence of n requests, n−1 requests may cost 1 and one may cost n; amortized cost stays below 2 while the maximum grows with n. In a sharded store the total number of updates or expired objects likewise says little about one hotspot. A throughput claim needs the distribution of conflict and migration work; a worst-case latency claim needs a per-operation service bound and scheduler assumptions. No PDE energy estimate supplies those missing hypotheses.

### 4.5 Infinite limiting constructions are not executable schedules

Fluid constructions may require an unbounded hierarchy of frequencies, derivative orders and exact real parameters. A state store must use finite integers, bounded memory, and finite completion steps. The existence of a convergent infinite correction sequence does not establish termination of an online repair. To transfer it, prove a discrete ranking function, a finite maximum hierarchy depth, and the effects of integer overflow, generation reuse and preemption. If repair remains indefinitely pending, visibility and memory retention bounds must explicitly allow it.

### 4.6 Separate search from verification

A practical transferable research workflow is to let heuristics discover unusual schedules, layouts and counterexamples, then use a smaller exact checker for the claimed invariant. Exhaustive bounded interleavings can refute candidates and discover minimal counterexamples; they do not prove unbounded concurrent correctness. A checked inductive invariant plus source-level memory-order reasoning provides the bridge. Likewise, performance samples can reject promising theory but cannot prove a complexity claim.

## 5. Concrete next actions for the main investigation

1. Define the store's abstract transition system before choosing a PDE-derived analogy: exact expiration rule, transaction isolation, reclamation permission, and durability acknowledgement.
2. Explore conservative, locally repairable summaries with an explicit single-sided invariant and measurable maintenance debt. Compare against the actual baseline's existing lazy invalidation so ordinary laziness is not renamed as a discovery.
3. Construct adversarial schedules: deadline shortening amid concurrent scanning; generation reuse; a stalled reader; a hot block whose advertised minimum remains stale; cross-partition commit cycles; burst expiry just after a scan.
4. Prove correctness independently of the fluid literature. State every bound in finite machine operations and distinguish worst-case, amortized and expected costs.
5. If the candidate survives, implement a stable safe Rust prototype and test the exact same semantics. Formal hardware comparisons require reserved cores and absence of competing benchmark load; literature retrieval and source scanning are not a performance experiment.

No claim of an original algorithm or a demonstrated hardware speedup is made by this source audit.
