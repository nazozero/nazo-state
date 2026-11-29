# Algorithm prior art and transfer audit

Audit date: **2026-11-29**. Subtask: primary-source prior art, semantic boundaries, and falsification cases for the independent number-theory/algebra round of Nazo-State research.

This audit did not read Nazo-State issues, branches, source, first-round results, or any other contemporaneous researcher's candidates. It is an input to the parent researcher, not an engine benchmark or a claim of an original algorithm. No hardware performance measurements were performed. The small finite searches below are correctness/counterexample computations, not timing experiments.

## 1. The problem that a candidate must actually solve

Let an exact dictionary represent a partial function `D : K -> V`. Its query returns `None` precisely for absent keys, and a value for present keys. This is materially stronger than retrieval, which may return anything on absent keys. A perfect hash function that is injective on the current set also does not by itself decide membership.

For a finite key universe of size `U`, exactly `n` distinct keys, and arbitrary `v`-bit values, there are `binom(U,n) * 2^(nv)` possible dictionary states. Consequently any lossless fixed-size representation requires at least `ceil(log2 binom(U,n) + nv)` bits. This counting argument is independent of the names of the mathematical objects used to encode the state. It does not imply any particular cache-miss, latency, concurrency, or persistence bound.

If only a `t`-word summary of those states is retained, the summary has at most `2^(tw)` states. Once the number of possible dictionaries exceeds that, distinct dictionaries necessarily have the same summary. Exact answers then require additional information, a restricted input family, or a fallback. A probabilistic statement cannot remove this requirement from an exact API.

## 2. Primary-source evidence ledger

The summaries in this section deliberately distinguish a published theorem, a preprint, source inspection, and a locally rechecked formal proof. None of the external Lean/Isabelle projects was compiled by this subtask.

### S01. Dynamic perfect hashing is established prior art

Dietzfelbinger, Karlin, Mehlhorn, Meyer auf der Heide, Rohnert, Tarjan, **Dynamic Perfect Hashing: Upper and Lower Bounds**, SIAM J. Comput. 23(4), 1994, DOI `10.1137/S0097539791194094`.

- Primary publisher: <https://epubs.siam.org/doi/10.1137/S0097539791194094>.
- Read: publisher abstract and provenance; full publisher text is access-restricted.
- Established comparison point: randomized exact dynamic dictionaries with worst-case constant lookup, expected amortized constant insertion/deletion, and linear space already exist.
- Therefore “a finite-field map with O(1) expected updates and O(1) lookups” is not, by itself, a new asymptotic result. An original claim must improve a defined bound or provide a genuinely different construction with demonstrated advantages.
- Its deterministic lower bound applies to a specified class of hashing schemes. It must not be promoted to a lower bound for every possible dictionary.

### S02. Algebraic cell aggregation and peeling are established prior art

Goodrich and Mitzenmacher, **Invertible Bloom Lookup Tables**, arXiv `1101.2245`, submitted 2011, revised through v3 in 2015.

- Primary full text: <https://arxiv.org/pdf/1101.2245>.
- Read: operations, architecture, GET analysis, and the assumptions on hashing and valid insertions/deletions.
- The construction combines per-cell count, key sum/XOR, value sum/XOR, and additional verification information. Insertion/deletion touch several cells. Decoding repeatedly extracts pure cells.
- GET can return an indeterminate failure; listing can be incomplete. Successful responses and high-probability recovery are not a total exact dictionary contract.
- Known-key/value deletion assumptions matter. An arbitrary delete of an absent key, duplicate insertion, or delete without knowing the value is not automatically equivalent to the original update primitive.
- Arithmetic linearity permits compact reconciliation and aggregation. It does not guarantee that every queried key is locally recoverable, or make multi-cell writes atomic.

### S03. Characteristic-polynomial reconciliation, including a formal proof

Minsky, Trachtenberg, Zippel, **Set Reconciliation with Nearly Optimal Communication Complexity**, IEEE Trans. Information Theory 49(9), 2003, DOI `10.1109/TIT.2003.815784`.

