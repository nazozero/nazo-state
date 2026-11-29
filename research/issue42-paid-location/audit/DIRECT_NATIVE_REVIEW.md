# Independent source review: direct native control

Date: 2026-11-29. Reviewer: theory/source agent, separate from the implementation
and benchmark authors. Result: **no correctness blocker found for the declared
scoped contract**. This is source/contract review, not an independent claim to
have rerun the author's tests, a weak-memory proof, or a measured performance
acceptance. Exact reviewed bytes are in `direct-native-review-source.json`.

The reviewed direct-native crate was compared against parent C5 at
`1913b57fa0e561acf9b83e95c1f75e26e9434886`. The new map, store adapter, and entire
durable wrapper were read. The inherited/adapted tests were inspected as test
coverage, not relabeled as new independent tests. Byte comparison verified the
durable implementation body is identical to parent after its two documentation
lines, and the imported lifecycle and journal source bytes are unchanged.

## 1. Native ownership and all physical movements

Every resident occupies exactly one `Option<Record<K,V>>`. `Cell::insert` fills
the first free position of the compact prefix. `Cell::remove` takes the removed
record, moves the last occupied record into the hole if needed, and leaves that
last slot empty. This consumes no duplicate native owner and adds no Clone or
Unpin bound. Ordinary moves of an unpinned !Unpin value are legal; the API grants
no permanent outer-value pinning or cross-callback address stability.

The tail move stays within its physical group. The destination fingerprint is
copied separately from the upper gate fragments: those upper bits remain bound
to physical words. The moved record's unchanged deadline therefore remains in
the same minimum constraint set. Only the removed owner can invalidate an exact
minimum; it cannot make a conservative lower bound too high.

`reserve` allocates the new cells, overflow vector and optional side gates before
swapping native storage. It drains each old `Option<Record>` through `take()`,
then calls `place` for every actual native arrival. No hash table or allocator
secretly changes group membership behind the gate maintenance. Old cells are
iterated by mutable reference to avoid staging a complete large Cell. Actual
Record movements remain and must be charged.

Every path that mutates the RegionMap is reached under the exclusive shard
guard or during private construction. Shared guards cover both ordinary and
prepared callback references, so growth, tail fill and removal cannot invalidate
an admitted borrow. Removed/replaced ownership is returned or destroyed after
guards are released. The tests include pauses, but the safety argument comes
from these guard and unique-ownership facts, not timeout observations alone.

## 2. Routing, negative queries and coordinate decoding

The table keeps cached full hashes, 48-bit fingerprints, and exact Key equality.
`find` visits each relevant four-slot group, checks occupancy before exact-key
comparison, and terminates only on an exact zero-overflow continuation or one
complete cycle. `place` increments the overflow counts for precisely the full
groups passed by a resident. Removal decrements exactly the route from that
resident's home to its actual group. Tail fill stays in the group, so it needs
no survivor-route correction. Growth rebuilds every route counter and flag.

The 3-records-per-cell capacity target ensures spare physical slots for insertion
before a full probe cycle. Full hash collisions retain exact equality checks;
none of the 48-bit filters is treated as an identity or proof of global absence.

A prepared hint is `(4*cell+slot+1)` in `Option<NonZeroUsize>`. Each actual Cell
has at least four bytes and is nonzero-sized. The same Vec byte-capacity proof as
`FOUNDATIONS.md` gives a positive value no greater than `isize::MAX`, including
zero-sized K/V types; decode is exact Euclidean quotient/remainder. The packed
word is never exposed as an arbitrary user-provided borrow right. Resolution
checks current bounds, occupancy, full hash and exact Key under a newly acquired
guard. Reuse by another key falls back; reuse by the same key returns the current
incarnation, as the named contract permits. Misses are not cached.

Ordinary `read` delegates to `read_direct`, which hashes, guards, finds, checks the
native deadline and invokes the callback without constructing a PreparedRead.
It still returns coordinates from find and then resolves get; whether the
compiler removes repeated address work is an actual code-generation question.
No read-path gate mutation or shared counter was added to pretend that TTL work
was free.

