# Millennium-problem source audit for Nazo-State round 2

Audit cutoff: **2026-11-29 (Asia/Shanghai)**. This is a source-audit checkpoint, not a new proof, a complete review of every 2026 paper, or a claim of an algorithmic breakthrough. No Nazo-State branch, issue, or concurrent researcher's candidate was read by this auditor. Browsing included original papers, selected actual Lean declarations/proof modules, and independent verification reports. The large Lean projects were **not rebuilt locally**; reproduced checks below are attributed to their named authors.

## 1. Status of all seven problems

The current CMI index separates three categories: Poincaré is Solved; Navier–Stokes and Riemann are Active; BSD, Hodge, P versus NP and Yang–Mills/mass gap are Unsolved [M01]. The labels are institutional status, not a substitute for examining new proofs. Prize eligibility additionally requires qualifying publication, two years, and general mathematical acceptance [M02].

| Problem | Audited 2026 development and scope | Evidence classification |
|---|---|---|
| Riemann hypothesis | Alpöge/Claude's November 20 formal proof of Mathlib RH and GRH **for Dirichlet L-functions**; shortened November 25 version proves the same five statements. | Independently machine verified, with trusted-statement comparison and multiple kernels; human explanation is still developing. This is materially stronger than an unsupported claim [M03–M09]. |
| Navier–Stokes | September forced finite-time breakdown, for every positive viscosity, whole space and torus: official alternatives C/D. November 20 Alpöge–Buckmaster unforced breakdown is a separate result claim. | September Lean result accepted by official and independent checkers; paper-to-Lean proof correspondence has documented mismatches. November package depends on a numerical certificate not present in the inspected release [M10–M16]. |
| Yang–Mills and mass gap | October continuum existence construction; November submission adds finite-order matching to a specified perturbative reference. | October group-approved independent assessment and formal checks. November summary has limited human review. **Neither proves a mass gap or uniqueness of the infinite-volume limit** [M17–M20]. |
| Hodge | Rational Hodge conjecture for **CM abelian varieties**, all dimensions/codimensions, with derived consequences for abelian varieties. | Original proof plus van Hoften–Sempliner human-written exposition and Milne's mathematical confirmation. General Hodge remains open; the independent machine replay of this exact Lean target was not established in this audit [M21–M26]. |
| Birch–Swinnerton-Dyer | Full leading-term formula proposed for elliptic curves over Q whose **full q-power Selmer group** has Z_q-corank 0 or 1 for some prime q. | Provider manuscript with companion inputs; independent comprehensive verification not located. This condition cannot be replaced with merely Mordell–Weil rank ≤ 1 [M27–M28]. |
| P versus NP | CMI still Unsolved. New nearby claims include subexponential fixed-width #SAT (ETH refutation) and arithmetic-circuit VP/VNP separation. | The adjacent claims are not a resolution of P versus NP. Their original manuscripts and validation belong in the separate complexity audit [M29–M30]. |
| Poincaré | Established Perelman result; original preprints 2002–2003, CMI prize announcement 2010. | Established historical baseline. No new 2026 solution is required or implied [M31]. |

## 2. RH / Dirichlet GRH: what was actually verified and read

The Lean FRO/Mathlib Initiative's November 21 joint statement certifies the RH statement and proof. It explicitly distinguishes statement matching, successful compilation, absence of extra axioms, and independent checking of the inert proof export [M04]. Sutherland's MIT pages, updated November 27, give completed checks of both the original and shortened versions. The latter's readable and compact editions passed sandboxed Comparator with paranoid and external checkers. A smaller-machine run of the readable edition was stopped for insufficient memory; the larger-machine run passed. That stopped run is not a mathematical rejection [M05–M06].

The exact headline scope is RH plus nonvanishing to the right of 1/2 and critical-strip zeros on 1/2 for Dirichlet L-functions. The trivial character's pole is excluded. This does **not** assert GRH for every Hecke, Dedekind, or general automorphic L-function. Actual Main.lean was read; it derives the five headline theorems from New.grh and its reduction lemmas [M07].

