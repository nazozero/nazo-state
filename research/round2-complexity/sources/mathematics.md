# Mathematical source audit for round 2 complexity research

Cutoff: **2026-11-29**. Scope: all seven Millennium problems, selected 2026
constructions with a plausible connection to exact discrete algorithms, and the
verification boundaries of the corresponding evidence. This is a source audit,
not a claim that a new storage algorithm has been obtained.

No other contemporaneous Nazo-State research branch, issue, or candidate was read
for this audit. The mathematical publications below are external literature.

## 1. Verification vocabulary

These are separate facts: a paper states a theorem; source code expresses that
theorem; a kernel accepts a proof; an independent specification matches it;
specialists validate the specification; and an institution awards a prize.
Neither a repository's existence nor a successful build by itself establishes all
six. In this audit, `inspected` means the indicated parts were actually read.
`Independently checked` describes attributable public checks, not a local replay
by this research session. No large Lean development was rebuilt here.

## 2. All seven Millennium problems

Clay's retrieved problem listing explicitly separates **Active**, **Unsolved**,
and **Solved**; it does not define Active as a prize decision. [M01, M02]

| Problem | Clay label at retrieval | Additional evidence and exact boundary |
| --- | --- | --- |
| Poincare conjecture | Solved | Perelman's established result; no new 2026 resolution is needed. |
| Riemann hypothesis | Active | Alpoge's November 20 formal proof has an explicit joint Lean/Mathlib correctness statement and extensive independent replay records. It also proves Dirichlet GRH. This is much stronger evidence than an unchecked announcement, while Clay's administrative label remains Active. [M03-M07] |
| Navier-Stokes existence/smoothness | Active | OpenAI's September result concerns smooth **forced** breakdown; formal checking and paper/code correspondence must be distinguished. The November Alpoge-Buckmaster **unforced** claim has a separate missing numerical-certificate issue. [M08-M14] |
| Yang-Mills existence and mass gap | Unsolved | An expert group assessed a four-dimensional existence construction. Neither a positive mass gap nor uniqueness of the infinite-volume limit is established by that assessment. [M15-M18] |
| P versus NP | Unsolved | ETH and VP/VNP claims are not resolutions of this problem. Their separate source audit must determine which conditional consequences can be used. |
| Hodge conjecture | Unsolved | Special-family claims do not settle arbitrary smooth projective varieties. OpenAI withdrew three dependent Hodge-related manuscripts after a sign error; the primary repository history records this. [M19] |
| Birch and Swinnerton-Dyer | Unsolved | Low-Selmer-corank special cases are not arbitrary rank. The official problem remains Unsolved. [M20] |

The evidence therefore does **not** support either blanket statement “nothing
happened in 2026” or “all Millennium problems have been solved.” Prize rules also
include publication, a two-year interval, and general acceptance; those rules are
not a substitute for reading a mathematically verified result. [M02]

## 3. Riemann hypothesis: a verified result with a difficult extraction problem

### What was inspected

- Alpoge's four-page announcement, especially its construction timeline. [M05]
- The joint Lean FRO/Mathlib statement dated November 21. [M03]
- Sutherland's MIT verification ledger, updated November 27, including theorem
  statements, allowed axioms, independent kernels, comparison runs, and caveats.
  The original development used Lean/Mathlib 4.33.1. [M04]
- Community source `src/Main.lean`, `GUIDE.md`, and
  `src/New/Reduction/MainInequality.lean`. The community branch is a later
  simplified development, not byte-identical to the original archive. [M06, M07]

The endpoint proves Mathlib's existing `RiemannHypothesis`. The four related
endpoints concern Dirichlet L-functions, including imprimitive characters; this
is not a claim about every automorphic L-function or every Dedekind zeta
function. The public independent ledger reports statement matching and replay
with multiple implementations, and only `propext`, `Classical.choice`, and
`Quot.sound` in the headline proofs. We did not rerun these checks. [M03, M04]

### Actual construction, not just the conclusion

The inspected main-inequality code bounds the same corrected lattice covolume
from above and below. It combines many independent short integral forms, an
index bound, and a lower bound obtained using twists and determinants of chains
of lifts. Cancelling the common main term bounds a prime-sum remainder:

\[
 m\,\mathrm{rem}\le f a(\log b)^5.
\]

The code explicitly requires scales including
`x^1000000 <= x1`, `x1^1000000 <= b`, and an enormous lower bound on
`log(log(b))`. A correct existence proof at those scales does not provide an
efficient procedure for selecting small machine-word hash parameters. [M07]

