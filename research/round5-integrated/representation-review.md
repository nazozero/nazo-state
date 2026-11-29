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
| Q round five R2 | `eebc84266b024631b0f0bb3d098c53e8f38a846f` | `identity-projection-round5/RESUME.md`, projection/future-refinement proofs, `publication/POINTER_INTEGRATION.md`, pointer controller and experiment contract; absorbed at C3 |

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
the unique owner of a native record `(hash, key, value, deadline)`. C1/C2 used
lexicographic `(hash, key)` order and required an ordered key type. C3 inherits
Q's live-native-address lift: order exact owners by `(hash, Box address)`.
The full hash is compared inline and a tie compares the already-held owner
pointers as opaque addresses, without reading native keys. Keys now need only
equality and the enclosing store's hashing. Hash or address equality never
substitutes for full key equality in lookup. All proofs below need only a
strict total order on simultaneously live exact owners and therefore apply to
both instantiations. Section 12 states the address/lifetime premise precisely.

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
key comparisons for lookup; C3's routing-bit decoder instead orders the owner
addresses and does not read those keys. No SIMD or PMU benefit is presumed.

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

## 8. Source-frozen derivative: trade one representation bit for one deadline load

The following construction is **not implemented in the C1 engine**. It is an
independently enumerated next candidate, motivated by the two dependent loads
in Section 4; its derivation does not assert an observed hardware bottleneck.

For capacity `m>=3`, put an earliest owner at slot 0 at every nonzero occupancy.
For `n>=3`, encode `b` using the identity comparison of slots 1 and 2. For
`n=2`, store `b` in inactive inline word 2; for `n=1`, use inactive word 1;
for `n=0`, use word 0. Occupied slots always form a prefix. All words associated
with owners remain their complete hashes. Inactive words used as Booleans are
explicitly charged field writes, not free persistent memory.

Every logical map and bit has a representative: select any earliest owner for
slot 0, then orient the independent pair when it exists. With a unique minimum
and `n>=3`, a fixed-bit fiber has `(n-1)!/2` representations, exactly half the
shared-pair fiber. The minimum can now be read from one boxed owner. The
route-only query still uses inline hashes at slots 1 and 2, with C3's opaque
owner-address comparison on a hash tie. Thus fewer physical representatives buy a shorter
minimum-observation support; this is a concrete representation/cost relation.

Closed bounds are possible with at most two old-owner moves on insertion,
three on deletion, and three on arbitrary renewal. The exceptional insertion
is `n=2→3`: a new minimum must enter slot 0 while both old owners become the
oriented pair. For deletion of slot 0, first move a new minimum into its hole,
then repair the old routing pair using its remaining owner and the tail,
requiring at most three vacancy transfers. If occupancy falls below three,
preserve `b` in the now-inactive word and pack the remaining owners with a
minimum first. A deadline change can move a new minimum from the routing pair
to slot 0; if its former slot cannot receive the old minimum without reversing
the route bit, a three-owner cycle is required. These are endpoint/move bounds,
not a finished native controller or executed CPU advantage.

The separate safe Rust endpoint oracle `models/witness_width.rs` enumerates
all legal permutations at occupancy 0..4, five ordered deadline classes,
every insertion rank, every deletion and every renewal class. It searches
all exact legal successor permutations, rather than executing the proposed
controller. It found the following attained maximum minimum survivor counts:

| Family | Logical/physical states | Requests | Insert | Delete | Renew |
|---|---:|---:|---:|---:|---:|
| Existing pair witness | 10,112 | 250,700 | 1 | 3 | 2 |
| Proposed single witness | 5,802 | 143,930 | 2 | 3 | 3 |

These counts are a different model from the native transition checker and
must not be summed as unique coverage. The exact command is
`rustc +1.100.0 --edition=2024 -O models/witness_width.rs -o /tmp/witness-width`,
then `/tmp/witness-width`; it prints the maxima and explicit attaining states.
This oracle is finite and checks endpoints, not executed transfer sequences.

The next discriminator is a same-layout experiment that separates minimum
queries, extending a strict witnessed minimum, shortening a non-witness,
ordinary route misses and mixed updates. The direct side-minimum control
must stay. If its contiguous cached deadline wins, reducing two dependent
loads to one need not be sufficient.

At the C1 freeze there was also a simpler pending refinement to its conservative renewal:
only extension of a strict first-pair minimum can require a full minimum scan.
Non-pair updates need two old witness deadlines; a new earlier deadline can
swap directly into the pair. A first-pair decrease, no-op or update to a
non-minimum/tied witness retains an old minimum and needs no scan. That rule
was held until after the first source-bound measurement, so the cost of the
changed proof obligation could be measured separately. Section 10 records its
subsequent implementation.

### 8.1 Explicit online controller and exact deadline-probe tradeoff