The source note describes replacing multiplicity in a function-field analogy with a chain of theta lifts, of length approximately sqrt(X) for a Mangoldt sum of length X [M03]. Actual proof modules read: MainInequality.lean and ShortAndEnough.lean, plus the reading guide. The central comparison bounds the **same index-corrected covolume** from above and below. Short integral forms provide one bound, enough independent images fill much of a target space, and a determinant lower bound supplies the other. The common large term cancels, leaving a bound on an amplified prime-sum remainder [M08]. The short/enough module explicitly uses noncomputable choices [M09].

Rubinstein's November 27 outline is an independent mathematical reading aid, not a standalone replacement proof of every input: it proves reductions and deductions while outlining, rather than reproving, its three main Lean inputs. It notes that relevant finite class sums are in principle computable but astronomically large [M32].

**Transfer judgment (our analysis):** the useful research method is to compare two representations of the same invariant and cancel representation-dependent bulk terms before paying to construct them. This does not make theta lifts a cheap dictionary lookup. To transfer an invariant argument to a state engine, one must define a finite state representation, an explicit update rule, and a word-RAM cost bound. A mathematical finite construction can still be useless at machine scale. RH itself concerns prime distributions, not arbitrary application-key distributions; it does not confer collision-free hashing or a cache-miss bound.

## 3. Navier–Stokes: distinct statements and distinct verification obligations

The September paper's original theorem/outline and selected construction sections were read. The construction uses smooth external forcing and bounded kinetic energy. Its local flow, supported corrections, exact exterior behavior, and moment constraints are designed so the momentum residual extends smoothly despite velocity blowup. Selected Sections 4, 8 and 10 show preservation of moments while correcting other defects [M10]. Actual ComparatorSolution.lean exposes C/D, existentially quantifying smooth initial velocity **and forcing**; it does not silently prove the unforced A/B statements [M11].

The Lean Kernel Arena snapshot generated November 28 accepts the exported September results in the official kernel and several independent checkers. Other checker outcomes include decline, timeout, and an exception; they were not interpreted as mathematical counterexamples here [M12]. CMI's September 11 announcement says the problem has apparently been settled while leaving evaluation to its process [M13].

Bastounis–Circelli–Hansen's October 6 paper identifies a concrete semantic mismatch: written Lemma 8.6 uses m+4 input derivatives; the corresponding Lean bound uses m+5. It also discusses differences in the uniqueness argument. The authors expressly **do not claim the natural-language proof is false**. A formal proof of the target theorem and a faithful formalization of every written intermediate argument are separate assertions [M14]. The m+4 statement was cross-checked in the original PDF, not merely repeated from a news article.

The November 20 Alpöge–Buckmaster release has an unforced formulation. Its README says the numerical certificate and its interval-arithmetic computation are not in the repository; a patched Lean package had not been rebuilt when assembled. Actual Challenge.lean was inspected: breakdown theorems assume PeriodicSimilarityProfileExists (or a weak-profile variant). The presence of sorry in a *challenge* is intentional; it is the statement to be matched against Solution.lean, not evidence that an accepted solution proof uses sorry [M15]. Tao describes the strategy as an approximate discretely self-similar numerical solution followed by rigorous perturbation to an exact solution [M16]. The full 79-page November PDF could not be text-extracted through the available fetch path in this audit; no full-paper reading is claimed.

**Transfer judgment (our analysis):** preserving one invariant while correcting a small defect vector is a potentially useful construction discipline. An engine application needs an exact finite invariant and finite termination, not an analogy to a PDE singularity. Approximate profile search followed by rigorous certification is a research workflow, not an original data structure. Neither forced nor unforced blowup supplies a direct finite-memory addressing algorithm.

## 4. Yang–Mills: October existence and November refinement