**Research inference.** The useful abstract move is to compare two independently
derived resource bounds for one discrete representation, rather than separately
optimizing incompatible representations. A storage application must identify
that object, its update operation, the computable witnesses, and bit complexity.
No such reduction is established here. “Use RH to obtain faster lookup” has no
justification from the inspected proof.

## 4. Navier-Stokes: distinct claims and distinct verification questions

OpenAI's original Theorem 1.1 states, for every positive viscosity, a smooth
spacetime-compact force and zero initial velocity with bounded kinetic energy
but unbounded velocity as time approaches one. It addresses Clay alternatives
C/D. The paper's introduction, physical explanation, and proof-outline entrance
were read; the remaining 166-page argument was not fully audited. [M08]

Its construction balances a collapsing vortex with oscillatory pulses that
cancel the singular part of a residual; higher-order corrections leave a smooth
force. This is an infinite-scale analytical construction, not an algorithm for
finite-precision state placement. Reading the cancellation mechanism does not
establish a finite, stable, cheap discrete analogue. [M08]

The public Lean repository is pinned to commit
`f9e8bc5b38b6e212696e8a30e3e91517af887bbd`. An independent reproduction repository
records clean builds, axiom audits, statement comparison, and Lean/nanoda
acceptance, but expressly separates these checks from faithful encoding of
Fefferman's prose. [M09, M10]

Bastounis, Circelli, and Hansen's original October preprint was read in Sections
3.1 and 3.2. It identifies an `m+4` versus `m+5` derivative estimate and a
pressure-flux bound with different dependencies. This disputes correspondence
between paper and formalization; it does not itself refute the formal endpoint
or prove that blowup is false. The criticism is also a preprint. [M11, M12]

The separate Alpoge-Buckmaster repository, commit
`ad53419de079eb8f95f60313473374624a348546`, says its numerical certificate and
the Arb/FLINT interval computation validating it are absent. Its Lean README
states hypotheses such as `PeriodicSimilarityProfileExists` and
`IsExtendedCertificate`; the conditional implication must not be relabelled an
unconditional completed computer proof. Tao's November 20 account describes a
numerically approximated self-similar profile followed by perturbation theory,
while noting that the exposition still needs work. [M13, M14]

**Research inference.** The transferable discipline is to separate a finite
certificate checker from the existence and construction of a valid certificate.
A dynamic-data-structure proposal with a valid verifier but no bounded-time
certificate producer is incomplete for exactly the same reason.

## 5. Yang-Mills: assessed partial result

The 35-page November 10 assessment was downloaded and inspected at pages 1-8
and 13-21. It describes a Wilson-lattice scaling limit at fixed volume, a
subsequential infinite-volume limit, phase decomposition, and reconstruction.
The construction is assessed as a QFT satisfying Wightman axioms, for the stated
compact simple gauge groups. Mass gap and uniqueness remain open. [M15, M16]

The review strengthened an initially insufficient public target by retaining
connections among the lattice data, limiting correlations, selected phase, and
reconstructed fields. The recorded Comparator runs used the built-in Lean
kernel, not an additional external kernel, and the macOS launcher did not test
Linux/Landrun isolation. The November 25 committee statement explicitly marks
newly released, unassessed materials as unendorsed. These qualifications are part
of the evidence, not reasons to erase the assessed existence result. [M16-M18]

Actual source inspection, pinned to
`319ecd5274241200b27bb5b143a59133fd670ea6`, covered all 178 lines of
`AcceptanceSpec.lean`, 122 lines of `CombinedAcceptance.lean`, and 298 lines of
`OctoberChain.lean`; none was compiled locally. The acceptance specification
quantifies one `Family C`, then one refinement/table/`Spec.Final F` for each
requested extraction order. Lattice convergence, selected phase, translation
identity, field content, and short-distance trace all refer to that same `F`.
Its comments explicitly exclude IR uniqueness, intrinsic scale setting,
two-loop/all-orders matching, and additional Ward-identity clauses. [M33]
The proof calls `YangMills.constructed` once, then packages consequences from
the returned witness; it does not silently reselect one construction per
clause. This inspected wrapper still depends on the uninspected imported
construction proof. [M34]

