# Number theory source and transfer audit

Audit date: 2026-11-29. Subtask of the independent Nazo-State round-two number-theory/algebra study. No contemporary Nazo-State round-two candidate, branch, or issue was read for this audit. This file reports source inspection and mathematical analysis, not a local reproduction of the upstream Lean builds or a hardware performance result.

## 1. Current evidence changes the starting point

It would be incorrect to dismiss the November 2026 RH result merely because older references call RH open. There is a released Lean proof of Mathlib's RH statement and of GRH for **Dirichlet L-functions**, with substantial independent verification reports. This is stronger evidence than an unsupported proof announcement. It is also distinct from a complete human-reviewed journal exposition or a Clay prize decision.

The five checked statements cover ordinary RH; its expanded zero statement; nonvanishing for every Dirichlet character in Re(s)>1/2 except the principal character's pole; zeros in the open critical strip; and the primitive-character special case. They do not state GRH for arbitrary Hecke, Dedekind, or automorphic L-functions. `Classical.choice`, `propext`, and `Quot.sound` are the reported permitted axioms. Those standard foundations do not by themselves supply efficient executable algorithms.

### Source ledger

All URLs below were accessed during this audit. Source code URLs are immutable where a commit was obtained. A passing upstream check is attributed to its operator; no check was rerun locally.

