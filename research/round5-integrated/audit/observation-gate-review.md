# Independent review of the C4 observation-gate hypothesis

Reviewed `theory/OBSERVATION_GATES.md` before implementation or measurement.
This is an independent mathematical/source-contract review of the proposal,
not evidence of an implemented controller or a measured improvement.
No compilation, benchmark, or hardware test was run for this review.

## 1. Strict rejection is sound under the stated encoding

Let M = 2^63 - 1. Map every finite Instant d to zero when d is at or before
anchor a, and otherwise to `min(nanos(d-a), M-1)`; map infinity to M.
This function is monotone, including both noninjective ends. If

`L <= min(phi(deadline))` and `phi(now) < L`,

then a resident with `deadline <= now` would imply

`L <= phi(deadline) <= phi(now) < L`,

a contradiction. The strict inequality is essential. At equality, even an
unclipped deadline may be exactly due. At either clipped end, equal encodings
may correspond to different native times, which is why the fallback must
check authoritative Instants rather than delete by encoded equality.

The `M-1` finite saturation cap is also essential. Mapping a finite deadline
to the infinity sentinel and then treating that sentinel as “never due” would
lose the finite deadline. The stated encoding avoids that error.

## 2. Update closure

Insertion imposes one new constraint and lowering L to `min(L, phi(e))`
satisfies it. Replacement is deletion followed by insertion of a constraint.
Deletion removes a constraint and cannot invalidate a lower bound. Increasing
a deadline weakens its constraint, so retaining the old smaller L is sound.
Decreasing a deadline requires lowering L before the new state becomes
observable. All these steps occur under the existing region exclusion.

After a fallback scan removes every due resident, resetting L to the encoded
survivor minimum restores equality. Growth and recovery must rebuild from
retained native records. They cannot copy a packed field interpreted relative
to another runtime anchor without a proved conversion.

The exact native map, values and deadlines are still present. Equal gates do
not imply equivalent full future states. The gate is sufficient evidence for
one negative expiration question; it is not the quotient of the full state
engine, and its maintenance does not bypass the earlier dynamic-minimum
counterexamples for an exact-minimum cache.

## 3. Shard wake-up conversion

For finite L, passing the gate proves `now < a + L <= d` for every finite
resident deadline d. If now is at or before a, the positive L is strictly in
its future. Otherwise passing a finite gate excludes saturation of now, so
its offset is exact and smaller than L. The lower-bound invariant excludes
any deadline whose offset is smaller than L. Therefore `a + L` is a safe
finite reconsideration time, provided its checked construction succeeds.
Construction failure must force immediate reconsideration, not disable expiry.

The infinity case should be separate: L=M implies no finite deadline, since
all finite deadlines encode below M. It supplies no finite wake candidate.
Interpreting M as a finite offset would be conservative, but would introduce
an unnecessary future wake or checked-add failure for a cell with no timer.

For the shard-level hint H, retain the invariant

`H <= min(native finite deadlines in the shard)`, with infinity when justified.

An unscanned cell contributes its finite converted gate or infinity. A scanned
cell may contribute the actual native minimum of its surviving records. Their
minimum preserves H's invariant. An earlier insertion or renewal must lower
H before publication; a later renewal/deletion may leave H stale. Reusing an
old shard hint without these update obligations would not follow from the
cell gate theorem.

## 4. Restricted false-scan charging

The proposed amortized lemma is valid only on the stated injective, unclipped
time domain. Immediately after refresh, L is exact. Insertions and deadline
decreases preserve exactness when L is lowered as specified. A deletion or
extension that leaves another minimum witness does so as well. Therefore a
scan finding no due resident requires that the cache became stale after the
preceding refresh, through removal/extension of the last applicable minimum
witness (replacement includes such removal).

Charge that scan to an exact-to-stale transition since the preceding refresh.
Each fallback scan restores equality, so these intervals do not overlap and
the same mutation is never charged twice. Multiple mutations can precede one
scan. This proves a bound on false scans, not on all due scans, their record
counts, allocation/destruction, or time per operation.

At saturation, repeated false scans without any mutation are possible: both
the encoded current time and a later actual deadline can equal M-1. At the
pre-anchor plateau, distinct native times can likewise encode as zero. These
are correctness-safe fallback cases but are explicitly outside the charging
claim. They must not be silently counted as invalidating mutations.

## 5. API and experiment boundary

Functional equivalence covers exact values, visibility, owned return,
transaction effects, and which records a complete selected-shard sweep removes.
The public diagnostic fields `SweepStats.examined` and `cells_due` may change;
they report algorithmic work. A result must not call those different cost
observations identical. Full key/full hash checks remain authoritative after
the proposed 48-bit inline filter.

The same-layout eager control is necessary. It must use the same anchor,
fingerprints, packed layout and complete semantics, with competent unchanged-
deadline/direct-insert invalidation paths. Comparing lazy 48-bit gating only
against a pointer-loaded exact witness would conflate deferred maintenance,
metadata access, fingerprint width, and native deadline reads.

No correctness blocker was found in the mathematical proposal with these
conditions. Implementation still needs exact-boundary, clipping, expiry,
renewal, packing, overflow-route and native ownership checks. This review is
not permission to remove borrower guards, to alter durable decision order, or
to claim originality for ordinary conservative caching and fingerprint packing.