The single-witness upper bounds have a direct online construction for all
`m>=3`, not just a good finite endpoint:

* For insertion at old `n>=3`, a non-minimum appends. A new minimum replaces
  slot 0 after transferring its old owner into the tail vacancy. The routing
  pair at 1,2 is unchanged. At `n=2→3`, either append the non-minimum into the
  correctly oriented pair (at most one old transfer), or transfer both old
  owners into their required pair order before placing a new minimum at 0
  (at most two). The smaller occupancy rules directly install a minimum at 0
  and save the independent bit in the designated inactive word.
* For deletion at old `n>=4`, deleting outside positions 0,1,2 is tail fill.
  Deleting a routing-pair member uses the inherited pair vacancy controller.
  Deleting slot 0 first selects a true new minimum at `r`. If `r>=3`, transfer
  `r→0` and then `tail→r` unless they are the same source. If `r` is in the
  routing pair, transfer `r→0`; fill the pair vacancy with the tail when that
  preserves order, or first move the other pair owner into the vacancy and
  then the tail into the resulting hole. At most three distinct owners move.
  At `n=3→2`, save the bit before mutation, keep a true minimum at 0, pack the
  other owner at 1, and write the bit into inactive word 2. At `n=2→1` the
  survivor moves to 0 when needed and the bit goes into inactive word 1.
* For deadline changes, retain slot 0 when it is still a minimum. Otherwise
  choose a new minimum at `r`. For `r>=3`, swap it with slot 0. For `r=1` or 2,
  put it at 0 and choose the unique order of the old minimum and the other
  pair owner that encodes `b`. This is either a swap or a three-owner cycle,
  with a transient descriptor temporary. No native pointee moves.

Every rule preserves exact keys, the saved independent bit and all current
deadlines. Its searches still pay for reading current owners; it does not use
an oracle to choose `r`. Deadline ties may choose any minimizer and retaining
the current witness avoids unnecessary moves.

Both families cover all legal live permutations modulo irrelevant inactive
words, not only the states of the finite test. For the pair family, insert the
target first pair in the order giving its target positions, then append the
remaining target owners: none is earlier than the minimum already in that
pair. For the single family, insert the target slot-0 minimum, then the target
pair in its final order, then append the rest. Thus the following adversaries
are not excluded by an unmentioned initialization restriction.

**Probe theorem.** Count only observations of resident deadline fields, allowing
free observation of keys and arbitrary exact deterministic computation, and
give the decoder no extra value-dependent summary. At occupancy `n>=2`, the
pair family has exact worst-case minimum-query cost two. After a decoder reads
one first-pair deadline, the unread mate can be made earlier without changing
that observation or the fixed physical identity permutation; both images are
legal. Reading a non-pair owner first cannot resolve this ambiguity either.
Two first-pair reads suffice. For the single family, one read of slot 0
suffices; zero cannot determine an arbitrary deadline because translating all
deadlines preserves every identity/position while changing the answer.

This is an exact *deadline-field observation* result, not a cache-miss or
latency theorem. The fields may already be cached, the CPU can overlap two
loads, and a separate explicit summary changes the decoder's information.
The single family retains the same logical state space while spending half
the unique-minimum permutation freedom at occupancies `n>=3` and accepting
the proved larger insertion/renewal move bound.

## 9. A general witness-cover relation, and a sharper compatibility boundary

Let `q` current obligations ask for minima of independently specified
record-local scores `w_j(r)`. Restrict to **direct-witness certificates**, whose
decoder returns `min_{r in W} w_j(r)` from one shared owner set `W`. Let `A_j`
be the set of exact native identities attaining minimum `j`. This decoder is
exact for all these extrema if and only if `W` intersects every `A_j`: an
intersection supplies a true minimum, and its absence gives a strictly greater
minimum on the finite inspected set. The representation must promise this
intersection invariant; arbitrary sampled owners do not give a certificate.
The minimum support in this model is therefore the transversal number of the
minimum-owner sets, not the sum of separately maintained index sizes. Exact
record identities remain essential. This is not a lower bound against other
encodings that reconstruct omitted score values from additional promises.

For unique minima there are `a` distinct winning owners, so the smallest shared
support contains exactly those `a` owners. If a prefix of width `w>=max(a,2)`
must contain them, and its first pair also encodes `b`, then the number of legal
permutations per bit is

`(n-a)! w! / (2 (w-a)!)`.

Choose the `w-a` additional prefix owners, permute the whole prefix, permute
the rest, and divide by the pair-swap involution. The pair-minimum family is
`a=1,w=2`. A first pair holding both minimum and maximum deadline is
`a=2,w=2` when they are unique: it has `(n-2)!` representatives per bit and
could classify a region as wholly unexpired, mixed, or wholly expired from
two deadline fields. That min/max family is a **research proposal**, not an
implemented engine feature or evidence of cheaper destruction/collection.