The 35-page independent October assessment was inspected, especially its opening scope, continuum/volume-limit construction, phase decomposition, and validation sections. It reports a construction from four-dimensional Wilson lattice theory satisfying Wightman axioms under its stated existence criterion. Infinite volume is subsequential; pure-phase decomposition enables OS reconstruction. The group reports clean rebuild, axiom audit, Comparator and additional independently formulated checks, while not claiming full conceptual mastery [M17].

A later primary source matters: the group's **November 25** assessment of the **November 4** submission. It adds matching to one specified perturbative reference at every finite order, with shared witnesses and calibrated fields/coupling. It does not assert convergence of the expansion. Agreement with conventional Yang–Mills perturbation theory remains under review. Neither release establishes mass gap or unique infinite-volume limit. The group's index distinguishes the human-approved October assessment from later AI-generated analyses under supervision with limited human review [M18–M19]. The PDF was retrieved from GitHub and read locally; its blob SHA is recorded below.

Actual commented OctoberChain.lean was inspected. It distinguishes invertibility at finite cutoff, full ultraviolet convergence, subsequential infrared extraction, mixed tables, and selected phases. In particular, finite-cutoff invertibility does not itself prove a nondegenerate continuum limit, and two successive limits do not establish interchange, a convergence rate, or uniqueness [M20].

**Transfer judgment (our analysis):** separating local representation changes from global limiting guarantees is useful for proof obligations in reclamation or compaction. The compactness step is not a bounded-latency algorithm; phase decomposition does not furnish a transaction commit mechanism. Any transfer must replace existential limits with effective finite constructions and quantify every schedule-dependent cost.

## 5. Hodge: real partial progress, exact boundary

The original October 6 introduction states cycle-class surjectivity for complex CM abelian varieties, including products/powers. It describes reduction of balanced embedding-line tensors to four-label relations, auxiliary CM factors, and surface periods. Originality belongs to those authors; component decomposition or four-label switches cannot be renamed as a new storage algorithm [M21].

The van Hoften–Sempliner exposition gives an independent human-readable proof following the original work: reduce to codimension two, decompose into indexed components, then construct a separate argument for each component using auxiliary varieties. Its source states its AI assistance transparently [M22]. Milne's report places the result and its Tate/standard consequences in context; his own publication page explicitly says the human exposition confirms the CM result proved [M23–M24]. This supports human mathematical confirmation of the special case, beyond a bare provider announcement.

The Lean scope document excludes the Tate and Hodge-standard consequences from its selected formal statement. The actual challenge adds CM data to the abelian-variety Hodge statement; its nontrivial foundational definitions require review. A reference challenge existing is not itself evidence of a completed third-party run [M25]. Three separate K3/Weil-class manuscripts were withdrawn after a sign error; the recorded withdrawal is not a withdrawal of the CM result [M26].

**Transfer judgment (our analysis):** decomposing a global obstruction into components with small local certificates is a worthwhile proof strategy. For arbitrary finite keysets one must prove those components exist and are cheaply computable. The algebraic-geometric assumptions are strong; a general state engine has no CM structure merely because its data can be encoded as integers.

## 6. BSD and P versus NP: avoid changing the question

The exact BSD manuscript's original introduction and theorem were read as TeX. Full q-infinity Selmer corank zero or one, for some prime q, is essential. Rank/finiteness and the two-primary part come from companion manuscripts; the new argument concerns odd-primary valuations. It compares a nonnegative arithmetic discrepancy with a paired-twist identity to force the discrepancy to vanish [M27]. Independent source discovery did not establish comprehensive verification; this remains a proposed partial result for this audit [M28].

**Transfer judgment (our analysis):** nonnegative local defects plus a global cancellation identity can prove exactness, but for storage the relevant defects must be computable without executing a more expensive reconstruction. No arithmetic hypothesis here implies a generic fast finite map.

P versus NP remains unsolved on CMI's current page [M29]. OpenAI's latest history records ETH-refutation and arithmetic VP/VNP claims, along with newer November 24 tensor and LP results [M30]. Even a subexponential fixed-width SAT algorithm does not imply polynomial-time SAT; arithmetic-circuit separation is a different formal model. Any storage lower bound that assumes ETH must therefore flag that assumption and the current verification status of its challenged premise. Unconditional information/cell-probe bounds are a different matter.