The walkthrough exposes a finite-cutoff coefficient transformation as a
composition of inverse terminal renormalization and invertible diagonal
threshold scaling. Its actual insertion identity is definitional. Surjectivity
shows each raw coefficient direction remains represented at a fixed cutoff;
that alone gives neither a uniformly bounded inverse nor a nondegenerate
continuum limit. The limit statement uses full UV convergence followed by a
subsequence of volumes, for the mixed table; it does not assert interchangeable
limits, a convergence rate, or a unique selected phase. A boundary uniqueness
lemma assumes equality of analytic continuations. All three files use
`noncomputable section`; they are evidence about mathematical scope and
witness consistency, not an extracted executable storage algorithm. [M35]

**Research inference.** A common witness linking all stages is directly relevant
to storage correctness: proving “some valid layout”, “some valid version”, and
“some durable log” separately does not prove they describe the same committed
state. The multiscale analytic construction itself supplies no measured CPU
advantage for a state engine.

## 6. Discrete constructions worth further algorithmic investigation

### 6.1 A local polynomial tester from the 2026 sunflower proof

Bucic, He, and Lee, arXiv:2610.26686v1 (October 19), prove the ground-set
Erdos-Szemeredi sunflower statement, with bound
`3 * (2 - 1/(16*k^3))^n`. This differs from the unrestricted uniform
Erdos-Rado conjecture. Lemmas 3 and 6 and the interpolation argument were read.
The authors report checking all results and a Lean 4.35 formalization whose
release was forthcoming; no public replay of that formalization was established
in this audit. [M21]

For a prefix of pairwise distinct alphabet elements, their construction uses

\[
P_h(t)=\prod_{i=1}^{h-1}\frac{t-a_i}{a_0-a_i},\qquad
R_h=R_{h-1}\bigl(\mathbf1_{a_h=a_0}-P_h(a_h)\bigr).
\]

The residual is nonzero exactly on all-distinct prefixes. Subtracting the final
residual from the all-equal indicator gives a tester supported on all-equal or
all-distinct tuples. Its low-degree factors lie in one shared small space;
linear-algebraic annihilation then bounds a diagonal family by that space's
dimension. [M21]

**Research inference.** This is an executable finite construction, unlike a
large nonconstructive limit. It offers a concrete way to study equality-pattern
predicates or compressed conflict witnesses. It does **not** imply a cheaper
general dictionary: divisions, coefficient sizes, preprocessing, and actual
input reads must be charged. Over a finite field, the alphabet embedding must
make every denominator invertible. Over machine integers, wrapping arithmetic
does not inherit the argument. Reimplementing this published tester would be a
literature replication, not original research.

### 6.2 The stronger November sunflower claim

OpenAI's November 24 manuscript claims a fixed-petal bound independent of the
ground-set size. The actual `FixedBase.lean` endpoint was inspected in full.
Its order of quantifiers is `for each r >= 3, exists C, for every k and ground
type`; the finite family consists of exactly `k`-element sets. The proof extracts
a base from a tensor-price gap and transfers a word-family bound. [M22, M23]

The primary formalization scope explicitly excludes the manuscript's stated
quantitative dependence of the base on `r` for sets of size at most `k`. Source
inspection is not a local build or an independent specialist review; this audit
therefore records **published claim plus formal source**, not a newly certified
theorem. It cannot be used to justify a practical kernel size without an
effective, usable base and a search algorithm. [M24]

### 6.3 Unit-distance counterexample: lifted representations

Sawin's original arXiv:2605.20579v1 gives an explicit exponent above 1.014 for
arbitrarily large planar point sets. Its introduction and lattice-reduction
discussion were read. The construction uses a higher-dimensional number-field
lattice and a planar projection, with many projected vectors sharing a length;
class-group and small-prime structure control the count. [M25]

Alon et al., arXiv:2605.20695v1, independently present a human-verified version of
the underlying disproof; their Theorem 1.1 and proof overview were inspected.
They identify the established work on which it builds. A reused tool should
retain those attributions rather than be renamed as a new storage primitive.
[M26]

**Research inference.** Rich structure can appear after lifting and projection,
so the representation space need not equal the query space. For a dictionary,
however, projection collisions require exact disambiguation, and the lifted
representation has storage/update cost. The result gives neither free hashing
nor a subconstant lookup bound.

### 6.4 Jacobian counterexample: a concrete failure of an attractive shortcut

The explicit three-variable polynomial map is

\[
\begin{aligned}
P&=(1+xy)^3z+y^2(1+xy)(4+3xy),\\
Q&=y+3x(1+xy)^2z+3xy^2(4+3xy),\\
R&=2x-3x^2y-x^3z.
\end{aligned}
\]