For arbitrary tied minimum sets, constructing a smallest `W` is the ordinary
hitting-set optimization: any nonempty sets can be encoded by assigning score
0 to set members and 1 to other records. Consequently no free general optimal
support planner is assumed. Small fixed obligations can have direct local
controllers; broad obligations may require additional search and metadata.
This is the same reason #27 optimizes a joint support and still charges its
discovery. Three independently unique minima at three different owners cannot
be certified by a two-owner-only scan without another retained summary or a
stronger placement/observation mechanism.

The physical relation is useful even when the scores are not literally time:
independent lifetime and durability predicates may share accessed owners, but
their independent facts are retained. This supplies no authority to collapse
borrow safety, deadline expiration and crash stability into one scalar epoch.

## 10. C2: exact witness invalidation, following the first physical screen

The C1 source freeze was `ab9e825`; its complete hardware results are maintained
by the root experiment ledger. The joint-cell implementation was held unchanged
through that screen. C2 subsequently replaces the always-scan renewal with a
transition derived from the existing invariant, without changing the logical
contract, the 64-byte representation, or the insertion/deletion rules.

Let an update replace deadline `d_i` by `e`, and let `j=1-i` for a first-pair
position. Infinity is larger than every finite instant.

* For `i>=2`, the old pair minimum `D` is unchanged by the record update. If
  `e>=D`, an old pair witness still proves the minimum; if `e<D`, the changed
  record is itself a proved new global minimum and can be promoted immediately.
  Both cases use exactly two resident witness deadlines and no full scan.
* For `i<2`, a decrease or equality `e<=d_i` cannot invalidate the pair's
  witness. This path reads only `d_i` and changes the requested deadline.
* For a first-pair extension `e>d_i`, if `d_j<=d_i`, the unchanged mate remains
  a global minimum. Two resident deadline reads suffice.
* Only `d_i<d_j` and `e>d_i` invalidates every currently known witness. Start
  the new best candidate from the already known `e,d_j`, then inspect current
  non-pair deadlines. The old `d_i` is a lower bound on every unchanged owner.
  Finding an unchanged deadline equal to `d_i` proves it is globally minimal
  and permits early termination. Without such a witness, an uninspected owner
  could still attain that old bound; no unconditional skip is claimed.

The remaining minimum is promoted by the same at-most-one-swap rule. Thus all
previous closure/ownership proofs apply, the maximum two moved owners remains,
and the maximum number of resident deadline loads is `n` rather than a scan
plus re-reading the pair. At occupancy at most two no scan or comparison is
needed because every owner already belongs to the witness pair. The direct
route-only control still changes metadata without any local minimum repair.

The first five-test C2 run repeated the complete 8,844-state / 355,476-request
finite controller check and the 20,000 paired control history; all passed.
The added targeted test verifies the one-read pair decrease, two-read unchanged
tail, two-read new minimum, tied-witness extension to infinity, and a strict
extension where the third read attains the old lower bound and skips the fourth
owner. These are source-level logical deadline counts, not hardware counters.
The early-exit invariant was separately checked by the visibility/lifetime
reviewer before implementation. C2's exact source SHA and physical outcomes
belong to the root checkpoint and benchmark records.

## 11. A stronger control: spend redundant hash bits on an explicit witness

Before measuring the single-minimum family, the complete engine exposes a
stronger same-size control than an extra side array. Exact identity is decided
by the full key in its owner, and the record already retains its full 64-bit
hash for rehashing. Therefore the four inline words may be fingerprints rather
than complete hashes without weakening dictionary semantics.

The planned packed control uses 61-bit inline fingerprints, and the top three
bits of word 0 store a two-bit argmin position plus one continuation bit. All
four owners occupy a prefix. Lookup checks the fingerprint, then the owner's
full stored hash and exact key; a fingerprint match alone never returns a
value. The minimum needs one checked in-range owner deadline. Empty state has
canonical argmin zero and no dereference, while all-infinite nonempty state
retains any in-range winner. It still occupies the same 64-byte aligned cell,
with no side allocation or extra record field.

Insertion appends without survivor movement and compares the incoming deadline
with the recorded winner. Deletion tail-fills at most once; if the tail was the
winner its index must follow it into the hole, and if the deleted owner was the
winner a new winner is selected from the compacted survivors. Renewal moves no
owners: a non-winner can become the new winner, while extending the chosen
winner may require a scan. Tied minima allow the same lower-bound early exit
as C2. Every overwrite of inline word 0 must preserve or restore both metadata
fields. Full hash collisions and distinct hashes with identical 61-bit
fingerprints are separate mandatory controls.

