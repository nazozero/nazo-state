# Source review: grouped native Swiss control

Date: 2026-11-29. Reviewer: theory/source agent, **not the implementation author**,
but a participant in the preceding design discussion. This is an internal
non-author source review, not an external independent priority or performance
assessment. Result: **no correctness blocker found for the stated contract**.
A source binding accompanies the finalized review; author execution receipts
remain separate and are not relabeled as this reviewer's tests.

## Actual implementation, beyond the design proposal

The new RegionMap uses a Vec of native `HashTable<Record<K,V>>` leaves and a
parallel Vec of `Option<Instant>` conservative deadlines. The group assignment
uses low bits of the single cached full hash. There is no per-record Box, arena
ID, custom physical four-slot filter, min-permutation decoder, or relative-time
anchor in this control. Ordinary reads call `HashTable::find` through
`find_record` and directly receive a guarded `&Record`. Coordinate interfaces
remain for prepared and transaction paths only.

This is an explicit stronger conventional implementation, with equivalent
logical native/TTL/transaction semantics. It changes both lookup structure and
expiry-group granularity/time representation. A measured difference against the
four-owner direct table cannot all be credited to one of those changes without
a further same-layout ablation. No such causal attribution is accepted here.

## 1. Membership and expiry invariant

For current group count G, every resident belongs to `g=hash & (G-1)`. Internal
Swiss relocation retains that assignment; it merely changes its bucket within
the group. Consequently the group's lower deadline remains valid through an
internal reserve, rehash, or tombstone repair without extra movement callbacks.
This is the exact reason hidden physical movement is safe here.

Interpret None as positive infinity. `lower` retains the minimum of the old
bound and any finite incoming deadline. The following preserve the invariant:

- `place` lowers both the destination-group bound and shard wake-up hint before
  insertion under exclusive protection.
- `replace` and `renew` lower those bounds before writing the new native deadline;
  extending/removing a deadline may leave a conservative early bound.
- `remove` transfers the exact current record; a departure cannot make a lower
  bound unsafe. It does not attempt to subtract min.
- Outer group-count growth creates fresh None bounds, drains every native
  resident into its actual new group, and rebuilds the shard wake-up hint from
  the retained native deadlines. There is no unmaintained cross-group move.

The native Instant comparison has no clipped-code corner case. A due group is
selected only when its finite bound is at most the observation time; otherwise
all its native residents are necessarily unexpired. Fully exhausted `extract_if`
removes every native deadline at or before now and simultaneously computes the
exact surviving minimum. `retired.extend(...)` consumes the entire extraction
iterator. Rebuilding next_expiry from every final group bound is conservative
for the whole shard. Empty/all-nonexpiring groups correctly end with None.

The selected group can contain more than TARGET residents, including all
residents under a complete-hash collision. `examined += group.len()` counts one
native predicate visit per pre-sweep resident in a selected group; it is not a
bound of TARGET, a PMU event, or the number of raw control bytes scanned.

## 2. Hash and exact identity

The implementation preserves the original high seven tag bits while shifting
post-group bits into the leaf H1 low positions. Each leaf lookup, insertion,
reserve callback and rebuild uses that same current bit count. The resident
retains the original full hash, and the equality predicate checks both that
hash and complete borrowed-key equality. Filter collisions and complete hash
collisions do not collapse identity.

The fixed tag mask is correct for the admitted 64-bit hashbrown target, whose
actual `Tag::full` source was inspected. On a 32-bit target it remains a correct
dictionary hash but does not preserve that target's native tag source bits;
performance and equal-control-entropy claims are limited to the tested target.
Likewise independent H1/tag entropy is conditional on the admitted bucket/group
sizes and original hash distribution, not a promise for malicious hash functions.

## 3. Prepared hints and native lifetimes

PreparedRead stores one `NonZeroUsize(bucket+1)` candidate and recomputes the
current group from its retained full hash on every read. A stale candidate from
an older group count or inner resize is looked up only through safe get_bucket,
then checked against the current full hash and key. Failure takes ordinary
lookup. No negative absence certificate is cached. This gives current-key
semantics after same-key reincarnation; it does not give old-incarnation identity.