The independent Isabelle/AFP proof document was read at its normalized
counterexample and identity-padding theorems. It checks the determinant,
collisions, and absence of a polynomial inverse; no two-dimensional resolution
is claimed. [M27, M28]

**Local symbolic check performed in this session:** exact SymPy expansion of the
3-by-3 derivative determinant returned `-2`. Exact rational substitution gave

| Input | Output |
| --- | --- |
| `(0, 0, -1/4)` | `(-1/4, 0, 0)` |
| `(1, -3/2, 13/2)` | `(-1/4, 0, 0)` |
| `(-1, 3/2, 13/2)` | `(-1/4, 0, 0)` |

This check is finite symbolic validation, not a Rust prototype benchmark or a
replay of Isabelle. The formulas and witnesses are sufficient to reproduce it:
differentiate each coordinate, expand the determinant, and substitute the three
triples over the rationals.

**Research inference.** Nonzero local Jacobian is not a certificate of global
collision freedom. A proposed algebraic address map needs a proof of injectivity
on its actual finite key domain, not an analogy to continuous local
invertibility. This is a counterexample to a potential proof shortcut, not an
original impossibility theorem about all storage maps.

### 6.5 Broader 2026 screening

The August 6 edition of *Ten Advances* was inspected selectively: Chapters 1-3
introductions, Chapter 8 Theorem 1.1, and Chapter 9 Theorem 1.1/proof outline.
It gives sphere-packing/code bounds, an expander-matching route to nonsoficity,
the Ehrhart volume inequality, and a multicolor Ramsey construction. The last
uses saturated matrices, two-sided coordinate covers, and recursive palettes;
the paper expressly credits the existing saturated-matrix construction. Its
Ramsey application is the new step. The collection has public Lean artifacts,
but this audit did not replay them or verify all ten results. [M29, M30]

The 2026 ICM survey by Zahl concerns the Wang-Zahl **three-dimensional** Kakeya
result, whose main preprint dates to 2025. It must not be called a new 2026 proof
in every dimension. [M31] OpenAI's later all-dimensional wave-smoothing claim,
Hodge special cases, and the rational Hilbert-tenth claim were located but not
used as established lemmas in this research. Reading a release catalogue is not
reading their proof. [M19, M32]

## 7. What this audit permits and what remains open

1. Use exact published local constructions as candidate *inputs* to an
   independently specified algorithm, with correct attribution.
2. Start extraction with the sunflower interpolation tester and its field model;
   it is small enough to implement and exhaustively refute incorrect variants.
3. For lattice/covolume, tensor-price, and multiscale arguments, first identify a
   finite computable witness and bound the cost of producing and updating it.
4. Compare any successful extraction with direct equality, existing algebraic
   retrieval/filter methods, and current word-RAM lower bounds. A mathematical
   analogy alone is not novelty or a hardware advantage.
5. Keep verified theorem statements and unverified candidate consequences in
   different evidence categories. Nothing in this audit supplies a faster
   Nazo-State implementation or establishes a lower-bound violation.

Outstanding source work: independent replay of selected small formal endpoints;
locating the released Bucic-He-Lee Lean project; whole-proof specialist review
where only excerpts were inspected; and practical explicit constants for any
new construction used in an algorithm. The primary research task remains open.

## 8. Source register

Each URL below was retrieved or locally downloaded on 2026-11-29 unless its
record explicitly says “identified only.” Pinned revisions and downloaded-file
hashes are recorded in `mathematics-urls.json`.