| ID | Source and version | Evidence and limits |
|---|---|---|
| N01 | [Levent Alpöge, announcement](https://alpo.ge/remark.pdf), announcement dated 2026-11-20; live PDF | Primary announcement and sketch: theta lifts imitate multiplicity in a descendant of Stepanov's method. The document points to the Lean archive. Its broad prose must be narrowed to the formal theorem statements. |
| N02 | [lsernau/grh-lean](https://github.com/lsernau/grh-lean/tree/72fead102f663d5c7a407964a13dc0cf9d977207), 2026-11-25 | Pinned shortened formal artifact. Reviewed `Statements.lean`, `Main.lean`, `MainInequality.lean`, `OneSidedBound.lean`, `Data/Sizes.lean`, `Data/Existence.lean`, and relevant lattice definitions. The README says machine checks only and no complete human reading. |
| N03 | [Andrew Sutherland, MIT, original-proof verification](https://math.mit.edu/~drew/grh/), updated 2026-11-27 17:27 UTC | Independent build, axiom audit, kernel replay, independent kernels, and statement comparison are reported successful. Original Lean v4.33.1 / Mathlib `0df444a3`; complete export approximately 61.6 GB. Some bundled checker versions were incompatible, which is not a mathematical rejection. |
| N04 | [Sutherland, shortened-proof verification](https://math.mit.edu/~drew/shortgrh/), updated 2026-11-27 17:27 UTC | Both editions pass sandboxed comparator checks; compact edition passed on two machines. Lean v4.35.0 / Mathlib `56a00585`. One readable-edition run stopped for memory without a verdict; another completed. The top-level statements coincide, but equivalence of every changed Mathlib dependency across versions was not itself formally established. |
| N05 | [Michael Rubinstein, Waterloo, source and independent checks](https://www.math.uwaterloo.ca/~mrubinst/alpoge_claude_grh/), 2026-11-29 retrieval | Reports successful original and compact proof checks. Compact comparator passed all six kernels on 2026-11-26; Waterloo's run lacked a sandbox because of cluster policy. This is independent verification evidence, not this audit's own execution. |
| N06 | [Rubinstein, outline of shortened proof](https://www.math.uwaterloo.ca/~mrubinst/alpoge_claude_grh/rh-outline.pdf), PDF version **1.5.1**, 2026-11-27 | Forty-five-page study guide. Its landing page still calls it 1.5. It proves/sketches the analytic reduction and deductions; Theorems A, B, C are outlined and rely on the formal development. It is not a complete standalone proof of those inputs. |
| N07 | [Clay RH page](https://www.claymath.org/millennium/Riemann-Hypothesis/) and [prize rules](https://www.claymath.org/millennium-problems/rules/), current retrieval | RH page remains marked Active. Prize rules require qualifying publication, elapsed time, and general acceptance. Institutional status must not be confused with absence of a machine-checked proof artifact. |
| N08 | [Guth–Maynard, original paper v2](https://arxiv.org/html/2405.20552v2), 2026-04-07 revision; [Annals publication](https://annals.math.princeton.edu/2026/203-2/p06), published 2026-03-01 | Peer-reviewed large-value and zero-density bounds; initial research is from 2024, not a wholly new 2026 discovery. It bounds possible exceptions and does not prove their absence. A search surfaced third-party Lean claims, but their full dependency closures were not audited here. |
| N09 | [Alpöge–Furman](https://arxiv.org/html/2608.13637v2), arXiv v2 2026-08-19 (HTML internal date says August 24) | Unconditional asymptotic proportion bounds via finite Hermitian rank/trace and inertia. Main coefficients 2/3 simple-on-line and 5/6 distinct; optimized window gives about .67250 and .83625. A preprint and reported formalization, not journal acceptance established by this audit. |
| N10 | [Lamzouri](https://arxiv.org/html/2609.02882v2), 2026-09-08 | Independent mathematical route replacing the finite-matrix argument with a Hilbert-space inequality; also gives further proportion estimates. This is an independent proof route, not an independent local execution by this audit. |
| N11 | [Anthropic Zeta23 proof](https://github.com/anthropics/formal-math/tree/db8472ee0fe3ebea21765160a6e3a04f5eaba4c5/zeta23) | The old `zeta-23-lean` URL redirects to `formal-math/zeta23`. Inspected actual `RankTrace.lean`, challenge and verification documentation. Headline challenge `sorry`s are deliberately unproved reference statements; the corresponding solution must be checked separately. |
| N12 | [AxiomMath/ZetaZerosV2](https://github.com/AxiomMath/ZetaZerosV2/tree/1d7edeb4e67096f9da1b37cd4b763e8b73886655) | Read README and Hilbert proposition code. Uses Mathlib and Axiom's `PrimeNumberTheoremAnd` dependency, and reports local comparator acceptance. This audit did not reproduce it or certify its full dependency closure. |
| N13 | [Carter–Wegman, universal hashing](https://research.ibm.com/publications/universal-classes-of-hash-functions--1), JCSS 1979 | Prior-art boundary: randomized algebraic hash families and input-independent expected behavior are established techniques. A new number-theory motivation does not make their reuse original. |

### Reviewed Lean content identifiers

All `grh/` paths below are relative to the N02 pinned commit. These are Git blob hashes returned by the GitHub connector, not SHA-256 content hashes.

| Path | Git blob SHA |
|---|---|
| `grh/src/Statements.lean` | `1cd1bce93344065936b2b392b23306254e0785ef` |
| `grh/src/Main.lean` | `1adf4187a938510363cdb0dde0a6d628ff39c600` |
| `grh/src/New/Reduction/MainInequality.lean` | `97f83ab52b2feb420e952a2722b4cef454b9e579` |
| `grh/src/New/Reduction/OneSidedBound.lean` | `99e5240de112527b739068b692e5007720d310c1` |
| `grh/src/New/Reduction/Data/Sizes.lean` | `6007f8713e359ad70d320b6e7ce134cad278e424` |
| `grh/src/New/Reduction/Data/Existence.lean` | `04b419440e5a6dc097a63c51513dc2f2ed702c3b` |
| N11 `zeta23/Zeta23/LinAlg/RankTrace.lean` | `abc3f005da0c5daf59e22884d7d03757bfb27856` |
| N12 `ZetaZeros/Hilbert/Propositions.lean` | `0ac6da865aefc7616e1e69eb69038cd6f91db149` |

## 2. What the RH proof actually does

The directly inspected [main-inequality code](https://github.com/lsernau/grh-lean/blob/72fead102f663d5c7a407964a13dc0cf9d977207/grh/src/New/Reduction/MainInequality.lean) compares bounds on one corrected covolume. Many independent short integral forms give an upper bound; integrality, twists, and the product formula give a lower bound. A common main quantity cancels symbolically. The number of independent images is at least half the target dimension. After accounting for size, index, and covolume losses, the conclusion is

\[
m\,\mathrm{rem}\le f a (\log b)^5.
\]

This is a rigorous proof device for eliminating a common large term. It is not a theorem that a data structure may skip the work or memory occupied by that term.

The [one-sided-bound code](https://github.com/lsernau/grh-lean/blob/72fead102f663d5c7a407964a13dc0cf9d977207/grh/src/New/Reduction/OneSidedBound.lean) turns the inequality into an eventual bound on a smoothed prime sum. The weights involve the von Mangoldt function, a quadratic character, and a residue condition. A second, much larger cutoff is controlled by prime-number estimates, then a one-sided analytic criterion excludes zeros to the right of the line. None of these functions is an arbitrary key-distribution statistic.

### Constructivity and actual scale

The inspected [size file](https://github.com/lsernau/grh-lean/blob/72fead102f663d5c7a407964a13dc0cf9d977207/grh/src/New/Reduction/Data/Sizes.lean) proves, among other inequalities,

\[
\sqrt{x}\le m\le2\sqrt{x},\qquad x^5\le r\le3x^5,
\qquad x^{11}\le f\le q_1\le x^{12},
\]

\[
x^{1,000,000}\le x_1,\qquad x_1^{1,000,000}\le b,
\qquad (\log b)^{100}\le x.
\]

These are proof-scale requirements, valid sufficiently far out, not candidate data-structure complexity bounds. Instantiating the associated fields, spaces and lifts for a storage operation has no demonstrated feasible cost. The enormous shared main term is deliberately never evaluated in the proof. A logically valid existence theorem and a finite formula do not imply a fast construction; conversely, the use of classical axioms alone is not a proof that efficient extraction is impossible. The precise conclusion is that **this inspected proof chain does not provide an implementable storage primitive with useful resource bounds**.

Rubinstein's outline [N06] explains an additional useful distinction: a seesaw identity relates an infinite-looking chain to finite matrices, while the proof still needs global size/divisibility estimates and denominator control. Finite representability is a prerequisite for computation, not a favorable complexity estimate.

## 3. An executable subconstruction and its boundary

The [data-existence source](https://github.com/lsernau/grh-lean/blob/72fead102f663d5c7a407964a13dc0cf9d977207/grh/src/New/Reduction/Data/Existence.lean) contains an explicit finite combinatorial step. It encodes digit vectors on a common squared-radius sphere in base `L*H`, avoiding weighted three-term relations with positive weights whose sum is at most `L`. The file explicitly credits Behrend-type constructions, including Shapira 2006; it is not new to this study.

For a finite implementation, enumerate vectors in `{0,...,H-1}^d`, group by squared norm, choose a largest group, and encode each vector in base `L*H`. No carries occur in the permitted weighted relation; strict convexity of squared Euclidean norm forces the three vectors to coincide. Enumeration costs `O(d H^d)` integer work and can be performed exactly. The theorem supplies at least `H^d/(d H^2)` selected values in a universe of size `(LH)^d`; the guaranteed density is only `1/(d H^2 L^d)`.

The following are **our transfer deductions**, not claims in the RH paper:

* A no-arithmetic-progression address set does not imply a cache conflict-free address set. The three offsets `{0,4,9}` have no nontrivial three-term arithmetic progression, but two offsets have residue zero modulo four.
* Even two equal-norm vectors `(1,0)` and `(0,1)`, encoded in base `B`, give codes `1` and `B`; they collide modulo `B-1`. A condition on three-way algebraic relations does not control pairwise bank conflicts.
* Reserving all encoded addresses creates sparsity. Compressing them densely requires a rank/lookup map, whose cost must be included. Using the sparse codes merely as hash inputs falls back to an ordinary hash-table question.
* This construction remains interesting if the actual workload has a bounded three-term interference equation. No such equation has been established for general exact dictionaries, TTL, memory reclamation, or transactional visibility.

## 4. Partial results: useful inequalities, not automatic algorithms

[Guth–Maynard, Theorem 1.1, N08](https://arxiv.org/html/2405.20552v2) assumes coefficients `|b_n|<=1` and one-separated sample points in `[0,T]`. For a Dirichlet polynomial of length `N` exceeding `V` at `R` samples, it proves

\[
R\le T^{o(1)}(N^2/V^2+N^{18/5}/V^4+T N^{12/5}/V^4).
\]

Its proof uses singular values, cancellation, affine transformations and additive energy; its zeta zero-density consequence is not a uniform bound on arbitrary storage occupancy. Transferring it requires a proved embedding of the storage workload into that special oscillatory matrix, with all costs charged. We have no such embedding. Encoding every query as a Dirichlet-polynomial evaluation introduces substantial work without delivering the returned value or exact membership.

[Alpöge–Furman, Lemma 3.2, N09](https://arxiv.org/html/2608.13637v2) treats Hermitian `P,Q`, with `P` positive semidefinite, `rank(P)<=r`, and at most `b` positive eigenvalues of `Q`. Its inequality is

\[
r\ge2\operatorname{tr}P+4\operatorname{tr}Q-4b-\|P+Q\|_{HS}^2.
\]

The indefinite component matters in their proof. [Lamzouri, Proposition 2.1, N10](https://arxiv.org/html/2609.02882v2) obtains counting bounds from a normalized Fourier kernel of a compactly supported even function and a conjugation-invariant multiset. This removes the need for term-by-term positivity, but retains strong structural hypotheses.

### Exact storage specialization: a useful negative result

Our elementary specialization illustrates both applicability and lack of a new algorithm. Let bucket occupancies be integers `n_b>=0`, total `n=sum n_b`, and `E=sum n_b^2`. Then the number of singleton records `s` satisfies

\[
s\ge2n-E.
\]

Proof: for `t=0,1,2,...`, the singleton indicator is at least `2t-t^2`; sum over buckets. Inserting into a bucket of old size `t` updates `E` by `2t+1`; deleting updates it by `-2t+1`. This is an exact constant-time-maintainable collision-energy potential, but it is already the elementary occupancy second moment. It supplies neither a locator nor an improvement over explicitly maintained bucket counts. Calling it a “Riemann rank-trace index” would overstate novelty.

An effective-rank statistic can be excellent while one bucket is bad. With `n-t` singleton buckets and one bucket of size `t`, `E=n-t+t^2`. For `t` much smaller than `sqrt(n)`, `n^2/E` is close to `n`, yet that bucket still requires `t` work under a linear scan. Global spectral or average control alone does not establish a per-operation tail bound.

## 5. Candidate and falsification ledger

These are derivations for evaluation, not claims of originality or measured superiority.

### C-NT1: prime-distribution routing

**Proposal:** use a prime or character sequence whose discrepancy is certified by RH/GRH as a deterministic address generator.

**Failure:** prime-counting control concerns a specified arithmetic sequence. For any fixed reduction `h(x)=x mod p`, keys `a, a+p, ..., a+(k-1)p` all collide. For any finite deterministic map from a larger universe to fewer slots, a large fiber exists by pigeonhole. The theorem does not forbid an application from selecting that fiber. Randomizing a proven universal family addresses fixed-input expectations, but is established universal hashing, and adaptive adversaries need separate analysis. **Disposition:** reject direct transfer; no benchmark needed to refute the claimed worst-case guarantee.

### C-NT2: determinant-certified microdirectory

**Proposal:** map keys represented by length-`d` vectors over `F_p` to `h_t(x)=sum_j x_j t^j`, choosing a seed `t` that makes a small tile collision-free.

**Correctness derivation:** distinct keys have a nonzero difference polynomial of degree at most `d-1`, hence at most `d-1` bad seeds. For a tile of `k` distinct keys, at most `choose(k,2)(d-1)` seeds are bad. If `p` exceeds that quantity there exists a collision-free seed. Exhaustive seed search is finite; query arithmetic costs `O(d)` field operations. A separate lookup from the resulting field element to a tile position is still required unless the whole `p`-slot array is reserved.

**Cost and boundary:** finding a seed can cost `O(pkd)` with collision checks per attempt; changing the seed changes every tile address, so relocation is `Omega(k)` in the ordinary explicit layout. Reducing field outputs again to fewer slots loses the root-count guarantee unless re-proved. Variable-length arbitrary keys need a collision-free encoding or full-key equality; a lossy initial fingerprint cannot provide exactness. This is closely related to established polynomial universal/perfect hashing [N13], so it is a control candidate, not a certified novel result. A useful research extension would need to remove the relocation/space tradeoff while preserving exact membership.

### C-NT3: algebraic independence as concurrency independence

**Proposal:** use orthogonality, rank, or vanishing cross terms of update vectors to avoid synchronization.

**Counterexample:** updates `(1,1)` and `(1,-1)` are orthogonal over the reals yet both read/write both state cells. Their vector sums commute, but two separately visible writes do not provide atomic multi-state visibility. An algebraic invariant does not produce a linearization point, protect object lifetime, or make cache-line writes independent. **Disposition:** reject as a concurrency correctness claim; a concrete publication protocol is still required.

### C-NT4: compressed moment certificate for exact state

**Proposal:** maintain cardinality and a few power sums of keys and use equality of the summaries as an exact state or transaction certificate.

**Counterexample:** the distinct sets `{0,4,5}` and `{1,2,6}` both have cardinality three, sum nine and squared sum forty-one. Thus even two moments cannot certify equality of arbitrary three-element state. In a finite field, a summary of `r` field elements has only `p^r` possibilities, so it cannot distinguish every `k`-subset of a universe of size `U` whenever `binomial(U,k)>p^r`. Full equality or explicit collision handling is required. **Disposition:** reject exact-summary replacement. Probabilistic fingerprints may be filters with full verification, but change the analysis and are established prior art.

### C-NT5: Behrend sparse layout

**Proposal:** avoid short additive relations among memory locations using the constructive sphere step in the RH proof.

**Counterexample and cost:** the exact finite examples in §3 defeat cache-conflict claims; sparse-universe allocation or a compensating rank structure defeats any uncharged density advantage. **Disposition:** retain as a finite falsification experiment or specialized interference model; do not integrate into a general engine without a concrete workload equation.

## 6. Research implications and next executable checks

The present audit establishes no theorem that modern RH/GRH machinery makes general exact lookup, mutation, TTL, transactions, reclamation, or persistence faster. It identifies genuine new mathematics and examines particular proof components, while rejecting unsupported transfers with explicit semantic or cost counterexamples.

For the implementation phase, useful finite tests are: enumerate the sphere construction and its modular collisions; enumerate moment-summary collisions; evaluate polynomial seed-search cost and tile relocation, with full-key equality; and compare any candidate's arithmetic, bytes touched, and writes with a baseline under identical semantics. These checks may refute an attractive hypothesis cheaply. They cannot establish priority over prior art or replace isolated same-toolchain hardware measurements.

A continuing research direction should state the exact new finite combinatorial lemma it needs—e.g. simultaneous low probe count, constant expected relocation under insertion, near-minimal metadata, and exact collision detection. A new lemma, implementable algorithm, and verified cost bound would constitute progress. Rebranding a known hash family or amortized potential after a recent theorem would not.

## 7. Coverage and access limitations

* Full end-to-end upstream formal proofs were not personally replayed. Only the listed code paths and public verification evidence were inspected.
* Some raw GitHub URLs failed through web search; the GitHub connector successfully retrieved pinned UTF-8 code instead. The `www.math.uwaterloo.ca` PDF URL succeeded where the host without `www` initially failed.
* The study guide is a changing document; the PDF's observed version is 1.5.1 even though its index says 1.5. Upstream URLs and dates are retained to avoid silently combining versions.
* Search results for third-party Guth–Maynard Lean formalizations were not treated as verified evidence. No sweeping assertion that no other result exists is made.
* BSD/Hodge and unrelated algorithm prior art are handled by other subtasks of this same independent study. This file does not infer their status from RH.
