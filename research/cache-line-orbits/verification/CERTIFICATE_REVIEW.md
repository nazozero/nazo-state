# Independent certificate and hardware-cost review

Issue #34; source review on 2026-11-29. This review covers the new sequential
`CertificateCell` and exact-u64 `CertificateMap`, together with the amended
hardware-cost contract. The reviewer did not author these two certificate
modules, but did author the earlier `WordMap` from which some global routing
control was inherited. This is an internal research review, not an external
audit, a proof-assistant artifact, or production certification.

**Result:** no blocking identity, occupancy, continuation, or owner-lifetime
error was found in the reviewed source under its stated sequential contract.
The local family has a stronger restricted endpoint property described below.
This reviewer ran only the small independent Python endpoint oracle; Rust
tests, Clippy and timing remain separately evidenced by the coordinating
checkpoint. No Rust compilation or performance run was started for this review.

## 1. Hardware objective: the distinctions now hold

`HARDWARE_COST.md` correctly keeps the actual objective in an evolving machine
state. It does not equate address difference, a fitted region metric, nominal
load latency, or the number of distinct lines with elapsed CPU time.

The reviewed clarifications are material:

- The aligned region holds four **16-byte descriptors**, each consisting of
  an eight-byte word and a one-word owning handle. It is not four arbitrary
  native objects or four single-word descriptors.
- The critical-path/resource expression is a lower bound only inside a
  declared model with valid event-duration lower bounds and valid service-rate
  upper bounds. A median latency calibration or observed bandwidth does not
  by itself certify such a bound for the real CPU.
- The metric theorem's source and destination line sets are endpoint relocation
  sets. The full execution additionally pays for finding the endpoint, clearing
  source owners, compaction, temporary staging, allocation, validation,
  publication and potentially repeated ownership transfers. The separate source
  and destination subset statements must not be silently replaced by a claim
  about the complete execution's reads, writes, traffic or latency.

The physical line-subset result still requires the fixed class-slot lift or a
genuinely one-line region. An endpoint can improve the surrogate and still be
slower to find or execute. No contradiction with the actual hardware objective
was found after those qualifications.

## 2. The admitted physical family is precise

For a fixed independent continuation Boolean `b`, an empty cell stores `b` in
`words[0]`; a singleton occupies slot `b`; two or more live descriptors occupy
a prefix whose first two complete words compare increasingly exactly when
`b` is true. All live words are distinct.

This provides both bits even at occupancies zero and one. The empty case uses
an existing unused word as explicit storage. It should not be described as
eliminating all metadata. Empty positive certificates are necessary: later
cells can contain records whose route passes through this empty cell.

The actual `matching_mask` intersects comparisons with occupied owners.
Consequently stale inactive words, including `0`, `1`, arbitrary old keys and
`u64::MAX`, do not create a false match. Unlike the dense orbit decoder, this
family does not require clearing inactive key words after every move.

For the map under review, each word is the complete u64 key, so distinctness
follows from exact key uniqueness even if every hash collides. A future generic
key map using cached hashes must put all equal complete hashes into one external
exact-key fibre; otherwise the two-word ordering premise fails. It must still
retain and compare complete keys in that fibre.

The 64-byte size claim applies to this cell with one-word niche owners on the
measured target. `CertificateCell<T>` remains a generic safe Rust type, but
neither one-line size nor stable addresses of an inline `T` follow for every
`T`. The actual map uses `Box<V>`, and moving that owner preserves the pointee.

## 3. Each local transition preserves the exact native association

**Insert into an empty cell.** The incoming pair goes to slot `b`. This
preserves the bit even when `words[0]` ceases to be the decoder's input.

**Singleton to two records.** For old word `x` and new distinct word `y`, the
new slot is `[(y<x) XOR b]`. When `b=0`, this places the greater word first;
when `b=1`, it places the smaller word first. The old descriptor moves only
if its current singleton slot is not its final slot. The destination is then
vacant. For two or three existing records, simple prefix append leaves the
first pair unchanged.

**Delete the last record.** The old Boolean is read before taking its owner,
then written canonically into `words[0]`. The new empty cell therefore keeps
its positive certificate if it had one.

**Two records to one.** The sole survivor is moved to slot `b` if necessary.
If a move is necessary, its destination is exactly the removed record's hole.

**Delete from a longer prefix.** Deleting the tail needs no repair. Deleting
another slot at index at least two moves the tail to the hole and leaves the
first pair unchanged. Deleting a first-pair slot either admits that same direct
tail-fill, or requires the opposite orientation. In the latter case, the other
first-pair descriptor moves to the hole, and the tail moves to its new hole.
Distinctness makes this pair's comparison the opposite of direct tail-fill,
which is exactly the required Boolean. Both surviving identities move once.