- **M01:** [Clay problem listing](https://www.claymath.org/millennium-problems/).
- **M02:** [Clay prize rules](https://www.claymath.org/millennium-problems/rules/).
- **M03:** [Lean/Mathlib RH verification statement](https://leanprover-community.github.io/blog/posts/riemann-hypothesis/).
- **M04:** [Sutherland, MIT verification files](https://math.mit.edu/~drew/grh/).
- **M05:** [Alpoge's original announcement](https://alpo.ge/remark.pdf).
- **M06:** [RH community main endpoint](https://github.com/leanprover-community/riemann-hypothesis/blob/main/src/Main.lean) and [guide](https://github.com/leanprover-community/riemann-hypothesis/blob/main/GUIDE.md).
- **M07:** [RH main inequality source](https://raw.githubusercontent.com/leanprover-community/riemann-hypothesis/main/src/New/Reduction/MainInequality.lean).
- **M08:** [OpenAI, Finite time blowup for Navier-Stokes](https://cdn.openai.com/pdf/32d9f210-8b73-45e0-91bc-82a30aef8a9a/navier-stokes.pdf).
- **M09:** [OpenAI Navier-Stokes/ Euler formal source](https://github.com/openai/NavierStokesAndEuler).
- **M10:** [Independent NS rebuild and checker records](https://github.com/rayman813/navierstokes-lean-independent-rebuild).
- **M11:** [Bastounis, Circelli, Hansen, arXiv:2610.08144v1](https://arxiv.org/html/2610.08144v1).
- **M12:** [KCL account by the research institution](https://www.kcl.ac.uk/news/openais-navier-stokes-proof-called-into-question).
- **M13:** [Alpoge-Buckmaster NS source](https://github.com/tristanbuckmaster/navier-stokes) and [formalization scope](https://raw.githubusercontent.com/tristanbuckmaster/navier-stokes/main/lean/README.md).
- **M14:** [Tao's November 20 assessment](https://terrytao.wordpress.com/2026/11/20/unforced-euler-singularity-unforced-navier-stokes-singularity-and-the-generalized-riemann-hypothesis/).
- **M15:** [YM results and evidence repository](https://github.com/yang-mills-group/YM).
- **M16:** [Yang-Mills group assessment, November 10](https://raw.githubusercontent.com/yang-mills-group/YM/main/docs/assessment-1.pdf).
- **M17:** [YM committee's November 9 statement](https://www.kitp.ucsb.edu/sites/default/files/3rd-Statement-About-Quantum-YangMills-Theory_Nov-9.pdf).
- **M18:** [YM committee's November 25 statement](https://www.kitp.ucsb.edu/sites/default/files/4th-Statement-About-Quantum-YangMills-Theory_Nov-25.pdf).
- **M19:** [OpenAI mathematical release history and withdrawals](https://github.com/openai/math/blob/main/history.md).
- **M20:** [Clay BSD problem page](https://www.claymath.org/millennium/birch-and-swinnerton-dyer-conjecture/).
- **M21:** [Bucic, He, Lee, arXiv:2610.26686v1](https://arxiv.org/html/2610.26686v1).
- **M22:** [OpenAI fixed-petal sunflower manuscript landing page](https://github.com/openai/math/blob/main/preprints/An-exponential-bound-for-sunflowers-November-24-2026/README.md).
- **M23:** [FixedBase.lean](https://github.com/openai/math/blob/main/lean/OAI/Combinatorics/Sunflower/FixedBase.lean).
- **M24:** [Family 379 formalization scope](https://github.com/openai/math/blob/main/lean/docs/379.md).
- **M25:** [Sawin, arXiv:2605.20579v1](https://arxiv.org/html/2605.20579v1).
- **M26:** [Alon et al., arXiv:2605.20695v1](https://arxiv.org/html/2605.20695v1).
- **M27:** [Isabelle/AFP Jacobian entry](https://devel.isa-afp.org/entries/Jacobian_Counterexample.html).
- **M28:** [Isabelle proof document](https://devel.isa-afp.org/browser_info/current/AFP/Jacobian_Counterexample/document.pdf).
- **M29:** [Ten Advances, August 6 edition](https://cdn.openai.com/pdf/ten-proofs-oai.pdf).
- **M30:** [Ten Advances formal artifacts](https://github.com/openai/ten-proofs).
- **M31:** [Zahl, ICM 2026 Kakeya survey](https://epubs.siam.org/doi/full/10.1137/25M1805965).
- **M32:** [Primary Hilbert-tenth introduction, identified and excerpt inspected only](https://github.com/openai/math/blob/main/preprints/Hilberts-tenth-problem-over-the-rational-numbers-September-24-2026/build/sections/01-introduction.tex).
- **M33:** [Yang-Mills combined acceptance specification, exact inspected source](https://raw.githubusercontent.com/yang-mills-group/YM/319ecd5274241200b27bb5b143a59133fd670ea6/submissions/openai-20261028/checks/AcceptanceSpec.lean).
- **M34:** [Yang-Mills combined acceptance proof, exact inspected source](https://raw.githubusercontent.com/yang-mills-group/YM/319ecd5274241200b27bb5b143a59133fd670ea6/submissions/openai-20261028/checks/CombinedAcceptance.lean).
- **M35:** [Yang-Mills construction walkthrough, exact inspected source](https://raw.githubusercontent.com/yang-mills-group/YM/319ecd5274241200b27bb5b143a59133fd670ea6/submissions/openai-20261028/docs/examples/OctoberChain.lean).
