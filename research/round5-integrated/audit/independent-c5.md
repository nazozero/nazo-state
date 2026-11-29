# Independent C5 arena composition review

## Scope and reviewed source

This reviewer authored the independent semantic/durable integration tests,
but did not author the arena map, Store adaptation or durable wrapper. The
source assessment is independent of those implementation authors. The root
process owns compilation, formatting and execution; this reviewer ran no
concurrent build or hardware experiment.

| Artifact | Reviewed SHA-256 |
|---|---|
| `arena/src/map.rs` | `d29c4e3d9762dd512a2bce743d53d279a265173b84f729d4561f68db57f40e23` |
| `arena/src/store.rs` | `33b0cb0e8226fc3f050d7fedd09091520813fed73934fc0a77ac791322bc3a95` |
| `arena/src/durable.rs` | `c58bcdaa6500f8603d1c98580a756231b0ab81289c50359d147d83a5c0861286` |
| `arena/tests/semantic_audit.rs` | `944860fd5700c645a15c97ff36ff88fdc90122f606b81ff3f64425561d2d50de` |
| `arena/tests/durable_audit.rs` | `004f7b5b30acb5c53427e11543b11d1026dff43896b52c5c421a06384ba56171` |
| `theory/ARENA_LOCATORS.md` | `6da51f959820f01d68dbeb020e7da08405332c1c7888704f6c2c916f69cd6605` |
| `arena/src/lib.rs` | `cd1fb2bcbe972456bd26f31bdd0d184395eb00bcbd776ca24700f9e6511ad0ab` |
| `arena/Cargo.lock` | `c0bbacc466880f3904664e2572eea42aefbe91ff95468760d6045c2173b4fd46` |

**Source-level finding:** no unresolved semantic blocker was found in the
reviewed composition. Test execution and optimized-binary evidence are separate
gates; the source review does not manufacture either result. C4's frozen Box
implementation and historical tests remain unchanged.

These hashes were rechecked after the root's final formatting and its two
test-only discard-lint corrections. The production map/Store/durable
algorithm did not change during that cleanup. The independent proof reading
accepts ARENA_LOCATORS at the exact hash above, including the post-sync
allocation scope correction and the large-inline-value reverse family.
The final proof rebind changes only its opening execution-status sentence:
restoring that sentence reproduces the previously reviewed
`cd6a3d8570dcf7edea6cb56e476a7b8749a403166190d1bf7c1a46baa29caced`
byte hash. The proof body is unchanged; its status now acknowledges the
completed semantic gates while keeping performance unmeasured at the freeze.

## 1. The mobility premise is supplied by the actual interface

The exact baseline contract was separately checked in
`native-address-contract.md`. It permits native references only during a
callback protected by the relevant region guard and returns an owned V after
conflicting borrowers finish. It does not promise an unchanged outer-V
address across operations. Its own direct HashTable<Record> representation
can relocate records on growth.

The arena therefore admits ordinary owned moves of Record without adding
`Clone` or `Unpin` bounds. It preserves original nested allocations and the
unique native destruction responsibility. It never promises that arbitrary
pointer-to-integer observations are equal to those of the Box implementation.
The independent tests intentionally retain address equality only within a
continuously held borrow or for a nested allocation whose owner moves.

The source continues to forbid unsafe code in this crate. No integer is
reconstructed as a native pointer. This does not remove the need to prove
the map's logical identity and publication invariants: safe access to the
wrong occupied slot would still return an incorrect value.

## 2. Ownership partition and route closure

The source uses one safe enum Slot per arena position, either an owned Record
or a next-free index. Every occupied slot has exactly one directory ID;
every vacant slot occurs exactly once in the disjoint free chain. The
directory's occupied entries remain a prefix of each four-entry cell.

Insertion consumes one vacancy or pushes one reserved slot and installs one
directory ID. Removal first removes that ID, moves the Record out, links the
now-vacant slot to the free head and returns the unique owned Record. A local
directory tail transfer moves an ID and its low-48 fingerprint together;
the high gate fragments remain attached to their physical words. Vacancies
contain no V and therefore add no independent native destruction duty.

The maintained resident count and this partition imply that the free slot
count is `arena.len() - len`. `reserve(additional)` therefore needs at most
`additional.saturating_sub(vacancies)` new initialized slot positions. Vec
reallocation can move Records while preserving all numeric indices. Directory
growth redistributes the same indices, rebuilding its overflow counts and
deadline evidence from exact native Records. No user Clone, key rehash or
payload codec is needed to perform that redistribution.

