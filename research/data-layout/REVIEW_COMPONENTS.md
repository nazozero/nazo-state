# Component review: exact layouts and limits

## Review scope and independence

The reviewer authored `src/rank.rs` and `RANK_NOTES.md`; discussion of H3 here is a self-review, **not independent review**. The reviewer did not author `src/pages.rs` or the shared permutation implementation and independently inspected those source files after first-round hypotheses were frozen. This review does not cover the timing harness, full-engine integration or production readiness.

No other parallel researcher's nazo-state branches, Issue bodies or candidate results were consulted. H1/H2 findings below were returned to the implementing agent, which added explicit origin-through-growth and overflow-hole tests.

## H1/H2 source findings

No exactness or ownership-reconstruction bug was found in the inspected implementation.

1. `Page` has four 8-byte values, four 7-byte residues, two 1-byte bitmaps and two padding bytes. Its declared C layout/alignment and compile-time size assertion make each page exactly 64 bytes aligned to 64 bytes. The map starts with at least `2^8` pages, so a residue always fits 56 bits. Growth increases the page-bit count and cannot increase the required residue width.
2. An occupied unborrowed lane in physical page `s` has logical home `s`; a borrowed lane has logical home `s XOR 1`. The home is part of the key identity. `location()` checks unborrowed lanes in the home and borrowed lanes in its partner, so equal residues from neighboring homes remain distinguishable.
3. Growth recovers `mapped = (residue << old_page_bits) | logical_home`. This restores all 64 mapped-key bits before routing to the larger page array. Values are moved or copied as native `u64`; no lossy rehash or fingerprint acceptance occurs.
4. `insert()` checks the overflow table before taking an available primary lane. This is necessary: a previous primary deletion can leave a hole while the same requested key remains in overflow. Inserting into that hole without the overflow check would create a shadowing duplicate.
5. Removal clears both occupancy and borrowed ownership. Reuse of the lane writes ownership explicitly. Thus `borrowed` remains a subset of occupied lanes, and resident-count updates match insertion/removal semantics.
6. The overflow table stores the complete mapped 64-bit identity. Since the mapping is a permutation, its equality check is exact even under deliberate collision distributions.

Two necessary limitations remain explicit. The permutation is public and unkeyed, so chosen keys can concentrate all traffic in a page pair; this is not an adversarially secure generic map. The prototype has no lock/TTL/transaction/durability semantics and cannot stand in for the production engine in an equivalent-feature performance claim.

## H2 is exactly a grouped-bin capacity experiment

Fixed pairing does not create two independent random choices. It pools two deterministic neighboring pages into a single capacity-eight group. Insertion checks the logical home first, then its partner, then overflow; if either page has a vacant lane, the group still accepts the item. Therefore, after insertion-only construction, a group containing `x` logical keys has exactly `min(x,8)` primary residents and `max(x-8,0)` overflow residents. Order changes lane ownership and lookup costs, but not the group's total overflow count.

For `B` physical pages and `n` uniformly assigned keys:

- H1 has `B` bins, capacity 4, with `X ~ Binomial(n, 1/B)` per bin.
- H2 has `B/2` bins, capacity 8, with `X ~ Binomial(n, 2/B)` per pair.

The expected overflow fractions are respectively

`B * E[(X-4)+] / n` and `(B/2) * E[(X-8)+] / n`.

These binomial expressions are the finite-size model. When the Poisson approximation is appropriate, let `alpha=n/(4B)` denote logical items divided by primary slot count, **including items which subsequently reside in overflow**. Then H1 uses `lambda=4*alpha`, H2 uses `lambda=8*alpha`, and

`E[(X-c)+] = lambda * P(X >= c) - c * P(X >= c+1)`.

The fraction of all logical items in overflow is `E[(X-c)+] / lambda`. It is not the fraction of pages overflowing and not the fraction of primary slots unused.

| Logical occupancy alpha | H1: capacity 4 overflow fraction | H2: capacity 8 overflow fraction |
|---:|---:|---:|
| 0.25 | 0.4349% | 0.0147% |
| 0.50 | 3.7571% | 0.8407% |
| 0.75 | 10.6452% | 5.2337% |

These values are mathematical Poisson-model predictions, **not measured results**. A public deterministic permutation only yields the modeled distribution for the chosen input population; it gives no such guarantee for adversarial chosen keys. Actual page count is rounded to a power of two and has a minimum, so the requested capacity does not by itself establish `alpha=0.75`.