- Author-institution preprint record: <https://ecommons.cornell.edu/entities/publication/082e1fef-66c7-48a3-b03e-8b950d1a3842>.
- Formal implementation/proof by Paul Hofmeier and Emin Karayel, **Set Reconciliation**, Isabelle Archive of Formal Proofs, **2025-12-03**: <https://isa-afp.org/entries/Set_Reconciliation.html>.
- Inspected proof text: <https://isa-afp.org/browser_info/current/AFP/Set_Reconciliation/Set_Reconciliation.html>.
- It uses `chi_A(X)=product_(a in A)(X-a)`, evaluates at reserved field points, interpolates the ratio after common factors cancel, and factors to recover a bounded symmetric difference. The proof assumes an adequate difference bound and evaluation points outside the represented key domain.
- This is constructive algebra for **communication-efficient reconciliation**, not constant-cost arbitrary point lookup. The formal artifact is Isabelle/HOL, not Lean. Reading an AFP entry is not a local proof replay.
- The source was initially readable; a subsequent `find` retrieval returned 404. Preserve the canonical entry and proof-document links when rechecking.

### S04. Sparse linear systems, local support, and layered retrieval

Dillinger, Hübschle-Schneider, Sanders, Walzer, **Fast Succinct Retrieval and Approximate Membership Using Ribbon**, SEA 2022, DOI `10.4230/LIPIcs.SEA.2022.4`.

- Primary article and full PDF: <https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.SEA.2022.4>.
- Author source: <https://github.com/lorenzhs/BuRR>.
- Read: model, Theorems 1–3, GF(2) linear-system approach, experimental comparison caveats, and related work.
- The exact promise is retrieval on members; filters derived from it have false positives. The published implementations are static constructions.
- Local matrix support, banded elimination, bumping difficult rows into later layers, and word-parallel parity are established techniques. Rebranding them as an algebraic state field would not constitute originality.
- The paper explicitly shows why asymptotic succinctness alone can hide impractical constants. Its performance numbers are its own experiment, not evidence about Nazo-State.

### S05. Quotient/remainder encoding already supports compact dynamic filters

Bender et al., **Don't Thrash: How to Cache Your Hash on Flash**, PVLDB 5(11), 2012, arXiv `1208.0290`.

- Primary full text: <https://arxiv.org/pdf/1208.0290>.
- Read: filter semantics and the quotient construction.
- Hash-prefix-as-address plus stored remainder, local runs/clusters, deletion, resizing, and merging are established prior art.
- A quotient filter preserves the stored fingerprints, not the full original universe. To obtain exact membership, use an injective key encoding or retain sufficient verification information.
- Related implemented comparison: Pandey et al., counting quotient filter, SIGMOD 2017; author repository <https://github.com/splatlab/cqf>.
- Merely applying quotient and remainder, packing fingerprints, or transferring bits between address and record during resizing is not novel.

### S06. Spatially coherent perfect addressing and CRT are not new primitives

Lefebvre and Hoppe, **Perfect Spatial Hashing**, ACM TOG/SIGGRAPH 2006.

- Author page: <https://hhoppe.com/proj/perfecthash/>.
- DOI: <https://doi.org/10.1145/1141911.1141926>.
- Read: primary abstract and the construction's static/perfect/coherence scope.
- Static sparse spatial inputs can be mapped with a small offset table and a second table access. This does not solve dynamic arbitrary-key exact membership for free.
- CRT-based perfect hashing also has old literature; the 2006 article's related-work discussion references number-theoretic approaches. For the CRT rejection below, the decisive argument is direct arithmetic and the information required, not a novelty claim from an incomplete bibliography.

### S07. The precise hash-randomness model matters

Pătraşcu and Thorup, **On the k-Independence Required by Linear Probing and Minwise Independence**, ICALP 2010 / later journal version.

- Primary author-hosted paper: <https://people.csail.mit.edu/mip/papers/kwise-lb/kwise-lb.pdf>.
- Read: abstract, independence definition, polynomial construction, and linear-probing setting.
- Some 4-independent families yield logarithmic expected search time, while 5-independence suffices for expected constant time at a fixed non-full load. This is not a statement that every family below 5-independence fails; special constructions can have additional useful structure.
- A theorem under fully random hashing does not prove the same bound for an arbitrary fast integer mixer. Degree-`k-1` random field polynomials produce k-wise independent field outputs, but evaluation costs arithmetic and range reduction needs analysis.

### S08. A relevant 2025 lower bound separates insertion-only and dynamic retrieval

