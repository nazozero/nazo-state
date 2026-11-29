# Independent bounded-kernel review

Date: **2026-11-29**. Reviewer: the algebra/proof-audit subtask of the same independent number-theory/algebra research team. The reviewer did not author or edit the reviewed Rust files, did not read another contemporaneous nazo-state researcher's candidates, did not mutate Git, and ran no performance workload. This is a separate implementation review within this team, not an external academic referee report or an approval to merge a complete storage engine.

## Verdict and scope

**No blocking algebraic, exact-lookup, ownership, or new-unsafe defect was found in the final snapshots below, under the documented stable-prehash contract.** The inspected updates implement the identities proved in `interpolation_proof.md`. The reviewer reran the final diagnostic correctness suite: **2 unit tests, 17 exact-page tests, and 7 tuned-page tests passed**. The final benchmark driver compiled successfully with the requested toolchain. No speed, hardware isolation, TTL, concurrency, persistence, or engine-parity conclusion follows from this review.

The review found and closed a meaningful selector-test weakness: the original independent minimum tests used affine interpolation states for all root counts above one. A nonlinear witness supplied by this reviewer is now independently enumerated in the final tests. A benchmark seed-overflow edge was also corrected by the driver author. Both are recorded below rather than erased from the research history.

## 1. Exact reviewed snapshots

Paths are relative to `/workspace/scratch/277547d165cf/nazo-state/research/number-theory-algebra/kernel`.

| File | SHA256 |
|---|---|
| `src/lib.rs` | `84f7fd34042f887bf938dfcb5b3e4b2e5c3df9129045d89323551d4dc600925f` |
| `tests/exact_pages.rs` | `f1e7f18bd7a64662a44a3d216d55305b920422a13949d48aadf746919237c4d3` |
| `tests/tuned_pages.rs` | `6d824433204b85fbd615571a819ca8afdeaab686442d4d69844825dab7799238` |
| `src/bin/page_screen.rs` | `9ade57ef0c80141a58872f67dcb52cff6f84dc562b8bc867f1ba9164a7600789` |
| `Cargo.toml` | `1c1f71bf7e3a2d8c0f44a5ddacf631671dfc95dda0beee248de42d337d692f0f` |
| `Cargo.lock` | `3b0f1fbf5ed564ccda57003212ffa16430151a41c745e812f7f946b482372fc4` |

The source was changing during the early inspection. The initial C1/C2 library snapshot `acf4e8580c8b52be0592d2917f9df3375dcf4ffc94b148f4d1342a746cc3304f` passed an earlier 1+15+6 diagnostic suite, but it predates the two additional controls. Snapshot `eeafd60e805ca38fbaa07a3520caf553d1d14d0e65af0cd3768ea307eb1c2550` then passed 2+17+7 tests before the singleton/two-root selector specialization. The final verdict and final rerun's test counts refer to the table above. An early successful driver check was deliberately **not** attributed to its first-read hash because formatting/type-annotation edits happened concurrently; the final driver was pinned, read, and checked again.

The compiler was verified directly:

```text
rustc 1.100.0 (0ef1bc386 2026-11-09)
commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a
host: x86_64-unknown-linux-gnu
release: 1.100.0
LLVM version: 23.1.5
```

`Cargo.toml` specifies Edition 2024 and `rust-version = "1.100.0"`. The library and benchmark driver forbid new unsafe code. The hashbrown control uses the safe `HashTable` API from pinned hashbrown 0.17.2; this review is not a transitive formal proof of hashbrown, Rust, LLVM, or the standard library.

## 2. Algebra and exact lookup

### Field operations and coefficient bounds

`add` performs one conditional subtraction, justified because both inputs remain in 0..250. `sub` either subtracts canonical bytes directly or widens before adding 251. `mul` widens to `u16`; its largest product is 62,500, within range. Every result is reduced before it enters another operation. The constant inverse table uses the standard prime-modulus recurrence, whose index `251 % i` is smaller than `i`, so it refers only to previously initialized entries. The finite arithmetic unit test compares every pair of field inputs against widened modular arithmetic and verifies all 250 nonzero inverses.

