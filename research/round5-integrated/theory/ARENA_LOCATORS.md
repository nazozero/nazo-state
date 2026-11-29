# Guarded owner coordinates after removing a stronger address obligation

Status: C5 candidate, outside every frozen C1–C4 timing source. The minimal
map source is `../arena/src/map.rs`; the core now passes the separately recorded debug/release semantic gates,
but it is **not yet timed** at this source freeze. This is a conventional sparse arena/free-list technique
applied to the complete guarded state contract, not a new allocator or a
worldwide-original hash-table architecture.

## 1. Which identity must actually remain stable?

Baseline's guarded native interface permits `&V` while its region guard is
held and returns owned V only after conflicting borrowers finish. It does
not promise that an outer V retains its address between operations. C1–C4
additionally keep every surviving Box pointee stationary, partly because the
pair/single representation uses their address order. That is a stronger
implementation invariant. The H=1..4 gate families no longer use address
order to encode anything.

An exclusive region guard supplies a precise mobility boundary: no previous
shared native reference admitted by this API can continue across a mutation.
Within that boundary, ordinary owned records may move while their logical
keys, values, deadlines and destruction responsibilities are retained. A
Vec growth is then admissible, provided it precedes creation of new borrowed
views and no user reference survives the guard boundary. Merely using an
integer slot ID would not establish any of these premises.

This is refinement of the common published contract, not equality of every
possible pointer-observing trace. Safe callbacks can convert a reference to
an integer address and compare addresses in later calls. The contract does
not guarantee those later addresses agree. Programs relying on permanent
outer addresses or a `Pin<&V>` promise require a different representation.
Moving an owned outer `Pin<Box<T>>` does not move its separately pinned T;
no blanket `Unpin` bound is justified by this arena. The independent native
address review records the exact Baseline source and callback boundary.

The scope change is explicit: keep C1–C4's fixed address tests and historical
claims; do not rewrite them as if those implementations had always allowed
native movement. C5 tests common native ownership, nested allocation identity
and guarded borrowing while separately admitting movement between guards.

## 2. Minimal owned state and invariants

Each region map contains the same C4 directory cells, overflow counters and
optional side gates, plus one native arena and a free-chain head:

```rust
enum Slot<K, V> {
    Occupied(Record<K, V>),
    Vacant { next: Option<NonZeroUsize> },
}
```

A native Record retains full hash, exact K, V and optional Instant deadline.
The arena is `Vec<Slot<K,V>>`. A directory owner is
`Option<NonZeroUsize>` storing arena index plus one. Public-to-the-crate owner
coordinates are zero-based usize values. No integer is converted into a raw
pointer, no payload is cloned, and no unsafe code is needed. The free chain
uses the vacant variant's storage; no separate free-ID array is maintained.
The enum's actual size and capacity must be measured, including its tag and
padding rather than assuming it equals Record's size.

At every guarded public operation boundary:

1. Occupied arena slots are in bijection with directory owner IDs. Every
   directory ID is in bounds and names exactly one occupied slot; every
   occupied slot has exactly one such directory occurrence.
2. The disjoint free chain visits every vacant slot exactly once and contains
   no occupied slot. The map's resident count equals occupied-slot count.
3. Each cell has a compact occupied prefix. Its fingerprint belongs to the
   exact record named by that prefix slot. Full native hash and Eq remain
   authoritative after any fingerprint match.
4. C4's exact overflow multiplicities and route predicate are unchanged.
   H=1/3 keep exact encoded cell minima; H=2/4 keep conservative lower bounds.
   H=3/4 use the side gate while preserving the unused inline value at infinity.
5. Every reference into an occupied record is covered by the current region
   guard. The write guard excludes all such continuing shared references.

These are separate invariants. Arena occupancy supplies safe access to a
current native record; it does not prove that the record has a requested key,
that it is unexpired, that an old incarnation survives or that a durable
transaction committed.

## 3. Closed transitions without per-owner allocation

### Reserve and growth

Let `A` be the arena's current slot length and `n` its resident count. The
bijection/free-chain invariant gives exactly `A-n` reusable vacancies, without
an extra maintained free counter. At most