Kuszmaul, Putterman, Xu, Zhou, Zhou, **Tight Bounds and Phase Transitions for Incremental and Dynamic Retrieval**, SODA 2025; arXiv `2410.10002v1`.

- Primary full text: <https://arxiv.org/html/2410.10002v1>.
- Publisher: <https://epubs.siam.org/doi/10.1137/1.9781611978322.135>.
- Read: formal problem statement, Theorems 1.1–1.3, and the construction overview.
- With a polynomial universe and fixed maximum capacity, insertion-only retrieval can exploit temporary value-space slack and carefully chosen universe reduction. The fully dynamic setting with `U >= n^3` needs expected space at least `nv + Omega(n log log n)` in their model. The smaller insertion-only redundancy must not be attributed to arbitrary deletions.
- Their efficient version uses bucketing, lookup tables, and tiny pointers; the initially existential construction alone is not an efficient algorithm.

### S09. A real 2026 advance, with an important semantic boundary

Kuszmaul, Putterman, Xu, Zhou, Zhou, **Resizable Retrieval**, arXiv `2606.15944v1`, **2026-06-14**.

- Primary full text: <https://arxiv.org/html/2606.15944v1>; PDF <https://arxiv.org/pdf/2606.15944>.
- Author publication-status check: <https://www.louieputterman.com/home/research>, listed under manuscripts at inspection.
- Inspected Theorem 1.1, Sections 2–3, and the two lower-bound statements. For constant `k`, `v=O(log U)`, and `polylog(U)<=n<=U/2`, the claimed space is `nv + O(n log log(U/n) + n log^(k)n) + U^epsilon` bits; operations take `O(k)` with high probability on word RAM, `w=Theta(log U)`. The extra `U^epsilon` represents highly random hashing.
- The construction preserves distinguishability when fingerprints shrink by keeping longer exceptional fingerprints. It is a resizable **retrieval** result, so absent-key queries remain unconstrained.
- Status here: inspected preprint, not independently re-proved or machine-verified. No Rust implementation or hardware speedup is established by this source audit.

### S10. Another recent bound changes with the operation model

Farach-Colton, Krapivin, Kuszmaul, **Incremental Open Addressing Has No Time-Space Tradeoff**, arXiv `2611.04186`, **2026-11-03**.

- Primary text: <https://arxiv.org/abs/2611.04186> (the retrieval tool supplied the full manuscript text).
- Inspected model, main statement, insertion invariant, negative-query construction, and resizing discussion.
- The preprint claims constant worst-case **expected** insertion and positive/negative query time even at load 1, for fixed-capacity, insertion-only classical open addressing with reordering and random hashes. It uses hierarchical placement and implicit information encoded by swaps.
- Deletion is not covered by that upper bound. Its growing-table discussion instead gives a `Omega(log log epsilon^-1)` update lower bound in the specified classical model. Non-oblivious models have different bounds.
- This is not a proved constant-time high-churn concurrent database. An implementation would still need to establish useful constants, exact API behavior, safe publication, and persistence semantics. Preprint status; no independent verification or code execution in this audit.

### S11. Lean sources supporting the elementary algebra

Mathlib revision observed via generated documentation: `f9388e8dd988e8a6727407b07c27e72b76b44de1`.

- `Mathlib/Algebra/Polynomial/Roots.lean`: <https://github.com/leanprover-community/mathlib4/blob/f9388e8dd988e8a6727407b07c27e72b76b44de1/Mathlib/Algebra/Polynomial/Roots.lean>.
- Inspected `roots_prod_X_sub_C` and `ofMultiset_injective`, including actual proof bodies; hypotheses include a commutative integral domain.
- `Mathlib/Data/Nat/ModEq.lean`: <https://github.com/leanprover-community/mathlib4/blob/f9388e8dd988e8a6727407b07c27e72b76b44de1/Mathlib/Data/Nat/ModEq.lean>.
- Inspected `modEq_and_modEq_iff_modEq_mul` with the coprimality condition and `chineseRemainder_modEq_unique`.
- These formalize mathematical identities. They do not verify a Rust implementation, field reduction code, serialization, concurrent publication, allocator safety, or speed. No local Lean build, axiom report, or historical commit-date verification was performed by this subtask.