The zero inverse table entry is not a substitute for a valid inverse. The new-root path first establishes that no representative has the residue, making `P(r)` nonzero. A representative-change cofactor evaluates to the product of nonzero root differences. These invariants justify each private inverse call; invalid caller prehash changes are outside the API contract, not a permitted path to violate the invariant.

### Residual insertion, quotient deletion, and representative change

For a distinct new residue, the implementation calculates `(label - Q(r)) / P(r)`, updates Q using the old P, then multiplies P by `(X-r)` in descending coefficient order. Availability of an empty physical slot implies the old root count is at most seven, so the inclusive Q update cannot exceed its eight-byte array. The new monic coefficient fits P's ninth element.

Removing a unique root computes the monic synthetic quotient and subtracts the old leading Q coefficient times that quotient. This is exactly the one-term remainder formula because Q's old degree is below the old number of roots. The removed high coefficient becomes zero, and the quotient array is zero-initialized above its new degree. Removing the final root produces P=1 and Q=0.

When a representative has siblings, the cofactor `P/(X-r)` is used with the representative-label delta and its nonzero evaluation at r. Every other root sees zero correction. The successor is an existing physical slot; no other payload moves. Removing a nonrepresentative leaves the root polynomial and locator unchanged, while its representative's collision bit is cleared exactly when only the representative remains.

### Label gate, full-key comparison, and collision fallback

`slot_for_label` validates the label range and **representative bitmap** before reading a key. It does not accept all occupied labels. This matches the C2 counting theorem, which counts the representative label set L.

A present key's residue maps to its representative. If the complete key matches that representative, it is returned. Otherwise a collision bit authorizes scanning the other occupied slots, filtered by the query residue and exact key. A present nonrepresentative is therefore found; an absent key cannot be returned because every return requires exact `u64` equality. Arbitrary full-hash collisions and all-eight-keys-at-one-residue remain correct.

The base C1/C2 helper checks the complete representative key before checking its cached residue, and may scan after a mismatching representative belonging to another residue if that representative has collisions. This can cost extra work but does not break exactness. The guarded control explicitly measures that read-path choice.

The API requires the same supplied prehash for the same live key, including updates. The implementation does not promise to repair a client which changes a live key's hash; some controls happen to tolerate some such calls, but the matched contract must remain the common documented contract.

## 3. C2 selector and retuning trigger

For every nonroot x and actual representative label s, `retune` increments the unique index `(s-Q(x))/P(x)`. Its histogram counts the exact number of off-root inputs decoding to valid representatives. Choosing the first strict minimum implements the documented tie rule. Materializing `Q+cP` with the implicit zero coefficient beyond canonical Q's array is correct at root count eight. Trimming trailing zero coefficients makes the evaluation bound reflect the actual polynomial degree.

Empty state resets the selected polynomial and metadata. The final implementation specializes a singleton: it chooses the first nonzero coefficient, namely one, sets the slope to one, and calculates the constant coefficient as Q's constant plus P's constant. For two roots canonical Q is already an affine permutation; c=0 is the first minimum, so it copies Q's first two coefficients. Both paths have exactly two coefficients with a nonzero leading coefficient, set the exact false-preimage count to zero, and avoid histogram allocation, inversions, and multiplications. These cases and the transition back to a three-root histogram have explicit tests.

The retuning trigger compares `(root_count, representative_mask)` before and after each public single-key insertion/removal. This is sufficient for the present API:

- A distinct-root insertion/removal changes the root count.
- A promotion changes the representative mask because the removed and promoted slots differ.
- A value overwrite, nonrepresentative removal, or duplicate-residue insertion retaining the representative changes neither P nor Q nor the accepted representative label set.
- A rejected full insertion changes no state.

No operation here replaces one root by another without an intervening root-count change. If such a combined mutation is added later, the trigger needs a fresh argument. Existing rotations use separate remove and insert calls, so their complete retuning costs are included.

The final invariant check evaluates all 251 inputs to confirm the materialized polynomial equals Q+cP, recomputes the actual off-root representative count, enforces it is less than m, and verifies every physically present key can still be found. This is a finite certificate check outside timed paths.