The same route invariant as C4 remains: the exact overflow count at a cell
counts residents whose route crosses it; its continuation bit is nonzero
exactly when that count is nonzero. Remove decrements the old resident's
crossed prefix. Placement has available capacity after the declared reserve,
so its cyclic search does not rely on an unproved vacant-slot discovery.

No new smaller index namespace is introduced. Directory IDs use
Option<NonZeroUsize> with index-plus-one. The nonzero Slot size and Vec's
admitted allocation bound exclude an actual slot at usize::MAX. This is a
capacity premise, not a version-wrap proof or an incarnation guarantee.

## 3. Current-key hints and in-transaction coordinates differ

A PreparedRead stores an untrusted candidate arena index. Every call first
holds the current region read guard, then checks bounds, occupied state,
full native hash and exact borrowed Key. It evaluates the native deadline
only after this current identity check. A failed candidate falls back to the
full route lookup; an earlier vacancy or miss never proves current absence.

If a removed slot is reused for a different key with the same complete hash,
Key equality rejects it. If reused for a new incarnation of the same key,
returning that new value is correct for this query API. This would be wrong
for an original-incarnation handle, which the Store does not expose. No
generation field is necessary for the claimed current-key witness.

Transaction locations are instead directory `(cell,slot)` coordinates found
under all affected write guards. Their callback completes before reservation
can move Records. Because reservation or an earlier staged deletion can
invalidate those directory coordinates, the apply loop revalidates each
coordinate against complete hash and Key and falls back when required.
Distinct declared keys prevent an earlier staged action from replacing the
logical target of a later action. The stronger direct-owner apply path in
theory Section 5 is explicitly not used by this wrapper.

## 4. FnOnce, TTL and durable decision order

The Store acquires affected regions in one global order and keeps all of
them through observation, one callback and complete publication. A callback
panic leaves its staged changes unapplied. Duplicate keys are rejected before
invocation. Reads in those regions cannot observe a paused pending renewal;
the earlier unlocked-reader/FnOnce TTL counterexample therefore remains
excluded by the same guard premise.

Single-key absent Put now reserves one possible new slot after its callback
but before the before-publication hook. A transaction reserves every possibly
absent Put per affected region before that hook. Later insertions may call
reserve again, but cannot increase arena or directory capacity beyond this
already admitted plan: deletes only add vacancies and lower occupancy,
replacements consume no new slot and declared keys are distinct. The sealed
durable hook fills origins in staged Put values; it does not change the
operation kinds or insert additional keys after the reservation count.

The new free-chain push does not allocate. This removes the proposed separate
free-Vec growth risk after a durable decision. It does **not** claim that
the whole post-sync apply stage is allocation-free: inherited retirement
vectors are still allocated there, under the declared allocator-failure
boundary. The proof text was narrowed accordingly during independent review.

Durable semantics remain payload-origin replay followed by final expiry
filtering. Logical Put origin is the transaction epoch interpreted together
with Key; several different keys in one frame may share that epoch. Arena
positions and generations are not substituted for this identity. The
journal mutex orders complete durable frames while affected region guards
remain held through native publication. The preexisting error-poisoning,
codec-observation and sync-before-visibility boundaries remain applicable.

The H1–H4 gate algorithms still use exact native deadlines as authority.
They respectively maintain eager or conservative encoded bounds in inline
or side storage, use the same strict skip test and retain finite/infinity
separation. Sweep removes due native Records, repairs a selected cell once
after its final no-due pass and releases removed owners outside the guard.
Changing the owner storage does not change those certificate premises.

## 5. Independent tests and what they discriminate

The submitted integration suite contains five semantic tests, each covering
all four gate modes. The BTreeMap trace is an adaptation of the already
independent C4 trace: 10,000 controlled operations per mode, not four
different random distributions or new exhaustive-state coverage.

| Check | Concrete failure distinguished |
|---|---|
| Reference trace with non-Clone/non-Ord keys and owned !Unpin payloads | Wrong full-key association under shared 48-bit fingerprints and repeated complete hashes; stale TTL/renew/delete/transaction state; missing or repeated destruction |
| Reuse, growth and empty/refill | Trusting an old index without exact-key validation; caching a negative answer; confusing same-key reincarnation with current-key lookup; replacing a surviving nested allocation |
| Forty-key growth transaction, panic and duplicate keys | Invalidating callback borrows before they finish; stale apply coordinates; rerunning callbacks; partial staged publication; loss/double-drop of captured or unpublished native inputs |
| Paused non-Clone !Unpin borrow versus owned extraction | Returning or destroying the native owner while an admitted reference remains usable; losing the original owned payload buffer |
| Two writers and an observer across growing regions | Exposing a partial pair, losing conflicting updates or weakening the single-callback admission path while auxiliary arenas grow |