```
max(0, additional - (A-n))
```

new arena slots are needed to admit `additional` possible insertions.
Reserve that capacity under the write guard before any durable decision.
Existing slot indices do not change when Vec relocates its backing storage.
Directory growth rehashes the same IDs into fresh cells and rebuilds overflow
and gate metadata from exact records. It does not allocate or clone a native
owner per moved directory entry.

In a transaction, reservation must happen before borrowed views that could
be invalidated by Vec growth, or after those views are fully dead and before
the durable boundary. The pre-reservation must prevent new arena/directory
backing allocations or newly fallible slot admission during the synchronized
apply stage. It does not claim that every inherited retirement-vector or
other allocation has been removed; the declared allocator-failure boundary
still applies. The wrapper owns this sequencing proof; the map's reserve
method cannot infer it from an integer ID.

Index-plus-one is representable in this model. Slot is nonzero-sized because
its occupied variant contains a u64 hash. Vec's admitted allocation limit
therefore excludes an element at usize::MAX. This is an ordinary Vec capacity
premise, not a new smaller u32 engine limit.

### Insert, replace and renewal

For an absent key, insertion pops the free head if available or appends one
reserved Slot. It installs exactly one owned Record and places exactly one
directory ID. Directory placement retains the C4 fingerprint/gate policy.
Intermediate ownership is private to the write guard; no query can observe
an occupied slot before its directory association is complete.

Replacement keeps the occupied slot and moves out the old V while installing
the new one. Renewal updates only the native deadline and gate metadata.
Neither operation compacts or relocates the arena. Neither serializes V
merely to update TTL. The returned old V is a transferred owner, not a clone.

### Remove and expiry

Remove the directory occurrence and tail-fill that cell's hole with at most
one other ID. This moves only IDs and fingerprints, not the native records
they name. As in C4, the high gate fragments remain at their physical word
positions. Move the exact removed Record out of its Slot, replace the Slot
by a vacancy linked to the old free head, and update the free head.

This frees the index for reuse without an allocator call or free-list
allocation. The moved-out Record owns its K and V until they are returned
or destroyed. All other occupied IDs remain unchanged. C4's overflow repair
and eager/lazy gate rules are then applied under the same guard.

The sweep uses exactly the C4 guarded algorithm: reject cells by their gate,
read exact native deadlines otherwise, reselect after a directory tail
transfer, and let the final no-due pass establish the survivor minimum once.
Retired Records, rather than Boxes of Records, leave the guard for later
destruction. The owning enum/free chain and directory bijection show by
induction that every native owner has one disposition; vacancies own no V.

## 4. A direct positive witness can bypass the directory

A prepared current-key query may retain a candidate arena index `i` plus its
existing hash/key. On each region-guarded access:

1. Bounds-check i and verify that the current slot is Occupied.
2. Compare the record's full hash and exact key with the query.
3. If they agree, apply the current native deadline rule and borrow its V.
4. Otherwise perform the complete exact dictionary lookup and refresh i.

No generation is required for this current-key contract. If the old index
was removed and reused for another key, exact equality rejects it. If it was
reused for the same key, returning that new current record is the required
key-query behavior. A vacancy never proves global absence; the fallback may
find the key at another index. Negative hints therefore do not become cached
negative answers.

Sparse IDs survive directory rehash and unrelated deletions. A successful
prepared access can consequently go from arena base plus scaled index to
the current record without reading a directory line or its Box pointer.
This is a concrete source-level dependency difference, not a measured cycle
or cache-miss claim. Bounds, occupancy, full hash, key equality, native value
and optional clock observations still cost work. Large record strides and
poor arena residency may erase the advantage.

A Box address cached across guards is not an equivalent free control: after
removal it cannot safely be dereferenced merely to discover whether it was
freed. It needs a live-ownership validation mechanism. C4's directory lookup
supplies one; the arena's indexed occupied/vacant storage supplies another.
The latter shares the owner storage and coordinate validity test, avoiding
a separate raw-pointer liveness registry.

