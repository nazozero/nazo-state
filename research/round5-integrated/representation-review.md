# Joint routing and expiration witnesses

Round five, Issue #37. This document derives and implements one small new-to-project
representation family. It does not claim a globally new data-structure technique,
a complete performance win, or a concurrent publication protocol.

## 1. Fixed inheritance and the compatibility decision

The source evidence read for this construction is:

| Track | Fixed commit | Relevant evidence |
|---|---|---|
| #21 | `4662232a24f5dddaa9c056c5cea6d7eb23076feb` | Issue assessment and limitations of physical/support synthesis |
| #24 | `6a6953abc6a8b16599e3af9fb6bd069d6e64a429` | `issue24/ACTIVE-COEFFICIENTS.md`, future-observation closure and raw-state boundary |
| #26 | `9ab062fb5cf074a67ec35a49772ce7c636f48e9d` | Fixed issue, closed finite representation family, exact ownership, `RESUME.md` |
| #27 | `ca70bb978bfed51b37d5b40d297453f15a1aa377` | `BATCH_THEOREM.md`, exact shared-support objective and strict 4-to-3 counterexample |
| #28 | `16a49082ccec43d00c354bae1e640487ecfb5a52` | Fixed issue, exact identity lift, destination-sensitive cost obstruction |
| #34 | `1778a60935b851e463d02cc05b3a7b50d20b8fd3` | `theory/REGION_CERTIFICATES.md`, current report/recovery and hardware limitations |

These provide complementary tools, not interchangeable state models. #24 can
remove information that no allowed future observation can distinguish. Ordinary
native `&V` reads distinguish payloads, so its aggregate quotient does not justify
discarding arbitrary values, keys, addresses of live borrowed objects, or the
information needed for future TTL changes. #26/#34 provide many exact physical
representatives of the same map; choosing among them is a different freedom.
#28 explains why the counted representation must still carry exact owners.
#27 shows why independently optimal supports can have a worse union than a
jointly chosen support. Its linear-code theorem is not directly a theorem about
native maps, but motivates making both obligations inspect the same witnesses.

The concrete question here is: can an existing pair that encodes a region's
continuation bit also supply its exact earliest expiration, without storing a
separate cached deadline? We answer yes in a precisely closed local family.
The proof does not need a graph decoder, Graver oracle, aggregate algebra or
transaction descriptor on the execution path.

## 2. State, native identity and the shared pair

There are `m >= 2` descriptor slots. A descriptor contains a full stored hash and
the unique owner of a native record `(hash, key, value, deadline)`. Keys have a
total order consistent with their identity. The record identity order is
lexicographic `(hash, key)`, using the inline hash before inspecting the full key
on a hash collision. Hash equality alone never establishes key identity.

Each deadline belongs to the ordered set of instants augmented by infinity;
`None` means infinity. The logical region is the exact key/value/deadline map
and an independent continuation Boolean `b`. No value is copied or examined
to encode metadata. The complete native record stays in its original Box until
ownership is returned or dropped; only Box descriptors move.

At occupancy `n >= 2`, impose three invariants:

1. Occupied slots are the prefix `0..n`.
2. `b` is the comparison `identity(slot 0) < identity(slot 1)`.
3. At least one of slots 0 and 1 attains the minimum deadline of all `n` owners.

At `n=1`, the singleton occupies slot `b`, as in #34. At `n=0`, an inactive
inline word stores the canonical Boolean. These exceptions do not allocate a
separate mutable bit. The exact minimum is infinity when empty, the singleton
deadline when singly occupied, and `min(d0,d1)` otherwise.

**Static coverage.** For any two or more distinct exact identities, put an
earliest owner and any other owner in the first pair, order that pair to encode
`b`, and put remaining owners in any prefix order. Thus every logical map up to
capacity and either Boolean has a representative, including tied deadlines,
all-infinite deadlines, extreme hashes and complete hash collisions. Static
coverage alone is not a dynamic closure proof; the next section supplies one.

