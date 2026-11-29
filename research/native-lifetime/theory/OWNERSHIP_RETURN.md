# Delayed return of a native owner

This note extends the immutable support-cut construction to return an actual
non-Clone `(K, V)` after logical removal. It separates the publication event,
the remaining borrow permissions, and the unique destruction responsibility.
The construction uses the existing collector and the same participant slot;
it introduces neither an object reference count nor a second retirement list.

The implemented minimum is **ordinary collection followed by a second scan**.
The ordinary collection continues to count the removal ticket as a live Entry
guard. Only the subsequent ownership-transfer decision excludes that ticket's
own slot. This is intentionally simpler than teaching ordinary collection to
transfer a specially exempted candidate while it classifies garbage.

The argument is conditional on `LIFETIME_CUTS.md` and, when that feature is
enabled, `RELEASE_NARROWING.md`. The implementation review is recorded in
`C2_REVIEW.md`. This note is a proof argument, not a complete Rust memory-model
verification or a new general-purpose reclamation theorem.

## 1. Three different rights

Let `e` denote one Entry allocation identity, rather than its key or a reusable
numeric address. Associate with it:

1. **Membership:** whether a published immutable view contains `e`.
2. **Borrow permission:** a Root or Entry guard that may still read `e`.
3. **Destruction responsibility:** the unique raw `Owner(e)` that must
   eventually destroy the native allocation or transfer that responsibility.

These rights need not reside in the same object. A removed Entry can have no
current membership, several old borrow permissions, and exactly one Owner
inside a historical birth View or the collector's orphan-object pool. Moving
that Owner between inventories does not move the Entry or create a `Box` alias.

A removal ticket has two properties: a continuing Entry borrow and the local,
linear ability to request transfer of that Entry's Owner. It is not a second
Owner. It cannot duplicate itself, give another slot permission to borrow the
Entry, or publish that Entry again. If abandoned, it behaves like an ordinary
Entry guard: it clears its slot and leaves destruction to normal collection.

This gives a single permission progression:

`Root(v) -> removed Entry(e) ticket -> owned (K,V)`.

The first transition reduces a set of possible borrows to one Entry. The
second consumes that last local permission only after every other permission
has ended. Destruction and extraction use the same native-liveness predicate;
their difference is the destination of the unique responsibility.

## 2. The no-return boundary for an allocation identity

Suppose a writer successfully publishes `v'` from expected `v` by root CAS,
and `v'` omits `e` from `v`. Call this event `D`. Every future proposal can
inherit entries only from its exact expected current root or create fresh
native allocations. Consequently,