### Counterexample: coordinate identity is not incarnation identity

Slot 7 contains `(k, V0)`, is removed, and is reused for `(k, V1)`. A
current-key prepared read must see V1. A handle promising the original
incarnation must reject it. The same index cannot satisfy both contracts
without additional identity evidence. Similarly, a stale numeric index for
another key must not authorize deletion or ownership extraction just because
the slot is occupied. Cross-guard mutation still begins from exact current
key validation under its write guard.

## 5. A transaction may use stronger witnesses inside its reservation

Once a declared-key transaction holds every required region exclusively and
has completed capacity reservation, it can resolve each exact live resident
once. Those captured IDs name particular current owners during that guarded
apply interval. Renew/replace can access them directly. A deletion can find
its ID among the at-most-four entries of the already known cell, avoiding a
second full-key lookup after local tail transfers.

This stronger fact depends on the transaction's domain: distinct declared
keys, no rehash during apply, no reuse of an owner before its unique planned
action consumes it, and no native borrow remaining when relocation occurs.
It is not a rule for stale IDs from a previous operation. If the operation
deletes and then reinserts arbitrary identities outside this plan, the proof
must be redone for that action order.

The first minimal C5 map only exposes owner coordinates; this paragraph is
a bounded follow-up opportunity, not a claim that the wrapper already uses
the stronger apply path. A competent Box control can also capture exact
live Box identity under one write reservation and compare that identity
within a cell. Any later experiment must credit that control, not attribute
all in-transaction lookup savings uniquely to an arena. FnOnce user code is
still executed once, with no speculative replay authorized by the witness.

## 6. Full memory and physical costs; no hidden compact-index premise

The admitted minimal candidate uses **general usize IDs**. On the executed
eight-byte-pointer target, four `Option<NonZeroUsize>` values occupy the same
32 bytes as four optional Boxes. With four u64 fingerprint words the aligned
cell remains 64 bytes. Fingerprints remain 48 bits, the packed gate remains
63 bits plus route, the separate overflow vector is unchanged, and H=3/4
still pay an additional eight-byte side gate per cell. Thus the first
comparison changes native ownership/allocation and prepared coordinates,
not the fingerprint budget or expiration algorithm.

Arena storage is approximately `arena.capacity() * size_of::<Slot<K,V>>()`
requested bytes, with exact measured sizes required. It retains holes and
unused growth capacity. Old Box storage pays each record allocation and its
allocator's actual bookkeeping/retention; unavailable allocator statistics
must stay unavailable. Native nested allocations, keys, payload buffers,
returned records, directory growth and synchronization remain additional.
There is no assumed reduction in live payload information.

A dense `Vec<Record>` is not the same construction. Deleting its interior
with `swap_remove` moves the last Record and changes that owner's ID. Its
directory occurrence must then be found and repaired. Doing that without
a full dictionary search needs a charged reverse locator/backlink, whose
own validity must follow every directory movement. It would also invalidate
more prepared coordinates. The sparse arena intentionally trades high-water
retention for a simple fixed-ID invariant and no backlink subsystem.

### Outer native movement is a charged cost, including large inline V

C5 does not promise zero byte movement. An arena growth may relocate every
live outer Record, including arbitrary inline V bytes. Native borrowed reads
still do not clone or serialize V, and renewal itself only changes metadata;
those facts do not excuse growth-time relocation. For a sequence of ordinary
copy-based out-of-place growths, with A_g initialized slots before growth g,
the source-level relocation extent is

```
sum_g A_g * size_of::<Slot<K,V>>().
```

Actual allocator work can cover capacity rather than initialized length, or
can use in-place growth or page remapping. The formula is a relocation-byte
account in the copy-based model, not a measured memory-traffic counter or
a claim about every realloc implementation. Both allocated capacity and the
actual mechanism must remain visible in physical evidence.

