# Complexity literature audit and executable construction notes

Date cutoff: 2026-11-29 (Asia/Shanghai). This is one literature work package of the independent round-two complexity study. No other round-two Nazo-State candidate branch or issue was read. Source inspection, local finite checks, a reported upstream machine check, and an independent mathematical review are different evidence levels throughout this file.

## 1. Findings that change the research premises

There are substantive 2026 ETH-refutation and VP/VNP-separation manuscripts with accompanying Lean developments. It would be incorrect to dismiss these from older background knowledge. It would also be incorrect to identify a repository label with completed independent review, or to carry a paper's sharper quantitative bound over to a weaker formal endpoint.

For this work, the most directly executable recent construction is the robust information retrieval primitive in Mazor and Pass's geographic information retrieval (GIR) paper. Its finite linear identity can be checked independently of the full ETH proof. Below we derive its exact update and decoding costs. Those costs rule out a straightforward replacement for an ordinary point lookup in the equal-cost word-probe model, but leave narrower locality/erasure and workload-dependent questions open.

The new thin-matrix-product algorithm is also relevant to the methodology: computation can be restricted to demanded outputs while sharing encodings. Its theorem is about static matrices with preprocessing, not an arbitrary mutable key/value dictionary. Its online query result must not be mistaken for an online update result.

## 2. ETH and SAT: theorem, model, and formalization

### C01. OpenAI's October 25 ETH manuscript