\[
 e \notin S(v') \quad\Longrightarrow\quad
 e \notin S(w)\quad\text{for every later published descendant }w.
\]

An old proposal retaining `e` cannot succeed after `D`, because its expected
root is no longer current. A new insertion of an equal key creates a different
Entry identity. While the ticket or any old borrow remains, the old allocation
cannot be freed and its address cannot be reused for that new Entry.

Thus `D` ends the creation of new permissions for `e` through current-root
acquisition. It does not end already admitted Root or Entry permissions.
Those can continue indefinitely and must block ownership return.

The boundary is specific to this API. A method that republishes a historical
Entry pointer, clones a guard into another slot, or expands an Entry guard
back into a historical Root would invalidate the proof.

## 3. Minimum removal operation

The implemented interface consumes a protected snapshot:

```rust
SnapshotGuard::remove_owned(self, key: &K)
    -> Result<Removal<'a, K, V>, RemoveError>
```

It locates the exact physical Entry while the Root guard is installed, copies
the immutable descriptor directory without that Entry, and prepares a View
whose `previous` is the expected root and whose birth-owner list is empty.
There is one conditional root CAS.

* On success, that CAS is the removal linearization point. The still-active
  Root guard protects `e` until the **same atomic slot** is narrowed to Entry
  protection. The result is a non-Clone removal ticket.
* On conflict, the unpublished View is destroyed. It owns no inherited native
  entry, so its destruction cannot consume `e`. The operation returns no
  ticket and the old Root guard clears normally.
* If lookup finds no key, `Missing` means **absent in the consumed snapshot**.
  It performs no validation CAS and therefore does not promise absence at the
  later method call's current-state boundary. A stronger absence operation
  would need an explicit validation event or a differently stated contract.

This physical removal also applies to an Entry whose TTL has expired. It does
not use `get_at` visibility to pretend that an existing physical owner is
absent. A key/value callback is neither invoked nor retried by this operation.
Hashing and equality may execute user code while locating the Entry; any
panic there occurs before the publication CAS.

No failure-prone user operation is placed between successful publication and
slot narrowing. The old Root remains the safety cover if the winner is paused
in that interval. There is no null intermediate slot value.

## 4. Ordinary collection, then a transfer decision

The implemented extraction interface consumes the ticket by value:

```rust
Collector::try_recover(&mut self, ticket: Removal<'a, K, V>)
    -> Result<(K, V), Removal<'a, K, V>>
```

Its steps are:

1. Check pointer identity of the collector's Domain and the ticket's Domain.
   If they differ, return the untouched ticket. A matching slot index in a
   different Domain is not an authority to inspect or clear that slot.
2. Run ordinary `collect()` once, with the ticket counted as live protection.
   The fresh protected cut root is at or after `D`, so it excludes `e`.
3. Find `Owner(e)` in `garbage.objects` by Entry identity. If it is absent,
   return the ticket. In particular, its birth View may still be retained by
   a whole-Root borrower; this path does not move Owners out of retained Views.
4. Scan all participant certificates again, excluding only this ticket's
   exact slot. Another Entry certificate for `e` blocks the transfer. A Root
   certificate that matches a collector-owned retained View blocks it if
   that View's directory contains `e`.
5. If no blocker is found, remove the unique Owner from the pool, suppress its
   normal destructor, and consume the ticket to clear its slot. Only then
   reconstruct the unique `Box<Entry<K,V>>`, move out `(K,V)`, and release the
   Entry allocation itself.

The second scan compares Entry identities rather than key equality. It never
dereferences an unknown announced Root address and never calls `Hash` or `Eq`.
Excluding the whole ticket slot is justified by possession of the consumed
ticket and the exclusive participant borrow. The argument does not depend on
the collector obtaining a particular fresh word from its own ticket slot.

An extraction failure leaves that ticket's borrow intact. Collection may have
reclaimed unrelated objects or moved ownership inventories, but it has not
discarded the ticket's native Entry. Its references remain usable.

## 5. Why the second scan sees all relevant old Roots

The normal collection obtains a fresh cut root `r` after the successful
removal. Therefore `e` is absent from `S(r)` and from all later current roots.
Every earlier View lies either in the cut predecessor chain or in the
collector's previously detached inventory. This is the ownership partition
already required by ordinary support-cut collection.

After that collection, an old View containing `e` has one of two states:

* It remains in `garbage.views` because the ordinary scan retained its Root
  protection. The second scan can match it and inspect its immutable support.
* Its metadata was reclaimed because every previous View use had ended or
  narrowed to an Entry. A later stale, unvalidated announcement of its address
  cannot authorize a new access to that removed View.

Unknown, successfully validated Roots are `r` or its later descendants, which
cannot contain `e`. Unknown stale announcements authorize no dereference.
Consequently the second scan must only inspect the known retained Roots; it
needs no new registry or allocation lookup for other addresses.

The single-collector condition is essential here. No other collection can
free or replace `garbage.views` while this scan reads their directories.
Writers may continue to publish descendants, but they cannot reintroduce `e`
or mutate these retained immutable directories.

## 6. Why a sequential, non-simultaneous scan suffices

For a particular other slot, any successfully validated old Root that could
contain `e` has an admission before `D`. Its valid permission can only remain
at that Root, shrink to one of its Entries, or end. It cannot move to an
already scanned slot. A subsequent new acquisition must use a current root
that excludes `e`.

When the second scan sees a Root containing `e` or an Entry for `e`, it returns
the ticket. If it sees a narrowing to a different Entry, a completed clear,
or a later acquisition segment, that slot has ended every permission for `e`.
It cannot regain such a permission later in the scan. Therefore after every
slot has passed, no other usable permission for `e` exists.

For all-SC ordering, this follows the admission and removal order used by the
base construction. With Release-only narrowing, the SC admission-floor lemma
prevents a scan from observing a modification before the relevant admission.
If it observes a later Release projection/clear, its Acquire component orders
the earlier ordinary accesses before the transfer. A later segment likewise
acquires the completed previous segment through the synchronized slot history.
The same proof applies to both ordinary collection and the second scan; an
Acquire-only second scan is not a permitted optimization.

Possession of the consumed ticket rules out outstanding Rust borrows from it
that could be used after the move. Removing the raw Owner before clearing the
ticket moves destruction responsibility to a local variable. Clearing itself
executes no user `K`/`V` destructor. Only after these conditions hold may the
implementation create the unique Box and move the native values.

**Conditional ownership-return theorem.** Under the base ownership partition,
no-resurrection rule, single-collector rule, exclusive same-slot guard API,
and the stated atomic orderings, a successful `try_recover` transfers exactly
one native `(K,V)` after every previous shared borrow has ended. A normal
`Err(ticket)` preserves that ticket's borrow and transfer request. No Clone
bound, per-Entry reference count, or finite generation counter is required.

## 7. The important inherited-Root case

Pool membership alone is insufficient. Consider:

* `r0 = {a}`; the unique Owner of `a` is born in `r0`.
* `r1 = {a,b}`; `r1` inherits `a`, owns `b`, and a reader holds Root(`r1`).
* `r2 = {b}`; a successful remover holds the ticket for `a`.

Ordinary collection can free `r0` and move `Owner(a)` into the object pool,
while retaining `r1`. Returning the pool's Owner immediately would conflict
with the reader's continuing ability to borrow `a` through `r1`. The second
scan's retained-Root check must reject the return.

If that reader narrows its same slot to Entry(`b`), it can remain paused with
that unrelated native borrow while extraction of `a` succeeds. This is a
stronger test than merely waiting for a reader of the birth View to disappear.
`prototype/tests/return_review.rs` implements this case with a non-Clone native
payload, a stable nested allocation, and per-object destruction accounting.

## 8. Pauses, panics, and the meaning of ownership

A paused Root containing `e` blocks extraction, even if the program has not
yet called `get(e)` on it. The Root retains that future borrowing permission.
A paused Entry guard for `e` also blocks extraction. A paused unrelated Entry
guard does not. This is the semantic cost of returning unrestricted `V` while
supporting previously promised shared references. No correct implementation
can return an independently mutable native `V` concurrently with those same
live references without changing the API or the ownership semantics.

No bounded completion is claimed. The caller can retry a pending ticket, or
drop it and leave eventual destruction to collection. Leaking the ticket may
retain the allocation indefinitely; it does not allow a second Owner.

Normal collection runs destructors of unrelated retired values after its
retained ownership has been restored. If one of those destructors panics
inside `try_recover`, the stack unwinds and drops the consumed ticket. Removal
has already committed, ownership return has not succeeded, and the target
Owner remains in the Domain. There is no transactional rollback or guarantee
to return the ticket through a panic. This is safe but is a different outcome
from the explicit pending result.

The Entry address remains stable for the duration of every borrow. Successful
return then moves the outer `K` and `V` out of their Entry allocation. Native
nested allocations remain the original allocations; there is no payload
clone. The API does not return `Pin<V>`, does not promise an unchanged outer
address after ownership return, and does not claim that ordinary ownership
moves require zero machine-byte copies.

## 9. Complete-path cost and what is not necessary

For `N` current descriptors, `P` slots, `G` orphan Owners, and `R` retained
Views, the current minimum pays:

* Removal: exact lookup, `O(N)` descriptor metadata copying/filtering, one
  proposed View allocation, one root CAS, and one same-slot narrowing. No
  native Entry is allocated or cloned by this remove operation.
* Recovery: a complete ordinary collection, then up to `O(G)` identity search
  and `P-1` further SC slot loads. A Root match currently searches up to `R`
  retained addresses and scans that matched directory for the Entry.
* Successful transfer: constant inventory removal, one slot clear, and one
  Entry-box deallocation, followed by native ownership moves. User destruction
  of the returned `K,V` belongs to the caller.

The second scan is an implementation choice, not a proven mathematical lower
bound. A carefully proved fused collector could decide transfer while retaining
the target as a special candidate, but that adds a different ownership path
to the existing collector. This minimum instead reuses its established safety
argument unchanged. A directory index could reduce the retained-Root search,
but would introduce maintenance and representation costs that must be measured.

The obligation to drain actual conflicting borrow permissions is necessary.
The exact number of scans, pointer-directory copies, global CAS conflicts,
and collector inventory searches is not shown necessary by this argument.
The prototype does not yet return values from a multi-key ownership-removal
transaction, integrate Q's dynamic regions, or synchronize a durable commit.
Those are further constructions, not consequences of the single-Entry ticket.