### Closed finding R1: nontrivial coefficient-selection coverage

The original `selector_is_the_first_global_minimum_by_independent_exhaustion` uses roots `19*i+7` and labels `i+1`. Those data lie on one affine map, so c=0 is already optimal for every m>=2. This is not a bug in the selector, but it left the independent optimality test mostly trivial.

The reviewer supplied roots `[0,1,3]` with labels `[1,2,3]`. They give canonical Q coefficients `[1,43,209]`; F(0)=3, F(1)=6, and the first minimizing coefficient is 13 with F=0. The implementation author added `nonlinear_locator_requires_a_nonzero_selector`, which independently enumerates all coefficients and all field inputs using a direct power-sum evaluator rather than the production Horner/inverse-histogram algorithm. It verifies the checksum, strict improvement over c=0, and the first global minimum. The test does not depend on trusting the reviewer's hardcoded c=13 calculation. This test passes in the final snapshot.

## 4. Ownership, full insertion, and additional controls

All fixed-page payloads are stored as `Option<V>` in stable slots. `get` borrows a payload through `&self`; Rust prevents simultaneous safe mutation through `&mut self` while that borrow is used. Overwrite uses `Option::replace`, returning the old V. Removal uses `take`, returning ownership. A full insertion returns `Full<V>` containing the original input value, key, and prehash. No `Clone` bound is introduced, and the drop-count test covers rejected inputs, overwritten values, removals, slot reuse, and eventual page drop.

The full-capacity check happens after existing-key lookup, so an overwrite at capacity is allowed. A genuinely new key rejected at capacity changes no polynomial, slot, mask, diagnostic counter, or tuning state. Returning the payload avoids a hidden clone or loss of the input.

`GuardedAlgebraPage` is a transparent wrapper with identical C1 storage and mutation paths. It checks the predicted representative's cached residue before invoking exact-key lookup. If the guard succeeds, that residue is physically present; if a queried key is present, its correct representative passes the guard. Thus the guard accepts exactly the live residue classes. Its dedicated test enumerates all field residues during a sequence of collision promotions and deletions. The wrapper adds no unsafe access or allocation.

`ResidueSwarPage` transparently wraps the existing SWAR page and maps supplied prehashes to `(prehash % 251) << 56`, making its tag exactly the algebraic residue. Its error mapping restores the caller's **original** prehash in `Full<V>` and moves the rejected payload back without cloning it. The transformed hash is only a control input to SWAR; it is not claimed to be a new general-purpose hash function.

**SWAR accounting qualification.** The zero-byte idiom can mark an additional adjacent byte through borrow. Occupancy and complete-key equality make lookup exact, and the test suite checks that true zero-byte candidates are never missed. However, candidate key reads can exceed those from an ideal exact byte-comparison mask, including around vacant zero-tag lanes. The actual SWAR implementation must not be described as having exactly m accepted residue classes without accounting for its overmarked candidates. The guarded algebra control supplies an exact residue-class gate separately.

There is no new unsafe block, raw-pointer dereference, manual initialization, aliasing trick, unchecked indexing, or custom reclamation in these implementations. Test conversions of borrowed addresses to integers do not dereference those addresses later. Stable physical slots do not promise stable addresses if the whole page object itself is moved.

## 5. Benchmark-driver contract review

The driver is a bounded sequential prehashed-u64 page screen. It is not a Valkey/Kevy/full-engine comparison. The matched interface does not implement TTL, isolation, durable writes, snapshots, or shared-memory concurrency, and its timing excludes upstream hash construction and outer-directory lookup. Those scope limits are material to interpreting every result.

For the feasible configured test sizes, key IDs for initial entries, negative queries, and fresh rotations occupy disjoint ranges. The mixing function is a permutation of u64: XOR-right-shifts are invertible and its multiplication constants are odd, hence invertible modulo 2^64. Key construction therefore preserves the disjointness rather than relying on probable uniqueness. Each key is assigned a stable page and prehash throughout its lifetime.

