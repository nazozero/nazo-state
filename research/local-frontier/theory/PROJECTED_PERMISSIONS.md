# Directory permission, native permission, and exact synchronous death

Status: conditional proof and independent source review of the round-six
prototype. This is a blocking protocol for the ordinary Baseline API. It is not
helpable MCAS, an escaping-guard API, a whole-store snapshot, or a durability
implementation. The bounded model in `../models/projected_permissions.py` is an
SC interleaving check; the mixed-order argument below is separate and is not a
complete Rust weak-memory or aliasing verification.

## 1. The actual object of protection

Let `T_s` be a mutable directory for fixed shard `s`. It holds unique destruction
owners for separately allocated immutable `Node<V>` objects. Keys and directory
positions may move while a Node remains at its original address. A native Node
never migrates between live shard supports, never returns after death, and is
not updated in place. A later insertion of the same key has a fresh allocation
identity. Even zero-sized `V` has an aligned, non-zero-sized Node envelope.

For each participant `p` and shard `s`, one exclusive atomic slot has one of
three meanings:

* `EMPTY`: no permission.
* `LOOKUP`: permission to access `T_s`, including its keys, and to select a Node.
* `e`: permission only to borrow immutable Node `e`; no directory/key access.

The granted permission is therefore a *set of possible future accesses*, not a
historical version. One successful read follows the nonexpanding path

\[
 L_s\;\longrightarrow\;\{e\}\;\longrightarrow\;\varnothing.
\]

A missing or expired read takes `L_s -> empty`. In the `Scoped` control it keeps
`L_s` through callback completion. A single participant cannot run overlapping
operations or reuse its slot before its old permission ends. Registration is
exclusive; the public Client is not Sync, methods require `&mut Client`, and
callbacks must not reenter the store.

This distinction deletes the *need* for old directory versions in this API:
future callback execution can use `e`, but it has no right to revisit the old
directory. It does not retroactively weaken C4's full-snapshot/long-guard API.

## 2. Protocol and ordinary linearization

A projected reader first waits for the local gate to appear open. This first
Acquire load is only a retry optimization. It then:

1. stores `LOOKUP` to its own slot with SeqCst;
2. loads the shard gate with SeqCst, retrying if closed;
3. performs exact key lookup and any required TTL observation while `LOOKUP`
   is still held;
4. stores the selected Node's address, or EMPTY, to the **same** slot with
   Release;
5. runs the callback using only the selected `&V`;
6. clears the slot with Release after its last native use.

A writer acquires the shard gate by a successful SeqCst CAS. It scans every
slot with SeqCst loads, waiting only while that slot says `LOOKUP`. After all
those observations, it can inspect and mutate the directory. It must not
mutate an already exposed Node. A removed/replaced Node moves into one exact
raw-owning `Death` token. After directory publication, the writer reopens the
gate with Release, scans each slot with SeqCst loads until it differs from
each dead Node's address, and only then destroys or returns that native value.

All keys of a transaction have their distinct gates acquired in increasing
shard order. All gates are acquired and lookup permissions drained before its
single callback. All native births are staged before the first logical change;
the existing hash table obtains capacity as needed. As in the Baseline, Hash/Eq
and destructors must not panic; allocator failure is not a transactional rollback
promise. All changes are installed before **any** gate is
reopened. A successful transaction can be linearized immediately before its
first reopening: every preexisting projected read selects an old value before
that cut, while newly admitted reads see the completed new directories.
Transactions and update callbacks using an overlapping footprint cannot pass
the closed gates. Disjoint shard footprints use disjoint gates and slots.

The single-read selection and TTL check are made while the directory cannot
change. This supplies the read's store-level linearization point. Keeping a
selected native value alive during the later callback does not require keeping
its key present or its old directory immutable.

The protocol preserves store-level linearizability, declared-key transaction
isolation, once-only callbacks, callback-panic-before-publication behavior,
exclusive TTLs and synchronous owning returns. It does not promise the same
scheduling of arbitrary external callback side effects as an RwLock. Baseline
`docs/semantics.md` excludes callback side effects and interior-mutability
updates from the staged-change guarantee. The `Scoped` and `Locked` controls
retain the wider read-callback exclusion interval. A client depending on that
interval as an external synchronization device needs that distinct contract.

## 3. Why a mixed-order lookup drain is sufficient

Fix one writer closing gate `G` and one slot `A`. Its successful closing CAS,
reader announcement, reader confirming load and scanner loads are SC. Use the
SC order only for those events; do not claim that the Release narrowing and
clear are themselves SC.

