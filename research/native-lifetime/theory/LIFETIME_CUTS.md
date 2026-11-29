# Native support cuts and narrowing borrow capabilities

Issue #33, fifth-round continuation. Frozen parent:
`f0c662d9da699985c03b158c7d0ae39c21e8d9f7`.

This note develops a restricted, independently derived construction for
immutable native views. It does **not** claim to invent hazard pointers,
immutable publication, tracing, snapshot-at-the-beginning collection, or
reference-count elision. The claimed mathematical work is the support-cut
composition below: under explicit inheritance rules, one root CAS can
transfer both visibility and retirement responsibility, and a one-slot
capability can narrow from a whole interpretation closure to one native
object without a second acquisition gap. The applicability and actual costs
must be checked against the complete prototype and its hardware evidence.

## 1. Model and exact obligations

Use a sequentially consistent atomic model in this first construction.
`current` is an atomic pointer to one immutable query view. A successful
compare-and-exchange publishes a freshly allocated view. Its `entries` are
complete key/native-object associations; their immutable metadata may be
reordered, resized, or otherwise rebuilt privately. Each native allocation
has exactly one destruction responsibility. Views can share raw pointers to
that allocation; copying these pointers never clones `T` or duplicates its
destruction responsibility.

Each view also has an atomic `prev` link. A proposal based on protected view
`p` initializes `new.prev = p` before attempting `CAS(current,p,new)`.
Only a successful CAS makes this link an owning retirement link. On failure,
the proposal remains private, its `prev` is non-owning, and only its private
new allocations may be destroyed. A failed CAS does not replay user `FnOnce`
code. No previously published view allocation is ever republished.

Let the successful publication order be `v_0,v_1,...`; this index is a
mathematical order, **not a stored generation counter**. Let `S_i` be the set
of exact native allocation identities in `v_i.entries`, and `B_i` its fresh
native allocations. The admitted updates satisfy

\[
S_{i+1}\subseteq S_i\cup B_{i+1},\qquad
B_{i+1}\cap\bigcup_{j\le i}B_j=\varnothing.
\]

Every published birth is reachable from its publishing view. An unused
private birth can instead be destroyed before publication. Inherited
identities come only from the protected expected root. In particular, an
identity removed from the current view cannot be resurrected from an old
guard, a cached raw pointer, another store, or an external durable intent.
Inserting a new allocation at an old key is permitted: its identity is fresh.
Internal pointers owned by arbitrary `T` are opaque here. This is a store of
native entries, not a collector for arbitrary mutable cyclic object graphs.

Each reader/writer owns one fixed atomic certificate slot while operating.
The slot is one of:

* `Empty`;
* `Root(address)`, permitting immutable access to the entire matching view
  interpretation closure and its entries;
* `Entry(address)`, permitting access only to that exact immutable native
  entry and the storage owned by it.

Slots are not freely copied to other slots. Nested or simultaneously retained
guards need distinct exclusively owned slots. A writer protects its expected
root until its CAS succeeds or fails. Private new allocations remain privately
owned until success. A single collector owns all collection state and runs
collections sequentially. This ownership is not a registry lock on reads or
publications; obtaining or scheduling the collector still has a real cost.

## 2. The unavoidable information is a support, not necessarily a count

For a capability `c`, define `cover(c)` as the set of native identities it
authorizes the holder to access: `cover(Root(v))=S_v`,
`cover(Entry(o))={o}`, and `cover(Empty)=empty`. A correct reclaimer must
retain every identity in the cover of a continuing valid capability.

If a whole-root API permits its holder to choose any entry later, an object
in that root cannot be reclaimed merely because it has not yet been touched.
For any proposed reclaimed member, a well-formed future holder can select
that member. This is a lower bound within this API's permission model, not a
universal memory-reclamation lower bound. A narrower API can require less.

The parent's silent-reader adversary still applies: publication history
alone cannot distinguish a reader that has finished from one that will use
an old object. Enlarging a generation tag cannot supply that missing event.
Here the slot announces the capability and its end; the algorithm pays for
these observations. It does not make lifetime maintenance disappear.

### 2.1 Same-slot narrowing

After a successful root acquisition and a complete exact lookup, a reader
may replace its **same** slot atomically with `Entry(o)` for an entry in that
view. All future view accesses must cease before this replacement. The
returned entry guard keeps the original native allocation pointer and only
permits `&Entry`/`&T` access. It must not expose the old layout, an iterator
over it, or an operation that expands the permission back to the root.

This is a monotone transition in the permission order:

\[
\operatorname{cover}(\operatorname{Entry}(o))\subseteq
\operatorname{cover}(\operatorname{Root}(v)).
\]