**Flip the Boolean.** The empty word changes, the singleton changes position,
or the first two complete descriptors swap. The word fields and owner fields
are both swapped, so identity association is restored before exclusive access
ends. A safe concurrent reader cannot observe the intermediate state through
this sequential borrow API. This is not an atomic publication protocol.

**Drain.** `entries` and `into_entries` preserve the same physical slot order;
the consuming drain takes owners without invoking deletion's reordering. This
property is needed for the global staged-hash zip.

## 4. An additional restricted optimality result

Fix the current admitted representation, the requested logical change, and
the target Boolean. Among **all admitted successor representations**, this
controller minimizes the number of surviving identities whose slot differs
from its old slot. The statement holds for the parameterized `m>=2` family.

For insertion at occupancy zero or at least two, zero survivors move, so the
bound is immediate. At occupancy one, the two-word orientation uniquely fixes
the old identity's final position. Its zero-or-one move is therefore forced.

For deletion at occupancy one, no survivor exists. At occupancy two, the final
singleton slot is fixed. At greater occupancy, a tail deletion needs zero
moves. Every non-tail deletion forces the old tail identity out of the now
inactive final slot; hence at least one survivor must move. If that sole move
were used, it would have to be tail-to-hole, because every other survivor would
keep its slot. When that endpoint has the wrong first-pair orientation, it is
illegal, so at least two survivors must move. The fused repair attains two.

For a Boolean flip at occupancy one the new singleton position is forced.
At occupancy at least two, the occupied prefix is unchanged and a nontrivial
permutation is necessary. A permutation cannot change exactly one identity's
position; swapping the first pair attains the lower bound of two.

The two-survivor deletion bound is tight already for `m=3`: start with
`[0,1,2]` and `b=true`, then remove `0`. The unique one-survivor prefix repair
would give `[2,1]`, whose Boolean is false. Moving `1` to slot zero and `2` to
slot one gives the required `[1,2]`.

This result is limited to changed survivor identities in this physical family.
It is **not** minimum elapsed time, minimum source-level transfers, minimum
field writes, or optimality over every possible representation. In particular,
a pair swap changes two identities but the declared temporary-transfer model
charges three transfers. An empty Boolean update changes zero identities but
still writes metadata.

After ignoring inactive word bytes, every admitted occupied arrangement is
also constructible from the empty state with the same Boolean. For a target
of size at least two, insert its final slot-`b` word first, then the other
first-pair word, then append the remaining prefix in target order. No already
correctly placed survivor need move in that construction. The quotient retains
the empty region's explicit Boolean. This is a construction from empty, not a
claim about connectivity under only Boolean flips at fixed contents.

Arbitrary admitted **full field images** are not all reachable from `new` using
only the public transitions. The cell author identified the following useful
boundary, which this reviewer checked by last-entry cases: every reachable
`b=true` singleton with live word `w` in slot one has inactive `words[0] <= w`
or `words[0] == 1`. Entering from empty leaves the canonical word `1`; flipping
a false singleton leaves its old word `w`; deleting from an increasing pair
leaves either the removed smaller word or `w`. Operations that keep a true
singleton without leaving that occupancy preserve the property. Thus a legal
field image with live word `0` in slot one and inactive `words[0]=2` is outside
this operational orbit. Both lookup and subsequent transitions still support
that admitted image if supplied internally. The quotient coverage result must
not be promoted to full-byte reachability.

### Independent finite endpoint check

`verification/certificate_review_oracle.py` enumerates all **212** admitted
occupied-arrangement/Boolean states over five ordered words, in the quotient
that ignores inactive words. For each it checks both
Boolean requests and all insert/remove requests over six words: **2,968**
requests. It independently enumerates **20,228** admitted successor candidates
and minimizes changed survivors over that complete set. Every modeled
controller endpoint achieves that minimum.

The oracle constructs an insertion's final ordered pair directly. For deletion
it obtains the endpoint using abstract tail-fill followed by orientation; it
does not call or reproduce the Rust fused vacancy executor. It therefore checks
an endpoint property in addition to the Rust controller's tests. It does not
execute Rust or check native pointer lifetimes, instruction counts, cache
behavior, or allocator effects. Its receipt is
`results/certificate-review-oracle.json` and binds the Python and cell sources.

## 5. Global routing, ownership and failure boundaries