## 3. Exact TTL and transported physical gates

Finite time encodings saturate at `M-1` and infinity alone uses M. Native Instant
comparison decides expiry. `time < gate` only skips, and equality causes native
inspection. `place` reads the actual incoming `expires_at`, updates the shard's
conservative wake-up hint and lowers the actual destination's gate. Growth keeps
the anchor but starts fresh destination gates; it does not copy unconverted or
stale source gates.

H1/H3 maintain exact encoded group minima: lowering is direct; removal/extension
of an old minimum causes refresh. H2/H4 keep conservative lower bounds on those
same transitions. For a full group sweep, repeated removal consumes due native
residents, the final scan obtains the exact surviving minimum, and the gate is
reset once. A clipped equality never itself authorizes destruction.

Skipped gates contribute to the shard wake-up bound; checked anchor addition
falls back to now on failure. Scanned groups contribute exact native future
minima. Thus the shard-level precheck does not invalidate a finer gate's sound
skip. Finite saturation and pre-anchor values may cause extra scanning, which is
explicitly outside the parent's injective-time amortized claim.

The deliberately broken hidden-relocation unit test is a valid negative witness
for the gate invariant. It also bypasses normal routing maintenance by design;
its asserted failure concerns expiry scanning only, not a valid complete-map
transition. It must not be reported as a failed production path.

## 4. Transactions, panic and durability

The store keeps the parent's exact declared-key transaction contract: reject
duplicates before invoking the callback; acquire unique shard guards in sorted
order; observe one Instant; call FnOnce exactly once; stage changes; reserve all
possible missing-key inserts before durable publication; then apply all changes
before releasing the first guard.

Pre-callback coordinates can be invalidated by reserve or an earlier tail-fill
in the same transaction. The apply loop correctly calls `resolve(old_location,
full_hash, exact_key)` before **every** non-Keep change. A moved survivor is thus
found again and cannot receive a different key's change. Renewal of a previously
nonlive entry was already converted to Keep. The single-key mutate path reserves
only when its old coordinate was absent, so it does not retain a displaced Some
coordinate across growth.

The stated no-panic/no-reentry Hash, Eq and destructor premise remains necessary.
A callback panic occurs before publication. Interior-mutability side effects
inside a callback are excluded from rollback. Allocation failure handling is
inherited; this review does not strengthen it into transactional recovery from
process abort.

The durable wrapper stores `Native { origin, value }` directly, so physical
movement preserves the logical origin. It retains key-scoped origin validation,
one committed transaction epoch for its births, complete-frame/checksum replay,
lifecycle interpretation before final expiry, and decoding only the final live
payloads under the accepted stable-codec contract. Its unchanged append path
calls the journal's synchronous append before publishing native changes; I/O
failure sets the failed flag and does not apply that operation. A slot coordinate
never substitutes for the logical origin. No new checkpoint API, group-commit
API, physical power-loss validation or durable-throughput claim is implied.

## 5. Costs and experimental boundaries that must remain visible

- `Cell<K,V>` is 64B aligned but can span many cache lines; large inline V increases
  every cell's stride, preallocated capacity, initialization and growth cost.
- `Option<Record>` representation, alignment padding, empty slots, full hash,
  overflow counts and optional side gates remain real storage.
- Removal can move a large native survivor. Expiry collects owned Records into a
  Vec before destruction; allocation/movement of that retirement batch is paid.
- `storage_stats` reports constructed vector capacities and type strides. It
  excludes shard/control allocations, allocator slack, other live objects and
  process memory. It is a non-atomic census and must be observed quiescently.
- No shrinking path was added. Post-deletion high-water capacity remains retained.
- The code has the parent's ordinary lock and per-shard sweep-cursor coordination;
  it does not implement P's disjoint-publication frontier or lock-free reclaim.
- The new source-envelope alternative in `FOUNDATIONS.md` is **not implemented**
  in this control. This source pays actual incoming native deadline evidence.

The evidence can establish whether this stronger control changes whole-path
costs. Merely eliminating an arena/Box edge is not permission to declare it an
original or generally faster state engine.