**Narrowing lemma.** One atomic scan of that slot cannot miss a continuous
permission to use `o` solely because of the Root-to-Entry transfer. If it
observes the old certificate, the root cover contains `o`; if it observes
the new one, the singleton cover contains `o`. A later clear is allowed only
after all uses protected by this slot have ended.

This lemma does not justify arbitrary movement between independent slots.
The negative schedule is `scan(entry_slot)=empty; store(entry_slot,o);
clear(root_slot); scan(root_slot)=empty`. A collector can miss both locations.
It also does not justify expanding an old `Entry` certificate back to a
retired layout. That would grant access to objects the collector could
already have destroyed. Expansion requires a new current-root acquisition.

## 3. Publishing the retirement link in the same CAS

The traditional sketch `root CAS; enqueue old root` has a suspension window:
a writer can stop after publication and before enqueueing the old root. A
collector that only knows enqueued views cannot interpret a root certificate
for that old root. Keeping all candidates whenever such a certificate occurs
can turn a single stalled operation into unbounded retention.

The predecessor link removes that particular window. A successful CAS changes
the owning current-root chain from

`p -> older`

to

`new -> p -> older`

as one publication event. No post-CAS enqueue is needed. A writer paused
immediately after the CAS leaves a complete reachable retirement chain.

The collector first protects a current root `r` using the ordinary validated
root protocol, then atomically takes `r.prev` and replaces it with null. The
returned chain becomes the collector's exclusive retirement responsibility.
The collector traverses it before scanning participant slots. Concurrent
writers may have made `r` an old root by then; its certificate still permits
the atomic access, and every new successor continues to link through `r`.
The `prev` link is reclamation metadata and is never read by user queries.

**Retirement partition lemma.** After any finite sequence of successful and
failed root CAS operations and collector cuts, every published, not-yet-freed
view belongs exactly once to either (a) the chain reachable from current or
(b) the collector's detached/retained collection. These chains are acyclic.

Proof by induction. Initialization has one current view. A successful CAS
adds one fresh view with its predecessor equal to the previous current view,
preserving a chain and unique responsibility. A failed CAS adds no published
view and transfers no predecessor responsibility. Taking `r.prev` detaches
exactly one suffix of the current chain; its head link is cleared atomically
before the suffix is placed in the collector's set. Later successors can
only prepend fresh nodes, and do not restore a cleared predecessor link.
Previously cut suffixes are disjoint. A reclaimed view is removed only from
the collector's set. These are all transitions. QED.

After the collector has expanded a detached suffix into its owned set, those
views' old `prev` values are no longer owning links. A retained old descriptor
can consequently contain a previous-address value for a separately reclaimed
descriptor. Neither queries nor later collection traversals may follow that
stale field. Only the chain currently reachable from `current` is cut and
traversed; final domain destruction similarly treats its current chain and
its individually retained descriptors as disjoint owner sets.

A proposal prepared before a cut cannot reconnect a detached ancestor: if
its expected root ceased being current, its CAS fails. If its expected root
is still current, prepending it links to the expected root's **current**
`prev` field, which the collector may already have cleared. The proposal
does not carry a copied predecessor suffix. This distinction is essential.

## 4. A cut bounds the support of unknown future roots

Let `r=v_k` be the collector's validated cut root. Let `O_k` be all native
identities born through `v_k`. The collector's native candidates come only
from births in detached/previously retained views and previously orphaned
owners. Consequently every candidate is in `O_k`. Private or subsequently
published fresh objects are not in that candidate set.

**Prefix-support lemma.** For every `j>=k`,

\[
S_j\cap O_k\subseteq S_k.
\]

Proof. The case `j=k` is immediate. If the inclusion holds for `j`, then
`S_(j+1) subseteq S_j union B_(j+1)`. Freshness makes
`B_(j+1) intersect O_k` empty. Intersecting with `O_k` proves the next case.
QED.

This says that future publications can remove earlier identities but cannot
introduce a previously absent earlier identity. It permits arbitrary
reordering, exact-key collision handling, immutable directory rebuilding,
growth/shrink, replacement, and multi-key conditional publication. It forbids
resurrection and cross-root inheritance that bypasses the expected root.

The collector knows all detached and retained predecessor views, plus `r`.
A sampled `Root(address)` need not identify an allocated view: it may be an
unvalidated stale sample that another thread has just announced. It is
therefore invalid to dereference this slot directly, even after untagging.

Instead, match its address against the collector's own known live views.
A match uses that owned view's valid provenance. A non-match is ignored for
native candidates after the collector has protected **all of `S_k`**:

* A valid non-matching root is a later descendant of `r`; every candidate
  identity it could expose is already in `S_k` by the lemma.
* A certificate for a previously destroyed root has not validated as that
  destroyed identity and authorizes no native use. It must not be followed.
* If a stale address happens to equal a currently owned view address, matching
  can conservatively retain extra objects, but cannot omit the actual cover.