**Fiber size.** With a unique earliest owner and fixed `n>=2`, there are
`(n-1)!` legal permutations for either fixed `b`. There are two choices of the
earliest owner's position, `(n-1)!` orders for the other owners, and swapping
the first pair is a fixed-point-free involution reversing `b`. The route-only
family has `n!/2` representatives per bit; the new condition retains a `2/n`
fraction. Thus the shared certificate consumes representation freedom, rather
than making independent information disappear.

If exactly `k` owners tie for earliest deadline, the count per bit is

`k (2n-k-1) (n-2)! / 2`.

This follows by subtracting permutations whose first two owners are both among
the `n-k` non-minima, then applying the same involution. The formula includes
the all-infinite case `k=n` and agrees with the route-only family there.

## 3. Closed transition rules

All mutations below hold the caller's exclusive access. Intermediate slot
associations are not externally visible. The proof is parameterized by `m`;
the submitted safe Rust implementation fixes `m=4` to match one descriptor line.

### Insertion: at most one survivor transfer

An exact duplicate or a full cell returns the incoming owner unchanged.
The empty and singleton transitions are inherited from #34. The singleton
pair has a unique identity order for `b` and needs at most one old-owner move.

For `n>=2`, if the incoming deadline is not earlier than the old exact minimum,
append the record at the tail. Both pair invariants remain true. If it is
earlier, retain one of the old pair owners in place and place the new owner in
the other pair slot. There is always a compatible choice: replace slot 0 if
the comparison of the incoming identity with slot 1 equals `b`; otherwise
replace slot 1. The old pair order and transitivity prove that the latter
choice has the required comparison with slot 0. Transfer the displaced owner
directly to the new tail before putting the incoming owner into its vacancy.

The old minimum no longer needs to remain in the pair because the incoming
owner is the new minimum. Exactly one survivor moves in this case. Two current
resident deadlines suffice for the decision; the supplied incoming deadline
is an operation input. All original identity/value associations are retained.

### Deletion: at most three direct vacancy transfers

Save `b`, remove the requested exact owner, and keep it for the caller. Empty
and singleton results use the low-occupancy rules above. If a removed position
is at least 2, moving the old tail into its vacancy when necessary preserves
both witnesses: at least one original minimum remains in the first pair.

It remains to delete a first-pair owner from old occupancy `n>=3`. Let `s` be
the hole, `o=1-s` the other pair position, and `t=n-1` the old tail. Scan live
deadlines to find a true remaining minimum, preferring `o` or `t` on ties.
Let `r` be this position, and choose donor `a=t` when `r=o`, otherwise `a=r`.
The final pair will contain the owner at `o` and the donor at `a`, so it contains
a true minimum. There are two cases:

* If moving `a` into `s` gives the required identity order, do that transfer.
* Otherwise move `o` into `s`, then `a` into the newly vacated `o`.

If `a != t`, move `t` into the now-vacant `a`. The final occupied prefix has
length `n-1`; its pair has the correct bit and minimum. Every transfer is into
a genuine vacancy, every moved survivor is distinct, and there are at most
three transfers. No temporary payload copy or tail-fill-then-swap repair is
used. At most `n-1` resident deadlines are read during this exceptional repair.

**Tightness within this family.** For `m>=4`, consider occupied slots with
identities `[0,1,2,3]`, deadlines `[0,5,1,6]`, and `b=true`. Delete identity 0.
Identity 2, the new unique minimum, must move from slot 2 into the first pair.
Identity 3 must leave the now-outside tail slot 3. If only those two survivors
moved, identity 1 would remain in slot 1, forcing identity 2 into slot 0;
`2<1` is false. Therefore at least three survivor identities must change slots.
The vacancy chain `1→0, 2→1, 3→2` attains three. This is a lower bound for the
specified family, not for every possible TTL-aware representation.