A sharp adverse family is large arbitrary inline values. For example,
65,536 live `[u8;4096]` payloads contain 256 MiB of native value bytes before
keys, deadlines or slot tags. A forced elementwise backing relocation in this
model moves that payload extent. The Box control retains all surviving
payload addresses and only moves its descriptors during directory growth.
This is a cost counterexample, not an executed allocator experiment. C5 may
therefore win small-wrapper paths while losing substantially on large inline
V. Baseline's permission to move values does not establish a physical gain,
and no added `V: Unpin` restriction is needed to state this distinction.

A paged/chunk arena is a stronger **unimplemented** alternative. A stable
allocation can contain several Slot records, and a directory of page owners
can grow without moving those records. It amortizes one allocation across
multiple native owners and can preserve their outer addresses while live.
It also adds a page-pointer dependency, page table storage, capacity slack,
page lifetime bookkeeping and possibly a more expensive locator decode.
Projected or old-root borrows would still require their own backing-page
protection. This alternative must receive its own source and matched physical
comparison; it cannot be credited as a property of the contiguous C5 source.

### Narrow IDs and embedded counters remain unimplemented

With an explicitly admitted u32 slot domain, four full hashes (32 bytes),
four IDs (16 bytes), one u64 gate (8 bytes) and one u64 crossing count
(8 bytes) can fit a 64-byte header. Prefix occupancy can be derived from
the ID sentinels. That could eliminate the external overflow array and
distributed fingerprint/gate packing, but it imposes a real smaller slot
namespace and changes the gate scan layout. It is **not implemented** here
and must not be described as preserving arbitrary usize capacity.

The previously proposed 512-byte grouped gate tile is likewise unimplemented.
C4's side-gate result makes gate scan locality a live cost constraint; packing
everything into one row is not automatically beneficial. Any future compact
variant must retain a general-capacity control, disclose the finite domain,
measure actual layout sizes and compare complete read/mutation/sweep paths.

## 7. Persistence and P's deaths cannot borrow authority from slot reuse

The existing durable payload origin is a logical identity scoped by key and
Put transaction. One frame can Put several distinct keys with the same txid;
the bare txid is therefore not a unique per-record arena handle. Reusing a
vacant slot neither preserves nor creates that origin. Replay must validate
the original lifecycle references and may assign completely different
volatile slots and addresses afterward. The arena should keep the origin
with its native value wrapper exactly as before, not create a second origin
lookup map or silently reinterpret an ID as a durable incarnation.

A changed log format could supply globally unique per-Put identities, but
their assignment, wrap policy, restoration and validation would be new paid
requirements. No such format or protocol is implemented in this candidate.
Even a unique durable ID would prove identity, not permission to read a
relocated allocation without a guard.

P's exact deaths concern allocation identities under a different immutable
root/borrow protocol. If a Root or Entry guard may survive publication, the
containing arena storage cannot move or reuse its cells while that permission
continues. An integer comparison after reading freed/moved storage does not
repair the lifetime error. Combining P with this arena would require protected
backing allocations or another independently proved scheme. C5 deliberately
uses its existing write exclusion instead and adds no P collector, generation
field or address-based death queue.

The connection is a permission boundary, not a universal shared epoch. Under
this guard contract, the old borrow support is empty at an admitted movement
cut, so a larger physical representation family becomes legal. Under P's
retained immutable guards, that support may remain nonempty and different
allocations must be retained. Both conclusions follow their actual rights.

## 8. Falsifiable execution gate

Before timing, independently check growth with non-Clone native payloads,
free-chain reuse under same and different full keys, complete hash collisions,
48-bit-only collisions, removal/renewal/expiry, prepared hints across growth
and reuse, exact final drops, one-shot transaction callbacks and durable
failure-before-apply. Verify cell/record/Slot sizes and the occupied/free
partition against a literal map. Keep the Box engine's stronger address tests
as historical tests, not requirements secretly deleted from its own claim.

The first comparisons should retain the same H1..4 expiration controllers,
same traces and full work. Prepared-hit speed tests need a direct-slot and
ordinary-lookup ablation. Insert/remove cost must include native move-out and
destruction; capacity/holes and arena reallocation belong in memory/growth
evidence. A cheap slot load is not enough if the full ordinary read still
loses, and no result of this candidate is yet claimed at this proof checkpoint.