This is the useful conditional cut result. It is stronger than an arbitrary
unsynchronized tracing pass because the permitted publication graph has the
prefix-support property. It is weaker than a general concurrent collector:
the property is an explicit restriction and must be enforced by the API.

### Resurrection counterexample

Let old view `a={x}`, cut root `r={y}`, and a later root `s={x,y}` that
resurrects x from a cached old pointer. Suppose x is a candidate owned from a,
and a reader has a valid certificate for unknown successor s. Marking only
`S_r={y}` and ignoring unknown s frees x prematurely. The failure is exactly
the broken prefix-support inclusion, not a problem solved by a larger tag.

## 5. Complete collection rule and safety proof

One collection performs the following in order:

1. Protect current `r` with a collector-owned slot. Keep this protection
   through all uses of `r.entries` and `r.prev`.
2. Take `r.prev`, traverse the detached chain, and add every view to the
   collector's known retained set. Capture the eligible native owner pool.
3. Start the marked native set with `S_r`.
4. Read each participant slot once. A known `Root(p)` marks `S_p` and retains
   p's descriptor. An `Entry(o)` marks that object address. An unknown root
   is handled as in section 4; it is never dereferenced.
5. Reclaim known retired descriptors that had no matching Root certificate.
   Before destroying their metadata, transfer their still-needed native
   destruction responsibilities into the collector's orphan pool. Descriptors
   with a matching Root certificate remain intact, including their births.
6. Destroy eligible native objects absent from the marked set. All kept
   owners remain in retained views or the orphan pool. Finally release the
   collector root certificate.

The address-mark set can be computed by a simple exact scan in the minimal
prototype. That scan, its temporary storage, and every native owner's move
between collector lists are charged. No free locator, epoch minimum, or
per-object reference count is assumed.

**Native safety theorem (SC, restricted publication API).** Under the
premises above, this collection cannot destroy a native allocation that a
well-formed guard may subsequently access, nor a published view that a
well-formed Root guard may subsequently inspect.

For native safety, consider an eligible old object o and a continuing holder
that could use it after destruction. If its slot at sampling is Entry(o), o
is marked. If its slot is a known Root(p), it marks all of `S_p`, including o.
A transfer after sampling narrows this cover and cannot invalidate it. A
valid unknown root is a later descendant of r, whose candidate support is
included in `S_r`, so o is marked there. A new acquisition after its slot was
scanned can only validate a currently published root. Any such root is r or
a descendant, and candidate support is again covered by `S_r`. An earlier
root sampled before removal cannot validate after removal and authorize an
old native access. Clearing a certificate ends its permission; reacquiring
later is covered by the new-acquisition case. These exhaust the possibilities.

For descriptor safety, every eligible descriptor is already removed from
current before participant sampling. A continuing Root holder appears as
Root(p) at its slot scan; a holder already narrowed to Entry no longer has
permission to inspect p. A future root acquisition cannot validate p because
published identities never recur and p has not yet been freed/reused. Thus an
unmatched descriptor has no remaining or newly obtainable query permission.
Exactly one destruction responsibility is removed before freeing it.

Writers use the same Root permission while preparing proposals. A successful
CAS cannot resurrect an identity missing from r: its inherited entries come
from its expected root. Fresh staged objects are not eligible candidates.
On failure, inherited raw pointers do not create ownership; the still-held
Root guard supplies any remaining preparation accesses, and newly allocated
private objects can be returned to the caller or destroyed. QED.

This proof is not a weak-memory proof for downgraded operations. The parent
Release-prefix lemma orders installations by one writer and is not a
substitute for this multiwriter acquisition/collection argument.

## 6. Pointer reuse and Rust ownership representation

Proof identities are allocation identities, not integer addresses. No global
generation is needed, but correct acquisition and provenance are still
mandatory. Root acquisition first loads p1, announces its address, then
loads p2 and compares addresses. If they differ, it retries without accessing
p1. If they match, it builds the guard from **p2**, the confirming atomic
load, not from p1. An allocator may have freed p1's original allocation and
reused the same address before the announcement; the confirming load carries
the new current allocation's provenance. A protected expected root cannot
undergo this reuse before a writer's CAS, because its Root certificate keeps
that allocation alive. The collector only dereferences pointers it owns or
has independently protected, never a possibly stale certificate pointer.