### TTL renewal or value replacement: at most one descriptor swap

Changing a deadline can invalidate the minimum witness even if the old pair's
numeric minimum does not change. Recompute the minimum from the exact current
owners. If a minimizing owner remains in the first pair, no movement is needed.
Otherwise swap a minimizing owner with the first-pair position chosen by the
same identity-order rule as insertion. The other pair owner stays put, so the
route bit survives; the new minimum is now in the pair. At most two survivor
identities move. A conventional swap has a temporary descriptor transfer and
must not be described as two literal vacancy transfers.

The local routine permits arbitrary deadline changes. The engine decides
whether renewal of an expired resident is legal; exact map semantics normally
reject revival. No Clone, serialization, allocation or payload reconstruction
is required by the local TTL-only change.

### Continuation changes

At occupancy at least two, swap the first pair. This toggles the bit without
changing its set of owners, so it preserves the minimum witness. Singleton
and empty bit changes use the inherited position/word rules.

Together, these transitions prove closure by induction from either empty bit.
They do not claim that every raw inactive-word image is reachable. As in #34,
inactive words are ignored except for the empty canonical Boolean, and exact
membership is always intersected with live ownership.

## 4. What is shared, and what still costs work

The physical pair is a joint sufficient witness for two *current* observations:
continuation and earliest deadline. The rest of the map is retained for exact
key lookup and for repairing those observations after arbitrary future updates.
This is compatible with #24's future-information warning: it does not mistake
the two present observations for the complete future quotient.

A counterexample is a cell whose pair deadlines are 5 and 8 and whose other
owner has deadline 10. Renewing that other owner to 1 leaves both old pair
deadlines unchanged, but changes the exact minimum. A current-minimum-only
procedure that does not inspect the update or repair the pair is wrong.
Similarly, deleting a minimizing owner requires enough retained information
to discover the next one. The precise incarnation/owner is retained, so this
repair does not resurrect a previous value with the same key.

| Operation | Descriptor work | Existing deadline work |
|---|---|---|
| Exact point lookup | Inspect four inline hashes; follow exact candidate owner(s) | Only the matched record's deadline is needed for liveness |
| Current cell minimum | No descriptor mutation | At most two boxed deadlines |
| Insertion | At most one survivor transfer plus the new owner placement | At most two old deadlines |
| Tail/non-pair deletion | At most one survivor transfer | No minimum scan |
| Pair deletion | At most three vacancy transfers | At most `n-1` current deadlines |
| Arbitrary renewal | At most one two-owner swap | At most `n` current deadlines |
| Route-bit change | At most one pair swap | None |

The four-slot concrete cell has four u64 words and four `Option<Box<Record>>`
owners, explicitly aligned to 64 bytes. Its size is checked on the actual
64-bit compiler target. The record's full hash is also retained for rehashing;
this duplication, each Box allocation, native K/V storage, alignment, allocator
metadata, array slack and any enclosing locks are additional charged storage.
In particular, a 64-byte descriptor does not make minimum extraction a
one-cache-line operation: the two deadlines reside in boxed pointees and may
require two dependent cold loads. Exact hash collisions can also require full
key comparisons and their dependent loads. No SIMD or PMU benefit is presumed.

The direct same-layout control is `JointCell<K,V,false>`. It keeps #34's
route-only ordering, appends ordinary insertions, needs at most two survivors
for deletion, and does no rearrangement on renewal. Its `minimum()` scans exact
owners. An enclosing explicit-minimum array can cache this value and pay its
own update/storage costs. The const generic removes the unused candidate
branch from generated code. This control is necessary: a side minimum may be
faster than the saved metadata and the extra repair dependencies.

## 5. Exact positive coordinate hints are compatible, but separate