### S12. A one-memory-access result still changes the semantics

Bercea, Even, Even, Domingues, **Dynamic Filter and Retrieval with One Access to Modifiable Memory**, CIAC 2025, DOI `10.1007/978-3-031-92932-8_19`.

- Author-institution publication record: <https://cris.tau.ac.il/en/publications/dynamic-filter-and-retrieval-with-one-access-to-modifiable-memory/>.
- Read: publication metadata and abstract; this is not a full proof audit.
- The filter permits one-sided errors; the value-filter is for `O(log log n)`-bit values and claims `1+o(1)` expected accesses to **modifiable** memory, excluding read-only hash/program tables.
- This is useful prior art against a vague “one memory access” claim. It is neither exact arbitrary absent-key detection nor one total physical cache miss. Counting excluded tables and value storage matters in any practical comparison.

## 3. Candidate eliminations and concrete deductions

The following are direct derivations for this task. They are not claimed to be new theorems. The purpose is to identify which algebraic formulations survive exact semantics and which do not.

### C1. Full characteristic-polynomial bucket

For a bucket with distinct field keys `S={s_1,...,s_b}`, store

`P_S(X) = product_i (X-s_i)`.

**Correctness.** In a field, `P_S(x)=0` iff at least one factor is zero, hence iff `x in S`. Over a ring with zero divisors this implication fails: modulo 8, `(2-0)(2-6)=2*(-4)=0`, although `2` is neither `0` nor `6`. Therefore plain wrapping `u64` multiplication is not a substitute for field arithmetic.

**Hashing distinction.** If keys are mapped into the field by a non-injective fingerprint `h`, the test is exactly membership in `h(S)`, not in `S`. Every key whose fingerprint collides passes. It may be used as a rejection filter, with exact key verification after a pass. For arbitrary byte keys, an injective fixed-word encoding does not exist.

**Explicit dense implementation.** A monic polynomial has `b` non-leading coefficients. Horner evaluation takes `b` multiply-add steps. Multiplication by `(X-x)` on insertion and synthetic division on deletion each touch `Theta(b)` coefficients. These are costs of this representation and these algorithms, not universal lower bounds for all encodings.

**No location yet.** A zero answer identifies membership, not the record's address. Scanning a value array afterwards pays another search; storing an interpolating address polynomial adds another representation and evaluation. If two distinct keys have the same field fingerprint, interpolation from fingerprint to their two addresses is not even a function.

**Counterexample to using a 64-bit ring.** `S={0,2^63}`, query `x=2`; the two nonzero factors multiply to `4` modulo `2^64`, so this particular example is not a collision. The valid simple family is `S={0,2^63+2}`, query `x=2`: factors `2` and `-2^63` multiply to zero modulo `2^64`. Neither factor is zero, yet the test accepts. Use the modulo-8 example as the smallest regression test.

**Potential niche.** Small fields, small buckets, high miss ratios, expensive key equality, and reusable coefficient cache lines might make a rejector useful. This remains an experimental hypothesis. A candidate must beat a byte-tag/bitset rejector with the same routing, full-key verifier, load, and record layout. Comparing it only against a pointer chain would not isolate the algebra's value.

**Novelty assessment.** Characteristic-polynomial membership and algebraic fingerprints are classical. A new bucket policy or concurrent protocol could conceivably be original, but the polynomial identity itself is not.

### C2. Constant-size polynomial evaluation as an exact version or equality certificate

Store `P_S(alpha)` at a fixed point, or at `t` fixed points, to avoid coefficients.

**Decisive failure.** In `F_17`, let `A={1,2,6}`, `B={1,3,4}`. Both are valid distinct-element sets and

`P_A(0)=(-1)(-2)(-6)=5 mod 17=P_B(0)`.

Thus a matching certificate does not prove equal state. A mismatch is a sound certificate of inequality; equality is only a probabilistic indication under appropriate randomization and a fixed, independently selected pair of states. In an adversarial adaptive process, that probability needs a separate argument.

**Information proof.** With `t` field words, there are at most `q^t` summaries. If `binom(q,b)>q^t`, two `b`-element sets have the same summary regardless of clever evaluation choices. Keeping exact keys elsewhere restores correctness but also restores the storage/access costs the certificate was meant to eliminate.

