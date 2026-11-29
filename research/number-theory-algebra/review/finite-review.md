# Independent finite-model and candidate-scope review

Review date: **2026-11-29**. Reviewer: the algorithm-prior-art subtask of the same independent number-theory/algebra study. This review did not inspect other contemporaneous researchers' candidates. No repository file or Git state was changed, and no timing or hardware benchmark was performed.

## Verdict

**The independently recomputed finite results agree exactly with both a fresh execution of `finite_models.py` and the saved raw JSON. No mathematical error was found in the stated graph, sphere, summary, ring, sparse-inverse, or C2 claims.** The C1/C2 proof scope in `CANDIDATES.md` is substantially accurate, including the essential representative-mask condition and the distinction between missing residues and missing full keys.

This is an independent executable cross-check and a hand-proof review. It is not a formal proof-kernel replay, a validation of future Rust code, a concurrency/persistence proof, a hardware result, or an originality certificate.

There are two practical follow-ups before making broader claims:

1. Describe the F251 sweep as **128 structured configurations**, not broad coverage of arbitrary or random pages. Their roots are arithmetic progressions and the labels are cyclic rotations. Up to root translation, these are at most 36 distinct patterns across sizes 1–8.
2. Include the directly relevant polynomial-OKVS and Bloomier prior art in the candidate/source cross-references. If C2 is only tested after freezing, include the 2026 static cache-line k-perfect-hashing category in the comparator discussion. The existing statement that originality is unestablished is correct.

## Reviewed files and reproducible evidence

The reviewed repository files are:

- `/workspace/scratch/277547d165cf/nazo-state/research/number-theory-algebra/finite_models.py`
- `/workspace/scratch/277547d165cf/nazo-state/research/number-theory-algebra/CANDIDATES.md`
- `/workspace/scratch/277547d165cf/nazo-state/research/number-theory-algebra/results/finite-models.json`

Independent artifacts, written outside the repository:

- `/workspace/scratch/277547d165cf/finite_review_checker.py`
- `/workspace/scratch/277547d165cf/finite_review_results.json`
- `/workspace/scratch/277547d165cf/finite_review.md`

Reproduce with:

```sh
python3 /workspace/scratch/277547d165cf/finite_review_checker.py
```

The checker computes its own answers first. Only afterwards does it execute the target program and read its saved output. It compares the **entire parsed result**, not merely selected summary counts. It does not import the target implementation.

| Artifact | SHA-256 at review |
|---|---|
| `finite_models.py` | `c09acfaded5dce91ee9beaf84b9b8dab6709f189890a6c54bb030071cfa71a5b` |
| `CANDIDATES.md` | `8935340e3de9e4b8a64bb9dbe647aac1435fd192b0dcba80edd13e48b0d70f44` |
| Target `finite-models.json` | `ad692a5b647d34a6c8c444896175896774ccf6789d3632332df135e34021592c` |
| Independent checker | `47b36168bee5b341596f22d90767cfac6dbb73ef00a69e2a20d7f014148aa566` |
| Independent results | `86864d2b750e2fe7852bc5a7b57e1751cd29000ba2e16d3a5ec6ea8fd877fa70` |

## 1. Graph counts and the strict placement counterexample

### Independent method

For every possible three-by-three adjacency matrix, the checker recursively assigns each key an allowed unused slot. This differs from the target's permutation filtering. To assess connectivity, it explicitly swaps each pair of assigned keys and checks that both resulting edges are legal. It does not use the target's pairwise Hamming-distance test between precomputed matchings.

### Results

There are 512 binary adjacency matrices, of which **247** have at least one perfect matching. The distribution is:

| Number of perfect matchings | Number of graphs |
|---:|---:|
| 0 | 265 |
| 1 | 150 |
| 2 | 69 |
| 3 | 18 |
| 4 | 9 |
| 5 | 0 |
| 6 | 1 |

Exactly **6** graphs have a disconnected state graph under legal two-key swaps. Their encoded masks are `238, 245, 350, 371, 413, 427`; all have six edges. The first witness has placements `(1,2,0)` and `(2,0,1)`. These differ in all three key assignments and no legal intermediate full placement connects them by swapping only two keys.

For each chordless even cycle with `k=3,...,10` keys, the independently enumerated two perfect matchings are the identity assignment and the cyclic shift. They differ in all `k` coordinates. The general argument does not depend on the finite size cap: if one key uses its forward edge, injectivity forces the next key to use its forward edge, and so on around the cycle. Therefore all keys use identity edges or all use forward edges.

### Scope judgment

`CANDIDATES.md` correctly restricts the conclusion to **fully occupied, legal intermediate placements with no slack**. A move between the only two legal states changes `k` assignments. This rules out a universal two-key-repair rule within that state model. It does not rule out temporary overflow, auxiliary buffering, locking during an internally inconsistent state, atomic indirection, a different representation, or ordinary augmenting-path methods. Those mechanisms change the premise and must be charged separately. The document already says this; no broad dynamic-layout lower bound is being proved.

## 2. Sphere construction and cache-residue witness

### Independent method and results