The map's counter invariant is: `overflow[i]` counts the exact keys whose
strict preceding circular path from home to their current cell crosses region
`i`; the cell's Boolean equals positivity of that counter. Membership changes
inside a region preserve its Boolean. A placement increments each crossed
counter, setting its Boolean only on zero-to-one. Removal decrements the same
strict path, clearing a Boolean only on one-to-zero. Rearranging descriptors
inside their region does not change this invariant.

This makes the stop certificate sound: a key located strictly later along its
route contributes to every earlier crossed region's positive count. A zero
count therefore rules out such a later placement. Positivity by itself does
not prove termination. The code checks return to its start, so an absent query
visits at most the number of cells, including valid histories with all positive
certificates. The source's positive-cycle test also now explicitly asserts an
empty positive home cell and successful retrieval of its spilled key.

Insertion and rebuild placement terminate because advertised capacity is three
records per four-slot cell. The requested resident count is staged with checked
addition and checked power-of-two rounding before growth. At the point an absent
owner is placed, at least one physical vacancy exists. No assumption of uniform
hashing is needed for that termination argument, although bad hashes can make
the route linear in table size.

All key hashing for normal queries and updates occurs before ownership changes.
Rebuild first computes every resident hash in physical iteration order and
allocates replacement cells and counters, then moves owners. Its consuming
iteration has the same order as the staged hash sequence. A user hash panic
during that staging therefore leaves existing owners, layout and capacity
unchanged. This does not undo external effects or internal mutation performed
by a pathological hasher, and stable hashing of a key remains the usual
dictionary premise. No transactional guarantee for a panicking destructor is
claimed.

Every stored native value is in one `Box<V>`. Cell changes and directory
rebuild move owners without cloning or reallocating their pointees. Replacing
an existing key changes the value in the existing allocation and returns the
old value. Removal returns the native value and ends its stored lifetime;
subsequent allocator reuse of that address is not an address-stability failure.

The `EMBEDDED=false` control maintains exactly the same encoded layouts and
update work, but reads positivity from the side counter. It is appropriately
described as a causal read-location control rather than a separately optimized
explicit-metadata map.

## 6. Relation to the metric results and remaining limits

Four-slot local transitions stay within one aligned descriptor line. This is
a useful source/destination locality guarantee, but line counts cannot select
between their differing comparisons, owner clears, stores, temporaries or
branch paths. Their region-distance term can be zero even though execution
does real work. Source-level transfer and field-write counts remain models;
compiler output and actual timing are separate evidence.

The metric note's unequal-weight counterexample explains why moving arbitrary
inline payloads would not inherit its equal-weight shortcut theorem. This
candidate instead moves fixed-width words and Box handles. That removes the
specific payload-weight obstacle; it does not automatically put the pair-order
representation into the metric theorem's fixed-class eligibility model or
price its allocations and dependent pointee reads.

The nearest-representative counterexample still rules out using a fixed number
of anchor-nearest witnesses as a general metric-optimal global finder. The
certificate cell avoids a general local finder by a direct bounded controller.
The global table continues to probe regions and maintain route counters; it
does not claim to solve that unrestricted finder problem.

The reviewed map is the exact-u64 sequential tier. It has no arbitrary-key
implementation, TTL protocol, transaction, durable publication, lock-free
reader, native multiwriter reclamation, or universal performance theorem.
Pair-order bit encoding and group overflow accounting have known antecedents;
the source and theory correctly avoid presenting them as worldwide inventions.

## Reviewed source snapshot

These digests identify the review snapshot, not future edits to the files.

| File | SHA-256 |
|---|---|
| `prototype/src/certificate_cell.rs` | `d33bd55c3b01016ebad1dfa6dc4baea551c177323f246add5f6fd9bccdf7e01d` |
| `prototype/src/certificate_map.rs` | `6a74eb0330b0109d8c1aaa790c2c149439c3757e7f99d7ac79669e46398e65bc` |
| `theory/HARDWARE_COST.md` | `d6f1e4e2214fa30e45d27429dee4e400f3d98cedddfde8004fda6242a7b00944` |
| `theory/REGION_CERTIFICATES.md` | `da30bd26697c8b994e9c0fe675e5235ade7884f46c9bbfc01d1e602bf9437061` |
| `verification/certificate_review_oracle.py` | `ee87c20e54d9f30f5ea744411728400540f2f369084a1eeb809836d1399b6fee` |
| `results/certificate-review-oracle.json` | `7152eadabc6ebab4840a685b9e187924da2ac149c72b5d51efc6d5ec8946ba4f` |