## Churn counterexample to the static overflow model

Neither H1 nor H2 promotes an existing overflow entry when a primary slot is deleted. Construct more than the primary capacity of keys in one bin/group, then remove every primary key while leaving overflow keys. The primary storage is empty but overflow still contains keys. The insertion-only expression `max(live_group_keys-capacity,0)` now incorrectly predicts no overflow.

This is not a map-correctness failure: lookups and removals still find the exact value in overflow. It is a space/access-cost limitation. Churn experiments must report final overflow length and actual capacities, not assume the insertion-only model remains true. Replacements also keep an entry in overflow after a primary vacancy appears. Growth reprocesses live entries and can restore the static packing state, at the cost of rebuilding.

The source's `reserved_bytes()` includes actual overflow allocation and the full primary page array, but excludes allocator metadata, transient growth peak and unrelated process memory. It must not be labeled RSS.

## H3 self-review

The exact `(page,group,residue)` reconstruction and rank-directory mutation arguments are recorded in `RANK_NOTES.md`. Dense entries preserve arbitrary native ownership without a `Clone` or `Default` bound. The important negative result is structural: page occupancy is globally averaged, not individually bounded. Deliberate keys can make one page contain all `n` records, producing `O(n)` shifts for inserts/deletes and `O(log n)` reads. The bulk growth implementation sorts rebuilt pages; its worst-case bound is `O(n + sum(m_i log m_i))`, not unconditional linear time.

Borrowing remains enforced by safe Rust because all mutations require `&mut self`. There is no proposed concurrent publication or reclamation algorithm here. A separate reviewer is still needed before treating H3 as independently reviewed.

## H1b follow-up: word-coded certificates

The reviewer independently inspected the generalized `LayoutMap<P: PageStorage>`, both storage implementations, the shared `mix`/`unmix` functions and the generic component tests after `WordPage` was added. No correctness defect was found in the new representation or its integration. This is a source/invariant review; the root agent ran the shared test suite. It is not an independent timing reproduction.

`WordPage` stores four 64-bit certificates and four 64-bit values. Both its compile-time size assertion and the shared layout test require 64 bytes with 64-byte alignment. A certificate is `(q << 2) | 2 | owner`; zero denotes an empty lane. Since the map currently starts with at least 256 pages, `q` has at most 56 bits, comfortably below the representation's 62-bit limit. The occupied marker makes `q=0, owner=0` encode as 2, so key zero is not mistaken for vacancy. The owner bit is disjoint from the residue and the marker.

The common policy requests unborrowed identity in the logical home and borrowed identity in its fixed partner. Comparing whole certificates therefore preserves exact equality. `clear()` sets the code to zero but leaves the old native value readable long enough for `remove()` to return it; both provided storage implementations satisfy that ordering. Future implementations of `PageStorage` would have to preserve this invariant, or `remove()` should retrieve the value before clearing.

Growth reads `q=code>>2`, `owner=code&1`, reconstructs the logical home from physical page XOR owner, and then restores the full mapped identity. No origin information is discarded. The generalized tests exercise both representations, both pairing modes, exact neighbor-residue collisions, duplicate prevention after primary deletion, and borrowed origins through multiple splits. The constructor now uses `checked_next_power_of_two`, resolving the earlier release-overflow edge.

This is a shared-policy representation ablation. Static Rust generic dispatch specializes the map to each layout, but the resulting instructions still need inspection before claiming SIMD or a particular branch/load count. The packed page places values before residues whereas the word page places certificates before values; any measured difference is a layout/code-generation difference, not proof that byte unpacking alone caused it. The no-promotion churn limitation remains identical in both layouts.

A useful remaining boundary check is a direct certificate test covering an empty page with `q=0`, both owner values, the largest map-reachable residue `(1<<56)-1`, clear, and reuse with the opposite owner. Existing exactness arguments cover these cases; a focused test would verify the reserved-code boundary independently of hash-generated inputs. Generic full-map tests use `u64::MAX` as an original key, which is not the same as explicitly forcing the maximum mapped residue. This is a small representation-boundary check, not a reason to broaden unrelated testing.

The review approves these implementations for the isolated component experiment only. It makes no claim of novelty, adversarial protection, production readiness, or full-engine semantic equivalence.