## 7. Minimum transfer standard and current conclusion

This audit identifies useful proof mechanisms, but **no reviewed Millennium source directly supplies a practical state-store algorithm**. That is a conclusion about the inspected sources and present transfer analysis, not a theorem that no transfer exists.

For each proposed transfer, the research record should identify: (1) the exact cited lemma and hypotheses; (2) a finite engine object satisfying them; (3) executable construction/update rules; (4) correctness under the engine's actual semantics; (5) time, space, randomness and synchronization costs, including construction; (6) a nearest prior algorithm and the genuinely new claim; (7) falsifying workloads and isolated experiments. Proof-inspired engineering is not automatically mathematical novelty.

The highest-value methodological lessons are shared-invariant comparison, controlled defect correction, component-wise certification, explicit treatment of limits/quantifiers, and independent matching between the intended statement and what code proves. These are research directions for the parent team to evaluate; this auditor has not designed or benchmarked a candidate.

## 8. Source ledger and reading extent

All links were retrieved in this audit on 2026-11-29; dates below are source versions, not guesses about acceptance.

| ID | Primary / independent source | Version and inspected material |
|---|---|---|
| M01 | https://www.claymath.org/millennium-problems/ | Current categories for all seven. |
| M02 | https://www.claymath.org/millennium-problems/rules/ | Current prize process, rules adopted 2018. |
| M03 | https://alpo.ge/remark.pdf | November 20 note; proof scope and theta-lift multiplicity account. |
| M04 | https://leanprover-community.github.io/blog/posts/riemann-hypothesis/ | November 21 joint Lean FRO/Mathlib statement, read completely. |
| M05 | https://math.mit.edu/~drew/grh/ | Updated November 27; original-proof checks and exact theorem statements. |
| M06 | https://math.mit.edu/~drew/shortgrh/ | Updated November 27; both shortened editions; memory-limited run distinguished. |
| M07 | https://github.com/lsernau/grh-lean/blob/main/grh/src/Main.lean | Actual whole file; blob 1adf4187a938510363cdb0dde0a6d628ff39c600. |
| M08 | https://raw.githubusercontent.com/lsernau/grh-lean/main/grh/src/New/Reduction/MainInequality.lean | Selected statement/proof and explanatory head; plus grh/GUIDE.md. |
| M09 | https://raw.githubusercontent.com/lsernau/grh-lean/main/grh/src/New/Reduction/ShortAndEnough.lean | Selected declarations, noncomputable choices, divisibility/index setup. |
| M10 | https://cdn.openai.com/pdf/32d9f210-8b73-45e0-91bc-82a30aef8a9a/navier-stokes.pdf | 166-page original; theorem/outline and selected Sections 4, 8, 10, not full independent proof verification. |
| M11 | https://github.com/openai/NavierStokesAndEuler/blob/main/NavierStokes/ComparatorSolution.lean | Actual whole file; blob cc232068cd384dbbddce2753b1fc4a4017c0f2d7. Metadata formalization.yaml also read. |
| M12 | https://arena.lean-lang.org/test/navier-stokes-euler/ | Generated November 28; current official/independent checker results. |
| M13 | https://www.claymath.org/news/navier-stokes-announcement/ | September 11 official statement. |
| M14 | https://arxiv.org/html/2610.08144 | Bastounis, Circelli, Hansen, October 6; Sections 1 and 3 including derivative mismatch and explicit scope disclaimer. |
| M15 | https://github.com/tristanbuckmaster/navier-stokes | README, lean/README.md and actual lean/Challenge.lean; challenge blob 0ad1865e8651e1a136d090b9bafbac7f1f666979. November 20 patched release, missing certificate. |
| M16 | https://terrytao.wordpress.com/2026/11/20/unforced-euler-singularity-unforced-navier-stokes-singularity-and-the-generalized-riemann-hypothesis/ | Independent analyst's summary and digestion status. |
| M17 | https://alexisdpc.github.io/yang-mills/references/assessment-1-2026-11-10.pdf | 35-page group assessment; scope, compactness, phase reconstruction, validation. |
| M18 | https://github.com/yang-mills-group/submissions/blob/main/docs/assessments/november-4-assessment.pdf | November 25 assessment, whole one-page PDF read; blob 75328a3e2019aea2d565881a9a017c94d106d9df. |
| M19 | https://github.com/yang-mills-group/submissions/blob/main/README.md | Updated November 25; review provenance and received dates; blob c25bd4f7c8a5d42aac6a7501d42a8f1934c91182. |
| M20 | https://github.com/yang-mills-group/YM/blob/main/submissions/openai-20261028/docs/examples/OctoberChain.lean | First 170 lines actually read; blob bf79a7a65f288970f2276f8b373e076fcff7fc2b. |
| M21 | https://github.com/openai/math/blob/main/preprints/The-rational-Hodge-conjecture-for-CM-abelian-varieties-October-6-2026/build/sections/01-introduction.tex | Original theorem and construction roadmap; blob 59602fc8c2d93900eb6e2d8640d9eb8a976c2556. |
| M22 | https://jsempliner.github.io/sssu.pdf | Human exposition, retrieved 24-page version; introduction and reduction/construction overview. https://hexagonmath.org/2610.00259 records later version history. |
| M23 | https://hexagonmath.org/pdf/2611.00244v1 | Milne, November 9, 10-page report; theorem context and consequences. |
| M24 | https://jmilne.org/math/articles/abstracts.html | October 14 additions explicitly confirming human exposition of CM case. |
| M25 | https://raw.githubusercontent.com/openai/math/main/lean/docs/032.md | Whole scope page; actual ComparatorChallenges/HodgeConjectureCMAbelianVarieties/Challenge.lean also read, blob 8c1726268436ce5e19513234a5b2750085db9777. |
| M26 | https://raw.githubusercontent.com/openai/math/main/history.md | October 7 withdrawals, October 26/29 CM formalization updates. |
| M27 | https://github.com/openai/math/blob/main/preprints/Exact-Birch-Swinnerton-Dyer-Formula-from-Low-Selmer-Corank-October-7-2026/build/sections/01-introduction.tex | Original theorem, conventions, companion inputs and discrepancy argument; blob 8afa7de5ae4ade572e70565d81d624bd34476c4e. |
| M28 | https://openmath.dev/statements/bsd-openai-low-selmer-proposal | Discovery/status corroboration only, not expert theorem verification. |
| M29 | https://www.claymath.org/millennium/p-vs-np/ | Current Unsolved status. |
| M30 | https://raw.githubusercontent.com/openai/math/main/history.md | October 26 ETH claim and November 23/24 arithmetic-complexity/tensor/LP catalogue updates; original adjacent proofs delegated to separate audit. |
| M31 | https://www.claymath.org/millennium/poincare-conjecture/ | Historical proof/prize status, current Solved category. |
| M32 | https://www.math.uwaterloo.ca/~mrubinst/alpoge_claude_grh/rh-outline.pdf | Rubinstein, version 1.5, November 27; introduction, three-theorem comparison, computability/practical-size discussion, main-term cancellation. |

## 9. Explicit remaining audit work

1. Pin full commit SHAs for any mathematical dependency actually used in an engine theorem; blob identities above are enough to relocate inspected files, not to rebuild all dependencies.
2. Read the full selected proof cone, not just headline and interface lemmas, before claiming a transferred theorem is independently checked.
3. If reusing the unforced NS certificate strategy, obtain and verify the numerical certificate first; its published hash is not the missing data.
4. For Hodge, separate independent conventional mathematical proof from still-unconfirmed independent replay of the specific machine statement.
5. Recheck current source revisions if this checkpoint is resumed after its cutoff; do not silently propagate provisional status as permanent.

