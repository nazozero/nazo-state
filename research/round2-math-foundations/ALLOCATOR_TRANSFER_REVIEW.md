# Independent review: equal-sum bundling as an allocator transfer

Date: 2026-11-29. Scope: this team's `TRANSFER_MAP.md` and `FIRST_ROUND.md`, the cited original literature, and the small calculation below. No other round-two branches or researcher candidates were read. No allocator or benchmark was implemented. The small Rust audit was added after the root researcher explicitly requested it.

## Disposition

**Do not promote the sunflower theorem into an engine candidate yet.** A finite, executable combinatorial construction does survive scrutiny, and its cardinality boundary is exact. However, an independent finite audit already rejects the stronger inference that reducing four object-size classes to two bundle-size classes universally reduces even the static volume of one representative per class. Online repair, physical placement, and lookup costs remain additional obligations.

The useful research product here is a small lemma, a counterexample, and a more accurate objective for any future allocation experiment. It is not a novel allocator or a performance result.

## 1. Original source audit and proof-tool mapping

**Jin (2026).** Theorem 1.1 gives worst-case expected movement overhead

    O(log^4(1/epsilon) (log log(1/epsilon))^2)

against an oblivious adversary. Relevant proofs in Sections 1–4 and 6 were read. The official STOC 2026 proceedings list the paper; no formal proof was checked here. Its implementation problem remains distinct from its movement theorem.

The proof mapping is precise:

    equal-sum k-subsets of labelled indices
    -> sunflower
    -> subtract their common core
    -> disjoint equal-weight petals
    -> iterative bundling
    -> same-size substitution and scheduled reserve rebuilding.

Indices, rather than distinct numerical sizes, preserve multiplicities. Section 6 attributes a constructive improvement to Chen–Mao–Zhang: time about n + w^delta, suppressing logarithms, with worse logarithmic bundle factors depending on 1/delta. It does not supply a practical end-to-end allocator.