Consider a reader that could still access the old directory when this writer
finishes its first scan of `A`.

* If its successful confirming load precedes the writer's close in SC order,
  its SC `LOOKUP` store also precedes that close and the subsequent scanner
  load. The scanner cannot read a modification older than that announcement.
  It either observes LOOKUP and waits, or observes a later slot modification.
  A later exact/empty Release store synchronizes with the Acquire part of the
  scanning load and is sequenced after the reader's last directory access.
  A later SC LOOKUP from another use is waited on again. Thus no old lookup
  remains when the scan proceeds.
* If the announcement occurs after the writer's scan, its confirming SC gate
  load lies after the writer's closing SC CAS. It cannot read the initial open
  value. It sees closed, or a later Release reopening. In the latter case the
  confirming Acquire observes the already completed directory mutation.
* If the announcement falls between close and scan, the same gate argument
  applies. Waiting on a reader that has not yet performed its rejection is
  conservative, and can delay the writer, but cannot admit a stale lookup.

The initial `Acquire` fast check alone would not establish this result. Replacing
the SC announce/confirm pair by independent Release/Acquire operations permits
the familiar store-buffering execution: reader misses close, writer misses
announcement, and both access a mutable directory concurrently. The necessary
ordering is an actual cost, not something removed by renaming a permission.

## 4. Why exact death needs only one forward scan

Let `e` leave the current directory after the writer's completed lookup drain.
Before freeing it, examine each slot once, waiting while it equals `e`.
Different slots need not be observed simultaneously.

For an old reader of `e`, the first directory drain observed its Release
projection to `e`, or a modification after that projection. If it observed a
later modification, the old use had already ended; same-slot reuse requires
that completion. Otherwise, read-read coherence prevents the writer's later
death scan of this same atomic slot from moving backward before the earlier
observation. While the borrow remains active and the slot stays `e`, that scan
cannot report an older EMPTY or LOOKUP. A later non-`e` observation is Acquire
and establishes that the old reader's last use happens before destruction.

A reader whose SC announcement was not yet covered by the first scan can only
confirm a later reopening. By that time `e` is absent. It cannot newly obtain
the dead native identity. New slot claims and later reads therefore cannot
create a new valid `e` permission after this slot has been cleared for death.
The pending Owner keeps `e` allocated, preventing address reuse during all
these comparisons. Slot values are compared only; they are not dereferenced
or converted from integers into pointers. Destruction uses the original typed
pointer held by the unique Owner.

These facts make the set of possible old grants monotonically shrink after
removal. A single forward pass over the slots suffices; a common instantaneous
all-empty snapshot is unnecessary. The first-drain and death-scan observations
for a given death occur in the same operation/thread. Passing an unclosed Death
to an unrelated collector would require explicitly carrying the necessary
ordering/ownership proof; the current source does not do so.

The argument survives another writer acquiring/releasing the gate before the
first writer finishes its death wait. That second writer can only expose fresh
current identities. It cannot put `e` back. Conversely, the old writer must
not touch its newly published Node after reopening: another writer may already
have replaced and reclaimed that new Node. Its postpublication work uses only
the retained old death tokens.

### Reusing an already paid observation: the empty-drain certificate

During the first lookup drain, OR together whether any final slot observation
was an exact Node rather than EMPTY. If this `may_projected` bit remains false,
the same writer can skip the later exact-death scans for Nodes removed while
that gate remains continuously closed.

For each slot observed EMPTY, its earlier admitted native use has finished,
or its next announcement has not yet been admitted. The former is covered by
the Release/Acquire observation; the latter cannot confirm the old open state
after this writer's SC close. Therefore no old native grant can reappear after
that individual EMPTY observation while the gate stays closed. The per-slot
observations need no common cut: their established absence facts persist to the
end of the drain. A true bit merely means that some exact grant may exist and
requires the ordinary exact scan; it does not prove that any particular death
is blocked. The bit is local to one continuous write permit, not reusable after
reopening and reacquisition. Transactions carry it separately for each shard.

The `Scoped` mode drains all lookups to EMPTY and consequently supplies the
same no-native-grant fact; the `Locked` control obtains it from exclusive lock
admission. None needs an unnecessary second participant scan. The executable
positive model enables this empty-drain shortcut, including sequential slot
reuse and two writers on one key.

## 5. Native ownership and the bounded-debt statement

At every ordinary boundary, native value-destruction responsibilities partition as