**Deletion trap.** Maintaining `P_S(alpha)` by multiplying on insert and dividing on delete fails when an inserted key equals `alpha`: the accumulator is zero, and division by zero is undefined. Fixing this needs a zero-factor count, a reserved evaluation domain, or a different representation. A zero count solves this local algebraic issue, not the equality-collision issue.

**Suitable use.** Non-authoritative mismatch detection or bounded-difference reconciliation with exact subsequent validation. Unsuitable as the only predicate for a successful compare-and-swap, transaction validation, or absence answer.

### C3. Symmetric sums / power sums / sparse-recovery directory

Store element count plus some moments, for example `sum x`, `sum x^2`, and `product x`, hoping to recover keys or prove an empty/conflict-free state cheaply.

**Explicit collisions.** In `F_17`:

- `A={1,13,15}`, `B={2,3,7}`.
- Both have cardinality 3, sum 12, and product 8.

Even over the integers, `A={0,3,5,6}` and `B={1,2,4,7}` have cardinality 4, sum 14, sum of squares 70, and XOR 0. These statistics cannot distinguish the sets.

**Recovery is conditional.** Sufficiently many independent moments can determine a bounded sparse difference, through polynomial reconstruction and root finding. That is useful only with a proven bound on sparsity, an injective encoding, controlled characteristic, and a failure/overflow path. Newton-identity reconstruction divides by small integers; in characteristic `p`, division by `j` is unavailable when `p` divides `j`. The number of moments, arithmetic, and reconstruction work must be charged.

**Dynamic lookup issue.** A summary of a large population that is cheap to update need not permit a cheap lookup of one arbitrary key. Recovering the population to answer one query is not competitive merely because the summary is compact.

**Novelty assessment.** This is the neighborhood of coding-theoretic syndrome decoding, set reconciliation, and IBLT-style recovery. A new name for a few checksums does not establish a new exact dictionary.

### C4. CRT/residue tuple as collision-free addressing

Fix pairwise coprime moduli `m_1,...,m_t`, product `M`. Let

`R(x)=(x mod m_1,...,x mod m_t)`.

**Exact statement.** `R(x)=R(y)` iff `x=y mod M`. It is injective on `[0,U)` if `M>=U`; if `M<U`, keys `0` and `M` collide. More generally, the adversarial family `a+jM` all shares the tuple while in range.

**Space consequences.** Addressing the full tensor product directly provides `M` cells, which is at least `U` for full-universe injectivity, not `O(n)` for a sparse dictionary. Storing only occupied tuples returns to the sparse-dictionary problem. The tuple has about `log2 M` bits, so it does not erase the key's information.

**Dynamic moduli.** Choosing new moduli to avoid the current set's collisions changes the addresses of existing elements. That is a rehashing/reindexing problem whose migration cost and query transition must be counted. CRT reconstruction and modular reduction are also computations, not free mathematical notation.

**Useful restricted setting.** A key domain with known arithmetic structure may admit compact coordinates. Such structure is a documented workload assumption, not a universal arbitrary-key guarantee.

### C5. Linear-system/IBLT directory as a total dictionary

Suppose cells store linear combinations of keys/values and a query reconstructs a value from a few cells.

**Proof obligation.** Every supported current key set and update sequence must retain sufficient rank and allow a correct exact answer, or the algorithm must preserve a fallback and its costs. A random full-rank statement only for a static matrix does not imply updates preserve rank or sparse decoding.

**Simple obstruction.** If two keys use the same cell-incidence vector, their contributions add in exactly the same cells. With XOR, the pair can cancel in a key-only sketch; with values, only the sum is exposed. Counts may detect multiplicity but do not reveal two independent unknown values. Even without identical columns, a nontrivial kernel creates ambiguity. A peeling algorithm also stalls on a nonempty 2-core even when an expensive global solver could recover it.

**Concurrency obstruction.** Several ordinary atomic cell additions do not make the vector of cells an atomic snapshot. A reader can observe a mixture that satisfies neither the pre-update nor the post-update equations. A transaction descriptor, versioned snapshot, lock, or equivalent publication argument remains necessary.

**Novelty assessment.** Sparse linear retrieval/IBLT techniques are established; proving a new dynamic rank-preserving local-update construction would be a substantive result. It is not established here.