The scripted native cases maintain per-birth destruction counters, not only
an aggregate total. They perform no cross-operation outer-address assertion.
The concurrency test is a bounded execution with barriers and exact counts;
it is not exhaustive scheduler coverage or a new lock-freedom claim.

The seven durable tests include the six adapted frozen C4 real-file controls
and one new arena-specific discriminator. That test deletes and reinserts a
key around reused slots, records actual WAL frames, independently reduces
their per-key Put epochs, verifies two same-frame births share an epoch, and
checks every Renew against its current payload birth. It then recomputes
valid framing/checksums for a stale-incarnation Renew and requires recovery
to reject that exact WrongIncarnation without truncating the complete log.

The adapted controls retain torn-final-frame prefix atomicity, complete
checksum rejection, renewal past the original deadline, final-live lazy
decode, no payload serialization on Renew and pre-append codec-error
atomicity. These remain real-file tests, not power-loss or device-sync
experiments. The shared lifecycle and journal modules retain their own
source boundaries and are not newly authored arena components.

### Executed gate and authorship boundary

The root subsequently executed the complete debug and release test gates
with Rust 1.100.0. This reviewer read the actual release log at
`/workspace/scratch/868b60a32ca6/evidence/c5-release.log` and rechecked the
source hashes above; the reviewer did not rerun those tests concurrently.

| Executed group | Passed | Scope |
|---|---:|---|
| Library unit tests | 30 | Includes the inherited lifecycle/journal tests, adapted private gate checks, arena map checks and durable I/O failure check |
| `tests/durable_audit.rs` | 7 | Six adapted C4 controls plus the new stale-origin/reused-slot discriminator |
| `tests/semantic_audit.rs` | 5 | Adapted C4 reference trace plus arena-specific complete-operation checks |
| Total per debug or release gate | 42 | Forty-two passes, **not forty-two newly authored tests** |

The ignored crash-writer entry point is intentionally launched by the passing
`acknowledged_frames_survive_process_kill` parent test. The release log records
all 42 final-frame byte cuts passing. Intentional callback panics appear in
stderr and are caught by the test; their test result is passing. The root also
reports formatting, strict all-target/all-feature Clippy and zero-example
rustdoc gates passing. No additional test count is inferred from rustdoc.

All five semantic tests run their scenarios for H1–H4. The payloads include
PhantomPinned, proving that the submitted owned-value API works without an
Unpin bound. Those payloads are **unpinned owned values**. Their presence
does not prove a new `Pin<&V>` interface, permit moving a pinned pointee or
promise outer-address stability after the callback. The separately reasoned
Pin<Box<T>> boundary is not misreported as another executed test.

The release layout check reports an eight-byte pointer, a 64-byte directory
cell, 40-byte Record and Slot for u64 K/V, 4,128-byte Record and Slot for the
4KiB inline payload, and a 144-byte map header. These are actual type-layout
observations at this target, not allocator usable sizes, RSS/PSS or cache
traffic measurements.
The root separately reran the same existing layout test to obtain an
uninterleaved census and reports identical values. That corroboration is not
counted as a new test case or a hardware performance sample.

## 6. Attribution and remaining physical questions

Sparse arenas, intrusive free chains and guarded index lookups are established
techniques. This review accepts the scoped composition and mobility premise;
it does not certify a new allocator, a generally original hash table or a
performance victory before measurement.

The C5 physical change has two effects that must be distinguished in results:

- Ordinary lookup retains the C4 64-byte/48-bit directory and changes owner
  allocation/layout, adding the arena index, bounds and Slot-state access.
- Prepared lookup additionally changes from a directory coordinate to a sparse
  owner index that survives directory growth and unrelated tail transfers.
  A prepared-read gain can include that dependency change, not only allocator
  work or cache locality.

The arena retains peak slot capacity and holes; actual Slot tags/padding,
allocator capacity and temporary growth memory must be charged. Growth can
move large inline native values, a real reverse regime against stationary
Box pointees. Nested allocations remain additional. The proof's relocation
sum is conditional copy-model accounting, not observed traffic, and its
paged arena, narrower IDs, grouped tiles and stronger transaction witnesses
remain unimplemented alternatives.

P's retained Root/Entry permissions cannot be added to a movable backing Vec
without a new storage-lifetime proof. The useful relation is that this
guarded movement cut has no continuing admitted borrow support. It is not
a shared epoch merging access permission, slot identity and durable decision.
