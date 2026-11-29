# Logical hash-grouped native Swiss control

This is a conventional strong control for #42 under the user's corrected
objective: minimum necessary work and best actual performance. It makes no
originality claim. The new implementation reuses the direct control's guarded
Store/lifecycle contract and replaces its whole locator/owner map with ordinary
hashbrown 0.17.2 native HashTables and logical group expiry bounds.

Each shard contains a vector of native HashTables and a separate contiguous
`Option<Instant>` lower-bound vector. A key's already computed hash selects its
logical group. The remaining lower hash bits route within Swiss; the high seven
fingerprint bits are preserved explicitly. Ordinary read uses `HashTable::find`
and directly borrows the found record. It constructs no temporary coordinate.

The group has a conservative minimum native deadline; it does not use a packed
48-bit locator, relative-time conversion, owner ID, Box, arena or expiry event
queue. Swiss's private internal bucket movement stays inside its logical group
and cannot invalidate that group's expiry evidence. Global group growth moves
each owned record once and folds its actual deadline into the real destination
group. Native `Instant` remains the exact TTL authority.

Group size 64 is a declared target average, not a hard occupancy cap. Complete
hash collisions can place every key in one group. Controls at target 16 and 256
expose the lookup/expiry/metadata tradeoff; none is selected based on hidden
timings. Extra groups have real headers, allocations, unused capacity and one
more address lookup. The flat Baseline remains a necessary strong control.

Guarded current-key hints cache only `bucket+1` in one `Option<NonZeroUsize>`.
The current group is derived again from the saved hash. Bounds, full hash and
exact Key are revalidated every time; growth/removal cannot turn a hint into a
borrow right, old-incarnation token or durable origin. Raw HashTable indices are
never trusted across mutations. Hint width remains 32B for sized keys on this
64-bit target.

Before a durable decision, `reserve_hashes` uses the actual declared absent-key
hashes to reserve their actual leaves. It also performs any global regrouping.
The fixed declaration is counted directly; no per-operation dynamic map is
created for reservation. After the once-called transaction callback and any
growth, each original exact key/coordinate is revalidated before application.
All guards remain held through the complete atomic change. Expiry extraction
fully consumes `extract_if`, computes each survivor minimum in that same pass,
and destroys returned native records after releasing guards.

The tests adapted from the previous independent semantic/durable audit are
**author validation here**, and run at target 16/64/256/1024. New tests separately
verify high-tag preservation, complete-hash collisions through native bucket
growth/global regrouping/TTL, exact destruction, and no extra native table
allocation after declared batch reservation. The non-author source review is
in `../audit/GROUPED_SWISS_REVIEW.md`. This does not assert new power-loss or
durable-throughput evidence.

`storage_stats` is quiescent layout accounting: native table `allocation_size`
is hashbrown's requested allocation layout; capacity is usable record capacity;
groups are logical expiry groups. Those fields differ from physical four-slot
cell counts in the other control. Neither is allocator usable bytes or RSS/PSS.
The independent allocation census supplies those separate observations.

Build/test with exactly Rust 1.100.0, Edition 2024. Pure synchronous safe Rust;
no new Clone/Unpin bound, async runtime, business policy, retention/snapshot
contract or background thread is added. There is no main merge.