### C6. Low-rank or affine-coset certificates

View fixed-width keys as vectors over `F_2`. If a bucket contains an entire affine subspace `a+V`, membership can be checked by a linear map whose kernel is `V`; this can describe a structured key family compactly.

**Missing step for arbitrary data.** For a general set `S`, the affine span is a superset. Querying a vector in that span but outside `S` is a false positive unless holes are represented. In a `d`-dimensional span there are `2^d` possible points. Arbitrary occupancy requires corresponding information, not merely the basis. A high-entropy bucket often has full span quickly; its span then rejects nothing.

**Updates and layout.** A newly inserted independent vector changes the basis and can change the coordinate map for every existing element. An invariant basis or deferred transformation needs its own transition costs. Such a representation may be useful for genuinely structured keys, but has no demonstrated advantage for arbitrary hashed byte strings.

**Novelty assessment.** Linear transformations, quotienting, tries, and basis coordinates are old. An adaptive structured-data algorithm might be researchable, but neither the identity nor a basis-maintenance prototype is automatically an original storage algorithm.

## 4. Invariants algebra cannot silently replace

### 4.1 Negative certificates must cover all published members

If a rejection summary `F` is used before consulting the exact records, correctness requires that every logically published key be accepted by `F`. A state where insertion publishes the record first and updates `F` later permits a false negative. A safe conservative summary may have extra roots/bits after deletion; it may not omit live keys. A complete proof must identify the insertion linearization point and the ordering between record publication and the summary. An immutable root referencing both record and summary snapshots is one possible design, but its allocation and reclamation costs are real.

### 4.2 Commutative summaries do not make noncommutative operations commute

`insert_if_absent(k)`, `take(k)`, and compare-and-swap have results depending on which operation wins. Two processors can both compute a mathematically valid additive update while returning mutually inconsistent API results. An aggregate being a commutative monoid says nothing by itself about single-winner semantics or transaction isolation.

### 4.3 Algebraic roots do not encode deadline order for free

Finite-field arithmetic has no compatible total field order: if `1>0`, repeatedly adding it would eventually make `0>0` in positive characteristic. A root set of deadlines therefore does not directly answer `deadline <= now`. A monotone time-domain mapping, exact comparison, ordered index, or another explicit mechanism is needed. Testing roots at only one current time also misses all earlier expired deadlines.

### 4.4 Durability is another operation

If a proposed algebraic summary is reconstructed after restart, its reconstruction source and crash boundary must be specified. A faster volatile point-query result does not establish faster equivalent WAL commits or recovery. Persisting keys/values but losing the only reliable routing state can also leave an unrecoverable representation. Conversely, a summary derivable from persisted exact records can be a cache, but its rebuild work must be measured.

## 5. Small reproducible falsification cases

The following Python arithmetic was actually run locally in this subtask; it reports no latency:

```python
from itertools import combinations

p = 17
seen = {}
for s in combinations(range(1, p), 3):
    signature = (sum(s) % p, (s[0] * s[1] * s[2]) % p)
    if signature in seen:
        print(seen[signature], s, signature)
        break
    seen[signature] = s

# Observed: (1, 13, 15) (2, 3, 7) (12, 8)

seen = {}
for s in combinations(range(1, p), 3):
    value = 1
    for x in s:
        value = value * (-x) % p
    if value in seen:
        print(seen[value], s, value)
        break
    seen[value] = s

# Observed: (1, 2, 6) (1, 3, 4) 5
```

Additional deterministic fixtures for the parent prototype:

| Failure class | Input | Required result |
|---|---|---|
| Zero divisors | mod 8, roots `{0,6}`, query 2 | Reject membership; product-only wrapping test would incorrectly accept |
| CRT collision | moduli `{3,5}`, keys 0 and 15 | Both distinct records remain accessible; residues alone cannot identify one |
| Equal low moments | `{0,3,5,6}` vs `{1,2,4,7}` | Treat states as different despite matching count, sum, squares, XOR |
| Zero evaluation factor | evaluation point 0, insert key 0, then delete it | Restore previous summary without dividing by zero |
| Fingerprint collision | two full keys with equal short field tag | Preserve both and verify full key |
| Interpolation inconsistency | same tag, different record addresses | Detect collision, never interpolate two different outputs at the same input |
| False-negative publication | new exact record visible before rejector update | Must be impossible under the claimed linearization order |
| TTL skipping | deadlines `{3,7}`, current time 10 | Both are expired despite neither being a root at 10 |

