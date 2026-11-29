# Independent review: parked writer admission

Scope: `controls/src/parked.rs` versus the frozen round-six
`research/local-frontier/inline-prototype/src/lib.rs` at
`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`. This is a static protocol and
source-difference review, not a new weak-memory model or timing result.

## Exact changes inspected

Outside tests/doc imports, the difference adds `parking_lot::Mutex<()>` to
each shard and its `MutexGuard` to `WritePermit`; constructs that mutex; and
replaces the writer TTAS gate acquisition with:

1. acquire the writer mutex;
2. `gate.store(true, SeqCst)`;
3. construct a permit retaining the mutex guard;
4. scan every participant slot with SeqCst loads and drain active readers.

The native table, slots, participants, TTL, borrowing API, owned returns,
transaction publication and retirement code otherwise remain the same.
The following compared source sections are byte-for-byte identical:

| Source section | SHA-256 |
|---|---|
| `Shard::read` from its signature through closing brace | `9ab53ce42a75106fd47889196ebcf563ec3c2e334810601891f35174b5f84e28` |
| `Drop for ReadPermit` | `e35dc54f3f16b691acf6d20dcaf96a1bd0a27f42c2cb369c137729448f6f137d` |
| `Drop for WritePermit` | `85287b13ae8185de1746e3f807fe5ca19f84a64fc10f73131ef1ac63344a631c` |

Textual identity is **not** a measured unchanged-cost claim. A new field can
change offsets/code generation; mutex state and the gate can share physical
cache lines. Writer mutex traffic can affect readers even when their source
method is unchanged. The same-binary experiment must determine actual costs.

## Exclusion and native lifetime argument

The writer mutex supplies unique writer ownership, replacing the mutual
exclusion formerly provided by successful gate CAS. A SeqCst gate **store**
therefore suffices to close admission: no second writer can close, reopen or
mutate under a different permit until the mutex is released.

The reader/writer handshake remains the same SC exclusion argument. A reader
publishes its own slot before confirming the gate. A writer closes the gate
before scanning that slot. An admitted reader cannot miss the gate closure
while the writer also misses that reader's still-active announcement: that
would require the reader-store, reader-confirmation, writer-close and
writer-scan to form a cycle in the SC order. If the writer observes the
reader's later Release exit, that reader has already finished native access.
If the reader observes the writer's Release reopen, mutation has finished.
Participant exclusivity and callback lifetime remain necessary assumptions.

`WritePermit::drop` reopens the gate with Release before Rust drops its fields,
including the held mutex guard. That ordering is safe: the destructor performs
no table access after reopening, and a succeeding writer must first acquire
the mutex and then close/drain again. A reader that enters between reopening
and the next writer's closure is included in that next drain.

The permit is constructed immediately after the atomic closure without any
allocation or user callback in between. Normal callback unwind drops the
permit and releases both reader gate and writer mutex. Mutex ownership remains
held while any existing reader is drained. Native values are not moved,
overwritten or destroyed while a permit for their shard is still held by a
reader. Existing restrictions on reentrancy and panicking Hash/Eq/Drop remain.

This review found no new exclusion or lifetime blocker in this limited change.
It does not independently certify the complete preexisting unsafe prototype,
all compiler provenance rules or all target memory models.

## Diagnostic meaning and limits

The change adds writer work: an uncontended mutex acquisition/release plus a
separate SC gate store, whereas old Inline claimed the gate with one CAS.
The O(P) scan, O(SP) slot footprint and paused-callback blocking remain.
This is deliberately a diagnostic control for writer admission, not an
established improvement or recommended production mode.

Only writers waiting for **another writer** gain parking. The admitted writer
still uses spin/yield while draining a paused reader. Readers still use the
same spin/yield gate wait. parking_lot 0.13.0 default mutex release is unfair;
this change supplies neither a reader fairness guarantee nor a finite tail
bound. Per-role and per-thread progress, CPU cost and completed native lifetime
must accompany any throughput comparison. No hypothetical gain is asserted.
