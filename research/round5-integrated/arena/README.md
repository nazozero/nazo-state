# C5: guard-scoped arena experiment (source freeze)

This independent crate retains the C4 four-owner, 64-byte, 48-bit-fingerprint
routing/gate layout and eager/lazy inline/side controls. Native Records move
between guard intervals in a sparse arena. Occupied slots own exactly one
Record; vacant slots contain the free-chain link. Positive prepared hints name
an arena coordinate but revalidate full current hash/key under a new guard.
No generation is needed for current-key lookup; durable origins remain separate.

The public Store keeps native callback borrowing, non-Clone owned return,
exact TTL, FnOnce transactions and sync-before-publication file recovery.
The actual baseline permits outer-value relocation between callbacks. C1–C4's
stronger Box address invariant remains true for those frozen implementations;
this crate makes no such added promise. Nested native ownership is preserved.

Standard arenas, free lists and bit packing are credited techniques, not a
claim of global novelty. The experiment isolates owner allocation/placement
and current-key coordinates from C4's gate algorithm. There is no u32 capacity
restriction, narrowed index, grouped tile, owner-index-free P collector or new
WAL format. See theory/ARENA_LOCATORS.md and audit/native-address-contract.md.

C4 external matrices have completed. C5 has passed full debug and release
validation:30 unit,7 durable and5 independent semantic tests (42 total in
each mode); one ignored journal child is exercised by its passing parent.
Strict all-target/all-feature Clippy and fmt pass. No C5 performance result
exists at this source freeze. Independently reviewed source/proofs, matched
Box controls and all retained outcomes are required for its next measurement.