Rust's pointer documentation makes address equality distinct from permission
to access an allocation. See [Rust pointer provenance](https://doc.rust-lang.org/std/ptr/index.html#provenance).
The prototype must test the actual Rust implementation; the finite model
below only records allocation identities and demonstrates the logical
distinction. It is not Miri or a complete Rust provenance model.

Logical ownership need not be represented by a movable `Box<T>` during
borrowing. A simple conservative implementation turns a private Box into one
raw owning token at publication, moves only that token between ownership
lists, and reconstructs a Box exactly once when destruction is justified.
Keep retained descriptor responsibility as raw owned pointers until Root
guards have drained. This avoids introducing a fresh broad unique reference
or reconstructing a Box while a shared view is still borrowed. Native owners
and descriptor owners have separate token sets and separate reclamation
conditions. If a different Box-moving implementation is used, its aliasing
and destructor behavior require their own review.

The tag encoding requires actual alignment. An Entry wrapper that can contain
arbitrary Key/T must have the chosen tag bit clear even for byte-aligned or
zero-sized inputs. A tagged pointer is metadata only; its address is decoded
for matching, and the tagged value is never dereferenced. Trait bounds must
reflect that immutable `&T` can cross threads and that destruction may run on
the collector thread. A guard must not outlive the store or its exclusive slot.

## 7. Costs, retention, and progress limits

At a stable cut, the native support retained by the certificates is

\[
U=S_r\ \cup\!\bigcup_{p\in H_R}S_p\ \cup\ H_E,
\]

where `H_R` is the set of matched Root certificates and `H_E` the directly
protected Entry identities. The scan is asynchronous, so U is a conservative
support, not necessarily the exact live set at one wall-clock instant.
At quiescence it is exact for the stated capability semantics. For the
eligible old-object pool,

\[
|U|\le |S_r|+\sum_{p\in H_R}|S_p|+|H_E|.
\]

If every retained Root has at most N entries, with R Root and E Entry
certificates, the simple bound is `(R+1)N+E` eligible native identities.
Count actual payload sizes, descriptor arrays, the retirement chain, private
proposals, collector temporary buffers, and allocator retention separately.
Updates published after the cut and private staged allocations are outside
this bound. A collector that is never scheduled can accumulate arbitrary
retirement backlog. A paused whole-root borrower necessarily retains its
root's whole permitted support; a narrowed entry borrower needs only one
entry. This does not promise bounded total bytes under arbitrary user values.

Reader acquisition pays its announcement, validation, and eventual clear;
narrowing adds an announcement. Publication pays preparation, metadata copies,
allocation, and one contested root CAS. Collection pays traversal, matching,
support marking, native destruction, and descriptor destruction. The protocol
has removed the parent's Registry Lock, per-object Arc clone/drop, and finite
generation reset from this representation, but not those physical costs.

Root CAS allows conflicting writers to prepare concurrently and ensures that
a stopped preparer does not own a writer mutex. Successful publications still
serialize in that one root's modification order. Disjoint updates can still
conflict, allocation/destructors are not wait-free, and a slow collector can
cause memory pressure. The theorem is not a universal multiword transaction
or wait-free reclamation theorem.

## 8. Relationship to published work and next discriminator

The acquisition discipline is recognizably hazard-pointer protection; its
established origin must remain explicit. [WG21 P2530R3](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2023/p2530r3.pdf)
describes the relevant protected-pointer interface. Immutability-assisted
validation is also active prior art: [Lee, Kim, and Kang, PLDI 2025](https://iris-project.org/pdfs/2025-pldi-hp-revisited.pdf)
proves a different optimistic-traversal strategy using Rocq/Iris. We have not
ported that formal proof to this store.

For a linear history without resurrection, each object's root incidence is
an interval. That reduction is closely related to [Wen et al., IBR](https://www.cs.rochester.edu/u/scott/papers/2018_PPoPP_IBR.pdf),
and must not be represented as newly discovered reclamation mathematics.
The present construction does not store birth/death era counters; it uses a
fresh-root ownership chain and the prefix-support inclusion instead.

[Kim et al., CDPT, PLDI 2026](https://jhyeon.kim/papers/pldi26.pdf)
already combines partial tracing and HP-style local roots. Its phase barrier
addresses concurrent root scanning in a more general object graph. Our
restricted no-resurrection cut and same-slot narrowing replace neither its
general interface nor its proof. Their possible value is to remove a global
phase transition from this particular immutable-root API; that is a scoped
construction to test, not a claim of universal novelty or superiority.

The immediate discriminator is an actual native Rust prototype with exact
arbitrary keys, non-Clone values, partial replacements, full snapshots and
narrowed guards, concurrent conditional writers, repeated cuts, paused
acquisition, pointer reuse, and exact final destruction. Compare full-path
costs against equally scoped immutable-root/Arc and lock controls. Retain the
negative controls from the model even if the first timings are poor.

## 9. Finite-model status

`../model/check_lifetime.py` is an independent bounded SC model and algebraic
checker. It checks inheritance support, continuous same-slot narrowing,
acquisition/collection interleavings, and repeated cut/CAS ownership. It also
keeps explicit unsafe mutations and an address/provenance witness. Run it
and bind its actual output to the source checkpoint. Its finite counts are
not a parameterized proof, weak-memory verification, Miri run, hardware
experiment, or original-priority certificate.