## 6. A meaningful next experiment, not a claimed result

The smallest experiment with a chance of isolating an algebraic benefit is a **bucket rejection primitive** tested against equal-layout conventional rejection primitives. It is a falsifiable research probe, not yet an original engine.

1. Implement safe Rust 1.100.0, Edition 2024 versions of: full characteristic polynomial over a small prime field; fixed byte-tag vector; exact occupancy bitmap for the same tag domain; and an exact full-key comparison baseline.
2. Give every variant identical bucket routing, exact key/value storage, collision handling, operation sequence, and random seeds. Use the same bucket populations and loads. Count every coefficient, tag, bitmap, fallback entry, and allocator capacity.
3. Test hit ratios `{0, 0.5, 1}`, bucket cardinalities `{2,4,8,16,32}`, cheap `u64` keys and realistic byte keys, concentrated collisions, insertion/deletion churn, and value updates that need not modify the rejection structure.
4. Before timing, differential-test all variants against a reference exact map, including all fixtures above and empty/full bucket transitions. Do not equate “no false negatives in sampled tests” with a proof.
5. For arithmetic, record exact operations and compiler output. Horner chains are serial; parallel bit comparisons may exploit more instruction-level parallelism. Any claim that one is faster must come from actual measurements on the same machine.
6. Use exclusively reserved physical cores/NUMA memory and no simultaneous benchmarks. Record toolchain, target features, CPU, governor, thermal state, affinity, seeds, commands, elapsed time, correctness checks, RSS, and hardware counters where available. Affinity by itself is not proof of exclusivity.
7. Only if the primitive wins a meaningful workload without losing semantics should it be integrated into an engine candidate and compared to the same-toolchain baseline, Valkey, Kevy, and an appropriate leading implementation. Measure growth/shrinkage, churn, TTL, concurrency, and required durability separately and then with matched mixed traces.

**Stop/continue rule:** reject C2/C3/C4 as exact replacement proposals on the stated counterexamples; keep C1 only as a controlled rejector experiment. Do not infer a full engine win from a rejector microbenchmark. A negative result is a valid checkpoint and should retain its reasoning, seed, implementation, and minimal raw observations.

## 7. Novelty verdict and remaining uncertainty

No claim of originality is justified for characteristic-polynomial membership, CRT addressing, bounded-moment reconciliation, sparse linear retrieval, or quotient/remainder packing alone. Each belongs to known mathematics and data-structure traditions. This audit identifies **specific missing constructions** that would constitute substantial progress: a cheaper exact dynamic local certificate; a rank-preserving local update rule with provably bounded work; or a data-dependent exact layout with a new stability/cost guarantee. None has been proved here.

The 2026 papers are valuable as models of how changing a precise requirement changes a bound. They are not evidence that an arbitrary grand mathematical theorem yields faster storage. The currently useful transfer is disciplined proof design: state the invariants, identify exactly what information is discarded, prove when a local observation licenses a global conclusion, and charge the recovery/update cost.

### Web references available to the parent

- S01: `turn602884586view2`.
- S02: `turn144019765view1` (PDF output; canonical URL above).
- S03: `turn425080825view1`, `turn144019765view2`, `turn241345564view2`.
- S04: `turn425080825view2`, `turn689031141view2`.
- S05: `turn602884586view0`, `turn679480615search3`.
- S06: `turn679480615search0`, `turn679480615search1`.
- S07: `turn868826121search5`, `turn868826121search1`.
- S08: `turn261464571view2`, `turn348545604search0`.
- S09: `turn689031141view0`, `turn625183390view0`, `turn625183390view1`, `turn829014167view0`, `turn539418203view0`.
- S10: `turn177959996view0`, `turn197563835view0`, `turn406019020view2`.
- S11: `turn816854135view0`, `turn816854135view1`, `turn241345564view0`, `turn241345564view1`.
- S12: `turn868826121search0`.

For user-facing citations, the parent must open/search these sources itself before citing them, per the tool's parent-agent citation rule. The reference IDs in this appendix are recovery metadata, not user-facing citations.