The encoding does not multiply a large bucket by the number of groups. Record
has nonzero size from its cached u64 hash and deadline, even for zero-sized K/V;
the real nonempty hash-table allocation bounds each valid bucket below the
usize maximum, making bucket+1 positive and representable. All reference grants
are under a fresh shard shared guard retained through the complete callback.
Every inner/outer relocation needs the shard exclusive guard. Numeric buckets
never reconstruct a pointer or replace ownership admission.

Native V still needs neither Clone nor Unpin. The table may move an unpinned
outer V between callbacks, as the admitted contract permits. Inner buffers
preserve their allocation while owned. Removal/extraction transfers one owned
Record; no duplicate owner registry was introduced.

## 4. Reservation and atomic transactions

The critical changed preparation is `reserve_hashes([Option<u64>;N])` rather
than an unqualified per-shard insertion count. It first computes the actual
additional physical residents and completes any outer group-count change.
Only after that does it compute the pending destination groups under the new
mask. Each distinct touched group reserves exactly the count of its pending
new hashes, with the same leaf-hash closure used by placement.

Thus a batch concentrated in one leaf is reserved as a batch, and no permanent
counting index or one-allocation-per-pending-key structure is added. The fixed
array scan can be O(N^2) over the declared transaction footprint; this remains
paid work. The tested allocation-size equality before/after insertion is useful
author evidence but is not, alone, a proof against arbitrary allocator activity;
the reserve/insert contract supplies the underlying argument.

The store passes Some(hash) only for physically missing keys with staged Put
changes. An expired but still resident replacement already owns a bucket and
needs no extra resident slot. Each shard is prepared before the WAL callback.
Application resolves each old `(group,bucket)` coordinate again before changing
that key, after outer growth, inner growth, and all earlier staged mutations.
It cannot apply one key's update to a resident moved into an old bucket.

The rest of the parent contract remains: duplicate keys rejected before callback,
ordered unique shard locks, one observation Instant, exactly one FnOnce callback,
all stages prepared before changes, and publication of the complete key set
before releasing any shard guard. Hash/Eq/destructors retain the stated no-panic,
no-reentry premise. Callback interior mutability is outside rollback.

## 5. Durable integration

The wrapper retains logical `Native { origin, value }` inside the new table.
Its protocol differs from the already reviewed direct-native durable body only
in the target type parameter width/default and introductory description. Keys,
payloads, transaction epochs, renewal origins, complete frame verification and
sync-before-publication order are unchanged. Imported lifecycle and journal
sources must remain source-bound alongside the new crate.

Moving to a new bucket/group does not change the logical origin. Recovery still
interprets the whole lifecycle before final expiry and decodes final live
payloads under the inherited stable-codec logical-state contract. A successful
synchronous log append precedes application; failed I/O prevents application
and retires the durable handle. This review adds no power-loss experiment,
checkpoint/group-commit wrapper API or durable performance claim.

## 6. Fair costs and memory reporting

Logical group gates can preserve sparse-expiry gains, but coarsen the due
membership set. Finite sparse distributions, dense expiries and adversarial
hash concentrations must be observed separately. None of this imposes a need
for a more novel gate algorithm if the simple control performs best.

`storage_stats` now uses hashbrown's public `allocation_size()` for the sum of
leaf allocation layouts. This is stronger than multiplying usable capacity by
Record size. It remains the container's calculated/requested allocation bytes,
not allocator usable bytes, fragmentation, process RSS/PSS, or a peak census.
The separate auxiliary sum counts Vec storage for leaf headers and native
Option<Instant> gates. Shard objects, owner-allocated inner buffers and other
process objects are outside those fields.

The reused field names have different structural units from the four-owner map:
physical_cells means logical groups, cell_capacity sums usable leaf capacity,
cell_stride_bytes is native Record size, and cell_capacity_bytes sums leaf
allocation_size including container metadata. Reports must state these units
and must not compare them as though a Swiss logical group were one 64B cell.
Outer growing currently preallocates a TARGET-sized table in every destination;
all those allocations and retained post-delete capacities are real costs.

Source review accepts the declared implementation. Whole-path ranking still
requires the frozen source, actual executable/codegen, matching trace and
separate throughput/latency/resource observations. The result is not an excuse
to claim the best library control has been beaten before executing it.
