# Independent review of the narrow normal-release control

Reviewer: parent researcher; source author: baseline_audit. This is a source
review, not a receipt for tests or timing. The separate author validation receipt
and actual ELF inspection must supply those observations.

## Reviewed identities

- F7 complete Store: `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`.
- C1 complete Store: `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b`.
- C2 complete Store: `6780fea4f099b91fabbf5dbc486741b60f6d93d0ff43d22ef4549493feb56468`.
- Three-control main: `f8262250cde5da0e6a238edba1ec68ea4e9be2740bf3ce69a507fc0d215f50dc`.
- Frozen eight-condition plan: `027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91`.

Before any compilation or C2 timing, the first admission stopped at rustfmt's
module-declaration ordering check. The retained failure and its single formatting
correction are in `unlock-order/validation/PRE_ADMISSION_REVISION.md`. All 144 job
argument lists and their order remain byte-for-byte identical; the plan records
their digest and the previous source/plan identities. Case metadata now explicitly
says `mode=native`. No measured result prompted this correction.

The author supplied a six-added/one-deleted-line difference from C1. I read the
complete transaction implementation around both edits and the patch. Both use
`for (_, guard) in locked.into_iter().rev() { drop(guard); }`. No acquisition,
publication, index validity, callback, persistence or payload code changes.

## Correctness judgement

Acquisition remains sorted and deduplicated. Releasing in a different order
does not add an acquisition edge and therefore does not introduce a cycle in
the existing shard acquisition order. All changes are published while every
required shard is held. A transaction observer still obtains all its required
locks before executing its callback. Distinct point reads continue to lack a
cross-call snapshot guarantee; neither implementation claims otherwise.

The all-Keep exit also uses reverse release. The all-Keep predicate proves no
slot contains a V there. Explicitly releasing its guards before the normal
return does not move a live Change payload across that boundary. N=0 consumes
an empty iterator; one distinct shard has no relative order to change.

On successful mutation, all guards and the guard container are released before
`changes` and `retired_records`. Synchronous old-value destruction and the
original caller's wait for destruction remain. IntoIter owns every unconsumed
guard, so ordinary safe Rust cleanup remains available if execution unwinds.
There is no unsafe code, forgotten guard, manually changed Vec length or new
retirement owner.

Callback panic, commit error and partially acquired/unwound transactions never
reach these two normal loops. They retain the original cleanup behavior. This
patch does not make error-path staged-value destruction lock-external and does
not promise reverse order on unwind. An unexpected panic after partial
publication has the same pre-existing limitation; this patch supplies no new
rollback contract.

I found no source-level correctness blocker in that stated scope. This judgement
does not replace the complete engine's existing ownership, atomicity, TTL,
durability and crash tests.

## Mechanism and adoption limits

For transactions with exactly the same shard set, releasing the smallest shard
last means a successor that has acquired it is no longer blocked by the same
predecessor still holding a larger shard. This removes one possible redundant
admission window. It does not prove that a second park occurred in any ordinary
run, quantify its frequency, or remove contention on the first shard.

A point writer on the larger shard can acquire it between the two releases.
A successor can consequently still wait for that different owner. Partially
overlapping shard sets are another counterexample. The finite panel's uniform
trace distributes fixed adjacent pairs; it does not test arbitrary partial
overlap. Lower-prefix tail time in a diagnostic cannot erase these limits.

Reverse iteration can also delay release of the smallest shard until another
shard's unlock slow path returns, and can change emitted guard-container cleanup
code. Preserve negative throughput, CPU and tail results. An allocation count
or a static ordering argument alone is insufficient for adoption.

The original 164-record C1 prefix did not participate in the now-discovered
common host timing lock. It is retained as nonexclusive observation and cannot
establish causal performance improvements. The new three-control panel must
hold `/tmp/nazo-state-round5-timing.lock` over each complete process, preserve
all predetermined cases/repeats, and report both C2/C1 and C2/F7 directly within
one ELF. Cooperative serialization still does not establish physical-host
exclusivity, CPU-frequency control or measured coherence traffic.
