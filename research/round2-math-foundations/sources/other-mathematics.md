# Second-round source audit: non-Millennium mathematics and formal proof methods

**Retrieval cutoff:** 2026-11-29 (Asia/Shanghai).  
**Role:** literature/source audit within the independent Nazo-State research task. No Nazo-State issue, research branch, or concurrent researcher's candidate was read for this audit. No performance or originality claim is made here.

## 1. What was actually checked

The audit read original manuscript text, theorem statements, selected proof sections, actual Lean proof files, and independently authored mathematical discussion. It did **not** compile Lean, replay the full dependency graphs, or reconstruct every proof in the October/November collections. This distinction must survive any downstream summary.

There are four separate questions:

1. Does a particular formal proposition follow from the accepted logical axioms?
2. Does that proposition express the intended mathematical theorem, with the same hypotheses and quantifier order?
3. Is the argument new, or does it reuse known machinery?
4. Does it give an effective finite algorithm with useful cost on the target hardware?

A positive answer to one does not supply the others. In particular, a `ComparatorChallenges` file ending in `sorry` is a statement specification; the separate solution and its import closure must be checked. Conversely, a lexical absence of `sorry` in one proof file is not a dependency-closure audit.

## 2. Results with substantial mathematical engagement

### 2.1 Erdős #728: divisibility through digit carries

**Original:** Nat Sothanaphan, *Resolution of Erdős Problem #728: a writeup of Aristotle's Lean proof*, arXiv:2601.07421v1, January 12, 2026. [Paper](https://arxiv.org/html/2601.07421v1). [Problem editor's assessment](https://www.erdosproblems.com/728).

The manuscript establishes logarithmic windows for factorial divisibility and explains the reduction to
`choose(m+k,k) | choose(2m,m)`. Kummer's theorem turns prime valuations into carries. Small-prime bad events are separated into insufficient carries and unusually high prime-power spikes; a union bound leaves a valid integer in a large interval. The problem editor explicitly distinguishes the nontrivial intended question from trivial solutions admitted by some literal formulations.

