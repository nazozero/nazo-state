# Independent H value-view leaf

Completed independent-default stage: HOLD. See `VIEW_DECISION.md`; the text below
preserves the source review preceding measurement.

Reviewed 2026-12-13 UTC. H source `2c2eaf25245aeaa310aa83761969fe78c0f154d5`,
evidence `9200bee5ef8a0bca813f12e09b23d2f9ad835487`, J19. Only its changes to
`src/byte_memory/table.rs` and `src/byte_memory/table/compact.rs` are candidates.
Both parent file blobs are identical to PR e711. The f0755bc4 INFO/counter/carry
combination is not included; H branches and pu5/iqu are not modified or used.

For both table forms the live-value lookup still finds the same bucket, applies
the same row entry/deadline check, and invokes `access.observe(bucket)` exactly
once only for a live row. That method retains CAPTURE, NO_TOUCH, client no-touch
and LRU/LFU/LRM behavior. It removes only construction of discarded rich access
metadata and its extra atomic word read. Public rich EntryRef paths are intact.
No timestamp is reused between keys. The borrow remains protected by the same
table guard; allocation, persistence, indexing and mutation are untouched.

H's 27 controlled-clock checks and the actual opposite result [2,0] versus [2,2]
across seconds/24-bit wrap are retained in J19. The batch variant is rejected
for altered access-age semantics; no A timing is authorized for that variant.

H's actual default composite-parent panel has six aligned GET/MGET/mix gains,
but also 4 KiB/P64 QPS -1.7% (five adverse rounds), single-client CPU +0.5%,
and an invalid pu5 same-ELF gate. Those remain limits; they do not establish the
isolated leaf's performance on e711. No additive or cross-host gain is claimed.

A applied only those two file diffs to a clean detached e711 worktree. All 64
byte_memory tests passed with the actual default service's core feature union;
`h19-view-tests.json` fixes the exact paths, command and log digest. This covers
existing expiry, ownership, footprint, access modes, no-touch, snapshot, watch
and publication checks. Independent H CI and A's new default product/panel are
still required before an integration decision. No H experiment bundle is taken.