This is established fingerprinting/bit packing, included as a competent
control rather than an originality claim. It relaxes the earlier *complete
inline hash* representation restriction, but keeps exact keys, native owners,
deadlines and map behavior. The physical comparison must charge fingerprint
masks, extra false candidate loads, full-hash verification in the pointee and
metadata maintenance. It also must retain its zero-owner-movement renewal
advantage; weakening that control would make an implicit arrangement win
artificially.

The support theorem in Section 8 explicitly excludes extra value-dependent
summaries. The argmin is just such a summary, so its one-deadline query does not
contradict the pair-family lower bound. Conversely, if packed metadata wins,
the local implicit-family theorem remains valid but cannot support a general
performance advantage. This comparison is possible only because the complete
engine makes the duplicated hash and exact native identity visible in the
cost model.

At the C2 freeze, single-minimum and packed controller sources were staged
outside the measured crate and were not compiled or executed during its
measurement. Section 12 records their subsequent native implementation and
actual tests; the endpoint oracle in Section 8 remains separate evidence.

## 12. C3 implementation and absorption of Q's exact native-address lift

The single-minimum and packed control are now implemented in the same safe
`JointCell` with compile-time flags. No per-update allocation, runtime variant
dispatch, trait object or extra side field is added. The direct route-only,
pair, single and packed cells all remain 64 bytes on the executed target;
full keys, hashes and values remain in the same native record type.

### Native-address ordering removes an unnecessary key-order contract

