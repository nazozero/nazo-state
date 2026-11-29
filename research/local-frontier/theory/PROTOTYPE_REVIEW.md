# Independent protocol/source review

Reviewed source: `../prototype/src/lib.rs`, SHA-256
`f9bad4eee54bd74f2201d5ea180335f433ed3d5247ac3494f0936623c418be27`.
The reviewer wrote the independent permission proof/model and did not write the
Rust implementation. This is internal independent cross-review, not external
peer review or a complete unsafe-Rust verification.

**Verdict:** no remaining source-level safety or ordering blocker found under
the documented ordinary-operation contract, fixed exclusive participant slots,
no-reentry rule, immutable native Nodes and non-panicking Hash/Eq/destructors.
This verdict does not establish fairness, lock-freedom, a full weak-memory model
check, performance superiority, a helpable descriptor protocol, or durability.

## Checked obligations

1. **Admission and mutable directory access.** `read_permit` performs an SC
   LOOKUP announcement before its SC confirming gate load. Its first Acquire
   gate load is only an optimization. `write_permit` closes by SC CAS and reads
   each slot with SC loads until LOOKUP has ended. The returning write permit
   therefore justifies the mutable table reference. Its Release reopening
   precedes any later successfully admitted lookup of the modified table.

2. **Permission narrowing.** The reader extracts only a typed raw Node pointer
   while the table is protected. The exact lookup and TTL test are complete
   before one Release store narrows the same slot. Afterward the callback uses
   only immutable `Node::value`, not the key, table, expiration metadata or a
   saved directory reference. Missing/expired reads clear their permission before
   invoking the callback with None; no native access remains in that branch.

3. **Exact death and single-pass scans.** All current-to-death transfers are
   direct moves of the old raw Owner, and no current Node identity is republished.
   The initial drain and subsequent death loads of each slot are performed by
   the same mutating operation. Read-read coherence prevents the latter scan
   from observing a pre-projection value already ruled out by its first scan.
   A reader admitted only after reopening cannot obtain the old removed Node.
   Consequently the exact scan may advance slot by slot without an all-slot
   instantaneous snapshot. Another writer may proceed while an earlier caller
   waits; its fresh current Nodes cannot resurrect that earlier native identity.

4. **Empty-drain shortcut.** The `may_projected` flag ORs the final non-LOOKUP
   observations from the mandatory admission scan. It starts false for each
   newly acquired permit. If it remains false, each slot was EMPTY, and no new
   old-state permission can be admitted while the gate stays closed. Returning
   an empty `death_slots` slice is therefore sound. If any exact address was
   observed, the normal scan is retained. `Locked` always supplies exclusive
   access and legitimately uses an empty slice. `Scoped` naturally drains all
   its read permissions to EMPTY. The transaction and sweep use the flag from
   the relevant still-held permit, rather than reusing a prior admission.

5. **Native aliasing and typed provenance.** `Owner` is a typed `NonNull<Node<V>>`
   destruction token. Moving/replacing it or a Record does not form `&mut Node`
   or reconstitute a Box. Slots carry integer addresses only for comparisons;
   dereferencing/reconstructing uses the retained typed raw pointer. Native
   Nodes are not freed or returned until the Death wait. `into_value` suppresses
   the moved raw Owner and forms its unique Box only after that wait. An aligned,
   non-zero-sized Node envelope separates live identities even for zero-sized V.

6. **Unwind and publication boundaries.** Callback panics occur before any
   shared change. Existing write/read permits are RAII and reopen/clear during
   unwind. Native transaction births are staged before publication. Capacity
   growth is performed by the underlying table as needed, just as in the
   Baseline; no general allocator-failure rollback is promised. Once a published
   native leaves the table, it is held in Death before gate release. Old keys
   can be destroyed after release because projected callbacks never borrow
   keys. User Hash/Eq/destructor panic or reentry is outside the stated contract.

7. **Cross-shard transactions.** Duplicate keys are rejected before the callback.
   Distinct shard gates are acquired in sorted order; all are held and drained
   before the once-only callback and the common expiration instant. Every staged
   directory change finishes before any gate reopens. Read-only/all-Keep paths
   retain exclusion through callback completion. Expired values remain physically
   owned until safely removed, while their logical absence is determined by the
   protected time check. Synchronous owning return waits for the relevant old
   native permission; it is not replaced by a ticket or background garbage.

8. **Slot reuse and destruction.** An exclusive Client cannot concurrently
   reuse its participant slot because operations require `&mut Client` and the
   Client is not Sync. Every normal/exceptional read path clears via its permit.
   Registration reuse is synchronized by the release of the claimed participant
   and the next successful Acquire claim. The Store is borrowed for every
   Client's lifetime, preventing exclusive Store destruction while a usable
   client remains. Shared Store publication has the required K/V Send+Sync bounds.

## Independent finite checks executed by this reviewer

`projected_permissions.py` checks **26,291 states / 71,536 transitions** across
six configurations, with no positive violation. It covers two disjoint shards,
different keys in one shard, conflicting writers, an atomic two-key read
transaction, two separately scanned reader slots, and sequential reuse of one
slot. Its positive path enables the empty-drain shortcut. Three altered controls
produce failures: omitted lookup drain, omitted native wait, and a permission
gap between clearing LOOKUP and installing the exact address.

`ttl_projection.py` checks **28 states / 33 transitions** for the protected-time
variant. Its late-time variant produces a result absent from every logical state
during the read: the continuously present key changes from expiring A to immortal
B before A's deadline, but a delayed check of A returns absent. This directly
supports the source's placement of the clock check before projection.

The model has finite fresh identities and SC instruction interleavings; it does
not independently simulate Rust provenance, allocator address reuse, arbitrary
user code, or the mixed Release/SC memory model. Those remain explicit proof
premises and source-review obligations. Source hashes and complete short failure
traces are in `../results/projected-permission-model.json` and
`../results/ttl-projection-model.json`.

## Final source delta: test before attempting the writer gate

The initial complete review bound source SHA-256
`997a29ed8c2b009edc395d3ce49e2e9e7b8bd22347ac028d2e320622e59ba6b3`.
The reviewer compared that committed source with the final hash above. The only
Rust source difference is the waiting loop before writer admission: while a
Relaxed load reports the gate closed, the thread waits; after observing open,
it attempts the same `compare_exchange(false, true, SeqCst, Relaxed)` as before.
Failure loops back. This is the standard test-and-test-and-set waiting shape.

The polling load grants no directory permission and makes no visibility claim.
Only a successful SC CAS admits a writer, so the successful-close event, the
Release/Acquire gate handoff, every slot scan, and all earlier safety arguments
are unchanged. A stale polling observation can delay a contender or cause a
failed CAS, but cannot bypass ownership. No new fairness or bounded-delay claim
is made. The existing finite model already abstracts away failed admission
attempts, so this delta needs no rerun or alteration of that model. The change
can avoid repeated failed RMW attempts on a gate already observed closed; this
source review does not infer a measured coherence-traffic or timing improvement.

No blocker was found in this final delta. The review is now bound to the final
source hash at the top of this file; the original binding is retained here so
the review history remains explicit.