Sources: [Jin original v1](https://arxiv.org/html/2602.15417v1), [official STOC proceedings](https://acm-stoc.org/stoc2026/toc.html). Retrieval references: `turn614812827view0`, `turn744826411view0`, `turn348749698view1`, `turn744826411view1`, `turn744826411view2`, `turn348749698view3`, `turn683671620view2`.

**Bell–Chueluecha–Warnke (2021).** The original three-page *Note on Sunflowers* was read. Its bound is `(C p log k)^k` for distinct k-sets. The proof separates spread families from families concentrated around a core; in the spread case it randomly partitions into more than p classes and uses expectation to retain enough successful classes. This is an existence/counting tool until the relevant families and witnesses can be accessed efficiently. [Original paper](https://arxiv.org/pdf/2009.09327), retrieval `turn679281532view0`.

**Chen–Mao–Zhang, SODA 2026.** The publisher confirms the paper and publication date, 2026-01-07. Its abstract describes constructive sparse-subset-sum progress and an algorithmic sunflower argument. The full chapter could not be retrieved: PDF requests failed or returned the access page. Consequently, the precise theorem-1.6 running-time tradeoff above is explicitly **Jin's attribution**, not an independent verification of that chapter. Do not claim its proof was read. [Publisher](https://epubs.siam.org/doi/abs/10.1137/1.9781611978971.132), retrieval `turn716904199view0`.

**Earlier allocator controls.** Farach-Colton–Kuszmaul–Sheffield–Westover's original paper was inspected for its suffix-responsibility/substitution mechanism. Compact-fit's original USENIX paper was inspected for same-size compaction, size classes, address indirection, and time/space tradeoffs. Thus neither suffix substitution nor handle-based compaction may be renamed as new work. [FKSW original](https://arxiv.org/html/2405.12152v1), `turn683671620view0`; [Compact-fit original](https://www.usenix.org/legacy/event/usenix08/tech/full_papers/craciunas/craciunas_html/index.html), `turn683671620view1`.

The original Erdős–Sárközy 1992 PDF was not retrieved. Its relevant argument was read through Jin's explicit proof, not falsely recorded as direct reading of the 1992 source.

## 2. What a transfer would have to compute

For a useful implementation the mathematical object is a **partition of actual labelled allocations**, not just an equality among integer sums. A certificate must identify every participating object exactly once, its physical interval, its new interval, and the repaired location handle. Equal-size payloads retain their separate identities.

The natural initial component model is a store-owned variable-length byte arena with an explicit relocation handle. Reads can borrow its byte slices while a guard prevents relocation. This is a materially narrower representation than arbitrary opaque Rust `V`. A generic `V` has a fixed representation size in one monomorphization, and the engine cannot infer, traverse, or move arbitrary private allocations that `V` may own. In particular, the variable-size hypothesis does not follow merely from values having different logical contents.

A relocation must occur with exclusive access to the affected physical region. Any stable external native pointer or active borrow must be handled by the existing API contract; the algebra supplies no pointer repair. Persistence must continue to publish logical effects only after the existing required sync succeeds. These are scope requirements from the team's frozen baseline analysis, not features established by the allocation papers.

The charged work is:

1. Read sizes or maintain their histogram; find and validate bundle members.
2. Construct a partition and choose actual resident donor objects.
3. Copy every moved byte, including extra scratch copies required by the execution plan.
4. Repair every changed handle and any index or bundle-membership entry.
5. Maintain the supply invariant after insertions and individual-member deletions.

An algorithm that saves moved bytes but scans a large population to discover the donors has not met this cost model.

## 3. An exact small construction

### Lemma

Let at most eight labelled objects have sizes in `{8,9,10,11}` integer units. They admit a partition into bundles of cardinality at most three with at most two distinct **exact bundle totals**, without rounding or padding.

This is an elementary deduction for the proposed finite subproblem. No claim of mathematical originality is made.

### Constructive proof

Let the four multiplicities be `c8,c9,c10,c11` and let n be their sum.

- For `n <= 6`, divide the objects into at most two groups of at most three.
- For `n = 7`, the number of available duplicate pairs is

      sum_s floor(c_s / 2) = (7 - number_of_odd_counts) / 2 >= 2.

  Choose two value occurrences from this duplicate supply. Put one labelled copy of each occurrence in each of two bundles. These two pairs have equal total. Bundle the other three objects together.
- For `n = 8`, if `sum_s floor(c_s/2) >= 3`, similarly form two identical-composition triples, using separate labelled copies, and bundle the remaining two objects together.
- Otherwise all four multiplicities are odd. Some size a occurs at least three times. Take one object of each size, and two further objects of size a. Form the two triples

      [8,11,a] and [9,10,a].

  They both total `19+a`; the remaining two objects form the third bundle.

The construction uses a scan of at most eight objects, four counters, and at most eight selected labels. It does not enumerate subsets, invoke an asymptotic sunflower routine, or require a lookup table. A production implementation of this subroutine could use fixed arrays throughout. The supplied mathematical audit uses ordinary safe standard-library vectors for convenience.

The identity `8+11=9+10` is the actual algebraic step. The same proof works for four positive sizes `a,b,c,d` with `a+d=b+c`; no broad sunflower theorem is required for this special case.

### Cardinality two is insufficient

Consider the eight-object multiset

    {8,8,8,8,8,10,10,11}.

With bundles of cardinality at most two, the unique 11 must belong to a bundle of total 11, 19, or 21. No other bundle can have that same total. The remaining objects include both 8 and 10, so, if only one other total is permitted, it must be 18, the only common feasible total for a bundle containing 8 and for a bundle containing 10. Pairing 8 with 10 leaves, respectively, three, two, or four unmatched 8s in the three cases. Contradiction.

Three types suffice, for example singleton 8s, the pair `[10,10]`, and singleton 11. Therefore the counterexample's exact minimum under the cardinality-two restriction is three types. The lemma's cardinality-three bound is necessary for its universal two-type promise.

## 4. Independent finite audit

The audit exhausts every nonnegative four-count vector of total at most eight: `binomial(12,4)=495` profiles. For each profile it checks the explicit construction's labelled disjointness, complete coverage, cardinality and number of totals.

A separate recursive oracle enumerates **all set partitions** with block cardinality at most three: fix the least uncovered label, enumerate its possible block, and recurse. It does not assume the parity construction. Across the 495 profiles it visited 554,075 partitions. The pair-only counterexample was separately checked over all 764 cardinality-at-most-two partitions.

Result: PASS. Counts by population 0 through 8 were `[1,4,10,20,35,56,84,120,165]`. This is a mathematical finite audit, not a hardware performance measurement.

Compiler independently observed:

    rustc 1.100.0 (0ef1bc386 2026-11-09)
    commit 0ef1bc386059596dada8fb65b50425aab2ea637a
    host x86_64-unknown-linux-gnu
    LLVM 23.1.5
    --edition=2024; standard library only; no unsafe

Files beside this review:

- `allocator-transfer-audit.rs`: construction, independent enumerator and diagnostic.
- `allocator-transfer-audit.csv`: all 495 raw profile results and construction witnesses as labelled bit masks.
- `allocator-transfer-audit.txt`: aggregate results.

Reproduce from this directory:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -O allocator-transfer-audit.rs -o allocator-transfer-audit
./allocator-transfer-audit > allocator-transfer-audit.csv 2> allocator-transfer-audit.txt
```

SHA-256:

    rs:  668c67b7528d54e1dbc0799df54a186730c6e98004bbccd1d06eff1991630250
    csv: a3e646f36bef7a6729c12283d4a72899d1af1aaf4e7b93fed34e8bcf715cfae1
    txt: 3622aa5068944774aad9e6b62a75f110400ad376295018e3832c3c20f00a7d72

## 5. Fewer classes can demand more reserve bytes

For a partition P define

    R(P) = sum of its distinct bundle totals.

This is the byte volume of one representative bundle per type. It is a useful **static diagnostic** for a scheme that reserves one bundle of each type. It is not a lower bound on arbitrary allocators, and reserving one representative does not itself prove dynamic availability.

The exact-size singleton control has

    R0 = sum of the distinct resident object sizes.

The exhaustive oracle additionally minimized R(P) over all partitions with bundle cardinality at most three and at most two types. The result is:

| Profile set | R(P) < R0 | R(P) = R0 | R(P) > R0 |
|---|---:|---:|---:|
| All 495 profiles | 87 | 316 | 92 |
| All four sizes present, 70 profiles | 58 | 5 | 7 |

These counts are properties of the enumerated domain, not a workload distribution or an empirical probability of improvement.

There is a real static opportunity on some inputs. For counts `[2,2,2,2]`, form two `[8,11]` pairs and two `[9,10]` pairs. Every bundle totals 19, so one bundle representative costs 19 units, compared with 38 for one representative of each original size.

There is also a precise obstruction to universal domination. For counts `[1,1,2,4]`, the oracle establishes that every allowed two-type partition has R(P) at least 49, while R0 is 38. An attaining partition is

    [8,9] -> 17,
    [10,11,11] -> 32,
    [10,11,11] -> 32.

This finite minimum has a complete enumeration certificate in the audit; it is not claimed as a symbolic general theorem. For the earlier pair-only counterexample, allowing triples yields minimum R(P)=39, while R0=29.

Even the constructive lemma's uniform recipe is not reserve-optimal: for eight objects it creates two equal triples and one pair, so one representative of each total occupies five objects, at least 40 units. Four singleton size representatives occupy at most 38. The balanced example therefore needs a different partition from the lemma's default recipe to realize its static gain.

The quantity to optimize is at least `(reserve bytes, moved bytes, handle writes, lookup work)`, not merely the number of exact totals. A crude class-count-times-maximum-cardinality proxy gives `2*3=6` versus `4*1=4`; this is a warning about the missing cost argument, not a proof that every bundled implementation is slower.

## 6. Why the static lemma does not close under updates

Suppose a target bundle contains k objects including the deleted object x, and a donor bundle of equal total contains l objects. If the donor occupies the suffix, a straightforward exact substitution can move its l survivors into the target interval and move the target's k-1 survivors into the vacated suffix, shortening the prefix by size(x). It already relocates up to `l+k-1` surviving objects before charging scratch copies or any suffix beyond the donor. For the triple construction that can be five survivors. A same-size singleton donor needs only one survivor relocation under the corresponding availability assumption.

The equal total solves one placement equality. It does not guarantee that the needed donor exists at the right end after repeated member deletions. Re-forming it may change other bundles and their total alphabet. If a donor is not at the suffix, closing its old gap can force additional moves.

A simple arithmetic obstruction illustrates the missing promise: a left bundle of at most three size-11 objects cannot be replaced exactly by at most three size-8 objects from a tail containing only 8s. The equality `11k=8l` has no solution with `1<=k,l<=3`. An allocator may prevent such a tail state by maintaining reserves, but that maintenance is precisely the work still requiring a proof and cost bound.

For n objects in many eight-object cohorts, the local two-type statement also does not imply two types globally. Different cohorts can choose different totals. A global type index, rebundling, or a further concentration argument must be charged.

The two-type partitions mix genuinely different exact object sizes and use no per-object rounding, so this subproblem differs from a conventional homogeneous slab or power-of-two buddy rule. Nevertheless, heterogeneous bundling is already the published mechanism under review. This distinction provides a testable model; it provides no novelty claim.

## 7. A bounded next question, and the stopping rule

The finite implementable subproblem has now been answered: construct the bundles and compute the exact static reserve frontier for all profiles of total at most eight. The next useful question would be **online closure with physical cost**, not a larger subset-sum search.

If this direction is resumed, freeze the following model before writing an allocator:

- Objects are labelled variable-length byte regions of sizes 8–11 aligned units; at most eight are live in the finite screen.
- A state includes their physical order, exact intervals, bundle membership and the actual location map. The occupied region is an exact prefix with no internal padding or gaps. All scratch capacity is accounted for.
- A legal step inserts one object or deletes a specified identity. Every survivor's identity and byte contents are preserved.
- A transition lists all changed intervals and handle writes, restores the stated bundle invariant, and supplies a feasible copy schedule. Its charge includes lookup, construction, copies, remapping and scratch.
- Controls include exact four-class allocation with the same handle contract and slack accounting, full small-cohort compaction, and same-size substitution. Class count alone cannot be the winning objective.

The static counterprofile already makes the proposed universal statement `R(P)<=R0 with <=2 types and <=3 members` false. Do not launch an unbounded policy search for that statement. A positive subset of profiles is not closed under arbitrary insertions and deletions merely because each has a good static partition; the allowed sequence can reach any profile from empty.

**Minimal additional assumption worth testing:** useful equal-sum donor bundles can be replenished by a bounded amount of *local* work often enough that the saved reserve bytes outweigh the extra copied bytes and handle writes. This must be an invariant or an explicitly measured workload condition with a charged fallback. A numerical equality and an existence theorem do not imply it.

For the present generic fixed-representation state engine, no already-required variable-length arena has been established in this review. The evidence therefore supports **parking allocator integration** after this finite result. Resume only when a concrete owned variable-length storage component and an end-to-end cost target exist. The small case is a completed screen, not an excuse for more unmotivated search.

## 8. October 2026 updates: discovered, but not silently imported

The February discussion is not the entire 2026 subset-sum literature.

**Jin–Xiao Mao, arXiv:2610.20742v1, submitted 2026-10-14.** The primary abstract states a deterministic single-target witness algorithm in `O(n+Delta^(1+o(1)))` for explicitly listed positive integers bounded by Delta. Its stated ingredients are a subset-sum inverse theorem and quotient economic-cap covering. The actual PDF and HTML could not be retrieved in this review, so this is a **primary-source claim awaiting proof reading**, not a verified tool used above. [Primary abstract](https://arxiv.org/abs/2610.20742), retrieval `turn163213249view0`.

**Chen–Mao–Zhang, arXiv:2610.12953v3, revised 2026-10-16.** The original abstract, introduction, technical overview and formal-verification scope were read. It states `O_(d,eta)(n+N^(d+eta))` for fixed dimension d and fixed eta>0 on explicitly listed vectors in `[-N,N]^d`. The scope statement says its Lean endpoints are conditional on cited results and external primitive correctness/cost contracts, using an abstract cost model. No Lean repository or full kernel run was inspected here; this is not end-to-end executable timing verification. [Original v3](https://arxiv.org/html/2610.12953v3), retrievals `turn163213249view2`, `turn209754370view0`.

Even assuming these stated theorems, a single-target subset-sum witness is not a partition into many disjoint equal-sum bundles, and it does not maintain dynamic donor availability. Near-linearity in the largest integer is not near-linearity in its binary encoding length. Thus neither newly located claim removes the specific local closure/copy/remapping gap identified above.

No formal verification, benchmark advantage, or new state-engine algorithm is claimed by this review.