\[
 \mathcal A = C\;\uplus\;\biguplus_o D_o\;\uplus\;\biguplus_o B_o\;\uplus E,
\]

where `C` is current directory ownership, `D_o` is exact published removal
responsibility held by operation `o` for removed identities, `B_o` is its private
unpublished births, and `E` contains native values already returned to callers.
Here the universe is value-destruction responsibilities, not the allocation
addresses of Node envelopes. Current/private/dead values have distinct Node
identities while inside the store. `into_value` deallocates the Node envelope
after permission closure and transfers its V destruction responsibility to E;
the caller need not preserve V at that old address. Destroyed values leave this
responsibility universe. During sequential publication,
each replacement directly moves the old Owner from `C` to `D_o` and its private
birth from `B_o` to `C`. Keep does neither. There is no separate retirement
enqueue, ownership registry, historical directory, or collector membership
query. Metadata capacity movement moves raw-owning tokens, not native Nodes.

**Exactness matters.** Physical absence grants destruction responsibility; it
does not itself revoke a live `&V`. A pending Death cannot form a Box or mutable
Node reference while an exact permission remains. The implementation uses
`NonNull<Node<V>>` ownership tokens, not Boxes that might assert uniqueness while
shared borrows exist. Only the final permission check permits `Box::from_raw`
and moving out V. Raw pointer copies do not duplicate ownership.

With finite nonoverlapping participant operations, retained death *records* are
bounded by the total number of records removed by operations still in flight:

\[
 |D| \leq \sum_{o\in\mathrm{inflight}} |\mathrm{removed}(o)|.
\]

For point operations this is at most the number of in-flight mutators. For
transactions it includes their footprint sizes; a sweep can remove a whole due
shard and must be charged accordingly. This is not a fixed byte bound for
unbounded native values, unbounded transaction sizes, or unbounded participants.
A paused exact reader can retain its particular old value and that caller's
operation, while repeated updates of other identities need not accumulate a
history behind it. A paused LOOKUP reader can still stop its shard. The protocol
does not promise wait-freedom, lock-freedom, bounded scheduling delay, or fair
admission under continuous competing writers.

**Owning-return obstruction.** Let an old native non-Clone value have a live
`&V` in a paused callback. A concurrent synchronous remove cannot return unique
owned V and permit arbitrary caller mutation/destruction while that borrow
remains usable. Without copying, revoking the borrow, or changing the return
contract, some waiting is necessary. This is an ownership/aliasing restriction,
not a proof that all shard updates must wait or that a global reclamation epoch
is necessary.

## 6. TTL cannot be projected to a later time

The following tempting schedule violates even a single read's linearizability:

1. Key `k` holds old native value A, expiring at time 2. At time 0 a reader
   selects A, projects to A, but has not evaluated expiration.
2. At time 1 a writer replaces A with non-expiring B. The key is continuously
   present throughout this transition. The writer waits on A's native permission
   before returning its old value, but B is already current.
3. At time 2 the reader checks A's deadline and returns absent.

The current key was never absent during the read. Keeping A allocated does not
make this delayed interpretation valid. The correct implementation evaluates
the deadline while LOOKUP still protects the directory observation, **before**
projection. Non-expiring reads need no clock load. A callback can subsequently
run beyond that deadline just as under the Baseline's one-time expiration check.
The clock check and lifetime grant solve different obligations.

## 7. Required negative controls and limits of originality

The bounded model separately removes the lookup drain, the native death wait,
or the atomic same-slot narrowing. Each is required to produce a concrete
failure, rather than merely passing an unchallenged positive model. The TTL
model preserves the invalid late-time witness and checks the protected-time
variant. Counts and source hashes belong to the generated model receipt.

Distributed reader indicators are established prior art, notably Dice/Kogan's
[BRAVO paper, USENIX ATC 2019](https://www.usenix.org/system/files/atc19-dice.pdf)
and [official publication page](https://www.usenix.org/conference/atc19/presentation/dice).
Hazard pointers already grant exact native lifetime permissions; C4 already
used same-slot Root-to-Entry narrowing. Sorted footprint acquisition and staged
transaction application are also prior art and present in the Baseline.

The contribution claimed here is the explicit permission/ownership composition
and its consequences for **this** mutable-directory, callback-scoped API:
directory drain and exact destruction can use different supports, ordinary
state need not maintain a full historical snapshot, and synchronous return
debt can remain attached to the responsible in-flight operation. This is not
a world-priority claim for a new reader-writer lock or reclamation category.