[Original TeX](https://github.com/openai/math/blob/main/preprints/The-Exponential-Time-Hypothesis-is-False-October-25-2026/build/main_full_version.tex), dated October 17, revised October 25, 2026. Inspected: Theorem 1.1, technical overview, common counting routine, sparse-check and greedy-hash lemmas, Proposition 6.4, and arithmetic/space discussion; not a line-by-line audit of all imported appendices.

The manuscript states deterministic exact counting for each fixed clause width k, polynomial bit space, and time (n+m)^{O_k(1)} 2^{O_k(n log log n / sqrt(log n))}. At fixed clause density the exponent improves to O_{k,D}(n/sqrt(log n)). The interpolation route has an additional log log n factor. Its mechanism uses low-degree replacement forms, bounded shared measurements, Taylor recovery, sparse parity tests and disjoint sparsification. Crucially, a fixed-width result is not a uniform small-exponent result for width growing arbitrarily with n. Refuting an assumption removes that assumption's support for a lower bound; it does not automatically produce a faster algorithm for every problem to which SAT previously reduced. A reduction in the useful direction, with controlled instance size, is still needed.

### C02. OpenAI's actual formal endpoint

[Scope note](https://github.com/openai/math/blob/main/lean/docs/378.md), [comparator statement](https://github.com/openai/math/blob/main/lean/ComparatorChallenges/SubexponentialSAT.lean), [proof endpoint](https://github.com/openai/math/blob/main/lean/OAI/Algorithms/SubexponentialSAT/SqrtLogSpace/Final.lean). All three files were directly inspected. Blob identities are recorded in complexity-urls.json.

The scope is the weaker interpolation exponent n(log log n)^2/sqrt(log n), with polynomially many visited tape cells at every execution prefix. The statement defines a finite primitive multitape machine, exact Boolean CNF semantics, a canonical finite-set encoding including n, and a finite binary count output. Its runtime has a polynomial factor in encoded length L; it is not a unit-cost arithmetic oracle. The comparator challenge intentionally contains an unproved placeholder. The corresponding Final.lean endpoint imports and applies proofs; the challenge placeholder alone is not evidence of a hole in that proof. We did not rebuild the transitive dependency closure or run Comparator/nanoda, and do not claim to have locally certified it.

### C03. Anthropic's separate ETH development

[README](https://github.com/anthropics/formal-math/blob/main/eth/README.md), [MainResults.lean](https://github.com/anthropics/formal-math/blob/main/eth/MainResults.lean), [paper](https://github.com/anthropics/formal-math/blob/main/eth/paper.pdf). Directly inspected README and the complete statement file; full proof closure not rebuilt.

The formal MainTheorem chooses one finite-alphabet Mathlib TM2 machine and constant before k and the input. It counts, for k>=1, n>=4, m>=2, with all variables occurring and no duplicate clause lists, within 2^{O(min{km/sqrt(log m), k^2 n log log n/sqrt(log n)})} steps. The separate ETH predicate uses the infimum of achievable exponents for 3-SAT. Normalization and machine-model translation to the usual formulation must be accounted for; the statement file explicitly discusses that boundary. This MainTheorem does not itself assert polynomial workspace. The repository describes Lean 4.33.1, an axiom printout, Comparator and a second kernel, but these checks were not rerun here.

### C04. Independent examination, rather than a blanket verdict

[UC San Diego, November 19](https://today.ucsd.edu/story/computer-scientists-facilitating-an-independent-review-of-a-high-profile-open-ai-and-anthropic-resul) identifies Impagliazzo, Paturi and Williams as facilitating independent examination. [Their discussion site](https://ethdiscussion.blog/2026/11/01/announce-your-results/) contains individual replication, bridge and consequence announcements. A public comment is its author's report, not automatically the working group's verdict. This audit did not locate a final group verdict through the cutoff.

[Mazor and Pass, ECCC TR26-347](https://eccc.weizmann.ac.il/report/2026/347/) is a human-authored alternative derivation, dated November 25 and published November 27. It is stronger independent mathematical engagement than a news summary, but its existence does not mean this audit has verified every line of either laboratory's proof. The paper discloses extensive AI assistance. No corresponding Lean project was located in the targeted search.

### C05. Practical constants and a separate PPSZ result

[Dias and Lima, arXiv:2611.00517](https://arxiv.org/abs/2611.00517) is a separate preprint analyzing constants and restricted interpolation costs. Its reported crossover estimates are proof-bound analyses, not universal lower bounds on every future implementation. We inspected its abstract and theorem context, not its complete proof. We therefore do not use its enormous numerical thresholds as independently established measurements.

[Jiang and Cai, arXiv:2607.10697v2](https://arxiv.org/abs/2607.10697v2), revised October 27, analyzes unchanged PPSZ: randomized O*(1.306969598^n) for Unique-3-SAT and O*(1.307031578^n) for general 3-SAT. The improvement is in the analysis, using correlated auxiliary order distributions and an LP certificate, not a new implementation. This remains useful as a contrast between improved proofs and actual runtime improvements. No Lean endpoint was located in this audit.

## 3. GIR/RIR: a construction that can be implemented and falsified locally

### 3.1 Source scope

[Mazor and Pass PDF](https://eccc.weizmann.ac.il/report/2026/347/download/), Sections 3 and 5, Definition 5, Theorems 6 and 8, pages 7-8 and 12-15. The source constructs an address assignment for a request graph fixed in advance with maximum degree three on both sides. The address metric is Hamming distance in [g]^u. A small public linear hint permits exact recovery from geographically close entries. RIR supplies the building block using k-subsets of a 2k-element ground set and truncated disjoint-set sums. Section 5 explicitly relates it to index coding. Its small-hint theorem takes sufficiently large k for the chosen delta; small examples need not meet that inequality. It contains no theorem giving constant-time arbitrary insertions, changed request graphs, concurrency, reclamation, TTL or persistence.

### 3.2 Independently derived finite formulation

The rest of this section is our own derivation and finite verification of operational costs from that building block, not a claim to invent the source construction or to prove the full ETH result.

Let Omega be the k-subsets of [2k], with L = binom(2k,k). A database consists of D_T for T in Omega. Choose an integer 0<=d<k. For every U subset of [2k] with |U|<=d, maintain

    h_U = sum(D_T : T in Omega, T intersect U = empty).

There are exactly

    H(k,d) = sum_{i=0}^d binom(2k,i)

stored hint coordinates. No matrix inversion is needed to build this form.

For a requested S in Omega, put j(S,T)=|S minus T|. The following aggregated decoder is exact:

    D_S = sum_{U subset S, |U|<=d} (-1)^|U| h_U
        + (-1)^(d+1) sum_{T in Omega, j(S,T)>d}
                          binom(j(S,T)-1,d) D_T.                 (R1)

Proof. Expand the first term and collect the coefficient of D_T. It equals

    sum_{i=0}^{min(d,j)} (-1)^i binom(j,i).

For j=0 this is one. For 1<=j<=d it is zero. For j>d, the alternating-binomial identity makes it (-1)^d binom(j-1,d), canceled exactly by the second term of (R1). Since S,T have equal cardinality, j=0 exactly when S=T. Thus every coefficient is the desired Kronecker delta. The identity uses only addition and integer scalar multiples, so it holds in any abelian group; it does not require division or a randomized fingerprint.

### 3.3 Exact costs of the explicit maintained-hint representation

A change D_T <- D_T + Delta changes h_U exactly for U subset of the k-element complement of T. Consequently the nonzero update fanout is

    F(k,d) = sum_{i=0}^d binom(k,i).                              (R2)

This is an exact count for the representation that explicitly maintains every h_U. It is not a lower bound against every possible compressed or lazy representation.

The first term in (R1) reads F hint values. There are binom(k,j)^2 slots T at distance j from S. The second term has

    A(k,d) = sum_{j=d+1}^k binom(k,j)^2                           (R3)

nonzero terms over the integers or rationals. With precomputed supports, the decoder has F+A distinct value reads, plus metadata and arithmetic. A point update uses at least F hint read-modify-writes plus the original-slot write in this explicit representation. Building hints directly takes L*F contributions. Avoiding support precomputation substitutes enumeration/combinatorial-index work; it cannot make those nonzero contributions disappear.

These are the costs of a deduplicated decoder: evaluating every missing h_U separately would re-read some D_T values many times and is worse. Accumulation must use exact bounded arithmetic or a proved modular representation; integer overflow is not a valid optimization.

For binary D, h_U lies in [0,L]. A safe fixed-width encoding bound for the stored integer hints is H*ceil(log2(L+1)) bits. For unsigned b-bit words, a safe coordinate width is ceil(log2(L*(2^b-1)+1)); this exposes the distinction between a hint coordinate and a CPU word.

### 3.4 XOR-word specialization

Map (R1) to the additive group of b-bit words with XOR. Signs disappear and even binomial coefficients become zero. Store each h_U as XOR of the relevant words. This yields an exact finite word-code variant, with H extra b-bit words, update fanout F, and

    A_2(k,d) = sum_{j>d, binom(j-1,d) odd} binom(k,j)^2

far-word reads. This is a direct algebraic specialization, not an originality claim. Its space bound H/L is different from the original rational-hint encoding argument. It recovers a value by computation and therefore does not provide a borrowed zero-copy reference to arbitrary stored Rust V.

### 3.5 Exact small cases

Counts were computed with integer binomial arithmetic. Query reads exclude address metadata; update fanout excludes the original data-slot write.

| k | d | L data slots | H hints | F update fanout | A far integer reads | F+A integer reads | A_2 far XOR reads | F+A_2 XOR reads |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 0 | 6 | 1 | 1 | 5 | 6 | 5 | 6 |
| 3 | 1 | 20 | 7 | 4 | 10 | 14 | 9 | 13 |
| 4 | 1 | 70 | 9 | 5 | 53 | 58 | 37 | 42 |
| 4 | 2 | 70 | 37 | 11 | 17 | 28 | 17 | 28 |
| 6 | 2 | 924 | 79 | 22 | 662 | 684 | 625 | 647 |
| 8 | 3 | 12,870 | 697 | 93 | 8,885 | 8,978 | 4,901 | 4,994 |
| 8 | 6 | 12,870 | 14,893 | 247 | 65 | 312 | 65 | 312 |

These are algebraic test parameters. They are not all parameters satisfying the original delta<1/2 and short-hint conditions. In particular, k=4,d=1 corresponds to q=2 and would require delta>=1/2 in the source's q=floor(delta*k) choice.

For the source-aligned choice delta=1/4, d=k-floor(k/4)-1, explicit integer-hint encoding behaves as follows. Logarithms in the table are floors; no enormous database was allocated.

| k | d | floor(log2 L) | floor(log2 H) | floor(log2 F) | floor(log2 A) | H*ceil(log2(L+1))/L | <=1/4? |
|---:|---:|---:|---:|---:|---:|---:|:---:|
| 4 | 2 | 6 | 5 | 3 | 4 | 3.700000 | no |
| 8 | 5 | 13 | 12 | 7 | 9 | 7.489510 | no |
| 16 | 11 | 29 | 27 | 15 | 21 | 11.809670 | no |
| 32 | 23 | 60 | 58 | 31 | 46 | 10.059268 | no |
| 64 | 47 | 124 | 118 | 63 | 97 | 2.996140 | no |
| 128 | 95 | 251 | 240 | 127 | 200 | 0.112201 | yes |
| 256 | 191 | 507 | 484 | 255 | 407 | 0.000071965 | yes |

This establishes a finite witness that the advertised short hint can coexist with an enormous explicit block and update fanout. It does not prove that k=128 is the first valid parameter or that alternative constructions cannot improve these values.

### 3.6 Finite validation and a minimal reproducible checker

We checked all (S,T) coefficients for (k,d) in {(2,0),(2,1),(3,1),(3,2),(4,1),(4,2),(5,2)}: 74,176 basis pairs, all equal to [S=T]. By linearity, a basis check establishes the full finite identity over integers and every quotient ring for each tested parameter pair. It does not establish implementation memory safety, concurrent correctness or the general theorem beyond the mathematical proof above.

The essential checker can be reproduced without any external package:

    from itertools import combinations
    from math import comb
    for k, d in [(2,0),(2,1),(3,1),(3,2),(4,1),(4,2),(5,2)]:
        slots = [sum(1 << i for i in s)
                 for s in combinations(range(2*k), k)]
        hints = [sum(1 << i for i in u)
                 for r in range(d+1)
                 for u in combinations(range(2*k), r)]
        for s in slots:
            for t in slots:
                low = sum((-1)**u.bit_count() for u in hints
                          if u & s == u and not (u & t))
                j = (s & ~t).bit_count()
                high = (-1)**(d+1)*comb(j-1,d) if j > d else 0
                assert low + high == int(s == t)

### 3.7 Consequences for the proposed state engine

In a model where a directly indexed word read costs one probe, this explicit decoder cannot improve a lookup's probe count: F>=1 and A>=1 for d<k, and XOR pruning still retains the j=d+1 layer. A new arbitrary key must also be mapped to its slot. GIR does not supply that dictionary mapping for free.

The address promise is Hamming proximity across many possible coordinate partitions. It does not itself supply a one-dimensional array embedding with fewer cache lines or fewer NUMA transfers. To claim locality savings one must specify the placement, resident hint copies, read/write workload, cache-line size and transfer costs, then compare against ordinary replication and direct indexed loads.

An atomic update of D_T with F>1 dependent hints is a multi-location update. A reader mixing old and new hints can violate (R1). A concurrent implementation must synchronize the dependent read set or provide a proven consistent snapshot; per-word atomics alone do not establish a linearizable recovered value. Deferring hint updates saves immediate work but forces readers to account for pending deltas, shifting rather than eliminating the required information.

Thus the immediate research result is an explicit dynamic-cost accounting and falsifiable special-case prototype target, not a general new state-store algorithm. Plausible surviving questions concern immutable snapshots, erasure recovery, fixed access graphs and read-heavy placement; each changes the operational setting and must be labeled when compared with the baseline.

## 4. 3SUM, APSP and thin products

### C06. Original algorithm and data-structure theorem

[Alman and Vassilevska Williams, arXiv:2610.06783v1](https://arxiv.org/abs/2610.06783v1), [full HTML](https://arxiv.org/html/2610.06783v1). Inspected: Sections 1, 2.2, 2.4, 4.1-4.4, conclusion and formalization statement. On a word RAM with polynomially bounded integer inputs, thin product entries are computed by sharing encodings and pruning a tensor recursion. Theorem 24 preprocesses fixed N-by-D and D-by-N matrices in O(N^2 log^2(D)/D^gamma) time/space and answers a subsequent entry query in O(D^q log D), for each fixed epsilon<ln(4)/(5ln(10)), q>0, and some gamma>0, with D<=N^epsilon. The construction partitions large-order recursive leaves into shared boxes. It proves no dynamic matrix-update bound. Theorem 22 includes 3SUM O(n^1.9992) and APSP/min-plus O(n^2.99942), with an earlier-route slightly weaker exponent. Sections 5 and the conclusion distinguish real-input reductions, hinted OMv, ordinary OMv, and problems having reductions in the wrong direction for a speedup.

### C07. Formal scope and human engagement

[Lean scope README](https://github.com/anthropics/formal-math/blob/main/3sum-apsp/README.md), [EndStatement.lean](https://github.com/anthropics/formal-math/blob/main/3sum-apsp/EndStatement.lean). The short endpoint defines word-RAM programs and five integer-input claims. It fixes the magnitude exponent before the program and a sufficient O(log n) word size. The README lists proved machine statements separately from mathematical identities and conditional running-time implications. It expressly excludes machine-time proofs for the real-input results, Section 5.1 bounds and some printed reductions. Claimed program existence is not an optimized extracted executable. We inspected the statement/scope but did not rebuild the closure.

[Cornell's October 26 seminar](https://www.cs.cornell.edu/events/theory-seminar/truly-subquadratic-3sum-and-truly-subcubic-apsp-triangles-sparse-lopsided-graphs) and [IAS's announced November 30 seminar](https://www.ias.edu/math/csdm) describe Alman and Vassilevska Williams's involvement in understanding and writing the algorithm. The IAS event was still future at this audit's cutoff; it is not evidence that a talk or subsequent validation had already occurred.

Our transfer assessment: a returned matrix entry is a derived aggregate, so computation below the D-term dot-product cost is meaningful. A stored arbitrary key's payload already has an expected O(1) dictionary route. Re-encoding it as a matrix product adds a maintenance problem unless a real repeated aggregate workload can amortize preprocessing. Skipping unneeded algebraic branches is a useful research idea, but naming it lazy reading is not a novel theorem.

## 5. VP/VNP and algebraic complexity

### C08. OpenAI's November 23 separation

[Manuscript](https://github.com/openai/math/blob/main/preprints/VP-and-VNP-are-different-November-23-2026/build/Paper.tex), [README](https://github.com/openai/math/blob/main/preprints/VP-and-VNP-are-different-November-23-2026/README.md), [exact separation endpoint](https://github.com/openai/math/blob/main/lean/OAI/Computability/VPVNP/ClassSeparation.lean). Inspected the statement, strategy, exact endpoint, Separation.lean and the class-equivalence bridge. The paper states a border-circuit exp(Omega((log n)^(5/4))) lower bound over every field for an explicit VNP family, transferring to Hamiltonian cycle and permanent except characteristic two for the latter. The inspected exact Lean endpoint is a superpolynomial separation; it must not automatically be cited as the full quantitative border theorem. The proof's geometric wire-cost dichotomy, replay/diagonalization and boundary-residue machinery are lower-bound tools. Their local algebraic computation is free in the wire-cost model, which is not a CPU cycle model. The November 24 successors were subsequently inspected to the limited extent recorded in C11-C14; no complete successor-paper certification is claimed.

### C09. Anthropic's November 23 separation

[Primary paper record](https://hexagonmath.org/2611.00954v1), [README](https://github.com/anthropics/formal-math/blob/main/vp-vnp/README.md), [Statement.lean](https://github.com/anthropics/formal-math/blob/main/vp-vnp/Statement.lean). The statement file was read in full. It defines actual formal polynomial computation by binary arithmetic gates, counting inputs/constants as gates; a bound m^{c(log_2 m)^(1/3)} for Hamiltonian cycle over all fields and permanent outside characteristic two; a Laurent-series approximation variant; and VP proper-subset VNP. The threshold may depend on characteristic. The README says no human mathematician had checked the proof and provides independent-kernel checking instructions. We did not execute them. This is evidence of an explicit, checkable claim; the missing local rebuild is not a mathematical disproof. Arithmetic polynomial identity over a field is different from Boolean evaluation, so neither separation establishes P!=NP or a dictionary cell-probe lower bound.

### C10. Other current algebraic results worth tracking

[Chukhin, Gajulapalli, Golovnev and Mihajlin, ECCC TR26-313](https://eccc.weizmann.ac.il/report/2026/313/) gives an unconditional disjunction between a strong Boolean circuit lower bound and a constant-free integer VP/VNP separation. Its fixed-finite-field low-degree PIT algorithm is O(s t^{d-1}); stronger hypothetical PIT savings imply other lower bounds. We inspected the original PDF's result statements/overview. The disjunction must not be reported as either individual alternative being settled. No Lean development was located.

[Arvind and Joglekar, ECCC TR26-300](https://eccc.weizmann.ac.il/report/2026/300/) states factor closure for noncommutative VP over every field, using weighted automata with replacement labels, with O(s D^3) left/right-factor circuit-size bounds. This was abstract-level triage only. Existence of a small factor circuit is not, without reading the constructive theorem and input assumptions, a uniform fast factorization algorithm or state-store optimization.

### C11. November 24 hierarchy successor: graphs as explicit polynomials

[Paths, trees and grids separate Valiant's hierarchy, introduction](https://github.com/openai/math/blob/main/preprints/Paths-trees-and-grids-separate-Valiants-hierarchy-November-24-2026/build/intro.tex), [models](https://github.com/openai/math/blob/main/preprints/Paths-trees-and-grids-separate-Valiants-hierarchy-November-24-2026/build/models.tex), [family scope 379](https://github.com/openai/math/blob/main/lean/docs/379.md). These files were read in full; the rest of the manuscript and the hierarchy proof dependency closure were not audited.

The construction is a graph state sum, not a key-value storage API. For a loopless multigraph G=(V,E) and q edge states, give vertex v an independent formal variable X_{v,alpha} for each assignment alpha to its incident edges. Define

    Z_{G,q}(X) = sum_{a in [q]^E} product_{v in V} X_{v,a restricted to E(v)}.

The paper claims VF strictly contained in VBP strictly contained in VP strictly contained in VNP over every field. Its explicit witnesses use q=n: an n-by-n grid for circuit hardness, a complete binary tree with floor(log2(2n)) levels for branching-program hardness, and an n-vertex path for formula hardness. The stated degree-component border lower bounds are, respectively, n^{Omega((log n)^(1/12))}, n^{Omega(sqrt(log log n))}, and n^{Omega(log log n)}. The formula bound is also transferred to the determinant. Scope 379 states that the exact hierarchy inclusions and the grid's exclusion from polynomial border circuits are formalized, but expressly says the grid's displayed quantitative exponent is not. We have not independently replayed that assertion in Lean.

The proof construction assigns one Euclidean price to many terms whose low-rank partitions differ. Each graph edge is an equality constraint; its two terminals occupy opposite directions on a separate coordinate axis. An auxiliary pair of sites can supply a rank-R cut with a shared R-valued label. Moving these sites gives a transport saving controlled by cut boundaries. Grids use balanced cuts, trees use a prescribed number of vertex groups, and formulas on paths use nested cuts at multiple scales. This is more informative for transfer than simply citing VP!=VNP: it suggests an explicit accounting of what shared summaries must communicate across varying read sets. It does not give a dynamic dictionary representation, an efficient method to discover the best placement, or a hardware communication bound without additional bridges.

The introduction also states a graph-family classification for one polynomial bound uniform in |V|+q: formulas require bounded maximum degree and bounded connected-component order; ABPs require bounded cutwidth; circuits require bounded treewidth and maximum degree. These are manuscript claims about independent-variable state sums. No inference to arbitrary mutable state stores or to all tensor-network implementations is made here.

### C12. November 24 Hamiltonian cycle/permanent successor

[Introduction](https://github.com/openai/math/blob/main/preprints/Circuit-lower-bounds-for-Hamiltonian-cycle-and-the-permanent-November-24-2026/build/intro.tex), [computational model](https://github.com/openai/math/blob/main/preprints/Circuit-lower-bounds-for-Hamiltonian-cycle-and-the-permanent-November-24-2026/build/model.tex), and scope 379 were inspected. The manuscript strengthens the displayed lower bound to

    exp(c * (log N)^2 / (log log N)^2),

with absolute c>0 and a threshold depending only on the field characteristic. This applies to directed Hamiltonian cycle over every field and permanent outside characteristic two. Gates perform binary addition, subtraction or multiplication; variables and scalar inputs are free. The lower bound allows arbitrary intermediate degrees and Zariski limits of the degree-N output component, over an algebraic closure. It therefore concerns a stronger approximation model than exact arithmetic computation. The source also states sparse-support versions with at most three incoming/outgoing graph edges or three matrix entries per row/column.

Scope 379 expressly limits the formalized Hamiltonian-cycle/permanent endpoint to eventual superpolynomial exact gate complexity, with a common threshold in each characteristic. The sharper displayed degree-component border lower bound remains unformalized. The signed path-count witness P_n^star has a separately stated 2^{c(log2 n)^(5/4)} exact lower bound derived from border hardness. These distinct objects and rates must not be combined into one purported Lean theorem.

The proof splits according to whether a field characteristic admits a uniform nonlinear Poincare inequality for bounded-degree expander placements in the relevant wire metrics. Failure yields a placement making every low-rank term cheap while exterior/minor tensors stay expensive. The other case permits tensor-network compression; a clocked signed-count computation replays its own count and adds one to derive a contradiction. Residues and Cartier operators handle poles at border limits. These are promising tools for lower-bound reasoning, but no finite fast storage algorithm follows merely from existence of the geometric prices or the dichotomy.

### C13. Matrix multiplication: exact source model and unresolved version alignment

[November 24 README](https://github.com/openai/math/blob/main/preprints/The-matrix-multiplication-exponent-is-nine-fourths-November-24-2026/README.md), [main](https://github.com/openai/math/blob/main/preprints/The-matrix-multiplication-exponent-is-nine-fourths-November-24-2026/build/main.tex), [introduction](https://github.com/openai/math/blob/main/preprints/The-matrix-multiplication-exponent-is-nine-fourths-November-24-2026/build/intro.tex), [consequences](https://github.com/openai/math/blob/main/preprints/The-matrix-multiplication-exponent-is-nine-fourths-November-24-2026/build/consequences.tex), [scope 107](https://github.com/openai/math/blob/main/lean/docs/107.md), [Comparator statement](https://github.com/openai/math/blob/main/lean/ComparatorChallenges/MatrixExponent.lean), and [ExactExponent proof endpoint](https://github.com/openai/math/blob/main/lean/OAI/LinearAlgebra/SpectralBooks/ExactExponent.lean) were read. The endpoint contains proof terms for square_exponent, dual_exponent and rectangular_exponent, rather than only challenge placeholders. Its imported closure has not been audited or executed here.

The main paper claims square exponent omega=9/4 over every field and a finite-size lower bound ceil(n^(9/4)/2) for nonscalar multiplication/division gates. The scope marks the latter finite-size corollary as unformalized. Scope 107 and the endpoint additionally state dual exponent alpha=1/2 and an exact rectangular formula. The formal model is explicit: constants and input gates have cost zero; binary +, -, and * gates each cost one; register programs must compute a formal polynomial identity, even over finite fields. For every epsilon>0, an admissible exponent permits a constant C such that for every size N there exists a correct program of cost at most C*N^(tau+epsilon). This is a nonuniform arithmetic existence definition. It supplies neither circuit-generation time nor finite-word bit cost, instruction latency, memory traffic or an implementation executable on a CPU.

For nonnegative weights sorted x>=y>=z, the claimed exact formula is

    omega = x + y + max((x+y)*z - x*y, 0)^2 / (4*x*y*z),

with the formal definition taking nonnegative parts of input weights and a zero correction on coordinate planes. At (1,1,1) it gives 9/4; at (1,1,t) the correction first becomes positive for t>1/2.

**Version/scope issue remains open at this checkpoint.** The paper introduction and consequences.tex state only 1/2<=alpha<=2/3. Their rectangular rank argument combines three cyclically permuted tensors and the square bound; it does not establish the endpoint's complete rectangular formula. The README acknowledges that the formal scope contains further dual/rectangular results, so the difference is not by itself evidence of a mathematical contradiction. However, the exact relationship between those stronger formal claims, the September 24 predecessors, the November 24 geometry paper and the proof dependency versions has not been reconstructed. This memo therefore records the different statements rather than presenting them as one fully reconciled paper version.

The next comparison must trace ExactExponent.lean through MatrixExponent/Integral/RingFormula.lean, SpectralBooks/DualExponent.lean, SpectralBooks/RectangularCircuitModel.lean and SpectralBooks/SquareRankModel.lean; compare formalOmega_eq_integral, omega_eq_and_rigidity, Rectangle.dual_square and Integral.exponent_eq to the predecessor manuscripts; and pin a repository commit plus dependency lock. File blob hashes alone do not establish that all inspected files belong to the same checkout. No independent expert verdict or local kernel replay for these new claims was established in this work package.

### C14. Fourier/integer multiplication: adjacent scope findings, not a completed proof audit

Scope 379 also claims lower and upper bounds with logarithmic exponent 1/2 for finite-group Fourier transforms in a binary weighted-linear gate model. It requires an admissible field containing the needed roots of unity, with the group order invertible. Its polynomial-multiplication upper bound uses integer-coefficient circuits that specialize to all fields; the corresponding matching product lower bound is explicitly unformalized. These arithmetic circuit statements do not include numerical conditioning, floating-point error, register pressure, or a uniform fast transform implementation. Only the scope was inspected in this work package; the full Fourier papers and proof endpoints remain pending.

For integer multiplication, that scope describes one fixed deterministic multitape Turing machine writing all 2n product bits in n*(log n)^(1/2+o(1)) worst-case time while visiting O(n) cells. It labels the matching Omega(n*sqrt(log n)) lower bound conditional on Weak ETH, defined there to prohibit deterministic 3-SAT in 2^{O(v^(1-eta))}*L^{O(1)} for every fixed 0<eta<1. This stronger prohibition of a stretched-exponential algorithm can coexist with the ordinary ETH refutation's 2^{o(v)} rate. The distinction is essential: the conditional lower bound is not made unconditional by the new SAT work, nor immediately refuted by it. The claim determines an infimum logarithmic exponent and leaves attainment at exactly 1/2 open. Division and integer square-root counterparts are listed as unformalized. The detailed machine comparator and proof closure have not yet been checked here.

## 6. Evidence gaps and next source work

1. Rebuild selected Lean targets at pinned repository commits and print the trusted axiom closures. Blob hashes below record what was inspected; they do not substitute for a whole-repository commit and dependency lock.
2. Complete the November 24 successor audits. C11-C14 preserve inspected source and formal-scope differences; the hierarchy proof closure, stronger quantitative border proofs, Fourier/multiplication machine claims and matrix rectangular-version alignment remain unfinished. In particular, do not cite the November 23 paper alone as the latest VP/VNP result.
3. Read the complete independent ETH/GIR proof and check its asymptotic parameter accounting. The local (R1)-(R3) argument does not depend on that accounting and is already independently established.
4. For thin products, inspect the concrete box supports under single input-coordinate changes; no update cost follows from Theorem 24's query time.
5. Any practical comparison must include support metadata, allocations, preprocessing, hint refresh, serialization and consistency costs. A table of arithmetic exponents cannot replace those measurements.

No original state-store complexity breakthrough, practical speedup, full-paper certification, or independent peer-review completion is claimed by this work package.