Q R2, fixed at `eebc84266b024631b0f0bb3d098c53e8f38a846f`, applies the inherited
quartet family to live Box addresses so that equal hashes and opaque keys still
have distinct exact owner identities. We reuse that identity lift only, not
the quartet decoder, its future-route state machine, or its growth timings.
[Q's fixed integration proof](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/publication/POINTER_INTEGRATION.md)
and [experiment contract](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/EXPERIMENTS.md)
make the attribution and measurement boundary explicit.

Every `Record` contains at least its u64 hash, so it is nonzero-sized even
when K and V are zero-sized. Simultaneously live Boxes therefore have distinct
nonzero addresses. Their pointees do not move when descriptors are swapped,
compacted, rehashed or transferred. The caller's region guard holds the exact
owners through each operation. `std::ptr::from_ref(record).addr()` extracts
an opaque comparison label; no pointer is reconstructed from that integer,
and no arbitrary memory is read using it.

Consequently `(full inline hash, live owner address)` is a strict total order
on current owners. The local closure proofs use only that order and so retain
their move bounds without calling user `K::Ord`. New insertion compares the
address of the incoming record in its final Box allocation; replacing only
V/deadline retains the owner. A removed address can later be reused because
its prior owner has left the family. The coordinate hint still validates the
current full hash and full key under the current guard and claims no old
incarnation. Durability does not serialize physical owner order: replay
reconstructs a valid family from the new live allocations. This is inherited
identity transport, not a new reclamation/ABA protocol or an originality claim.

### Exact source verification

The address-based source passed nine standalone tests under Rust 1.100.0 /
Edition 2024, including these complete finite controller scopes:

| Controller | Legal physical states | Tested requests |
|---|---:|---:|
| Pair witness, original two hash geometries | 8,844 | 355,476 |
| Single witness, three hash geometries | 7,890 | 346,290 |
| Packed metadata, three hash geometries | 39,390 | 1,744,710 |

The latter two scopes include separate full-hash collisions and different full
hashes that share a 61-bit fingerprint, every insertion order position,
duplicates/full rejection, every deletion, deadline ties/infinity, all renewal
classes and route-bit changes. They are overlapping model scopes, not counts
to add as distinct universal cases. Native non-Clone tests preserve exact
addresses through both new controllers, return the specified removed owners,
and count each destructor once. The single family attains its three-owner
renewal bound in a dedicated test. The old paired-control history remains.

The checker does **not** assume that allocations arrive in increasing address
order. It allocates the complete owner pool, sorts actual Box addresses, attaches
abstract identity-rank labels, then enumerates physical permutations. Model
copies preserve the original relative address order in newly allocated pools.
For insertion, old and incoming Boxes are allocated together and the incoming
Box is selected at every possible native-address rank. Scalar labels name the
abstract exact owners; equality-preserving relabeling does not affect the
controller, whose generic bound is now `K: Eq`. Whole-store non-Ord key checks
are a separate independent review gate.

Q's future-route/filter budget is compatible with this experiment's lesson:
extra observable information must come from explicit tag capacity, physical
arrangements or a later native read. The packed control spends fingerprint
bits on a current argmin/route summary; the single family restricts physical
arrangements to shorten an observation. Neither treatment gives free independent
future information. Q's own R1 reversal—fewer migration hash reads with slower
complete growth/misses—also prevents interpreting our one-deadline result as
a CPU speedup before measuring the complete path. No Q timing is combined with
this branch's timing matrix.

## 13. C4: enlarge the legal family to match the expiration observation

The C3 physical results are fixed separately in
[C3_RESULTS.md](hardware/C3_RESULTS.md). They distinguish a mathematical
one-owner minimum from a complete-engine advantage: shortening that local
dependency does not by itself make the complete read, mutation or expiration
path dominate its competent controls. The next experiment therefore changes
the maintained obligation before changing another decoder. Its primary proof
and prior-art boundaries are in
[OBSERVATION_GATES.md](theory/OBSERVATION_GATES.md).

Write `phi` for the map's monotone, saturating finite-time encoding, with a
distinct largest infinity value `M`. For authoritative native state `S`, let

```
E(S) = min { phi(deadline(x)) : x in S },  min(empty) = M.
```

The exact-summary representation demands `L=E(S)`. The conservative family
instead admits every `0<=L<=E(S)`. This is a strict expansion of the legal
physical representations of the **same exact native state**. A query at `t`
may reject the whole cell when `phi(t)<L`. Otherwise it consults the retained
native deadlines and performs exact expiration. The new family does not erase
the residual information that later observations may need.

That distinction is necessary. States with one record expiring at time 2 or
time 3 can have the same conservative bound 1, but a sweep at time 2 returns
different results. Thus `L` alone is neither a continuation-sufficient state
quotient nor a substitute for the original deadlines. The sound implication
of a failed gate, together with native refinement on the other branch,
establishes the simulation. This is compatible with I's exact-cache repair
obstruction: C4 weakens the auxiliary cache specification while retaining the
authoritative state, rather than claiming that an exact cache became free.

### Closure and a shared repair cut

The metadata update is a meet operation in the totally ordered encoding
domain: inserting or replacing with deadline `e` uses `L'=min(L,phi(e))`.
Deletion leaves `L` unchanged because it removes a constraint. This yields
closed transitions even if an updated owner was the unique old minimum.
An exact observation later resets `L` to `E(S)` after removing all due owners.
The map's existing exclusion guard provides the cut at which the invariant
must be restored; it does not become a new lifetime or persistence authority.

The same cut strengthens the eager control. During one exclusive sweep,
deleting several due owners need not repair an exact minimum between internal
steps. The final pass that finds no due owner already visits every survivor
and determines its native minimum. C4's H=1..4 controllers share this pass,
reset once per visited cell, and reduce the encoded gates of skipped cells
before making at most one native wake-time conversion. H=1/3 still preserve
exact encoded minima at public mutation boundaries; H=2/4 may retain a smaller
bound until an observation needs refinement. This avoids manufacturing a lazy
advantage through redundant repairs inside an unobservable eager operation.

The exact false-scan charging lemma remains restricted to the injective,
unclipped domain. Outside that domain, clipping can repeatedly admit a cell
whose exact native deadlines remain in the future. Correctness still holds;
the finite repair-charge bound does not. The prototype preserves both facts.

### Executed cell representation and the physical control

The C4 cell appends one compile-time `HORIZON` parameter and preserves the
64-byte cell and the exact owned record type. H=1..4 retain four low-48-bit
fingerprints. The four high-16-bit word fragments encode a 63-bit lower bound
and one route bit. Fingerprint matches still require the owner's full 64-bit
hash and exact key before a value is returned. A record inserted into a cell
is final native ownership, not a probabilistic approximation.

These fragments belong to **physical word positions**, not to their current
owners. In particular, tail-filling a deletion copies only the low-48-bit
fingerprint into the hole. It preserves both source and destination high
fragments. A route change writes only the high route bit of word 3. Insert
moves no survivor, deletion moves at most one, and renewal writes the native
deadline without a minimum-order repair. The enclosing map supplies the time
anchor and updates the bound before publication; `JointCell` alone cannot
establish the encoded-deadline invariant.

H=1/2 use the distributed inline field. H=3/4 retain exactly the same inline
fingerprint width and owner layout but use an additional eight-byte gate per
cell in a compact side array; their unused inline field stays at infinity.
This is a stronger control than comparing against a different fingerprint
filter or a different invalidation policy. In a cold directory scan, the
inline gate can require one 64-byte cell line per cell even though no owner is
due, while a contiguous side array fits eight gates per 64-byte line. This is
an access-layout distinction, not a measured cache-miss count. Inline sharing
saves storage but can force the sweep to bring unrelated lookup data into the
cache. The experiment must charge reconstruction, filter masks, actual full
paths and both arrays' allocation capacity before choosing either layout.

The first executed cell run used Rust 1.100.0 / Edition 2024 and passed ten
tests. In addition to the unchanged three finite controller scopes in Section
12, it covers all four horizon variants, both route bits, encoding boundaries
crossing each metadata fragment, four different full hashes sharing a 48-bit
fingerprint, full-hash rejection, insertions, renewals and all four removals.
After each tail transfer and route change it checks that the complete encoded
bound is preserved. These are cell tests, separate from the independently
authored map-level monotone-time, ownership and transaction tests, and are not
C4 hardware evidence. C4's complete semantic validation and physical results
are recorded at their actual later checkpoints.

Conservative caches, meet summaries, deferred repair, fingerprint reduction
and bit packing are established techniques. The contribution here is the
explicit connection between representation-family expansion, the observation
cut and the paid physical layout, followed by a falsifiable matched engine
experiment. Neither this connection nor the implementation establishes a
worldwide-original timer or a general-purpose new state-storage algorithm.

### Exact caches and sound certificates have the same repair question

The link to I can be stated without confusing a conservative gate with an
exact quotient. Let `C(S)` be the allowed certificate values for authoritative
state `S`. Fix an already implemented native transition `T` and the complete
observation `a` available to its certificate-repair step. Let `F(a)` contain
all predecessor states consistent with that observation and the old legal
certificate. The repair step may output one value determined by `a`.

**Finite certificate repair criterion.** Such a repair exists exactly when

```
intersection { C(T(S)) : S in F(a) }
```

is nonempty for every reachable `a`.

Necessity follows because indistinguishable predecessor states receive the
same output, which must be legal for all successors. For sufficiency, choose
any member of each nonempty finite intersection. This statement concerns
certificate repair; it does not make the native transition, lookup, chosen
intersection computation or physical writes free.

For an exact cache, each allowed set is a singleton. The intersection is
nonempty precisely when the required future cache is determined by the
available observations. In I's fixed linear replacement model this yields the
additional `CP_J` target after blind assignments, beyond correctness of the
present logical result. For a lower-expiration bound, `C(S)=[0,E(S)]`; the
intersection remains an interval and zero is always sound. Meaningful
optimization therefore asks for the largest computable bound, not just the
existence of some repair.

This produces a sharp, small support-sensitive rule. If an update leaves at
least one otherwise unobserved survivor and reveals only the old lower bound
`L` and an incoming deadline encoding `e`, then `min(L,e)` is the largest
universally sound new bound. A survivor may attain `L`, so any larger answer
fails on a state with the same observations. On deletion with an unknown
survivor, the analogous sharp answer is `L`. However, known empty support has
exact minimum `M`, and replacement of the sole owner has exact minimum `e`.
Those cases need no other deadline read. Compact-prefix occupancy is existing
location evidence that can establish the exception; it need not become a new
independent summary. These conclusions hold for the admitted encoded-value
domain, not for a hidden assertion that every concrete Instant is invertible.

This is an application of established sound-abstraction reasoning. The primary
antecedent is Cousot and Cousot's
[POPL 1977 abstract-interpretation paper](https://www.di.ens.fr/~cousot/publications.www/CousotCousot-POPL-77-ACM-p238--252-1977.pdf).
The model-specific content is the exact certificate obligation, the sharp
survivor counterexample and the physical support evidence available in this
engine. It is not a claim to have originated abstract interpretation, nor a
proof that finding the best certificate intersection is efficient in general.

## 14. Later published continuations: absorbed evidence, no automatic fusion

### Q R3: a count word can replace a stronger-looking implicit construction

Q's later fixed checkpoint
`e3044069ffa13af9d0ee42740cb25db460f3d146`,
[`GROUPED_ROUTE_CONTROL.md`](https://github.com/nazozero/nazo-state/blob/e3044069ffa13af9d0ee42740cb25db460f3d146/research/identity-projection-round5/theory/GROUPED_ROUTE_CONTROL.md),
supplies a stronger control for its 24-owner future-route construction.
Physical blocks by one of eight classes, together with eight five-bit counts,
encode all three future class bits for each owner. The count word, 24 u16
query tags and overflow owner still occupy one 64-byte header; the owners
occupy three more lines. Thus a naive 72-bit independent per-slot field is
not an information lower bound for the same 256-byte physical tile.

The same counts establish exact class candidate intervals, negative
main-tile class exclusion, legal movement boundaries and future split
classes. Prefix sums can be decoded by a fixed-word multiply because every
base-32 coefficient is bounded by population 24 and cannot carry. The
grouped insertion/deletion controllers move exactly the class-boundary
owners forced by their family, with at most seven/eight survivor transfers.
These are family-scoped movement statements; pointer-order representations
can still move fewer owners on particular requests. Overflow remains a
separate lookup obligation.

This reinforces the C3 packed-control lesson. A compact explicit field
already colocated with the read support can be more useful than eliminating
that field through a larger permutation family. The shared counts genuinely
participate in several decoders, whereas an auxiliary minimum order may
only add maintenance. A full-engine integration must still charge native
candidate loads, exact collision checks, movement and decoder arithmetic.
Q's local retagging fixture supplies future class independently and does
not by itself model unchanged-key deterministic-hash churn. Its growth
transformation is a proof, not a global resize timing result. No Q R3
controller or timing is incorporated into C4.

### I: adaptive completion and current coordinates are distinct advances

I's later fixed checkpoint
`b3e9a72532474f62e3a9113552843ffa9e16531a` includes
[`ADAPTIVE-COMPLETION.md`](https://github.com/nazozero/nazo-state/blob/b3e9a72532474f62e3a9113552843ffa9e16531a/research/issue24-round5/theory/ADAPTIVE-COMPLETION.md)
and
[`INCIDENCE-COORDINATES.md`](https://github.com/nazozero/nazo-state/blob/b3e9a72532474f62e3a9113552843ffa9e16531a/research/issue24-round5/theory/INCIDENCE-COORDINATES.md).
The former gives an exact characterization on each affine observation leaf:
logical-kernel annihilation, future-cache-kernel annihilation, and feasibility
of that leaf's particular center in the chosen write/control image. A global
column condition for one fixed write set cannot substitute for the last
condition when the write set depends on the observed leaf. Its finite minimax
recurrence and strict five-versus-six raw-read/store example are proof-only
results in their declared cost model, not a practical free planner.

The elementary repair intersection in Section 13 is compatible with that
result and does not claim priority over its exact linear characterization.
For adaptive physical actions, the safe objects to intersect are commands
valid for each observation leaf, not complete raw successor arrays with
different retained native contents. The separate formal statement is in
[`CERTIFICATE_REPAIR.md`](theory/CERTIFICATE_REPAIR.md).

The incidence note changes the representation of the **current** coefficient
matrix, replacing a possibly dense fixed-reference residual by path or tree
differences and matching control sums. A fixed tree bounds membership repair
by one plus its child count and tag repair by its depth; query cost depends
on current derivative support. It explicitly distinguishes that support from
matrix rank and charges conversion, discovery and redundant locality caches.
These are meaningful geometry-dependent results, with adverse geometries
preserved. They do not provide a universal favorable basis.

The algebraic compatibility boundary is essential for this engine. Incidence
differences use additive cancellation in a ring. A TTL minimum is an
idempotent meet without an inverse: deleting an old minimizer does not reveal
the next minimum from the former scalar value. The gate construction instead
changes the auxiliary obligation to a one-sided bound and retains exact
native deadlines for later refinement. Transplanting the incidence transform
into TTL without supplying the missing evidence would repeat the old exact
cache-repair error. No incidence or adaptive-planner runtime is incorporated
into C4.

### P: exact death support narrows the collection question

P's later fixed source
`952fc56362fba0abbf2261f271c47c6ad1fcaac6` adds
[`OWNERSHIP_RETURN.md`](https://github.com/nazozero/nazo-state/blob/952fc56362fba0abbf2261f271c47c6ad1fcaac6/research/native-lifetime/theory/OWNERSHIP_RETURN.md)
and
[`EDGE_SUPPORT.md`](https://github.com/nazozero/nazo-state/blob/952fc56362fba0abbf2261f271c47c6ad1fcaac6/research/native-lifetime/theory/EDGE_SUPPORT.md).
A removal ticket keeps an exact native borrow and the linear right to ask
for ownership. Ordinary collection followed by a further admitted slot scan
can return owned `(K,V)` after every conflicting old permission has ended.
The extra scan, directory copying, owner search and possible indefinite
delay remain part of that contract. It is not an immediate owned-return
operation with unchanged progress guarantees.

The edge construction records exact removed allocation support
`D_i = S_(i-1) ∖ S_i` with the successful publication edge. No resurrection
then proves each consumed death absent from current and future roots.
Collection may examine those candidates against historical permissions
without marking the whole current support or repeatedly scanning unrelated
live owners. This changes the direction of the same incidence question.
It pays for an owner index, persistent pending deaths, edge delivery and
exact historical membership. Immutable cached full hashes accelerate the
latter; full-hash collisions still require exact pointer membership checks.

The one-shot boundary is essential. A prior cut's null predecessor forbids
redelivery of its immutable death metadata. Successful destruction or owned
return removes both pending death and unique owner before addresses can be
reused. Discarding a death before its owner arrives can lose reclamation
progress; leaving it after ownership return can reclaim a later allocation
at the reused address. These counterexamples remain part of the inherited
evidence.

The relation to C4 is a restricted certificate domain that makes omitted
work provably irrelevant. The concrete permissions differ: expiration does
not end a borrow, a consumed edge is not a deadline, and neither is a durable
decision. This guarded prototype therefore retains its own lifetime and
owned-return mechanism and imports no P collector or new ticket API. The
published immutable-root source/review also does not validate a future
mutable Q-region composition or retrying an arbitrary `FnOnce` closure.

### Subsequent fixed result checkpoints and one finite-width correction

Q's later result checkpoint
`b2d44bb17dd83dab6396c24504306b1cb71eec11` preserves its physical failures and
adds an explicit finite-hash-width correction to
[`FUTURE_REFINEMENT.md`](https://github.com/nazozero/nazo-state/blob/b2d44bb17dd83dab6396c24504306b1cb71eec11/research/identity-projection-round5/theory/FUTURE_REFINEMENT.md).
An eager tag at directory width `b` has only `min(t,w-b)` variable bits,
not unconditionally `t`. The exhausted-window indistinguishability pair
requires an unused hash bit to exist. Its preserved example
`w=4,b0=2,t=2,d=1` has a one-variable-bit eager tag. The archived Q parameters
retain enough high bits, so this correction changes the proof's scope,
not those source-bound measurements. This branch does not rely on an
unavailable next hash bit either.

Q also records the stronger classical unary-count control: eight groups and
at most 24 residents need at most 32 unary-header bits, rather than its simple
40-bit fixed counters. Prefix Filter and VQF prior art therefore bound any
claim to have invented the grouped architecture. The relevant references
and precise native/local restrictions are retained in the fixed
[`GROUPED_ROUTE_CONTROL.md`](https://github.com/nazozero/nazo-state/blob/b2d44bb17dd83dab6396c24504306b1cb71eec11/research/identity-projection-round5/theory/GROUPED_ROUTE_CONTROL.md).
Its complete result report still finds no whole-dictionary superiority.

I's later result checkpoint
`f069b7c3d36924916228ff1df2b6bf03745fe44e` now reports the separately frozen
141-row tree matrix. The fixed
[`final synthesis review`](https://github.com/nazozero/nazo-state/blob/f069b7c3d36924916228ff1df2b6bf03745fe44e/research/issue24-round5/review/FINAL-SYNTHESIS-REVIEW.md)
and
[`numerical review`](https://github.com/nazozero/nazo-state/blob/f069b7c3d36924916228ff1df2b6bf03745fe44e/research/issue24-round5/review/BOUNDARY-NUMERICAL-REVIEW.md)
preserve the actual favorable low-churn subtree family and the zero,
interval, irregular and high-churn qualifications. In particular, improving
the old reference on zero incidence does not beat the eager control there,
and a specialized supplied-subtree rank-one control was not measured.
Those units include a native mutation, key read and column query; they are
not these prototypes' ordinary KV operations. No I timing is pooled with or
used as a speedup denominator for this branch. The adaptive minimax planner,
path/Fenwick alternative and arbitrary chart selection remain outside I's
executed tree result.

### C5 refresh: P's exact death also becomes its unique owner

The read-only refresh at the C5 timing freeze found a substantive new P
checkpoint: audit/documentation `49869dabe17e96b02232cbd8f3b3feb538220005`,
implementation `d48efac4d9cd8680fefe8e925ee2285ef158db4e`, both datasets
`2551d66e1635c1d422e3e094dbc27f86b23fd82d`. Its
[`OWNERSHIP_PARTITION.md`](https://github.com/nazozero/nazo-state/blob/49869dabe17e96b02232cbd8f3b3feb538220005/research/native-lifetime/theory/OWNERSHIP_PARTITION.md)
and implemented-source review prove that exact one-shot deaths can carry
the unique native destruction responsibility as well as future-absence
evidence. Current support, unconsumed owning-edge deaths and pending deaths
partition native ownership, with private and collector-local terms during
transitions. The previous C3 Owner-address index and birth-owner arrivals are
removed. The earlier C3 cost statement remains historically accurate; it
must not be promoted to an unavoidable P cost after this result.

This does not remove C5's sparse arena: its occupied slots are the actual
native payload storage, not a redundant birth-owner index. Nor does a death
certificate make C5's moving slots suitable for P's retained old Root/Entry
references. Guarded movement, immutable old-value permission and current-key
index hints have different contracts. A generation counter cannot preserve
an already issued reference across Vec movement or in-place replacement.
The new P post-success local-only cleanup and unwind-safe destruction batches
also remain essential. The detailed inspected-source scope, counterexample,
P/Q/I pins and C5 report boundaries are recorded in
[`audit/pqi-c5-refresh.md`](audit/pqi-c5-refresh.md). Q R4 and I R9 were still
the latest published result checkpoints observed; I's #40 is a new question,
not another execution result. The subsequently inspected P final explanation
`c5311d1e2155723891f223b3983b44a75586ca7a` adds only report/navigation/audit
files; its source, proof and data pins remain the ones above. No cross-track
performance is borrowed.
