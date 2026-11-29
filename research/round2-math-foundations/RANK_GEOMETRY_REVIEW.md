# Independent review of the complete four-slot rank obstruction

Date: 2026-11-29 UTC. Reviewer: algorithms-source-audit track, independent of the manuscript author. This review concerns only the current research branch and the stated mathematical model.

## Verdict and exact artifact

**Accepted as a finite analytic impossibility proof for the stated model, with no remaining mathematical blocker found.** I read the entire manuscript, checked its dependency chain, and matched an independently written safe Rust coordinate audit to the exact local predicates used in the proof. This is a mathematical review supported by bounded enumeration; it is not a Lean formalization, a kernel-checked theorem, a SAT UNSAT certificate, or an engine performance result.

Reviewed manuscript: `/workspace/scratch/cc4c10fe9090/rank-four-slot-impossibility.md`.

Final reviewed SHA-256:

`56029b285e6d8e9b123101035628aa03b49919a9f8041cee81d62b03d1d6522a`.

The initially supplied manuscript had SHA-256 `5cb52c6f945c4b79993ec0bbdc61a2e0050d2cfdb871c3f520f39135ea0ba92f`. During review I identified one missing scope qualification: the representation corollary requires at least four distinct residue values. A smaller universe need not contain the all-distinct four-record layers used in the reduction. The author added this hypothesis to the model and corollary, producing the final hash above. The finite combinatorial theorem and its proof did not change.

## Meaning of the accepted result

The finite theorem excludes pairwise disjoint, nonempty families of full and three-record layouts for every four-bit and three-bit home word, when every relevant insertion and deletion must connect selected layouts at survivor Hamming distance at most one. Multiple layouts for the same logical keyset remain allowed throughout.

The representation corollary additionally assumes uniform rank-equivariant membership: increasing relabeling between used residue subsets preserves which exact layouts are permitted. Its residue universe has at least four elements. These assumptions identify partial families reached in different insertion-gap and deletion contexts. They do not follow merely from describing an implementation as comparison-based.

The theorem does not establish impossibility for arbitrary residue-dependent finite-alphabet decoders. It does not settle the unrestricted four-label model or a finite-universe threshold. It proves a mathematical obstruction at completed operation boundaries, without a crash, persistence, concurrent update, or running-time claim.

## Full dependency-chain review

| Manuscript component | Review finding |
|---|---|
| Section 1: reduction to full and partial layout families | Coverage follows from insertion closure from empty. Decoder uniqueness gives disjoint families on a fixed residue set. Rank equivariance transfers the same normalized partial family between different concrete three-residue subsets, so every gap obligation is available even in a four-label universe. Hamming coordinates enumerate the same surviving exact keys; deleting a rank does not itself count as movement. |
| Lemma 1: common one-move centers | The distance-one case has exactly the two endpoints; at distance two, both injective cross-centers would require four distinct positions in addition to the common coordinate; at distance three the triangle inequality excludes a center. The independent enumeration checks the main intersection implication on all 576 ordered partial pairs. |
| Lemma 2: middle-pair candidate sets | The endpoint-coordinate arguments preserve the quantifier “for each deletion, there exists a possibly different selected partial layout.” The three complete candidate sets match the independent enumeration over all 24 position assignments. Candidate-set cardinality alone is not used as an activation lower bound. |
| Lemma 3: transfer from a full run to its partial word | The two extreme deletions of the three-equal-bit run have a unique injective common center; fixing it fixes three full coordinates and the fourth is the unused position. Thus a singleton partial family permits at most one full layout. The stated complements and whole-rank reversal preserve the relation. |
| Section 3: homogeneous multiplicity | The extreme targets of any one full layout differ in three coordinates, so one partial cannot lie within distance one of both. Applying insertion and deletion closure in the respective directions correctly proves both homogeneous cardinalities at least two. |
| Section 4: two-full homogeneous classification | Physical normalization changes no survivor distance. The extreme-gap condition allows exactly the seven table entries; the common-center and intermediate-gap exclusions leave the three adjacent-transposition cores. For a surviving pair, every partial must lie in one of the two extreme intersections, and both are needed by deletion. This justifies equality of the displayed partial family, rather than only its containment. |
| Section 5: exclusion of larger homogeneous families | A common center places the partial family in a four-vector star. Deleting the full record at the star's hole forces the survivor ordering to be the center ordering; the two extreme full completions then fail deletion closure. Thus a common center allows at most two homogeneous full layouts. The five-word groups and six balanced words are disjoint, so the 25-versus-24 counting argument is valid. |
| Section 6: exclusion of edge cores | The reduction to the chosen edge uses only whole-family home complement, whole-rank reversal, and physical relabeling. Both directions of closure between the two target families are used: deletion forces the last position to be 3, and insertion excludes the first position being 0 or 1. The resulting full layout is already homogeneous. This establishes the extra balanced multiplicity before the final count, with no circular use of the middle conclusion. |
| Section 7: alternating partial multiplicity | Assuming a singleton `P010` fixes the two eligible `0100` layouts and the two eligible `0010` layouts. Their separate lower bounds make all four active. Deleting the unique home-1 key then forces the singleton partial's first and last coordinates to be 0 and 3, colliding with the homogeneous partial family. The home-complement argument for `P101` uses only the resulting cardinality, so independent physical normalizations are harmless. |
| Section 8: balanced multiplicity | This is the independent premise needed in the terminal step. A unique `0110` layout and at least two `010` partials force the latter to its middle pair. Lemma 2 gives three remaining candidates each for `0100` and `0010` after excluding the unique `0110` layout. Their distinct last or first coordinates, together with the separate cardinality-two bounds, force the first position to 0 and the last to 3. The resulting partial pair collides with `P000`. Therefore `F0110` has at least two layouts; the complement proves the same for `F1001`. |
| Section 9: exact exhaustion | The eight listed full words are distinct. They require sixteen layouts, while the other eight words require eight by coverage. Decoder disjointness and only 24 full permutations force every bound to be attained. The uniqueness of alternating `0101` and `1010` is derived here; it was not imposed earlier. |
| Section 10: final collision | The two alternating partial multiplicities imply the two target-distance bounds. These force the displayed unique relation between the alternating full permutations. Lemma 1 then fixes `P010` to a middle pair. Lemma 2 and the independent Section 8 lower bound occupy both `0110` candidates. A third `0100` candidate is the already occupied alternating layout, leaving at most one, contrary to the Section 7 lower bound. |