The checker enumerates integers from 0 to 511, decodes their three base-8 digits, keeps those whose digits are below 4, and groups them by squared norm. This reverses the target's vector-to-integer construction.

The largest norm class has six elements. Tied squared norms are `5, 9, 10, 13, 14`; choosing the smallest produces norm **5** and addresses:

`[10, 17, 66, 80, 129, 136]`.

All nontrivial arithmetic-progressions are absent. This also has a short proof: base 8 prevents carries in `a+b=2c` because each digit is at most 3. The integer identity becomes a coordinatewise midpoint identity. If all three vectors have the same squared norm, strict convexity of squared Euclidean norm forces the endpoints to coincide with their midpoint.

The independent cache witness is also valid: `{0,4,9}` has no nontrivial three-term arithmetic progression, but `0` and `4` have equal residues modulo 4.

### Scope judgment

The finite code uses a weight-sum bound of 2, so its enumerated weighted relation is the ordinary three-term midpoint relation. It does not by itself test all positive weight bounds or reproduce the source's general weighted theorem. `CANDIDATES.md` should retain its division between the general source construction and this specific finite example. The code does not establish a storage speedup, a useful dense address map, or a lower bound on all possible uses of progression-free sets.

The phrase “six addresses in a 512-address universe” accurately describes this parameterization. It is not a universal optimal-density statement: the particular maximum emitted address is 136, and a different address representation changes the ambient universe. The rejection of the cache-independence inference relies on the explicit modular collision, not on a density-optimality claim.

## 3. Summary, ring, and sparse-inverse witnesses

All were independently checked with integer or exact finite-field arithmetic.

| Witness | Independently verified fact | Valid conclusion |
|---|---|---|
| `{0,4,5}` vs `{1,2,6}` | Both have count 3, sum 9, squared sum 41 | These three statistics do not identify an arbitrary set |
| `{1,13,15}` vs `{2,3,7}` in F17 | Both have count 3, sum 12, product 8 | Count, sum and product do not form an exact arbitrary-set certificate |
| Roots `{1,3}`, query 5 in Z/8 | `(5-1)(5-3)=8=0 mod 8`, but the query is neither root | Product-zero membership needs the no-zero-divisors premise; wrapping arithmetic is not a field substitute |
| `v_i=z_i+z_(i+1)` over F2, final equation `v_last=z_last` | Changing only the final right-hand-side bit changes every solved `z_i` | Sparse rows do not guarantee sparse updates of the explicit inverse representation |

For the last witness the independent checker uses bit-packed Gaussian elimination, rather than the target's backward-XOR recurrence, at sizes `1,2,3,8,64,1024`. It obtains the all-one solution in every case. The general proof follows immediately by induction from `z_last=1` and `z_i+z_(i+1)=0`.

The document's qualifications are correct: these examples do not refute probabilistic filters with verification, alternative dynamic encodings, or lazy corrections that pay their own read/drain costs.

## 4. C2 independent reconstruction

### Independent method

The target builds polynomial coefficients incrementally and maps each pair `(absent x, accepted label)` directly into a histogram bin via an inverse. The independent checker instead:

1. Evaluates the characteristic polynomial directly as a product at every field point.
2. Evaluates the locator using the full Lagrange basis formula, without constructing the target's coefficient arrays.
3. Enumerates every scalar `c` and every absent `x`, directly tests whether `Q(x)+cP(x)` belongs to the label set, and counts the result.
4. Checks every member constraint for every scalar.

This produces the exact same selected scalar, original extra-preimage count, optimum count, and recorded bound for all target fixtures.

### Exact sweep counts

The F7 count is

`sum_(m=1..4) binomial(7,m)*m! = 7+42+210+840 = 1,099`.

This is exhaustive over all root subsets of sizes 1–4 and permutations of the **particular label set `{1,...,m}`**. It is not exhaustive over all possible label subsets, every page representation, or arbitrary field sizes.

| F7 root count | Minimum extra preimages | Configurations |
|---:|---:|---:|
| 1 | 0 | 7 |
| 2 | 0 | 42 |
| 3 | 0 | 126 |
| 3 | 1 | 84 |
| 4 | 0 | 672 |
| 4 | 1 | 168 |

Thus selecting `c` does **not** always eliminate every extra preimage. A concrete independently recomputed case is roots `(0,1,2)`, labels `(1,3,2)` in F7. The extra-preimage counts for `c=0,...,6` are `[2,1,2,1,2,2,2]`; the minimum is 1. This is consistent with the theorem.

All **128** F251 configurations also match exactly. Their root construction is always `19*seed+37*i`, and their labels are rotations. For fixed root count and label rotation, changing the seed by a multiple of that count only translates the root set. Translating the query variable preserves the complete scalar histogram. Therefore these fixtures contain at most `1+2+...+8=36` translation-distinct patterns. They are useful deterministic regressions, not a random-page sample and not evidence for a distribution of tuning outcomes in a hash table.

### Proof and implementation contract

