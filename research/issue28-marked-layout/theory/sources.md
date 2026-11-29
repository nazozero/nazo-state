# Primary-source comparison for the move finder

Issue [#28](https://github.com/nazozero/nazo-state/issues/28), 2026-11-29.
Only immutable parent evidence was read from other project research. External
sources below were opened directly; no claim is made that all literature has
been exhausted or that any large proof assistant project was rebuilt.

## Inspected primary sources

| Source | Portions inspected | Consequence for this work |
|---|---|---|
| Jesús A. De Loera, Raymond Hemmecke, Shmuel Onn, Robert Weismantel, *N-fold integer programming*, Discrete Optimization 5 (2008), [DOI](https://doi.org/10.1016/j.disopt.2006.06.006), [author PDF](https://www.math.ucdavis.edu/~deloera/RECENT_WORK/nfold1.pdf) | Section 4, Proposition 4.1 and Theorem 4.2; relevant conformal-decomposition argument in Section 3 | Fixed-block Graver support stabilization and finite catalogue lifting are inherited mathematics. The `N^g` construction enumerates all placements; it is not a contemporary optimal algorithm. |
| Raymond Hemmecke, Shmuel Onn, Lyubov Romanchuk, *N-fold integer programming in cubic time*, [arXiv:1101.3267v1 PDF](https://arxiv.org/pdf/1101.3267v1) | Section 3, Lemma 3.1, Definition 3.3, Lemma 3.4 and surrounding algorithm description | A fixed finite partial-sum set and a layered dynamic program already avoid explicit enumeration of every Graver placement. The paper's fixed-step search scans the blocks; its result prevents presenting the elementary placement enumeration as the best known method. |
| Christoph Hunkenschröder, Martin Koutecký, Asaf Levin, Tung Anh Vu, *(Near)-Optimal Algorithms for Sparse Separable Convex Integer Programs*, [arXiv:2505.22212v1](https://arxiv.org/html/2505.22212v1), [journal version](https://doi.org/10.1007/s10107-026-02341-5), published 18 March 2026 | Section 6, Definition 6, Lemma 6 and its proof; Appendix A, Lemma 7 | This paper already maintains a convolution tree for sparse integer moves, with parameter-dependent initialization, logarithmic update dependence on variable count, and query cost independent of that count. Its sorting reduction limits simultaneous cheap initialization and exact weighted selection in the comparison model. |

The 2008 source credits earlier stabilization work by Hoşten–Sullivant and
Santos–Sturmfels. We use its stated theorem and do not claim an independent
reconstruction of those original proofs.

## Relation of the new repository derivation to prior art

The new note's arbitrary-candidate threshold is an elementary
representative-family/Hall argument. It is proved here without depending on
a particular data-structure implementation. The weighted version follows
by an exchange argument. Neither claim is described as a first mathematical
discovery.

Our restricted interface assumes a finite complete catalogue whose only
placement conditions are independent per-role eligibility and distinctness.
For **unweighted feasibility**, a complete intrusive eligibility list can
be maintained without an ordered cost data structure, so its operation count
can omit `log N` at fixed catalogue parameters. This does not contradict the
convolution-tree lower bound: arbitrary exact weighted minimum discovery is
a stronger interface. For weighted representatives we explicitly pay for
ordered-set maintenance, or for whatever alternative cost-domain structure
is actually implemented.

The exact-identity layout question is separate from all three integer
programming sources. Native keys and payloads cannot be replaced by type
counts merely because the count system admits a Graver move. The project
must prove a token-preserving lift and include its metadata and movement.

## Search and verification limits

Queries used both available web search systems and included `dynamic n-fold
Graver data structure`, `n-fold integer programming finite set dynamic
programming`, and representative-set matching terms. A search result for the
2026 paper led to its author preprint and open journal article; these primary
texts supplied the comparison above. A broad search does not establish
novelty by absence. No claim about an optimal practical implementation,
complete modern bibliography, or state-engine throughput follows.

The proof in `discovery.md` is self-contained except for classical Graver
stabilization/conformal decomposition and Hall's matching theorem. Finite
checker receipts are a separate evidence level and cannot establish
arbitrary-parameter catalogue completeness by themselves.