The inspected proof is [Erdos728b.lean](https://github.com/plby/lean-proofs/blob/main/src/v4.24.0/ErdosProblems/Erdos728b.lean), Git blob `efc335c498488e0e9bf08c3000cd5c5b4a680d7e`. The declaration `erdos_728_fc` expresses small positive epsilon, arbitrary positive C and larger C', and an existential triple with the required inequalities and divisibility. The source's recorded `#print axioms` output names `propext`, `Classical.choice`, `Quot.sound`; this audit did not rerun it. The stronger later `Erdos728p.lean` is a different development and must not silently replace the January theorem.

**Transfer assessment (our inference):** converting a global predicate into local digit events and proving a feasible region by eliminating distinct failure modes is useful. The proof does not supply a constant-time exact dictionary locator. Searching for an integer with all required local properties, storing it, and computing its prime representations are separate algorithmic costs.

### 2.2 Unit-distance counterexamples: algebraic lift with independent human reconstruction

**Original release:** May 20, 2026, [announcement and original proof link](https://openai.com/index/model-disproves-discrete-geometry-conjecture/).

**Independent mathematical reconstruction:** Alon, Bloom, Gowers, Litt, Sawin, Shankar, Tsimerman, Wang and Matchett Wood, [*Remarks on the disproof of the unit distance conjecture*](https://cdn.openai.com/pdf/74c24085-19b0-4534-9c90-465b8e29ad73/unit-distance-remarks.pdf). The abstract expressly presents a human-verified, simplified argument. The theorem constructs infinitely growing planar point sets with at least `n^(1+epsilon)` unit distances for a fixed positive epsilon. It does not determine the exact asymptotic maximum.

The proof uses number fields, bounded denominators, splitting primes and geometry of numbers. Its antecedents include Ellenberg–Venkatesh, Golod–Shafarevich, and Hajir–Maire–Ramakrishna. The large algebraic degree is part of the construction, rather than harmless representational overhead.

**Transfer assessment:** changing the ambient representation can expose structure invisible in a standard grid. However, an embedding into the reals is not a machine-word representation. Exact equality, height/degree, and bit complexity must be charged before any storage application. No applicable Lean certificate was inspected for this specific result. The original PDF fetch timed out; the independently reconstructed proof was read, including its original theorem and proof mechanism.

### 2.3 Sum-product and Elekes–Rónyai: genuine downstream reuse

Bloom, Sawin, Schildkraut and Zhelezov, [*The sum-product conjecture is false for real numbers*](https://arxiv.org/html/2605.28781v1), arXiv:2605.28781, constructs arbitrarily large real sets with both sumset and product set bounded by `|A|^(2-c)` for an absolute positive c. Its fields have degree growing with the set size. The authors expressly leave bounded-degree fields, including the original integer setting, outside that disproof. The construction combines additive boxes of algebraic integers with multiplicative boxes of units. The paper discloses AI assistance and identifies which part supplied a useful elementary lemma.

Pohoata, [*Split primes and the Elekes–Rónyai problem*](https://arxiv.org/html/2606.13619v2), June 28, 2026, uses local congruences plus bounded-root-discriminant towers. For `f_Q(x,y)=Q(x+y)+(x-y)^2`, reduction at completely split primes forces quadratic-residue outputs. Across d embeddings and the selected primes, the permitted density is a product of factors `((p+1)/(2p))^d`. This gives a power saving for the image of a polynomial outside the usual additive/multiplicative special forms.

**Transfer assessment:** these results justify examining several algebraic views of the *same* exact object and using independently checkable local constraints. They do not say arbitrary keys have compressible additive or multiplicative structure. Manufactured many-to-one polynomial images are especially unsuitable as exact locators without collision information. Large field degree, arithmetic cost and construction cost remain explicit barriers. No local kernel replay or independent full-proof audit of these two downstream papers was performed.

## 3. Formalized tools that require finite-cost scrutiny

### 3.1 Polynomial Freiman–Ruzsa and entropy

[PFR project](https://teorth.github.io/pfr/), [formal provenance](https://github.com/teorth/pfr/blob/master/formalization.yaml), and [actual solution](https://github.com/teorth/pfr/blob/master/PFRPalomar/Solution.lean) were read. These are principally **2023–2024 mathematical results with later formalization**, not new 2026 theorems merely because the repository was updated in November.

The inspected `pfr_conjecture_nine` covers a finite nonempty subset A of an exponent-two abelian group satisfying `|A+A| <= K|A|` by fewer than `2 K^9` translates of a subgroup of size at most `|A|`. It calls `better_PFR_conjecture`. The actual source supersedes an older homepage paragraph still describing exponent nine as ongoing. The six deliberate `sorry` declarations live in the challenge, while the solution supplies proofs. Source blobs: provenance `ddee8cd72f0937e2a9ca349ff3f616b9d31c8be3`; solution `4d49574ba10382abfe9fdd319b70a857e8842e14`.

**Transfer assessment:** entropy minimization and additive-defect decomposition are useful models of structured data, but small doubling is a real input hypothesis. An arbitrary byte-key set does not inherit it by being encoded in F2^w. Existence of a covering is also distinct from maintaining a covering under updates. Novelty must be separated from ordinary linear bases, coset coding, and dictionary compression.

### 3.2 Multicolour triangle Ramsey bounds

OpenAI's August collection, [revised paper](https://cdn.openai.com/pdf/ten-proofs-oai.pdf), Chapter 9, proves superexponential multicolour triangle Ramsey growth using recursive colourings, separated palettes and two-sided coordinate covers. The source explicitly attributes the saturated-matrix/coordinate-cover ingredients to Alon–Ben-Eliezer–Shangguan–Tamo (2020), with earlier antecedents. These ingredients are not newly invented by this audit or by the 2026 application.

The actual [MulticolorTriangleRamsey.lean](https://github.com/openai/ten-proofs/blob/main/MulticolorTriangleRamsey.lean), blob `24b55f531a4d36347cd2277b1b9c7d784d91ae35`, was inspected. It imports Mathlib; its headline explicit lower bound and divergence theorem are genuine proof declarations, with no `sorry`, `axiom`, `unsafe`, or `native_decide` token in that file. This is source inspection, not compilation.

A [human-accountable audit of the August collection](https://arxiv.org/html/2608.14673v3) reports a favorable Chapter 9 assessment while recording limited review redundancy. Its assessment of Chapter 8 remains materially more qualified; it must not be flattened into certification of all ten chapters.

**Finite-cost rejection:** with `m=ceil(2 H log H)`, the saturated matrix has `m(m+1)+1` rows and `H^m` columns. The proof obtains existence probabilistically and constructs one coordinate-cover side by enumerating exceptional words. Treating its maps as free O(1) functions hides exponential storage or construction. Small fixed instances could be studied as finite combinatorial objects, but they supply no general fast exact storage scheme.

### 3.3 Signed restriction: bounded mass is not bounded work

**Original source inspected:** [family 112, section 02](https://github.com/openai/math/blob/main/preprints/Beyond-the-Square-Root-Exponent-for-Depth-Three-Boolean-Circuits-September-23-2026/build/latex/sections/02_restriction.tex), blob `f18e632389d296e05b552c9cca6fb8f2795f6147`.

For width-k CNFs under a p-random restriction, the lemma constructs a finite signed expansion into width-b tests, provided
`theta = sum(l=b+1..k) choose(k,l) (2p/(1-p))^l < 1`.
Expected absolute coefficient mass is at most `1/(1-theta)`, independently of clause count. The key device divides by counts of eligible violations and counts paths backwards, canceling the branching count.

[Formal scope](https://github.com/openai/math/blob/main/lean/docs/112.md) and [actual main proof](https://github.com/openai/math/blob/main/lean/OAI/Computability/DepthThree/Main.lean), blob `6878be2842d3013ef26cac2936143972782aa6dc`, match a fixed polynomial-time language requiring more than `2^(A sqrt(n))` depth-three gates eventually for every fixed A. This is not an unrestricted-depth lower bound.

**Our counterargument to a naive migration:** N terms each weighted 1/N have total mass one but still require N evaluations for an exact sum in a black-box model. Thus the lemma's norm bound is not an O(1) evaluation bound. Randomly sampling the terms would change exact semantics. The reusable proof strategy is the cancellation of overcounted histories, with computation charged separately.

## 4. Very recent claims and the exact verification boundary

### 4.1 Euclidean tensor geometry, matrix multiplication and sunflowers

November 24 original [introduction](https://github.com/openai/math/blob/main/preprints/Euclidean-geometry-in-the-asymptotic-spectrum-of-tensors-November-24-2026/build/intro.tex), blob `badaa033ae1b8c48848922d57a6ac5d4e6aaebac`, was read. It builds tensor prices from spectral points, distinguishes shared labels from independent wires, and seeks Euclidean spectral flats. Additivity under direct sum is essential: a geometric mean of cut ranks fails that condition.

[Formal scope 379](https://github.com/openai/math/blob/main/lean/docs/379.md), blob `b1a856319056d10c922672e8dda0bb924355aaa4`, separates finite-dimensional formal statements from unformalized extensions and finite-size estimates. [ExactExponent.lean](https://github.com/openai/math/blob/main/lean/OAI/LinearAlgebra/SpectralBooks/ExactExponent.lean), blob `c0a1bc6519c86e87e9672b3cdf7b8e766acd3a37`, contains the square/rectangular exponent proofs through imported results. The challenge defines **formal polynomial correctness**, including over finite fields. It does not merely test equality on all field elements.

The [contemporary MathOverflow discussion](https://mathoverflow.net/questions/518206/what-is-the-main-new-idea-in-euclidean-geometry-in-the-asymptotic-spectrum-of-t) is an ongoing attempt to understand the argument, not a completed independent review. No full dependency replay or comprehensive independent proof validation was established in this audit.

**Transfer assessment:** tracking which information is shared rather than independently duplicated is conceptually relevant to storage. But a tensor spectral price is not CPU latency, cache misses, or retained bytes. A reduction preserving exact operations and accounting for initialization, constants, local maps and updates is required. Arithmetic-circuit exponents do not erase word-RAM dictionary lower bounds.

### 4.2 Strongly polynomial linear programming

The November 24 [proof overview](https://github.com/openai/math/blob/main/preprints/Strongly-polynomial-linear-programming-November-24-2026/build/overview.tex), blob `1959d56c5d14702d9b11ebeb48e909335392b2a7`, learns the support of a certificate from partial signs, compresses queried minor scales, then reconstructs exact coefficients. It combines a restart bound with adaptive information acquisition.

[Formal scope 380](https://github.com/openai/math/blob/main/lean/docs/380.md), blob `4bd8791266871ad39435b68b96551bddd43dde5d`, formalizes fixed rational-RAM programs and separately bounds instruction count and rational bit lengths. The inspected [Feasibility.lean](https://github.com/openai/math/blob/main/lean/OAI/Optimization/LinearProgramming/Feasibility.lean), blob `4674ac890745ccb884dc1c42933a4521c16e749c`, invokes a subspace decision theorem. The challenge quantifies the program and polynomial constants **before** dimensions and input. Rational formalization is narrower than the manuscript's arbitrary-real formulation.

**Transfer assessment:** identify a small exact certificate before materializing all numerical information. This could guide offline layout synthesis, but a polynomial-time optimization theorem is not a constant-time update bound or a competitive implementation. Independent expert validation and local kernel replay remain unperformed here.

## 5. Topology, analysis and algebra coverage

### 5.1 Hilbert–Smith: integral obstruction, not a data-access theorem

The original September [introduction](https://github.com/openai/math/blob/main/preprints/The-Hilbert-Smith-conjecture-in-every-finite-dimension-September-23-2026/build/sections/01-introduction.tex), blob `be9139b7ddd39cf81700cf46c9c1fefc79e1bb97`, studies faithful continuous actions of locally compact, Hausdorff, second-countable groups on connected finite-dimensional, second-countable manifolds. Its proof outline fixes an integral lattice before constructing increasingly divisible classes; the order of quantifiers drives the contradiction.

A distinct October [adbrw/HS_proof](https://github.com/adbrw/HS_proof) supplies an independent AI-assisted manuscript and Lean development. Its [Solution.lean](https://github.com/adbrw/HS_proof/blob/main/Solution.lean), blob `957126216b8e957c94b06aa4e3a5ac7249463582`, explicitly retains second countability for both manifold and group. It calls `HSFormal.hilbertSmith`; the full 239-module import closure was not audited or built here.

**Transfer assessment:** quantized invariants can rule out hidden loss during repeated transformations. A storage invariant would still need a finite executable definition; no index-locator follows from the topological result. The independent formalization is a distinct proof, not automatic verification of OpenAI's sheaf-theoretic manuscript.

### 5.2 Complete Crouzeix inequality

[Original LaTeX](https://github.com/openai/math/blob/main/preprints/A-direct-proof-of-the-complete-Crouzeix-inequality-September-26-2026/build/main.tex), blob `5976502d77febf477933f36f6205c6e1aa6370ae`, was inspected for the main theorem and proof structure. It claims the constant-two bound for matrix-valued polynomials of arbitrary degree and both matrix dimensions. The proof uses positive boundary kernels, top singular vectors and Faber coefficient estimates; the scalar result is not identical to this complete matrix-valued statement.

[Scope 325](https://github.com/openai/math/blob/main/lean/docs/325.md) distinguishes finite, Hilbert-space and structural statements. [MColbrook/AIM's statement review](https://github.com/MColbrook/AIM/blob/main/problems/023-complete-crouzeix.md) identifies the same finite target and discloses that its review is AI-assisted and statement-level, without fresh kernel replay. This supports correspondence, not an independent reconstruction of the entire analytic proof.

**Transfer assessment:** positive representations can preserve cancellations lost by crude triangle inequalities. For exact state storage, an operator-norm bound neither supplies exact key identity nor bounds updates; use the method only after a concrete finite reduction.

### 5.3 Non-sofic groups and provenance

The August volume's algebraic construction is supported by independently authored follow-up work, including Fournier-Facio's [*A torsion-free non-sofic group*](https://arxiv.org/abs/2608.02025), and a [Sapienza research seminar](https://www.mat.uniroma1.it/en/node/5267) explicitly identifies reliance on Kun (2016) and Kun–Thom (2019). The August audit distinguishes reuse of a proof mechanism from line-by-line validation. This is a useful caution about originality: a new bridge between known hypotheses and conclusions can be substantive, but its components must be credited.

No direct finite storage algorithm was extracted. Infinite-group approximation obstructions are not cache-coherence or allocation results without an explicit reduction.

## 6. Research decisions justified by this audit

1. **Do not reject interdisciplinary work merely because the theorem concerns a different subject.** The unit-distance → sum-product → polynomial-image sequence is concrete evidence that methods can migrate.
2. **Do reject unjustified changes of computational model.** Real/algebraic existence, arithmetic instruction counts, infinite-dimensional constructions and circuit size must not be silently substituted for machine-word operations.
3. **Prefer an exact certificate or invariant whose verification is cheaper than reconstruction.** Count the bits required to store and maintain it, and test whether it survives updates.
4. **Measure construction, repair and adversarial costs as well as the query path.** Most apparent free maps above hide these costs.
5. **Separate new theorem, new proof, new bridge, and new implementation.** None implies the others.
6. **Use finite counterexamples before importing an entire theory.** Coefficient mass versus term count, noninjective polynomial maps, and unbounded coordinate-cover tables already eliminate several attractive but invalid migrations.

These are methodological findings. No original Nazo-State algorithm, benchmark result, or completed research conclusion is asserted by this source audit.

## 7. Reproducible next steps and remaining gaps

- For any theorem actually used by a candidate, pin a **commit** as well as the content blobs recorded above; fetch the exact proof import closure.
- Rebuild with the repository's Lean version and run `#print axioms` on the exact declaration. Run the source's comparator under its documented fresh-build/sandbox assumptions. Record statement correspondence separately.
- Expand the independent academic checks for the five-day-old tensor/LP claims; current explanatory posts are not substitutes.
- Read the omitted full argument before using any of the topology or analysis lemmas as premises.
- Audit the finite algorithm and prove the relevant reduction independently. None of the inspected source results has yet met that implementation gate.
- The survey is a broad, selected source audit, **not an exhaustive certification of all 2026 mathematics**. Other 2026 papers and the full October catalogue remain a continuing literature task.