In particular, I found no use of a one-layout-per-keyset assumption, no hidden strengthening to family invariance under a physical symmetry, and no dependence on the earlier canonical-singleton SAT units. Reversing every rank context is used as a symmetry; arbitrary residue-rank permutations are not.

## Exact mapping of the independent Rust audit

Audit source: `/workspace/scratch/cc4c10fe9090/rank-geometry-audit/coordinate_audit.rs`.

The program uses only the standard library and `#![forbid(unsafe_code)]`. It constructs all injective three-vectors and all full permutations directly. Its `target(full,j)` removes coordinate `j`; the distance function counts unequal surviving positions. It does not import the solver, CNF encoder, the author's enumerator, or manuscript tables.

| Audit predicate | Manuscript use | Exhaustive finite extent |
|---|---|---:|
| Enumerate common injective centers of `a,b`; check at least two implies distance at most one, and distance-one endpoints are the exact pair | Lemma 1; Sections 6, 8 and 10 | 576 ordered partial pairs |
| For every `A=(s,x,t,y)`, enumerate `B` with `d(T0(B),T3(A))<=1` and `d(T3(B),T0(A))<=1` | Section 10, equations (16)–(18) | 24 choices of `A`, each checked against all 24 `B` |
| Obtain the exact two common-center sets for the forced alternating pair | Section 10, equation (18), and its symmetric counterpart | 24 alternating pairs |
| For `M={(s,x,t),(s,y,t)}`, enumerate full candidates supporting deletion ranks `1,2`, `2,3`, and `0,1` | Lemma 2, with its names `(a,b,c,d)=(s,x,y,t)` | All 24 distinct assignments of the four physical positions |
| Remove both `0110` candidates and the already occupied alternating full layout | Section 10 terminal contradiction | 24 assignments; exactly one `0100` candidate remains in each |

All assertions passed under Rust 1.100.0, Edition 2024, with warnings denied. The source, executable and complete raw output identities are:

- Source: `8bdf01dbef0f6921821a8f06f86c3a60afb783e259747b49d2ee1dbab70e6baa`.
- Executable: `73e8bbe010ea6337fde28006f436af6f0d71fa1ad4abf375ba253f8ce51bc04c`.
- Raw JSON: `8bc07d0936b193cded1b7cc1424499f089949b4a1988edf0210aa74de4175c79`.

The raw output retains every common-center, alternating-pair and candidate-set record. `rank-geometry-audit/audit-manifest.json` records toolchain, commands, return codes, summary counts, and the manuscript binding. No audit rerun was necessary for the manuscript's added universe-cardinality qualification, because no finite predicate changed.

### Deliberate negative premise check

Either individual member of the two-element `0110` candidate set can already support both `M` partials at both relevant insertion gaps. The audit checks and records this fact. Consequently local middle-pair closure alone cannot establish `|F0110|>=2`.

The manuscript avoids that invalid inference: Section 8 proves the multiplicity using other words and the homogeneous core, and Section 10 explicitly invokes Section 8 before excluding both candidates. The terminal lower bound `|F0100|>=2` likewise comes from the homogeneous middle core. These are mathematically reviewed composition premises, not hidden conclusions of the small enumerator.

## Verification boundary

The human proof supplies the global composition, quantifiers, coverage reduction, multiplicity arguments and counting. The independent Rust program checks the specified small coordinate facts. Earlier homogeneous-core audits are described in the manuscript; this review does not recast them as a formal verification of the entire theorem.

No new SAT search, full model enumeration, dependency change, engine modification or timing experiment was performed for this review. Earlier resource-limited SAT proof fragments remain without a verdict. The redundant-clause RUP certificates and the intermediate four-case symmetry reduction are not premises of the final analytic proof. Proposed finite-universe threshold or seeded-extension research remains a separate future task.