A per-reader remembered `(region, slot)` may be used as an untrusted positive
candidate. Under the current region read guard, first bounds-check it, then
check occupancy, full hash and exact key equality, then evaluate the current
deadline and borrow the current native value. On failure, perform the complete
exact lookup. Any rehash, pair rotation, renewal, deletion or reused coordinate
merely causes a miss or identifies the current exact key. No saved pointer,
saved lifetime, or epoch equality is needed for this restricted optimization.

The proof does not promise that the same key incarnation remains present:
the method asks for the current value of that key, exactly as ordinary lookup
does. An incarnation-sensitive operation needs an additional checked token.
The read guard is essential for the borrow and cannot be replaced by the hint.
Existing key identity must remain stable while stored, as required by ordinary
associative containers.

A failed positive hint is not a reusable negative certificate. Consider an
absent key, retain its old failed coordinate, and insert that key elsewhere
without modifying the remembered coordinate. The old local evidence is the
same while the correct lookup result changes. A valid negative shortcut needs
complete search/exclusion evidence or a checked structural version spanning
the relevant insertion support. This is why the implementation only saves a
positive candidate and always falls back on exact lookup.

This hinted access is a separately attributed implementation optimization;
it is not the original research claim of the shared witness family.

## 6. Source, finite checks and actual scope

Source: `prototype/src/joint_cell.rs`, safe Rust 1.100.0, Edition 2024. The first
standalone verification command was:

```sh
rustc +1.100.0 --edition=2024 --test prototype/src/joint_cell.rs -o /tmp/joint-cell-tests
/tmp/joint-cell-tests --nocapture
```

The exhaustive model enumerated **8,844** legal physical states and **355,476**
requests. Its universe includes occupancy 0 through 4, every identity
permutation, both continuation bits, four deadline classes including infinity
and ties, distinct-hash and complete-collision geometries, all deletion
positions, all four renewal classes, and every order position of a newly
inserted identity. The oracle separately computes exact minima and verifies
key/value/hash associations and complete lookup, rather than trusting the
controller's selected pair. It checks transition bounds and rejects full-cell
insertions. This finite run supports the implementation; the parameterized
proof above carries claims for larger abstract `m`.

Additional tests cover 20,000 deterministic fused/control history steps,
the tight three-transfer witness, and non-Clone owners whose allocation
addresses remain stable through moves and whose destructors each run once.
Four targeted tests passed. This is not a concurrency/linearizability proof;
the enclosing engine's lock, callback, transaction, crash and durability tests
must separately validate its integration. The test copies only scalar model
instances for exhaustive enumeration, not generic native values.

## 7. Prior art and claim boundary

The construction deliberately inherits pair-order bit encoding and the
route-only region from #34. Pair-order metadata is established in
[Franceschini and Grossi, *Optimal Implicit Dictionaries over Unbounded Universes*,
Section 2.1](https://pages.di.unipi.it/grossi/PAPERS/jfit.pdf).
Combining dictionary access with priority access is also established:
[Hinze, *A Simple Implementation Technique for Priority Search Queues*](https://www.cs.ox.ac.uk/people/ralf.hinze/publications/UU-CS-2001-09.pdf)
explicitly presents that abstract data type and discusses McCreight's earlier
priority search trees. Neither "a map with a minimum" nor "implicit metadata"
is claimed as new. Those primary texts were opened during this review.

[GCC's unordered-container implementation notes](https://gcc.gnu.org/onlinedocs/libstdc++/manual/unordered_associative.html)
also document exact-equivalent insertion hints and hash-code caching; hinting
must therefore be treated as prior art, even though those particular APIs do
not establish the entire stale-coordinate protocol above.

The specific contribution here is the closed all-occupancy shared-pair family,
its exact identity/native owner lift, the fused three-vacancy deletion rule and
tight four-slot counterexample, and its direct matched experimental control.
The bounded literature check did not establish worldwide priority. Hardware
results decide whether eliminating the independent minimum is useful; the
mathematical construction survives as a scoped result if its first physical
realization is slower.