For `x` outside the root set, `P(x)` is nonzero, so `c -> Q(x)+cP(x)` is a bijection. With `m` distinct representative labels, exactly `m` scalars accept that `x`, giving

`sum_c F(c)=(p-m)m`.

The minimum is no greater than the average, and an integer minimum satisfies the floor bound. With `p=251` and `1<=m<=8`, `0<m*m/251<1`, yielding `m-1`. This proof covers arbitrary distinct roots and arbitrary distinct representative labels in that parameter range; the structured finite tests do not limit the proof.

The representative mask is essential to this exact bound. For example, take one root `0`, locator `Q=1`, but erroneously accept two occupied labels `{1,2}`. Every nonzero `c` gives one extraneous accepted residue, whereas the claimed `m-1` for `m=1` would be zero. `CANDIDATES.md` explicitly requires the representative mask, so it avoids this issue.

The distinction between absent residues and absent full keys is handled correctly. A full key absent from the page can still hash to any of the `m` present residues. Hence the guarantee is at most `2m-1` residue classes causing representative key checks, not at most `m-1` total. That is a finite-domain cardinality result; an adversarial or skewed query distribution may concentrate on accepted residues.

### Dynamic scope

The selected polynomial has degree at most `m`, and member correctness is preserved regardless of how good the selected scalar is. A root or representative-label change requires updating the interpolation constraints. Retuning is needed to re-establish the selected-minimum certificate for the new constraints. Value-only changes do not need it. Adding/removing a nonrepresentative in a residue class also leaves the tuning objective unchanged if the roots and representative labels remain fixed; retuning anyway is safe but potentially wasted work.

The finite script does not test the Rust mutation implementation, representative replacement, root deletion, collision-cohort maintenance, state publication, or durability. Those require implementation review and differential traces. No such coverage should be implied by this finite-model pass.

## 5. C1/C2 novelty and source scope

The restrained wording in `CANDIDATES.md` is appropriate. No claim of originality has been established. In particular, the following prior art should remain explicit:

| Source | Direct relevance | What it does not establish for this candidate |
|---|---|---|
| Garimella, Pinkas, Rosulek, Trieu, Yanai, *Oblivious Key-Value Stores and Amplification for Private Set Intersection*, ePrint 2021/883 | Polynomial `p(k_i)=v_i` retrieval; Appendix A.2 explicitly evaluates hash-binned polynomial interpolation | The fixed-slot representative/collision protocol, its exact dynamic update semantics, or its hardware benefit |
| Chazelle, Kilian, Rubinfeld, Tal, *The Bloomier Filter*, SODA 2004 | Prescribed values on members and rejection of most nonmembers; mutable values with static support | This particular `Q+cP` scalar tuner or a dynamic arbitrary-key exact map |
| Groot Koerkamp, Hermann, Sanders, Walzer, *Non-Minimal k-Perfect Hashing*, ESA 2026 | Static cache-line bin addressing and negative/mixed-query comparisons | A dynamic update bound or equivalent persistence/concurrency semantics |

Original source URLs inspected during the preceding prior-art audit:

- <https://eprint.iacr.org/2021/883> and the original manuscript mirror <https://opencryptology.org/2021/883.pdf>.
- <https://www.ee.technion.ac.il/~ayellet/Ps/nelson.pdf>.
- <https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.ESA.2026.20> and <https://drops.dagstuhl.de/storage/00lipics/lipics-vol388-esa2026/html/LIPIcs.ESA.2026.20/LIPIcs.ESA.2026.20.html>.

The preceding audit's source IDs are S13–S15; web references are `turn799894152view0`, `turn126143039view0`, `turn126143039view1`, `turn599694833view1`, `turn108031315search0`, and `turn108031315search1`. These are recovery metadata, not a substitute for opening the sources before a parent-agent user-facing citation.

The C2 family is an affine family of interpolants, and its histogram bound follows from a standard averaging argument. Failing to find an earlier paper with precisely the same tuning objective does not establish novelty. An original implementation may still be useful, but a research claim needs a substantive new construction/bound or measured advantage with a clear explanation and all preparation costs included.

## 6. Gates for the forthcoming benchmark review

This finite-model pass supports moving to a minimal, controlled experiment. It does not support claiming a storage-engine advantage. The next review should check:

- Same exact-key equality, residue collisions, occupancy, fixed record layout, routing/hash work, and update trace across the page controls.
- A strong SWAR or SIMD tag control, plus scalar tags, with correct lane masks and full-key checks. C2 cannot accept fewer residue classes than an exact tag directory; its hypothesis concerns direct slot decoding and instruction/cache costs.
- C2 tuning cost, scratch space, extra coefficient storage, and update frequency included. Frozen construction and dynamic retuning results must have distinct scopes.
- Actual CPU reservation/exclusivity evidence, not affinity alone, before calling any run a formal hardware comparison.
- Immutable raw data, exact commands/toolchain, checksums, operation counts, seeds, repetitions, and uncertainty. No conversion of the finite counterexample sweep into performance statistics.

The reviewer remains available to inspect the harness and numerical analysis once they exist. No further finite checks are necessary to validate the specific stored results reviewed here.