The deliberate residue-collision mode computes `(raw >> 8) * 251 + page_residue`. Its largest intermediate is below u64::MAX, and all keys assigned to one page have the same residue. Every backend receives the same externally generated keys and prehashes; the residue-SWAR transformation is its explicitly included per-operation control cost.

Occupancy and page count make query-table lengths powers of two. The odd masked stride visits the table cyclically; the one-entry case intentionally has stride zero. Dependent-hit queries take their next index from the actual stored value, with a separately generated expected cursor/checksum. Normal reads perform complete preflight checks before timing and compare the timed digest afterward. Construction includes page creation/allocation and all insert-triggered retuning. Update/rotation traces and expected return values are generated outside timing, with equal return-value assertions inside each backend's timed loop.

The final driver borrows update and rotation vectors, moving their destruction outside the measured loops. It checks the complete resulting positive state and permanent negative-query set after overwrites. After rotations it also checks that every removed key is absent. Fresh rotation keys are not reused, so that last check is valid even when a page slot is rotated repeatedly.

### Closed finding R2: seed arithmetic edge

The early driver used `seed + 7` and `seed + 31`, although its key construction explicitly used wrapping arithmetic. Large accepted u64 seeds could therefore overflow in debug builds. The final snapshot uses `wrapping_add` for both stride seeds. This finding does not imply that any measured run with ordinary small seeds was wrong.

The binary records `/proc/self/status`'s allowed CPU list. This is process-affinity evidence, **not by itself proof that hardware resources were isolated from other processes**. Isolation, process scheduling, compiler/profile flags, reproducible build evidence, repetition strategy, noise treatment, and experiment-result interpretation belong to the external experiment procedure. This reviewer did not execute or certify those procedures.

## 6. Cost and claim boundaries retained after review

The present C2 implementation retains the complete canonical inner P/Q representation **and** an additional materialized tuned polynomial. It therefore uses more metadata than the minimal mathematical P+H representation described in the proof document. Its `resident_bytes()` correctly includes the actual object; a paper or report must use the actual measured layout rather than substitute the theoretical coefficient count.

The reviewer identified that the earlier selector computed a full histogram even for m=1 and m=2 despite their closed-form optimality proofs. The author specialized those cases before the final source freeze, as described in section 3. This avoids unfairly rejecting those mathematical cases on the basis of unnecessary enumeration. For m>=3, the final implementation still charges the full histogram after each relevant mutation. A negative write-cost result for this code remains distinct from a lower bound on all implementations of the mathematical family.

The field-level guarantee F<=m-1 excludes live residues. An absent complete key may share a live residue, so under an explicitly uniform conditional-residue model, total candidate probability is bounded by `(2*m-1)/251`, not `(m-1)/251`. Under arbitrary/adaptive key distributions there is no such average-time bound. Full-key equality is what supplies exactness for every distribution.

No part of this review establishes originality. The interpolation repairs and conditioned polynomial-hashing uniformity have substantial prior art documented in `interpolation_proof.md`; the geometric or arithmetic conjectures are not correctness dependencies of this finite kernel.

## 7. Commands actually executed by the reviewer

From the crate directory:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 -Vv
/home/agent/.cargo/bin/cargo +1.100.0 test --locked --offline --lib --test exact_pages --test tuned_pages --features diagnostics
/home/agent/.cargo/bin/cargo +1.100.0 check --locked --offline --bin page_screen
```

The final diagnostic test run returned exit code 0 with 2+17+7 passing tests, no failed or ignored tests. Its unedited tool output is saved in `kernel_review_tests.log`; the preceding pre-specialization run is retained in `kernel_review_tests_pre_specialization.log`. Those reported test durations are ordinary correctness-test harness output and are not benchmark data. The final driver check returned exit code 0 against the pinned driver SHA above. The author separately reported Clippy success; the reviewer did not rerun Clippy and does not present that report as its own execution.

The reviewer read every reviewed source/test file, the manifest, the API README, and relevant installed hashbrown source while examining allocation semantics. It did not run the timing binary, change source, modify Git, or make a production deployment. Further source changes need a new hash and review of the corresponding delta.
