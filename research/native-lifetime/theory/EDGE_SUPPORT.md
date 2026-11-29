# Publication-edge death support as a collection certificate

This is the next executable mathematical candidate after the measured native
support-cut and Release-narrowing prototypes. It is **not implemented in the
Rust timing source**, and no performance improvement is claimed. It responds
to a concrete observed cost: rebuilding live-support sets and visiting a large
pool of still-live owners during each collection can overwhelm small updates.
Moving that work elsewhere requires an explicit accounting, not merely a
different name for garbage collection.

## 1. The object: an exact boundary on each publication edge

Retain the premises of `LIFETIME_CUTS.md`: immutable views, fresh root
allocations, a successful CAS against the protected predecessor, native
inheritance only from that predecessor, fresh new allocations, and no
resurrection of removed allocation identities. For the mathematical
publication order `v_0,v_1,...`, write

\[
S_i=\text{exact native support of }v_i,\quad
B_i=\text{fresh published births in }v_i,\quad
D_i=S_{i-1}\setminus S_i.
\]

`D_i` is stored with the edge `v_i.previous -> v_(i-1)`, as descriptors
containing the cached key hash and the exact native entry pointer. It is a
set of removed **allocation identities**, not removed keys or physical slot
positions. Every admitted native identity appears in one birth set and at
most one death set. A replacement at the same key normally contributes an
old identity to D and a fresh identity to B.

The visible support obeys the set boundary equation

\[
S_i=(S_{i-1}\setminus D_i)\cup B_i.
\]

This is elementary set algebra. Its proposed use is specific: the owning
predecessor chain can deliver exact negative lifetime evidence at the same
cuts that deliver native destruction responsibilities, without maintaining a
numeric birth/death generation on every object.

### Death-certificate lemma

If `o in D_i`, then `o notin S_j` for every `j>=i`.

Proof: o is absent at i. Later roots only inherit the immediately preceding
support or add fresh identities, so no later transition can restore o. QED.

The lemma is not a new interval-reclamation theorem. It is the no-resurrection
half of the already proved prefix-support property. Here its consequence is
operational: an exact consumed death descriptor certifies that neither the
current root nor any future valid acquisition can newly expose this object.

## 2. The cut is also an exact edge-consumption rule

While holding protected cut root r, the collector atomically takes r.previous.
Only if the returned pointer is non-null does this pass consume r's D. It then
walks the newly detached suffix. For each node in that **new suffix**, consume
its D only if its predecessor pointer is non-null, and continue to that
predecessor. The first null predecessor is the boundary of an earlier cut
(or initialization); its associated edge must not be consumed again.

The rule applies to first traversal of newly detached nodes. Once the
collector has expanded a detached suffix into individual owned descriptors,
their remaining non-null previous words are historical raw values, not fresh
owning edges. Revisiting retained views and testing those raw words again
would duplicate death delivery.

**Edge-partition lemma.** Every successful publication edge is either still
reachable as an owning edge from current, or has been consumed exactly once
by a collector cut. Failed proposals contribute no published edge or D. The
proof is the same suffix-partition induction as for view ownership, with the
edge above the cut's first detached node included.

There is a useful asymmetry: r itself remains in the current chain, but its
edge has been consumed and r.previous is now null. Its immutable removed
metadata can remain allocated, yet is no longer an unconsumed obligation.
Treating the persistent presence of that metadata as a fresh notification is
incorrect, especially after allocator address reuse.

## 3. Death candidates remove the need to mark the current support

Maintain a collector-owned set C of consumed but not-yet-discharged death
descriptors. At a cut r=v_k, all newly delivered deaths satisfy `i<=k`.
Previously pending deaths have already satisfied the same property at an
earlier cut. The death-certificate lemma therefore gives

\[
C\cap S_k=\varnothing,\qquad C\cap S_j=\varnothing\quad(j>=k).
\]

Here intersection is by exact allocation identity. This justifies an actual
change in the collection query: **do not enumerate the whole current support
to prove these candidates absent from it**. Their edge certificates already
establish the stronger fact that they remain absent from every successor.

For each candidate d, only continuing historical capabilities can block
destruction:

\[
\operatorname{blocked}(d)=
[d\in H_E]\lor
\bigvee_{p\in H_R\cap\mathrm{KnownOldRoots}}[d\in S_p].
\]

An Entry certificate uses exact pointer-address matching. A Root certificate
is dereferenced only after matching a view still owned by this collector.
Valid unknown roots are successors of the cut and cannot contain d; stale
unvalidated unknown roots authorize no access. Thus they can be ignored for
these candidates without marking `S_k` first. This is a stricter candidate
contract than the first prototype's pool of arbitrary old birth owners.

The existing SC admission/scan proof and reviewed Release-narrowing proof
still cover late acquisition, same-slot Root-to-Entry transfer, and last-use
ordering. A death notification is not itself a substitute for those proofs.

### Exact historical membership without reading the native key

The prototype's immutable directory is sorted by cached hash and holds full
entry pointers. Given d=(hash,ptr), binary-search the matching hash range and
compare exact pointers within it. No native key dereference or Key clone is
needed: this is a known-identity membership question, not an arbitrary-key
lookup. The hash is only a search accelerator. Hash equality alone is not
membership and can indefinitely retain a different colliding object.

There is a necessary cached-metadata premise: the hash attached to a native
identity must be unchanged in every inherited descriptor and its eventual D
record. Copying existing descriptors satisfies it. If a layout change or a
mutable Key causes that identity's hash to be recomputed, the collector can
search the new hash range in an older Root, miss the same protected pointer
stored under its former hash, and reclaim it. Hash reseeding therefore needs
a different exact membership strategy or an additional proof; it is outside
this candidate's premises. The finite model represents one immutable cached
hash per native identity explicitly.

The charged cost is `O(log |S_p| + collision_fibre_length)`, not unconditional
O(log N). A legal Hash implementation can map all keys to the same hash.
Pointer equality is exact among simultaneously live nonzero entry allocations;
cross-lifetime address reuse needs the one-shot discipline in section 5.

## 4. Owner arrival is a separate stream

Death evidence does not create or locate the unique destruction responsibility.
That owner may still be inside the birth view. If that view has a Root
certificate, its immutable birth-owner collection must remain untouched; its
support includes the born object, so the candidate is also blocked.

One minimal next design keeps a collector-owned `address -> Owner` index.
When an unprotected birth view is destroyed, move each native raw owning
token into this index once. On candidate reclamation, remove its token once.
Owners of unchanged live objects remain indexed without being scanned during
every pass. The Root-held birth owners remain in their original views until
those views become unprotected. Rebuilding or moving a native Box while a
borrow remains would reintroduce the aliasing problem already avoided by the
raw Owner representation.

The two collector streams are therefore:

* **owner arrival:** an unprotected birth view releases its raw owner tokens;
* **death arrival:** a newly consumed publication edge supplies D descriptors.

They need not be processed in matching order. A pending death must survive
both a blocking guard and an absent indexed owner. Once that owner arrives,
the retained death record allows another attempt. Under a full unbudgeted
cut, a truly unblocked death's birth view is already in the known ancestry;
absence from the index can still reflect deferred view processing. With a
Root-held birth view, delayed index arrival is normal.

Discarding a death because the owner is not yet indexed loses the only
one-shot removal evidence. A later arrival then leaves a dead owner in the
live-owner index forever. This is a reclamation-progress failure, not proof
of an immediate use-after-free.

### Minimal candidate algorithm

1. Protect a cut root, detach its suffix, consume each new edge once, and add
   its D descriptors to C.
2. SC-scan participant certificates once. Retain matching old Root views;
   move birth owners from other detached/previously retained views into the
   collector index before destroying those descriptors.
3. For every pending death, check Entry protection and exact membership in
   the matching known Root views. Keep blocked candidates.
4. If an unblocked candidate's unique owner has not arrived, keep the death
   pending. Otherwise remove both candidate and indexed owner before running
   native destruction. Commit all retained ownership state before user Drop.

The candidate must not scan arbitrary indexed live owners looking for
absence. It only visits incoming owner tokens and pending death tokens.
Final exclusive Domain destruction can of course visit every remaining owner.

## 5. Reuse without a new generation field

While a candidate's object remains owned, its storage cannot be reused for a
different live Entry. Before destruction, remove its death record and owner
index entry together. Its source edge has already been consumed and can never
deliver that record again. Consequently an address can be reused after free
without confusing any pending valid death record with the new allocation.

This is a **protocol invariant**, not a property of raw pointer equality.
The following counterexample defeats a naive implementation:

1. R0 contains a at address 16; R1 removes a and stores D1={address 16}.
2. A cut at R1 consumes D1, frees a, and clears R1.previous. D1's immutable
   bytes remain in R1.
3. R2 inserts fresh b at address 16; R3 inherits b.
4. A later cut below R3 reaches R1. If it consumes R1.D despite R1.previous
   being null, the old death is delivered again.
5. The birth owner of b arrives from R2. Address-only owner lookup mistakes
   stale D1 for b's death and can free b while R3 still exposes it.

The correct edge rule skips R1.D at step 4. No numeric generation is needed
for this construction, but discarding the one-shot edge invariant is unsafe.

### Owning return is also a lifetime exit

Integrating the C2 `try_recover` API adds a mandatory condition. Its successful
owning extraction must remove both the unique Owner and every pending death
record for that allocation from collector state **before** clearing its
ticket and returning the native Box/value. The normal collection preceding
extraction must already have consumed the successful removal edge, or an
equivalent argument must exclude any later arrival of that edge's death.
Failure to recover leaves both records intact. Dropping an ordinary borrow
or removal ticket only clears permission and does not consume ownership.

The need is independent of destruction being performed by the collector. If
the caller drops a recovered allocation and its address is reused, an old
pending death left behind can match a new owner's address. A later collection
then destroys a currently published new object even though every edge itself
was consumed exactly once. The single collector can perform the owner/death
removals as one logical state update; no extra shared atomic transaction is
implied. This is a required invariant for a future edge-support implementation
of the API, not a defect claimed in the already measured C2 implementation,
which has no pending edge-death records.

Other necessary scope controls:

* **Resurrection:** an old D cannot certify absence from a later root that
  reintroduces the removed identity. Unknown-root skipping then fails.
* **Aliasing:** removing one physical occurrence is not a death when another
  current descriptor still points to the same Entry. D must be the difference
  of support sets, or the API must enforce unique native membership.
* **Private staging:** a private birth replaced again before publication is
  not an element of D. Publishing its already-freed pointer as death metadata
  can recreate the address-reuse bug. Compute D against the successful
  expected view's published support, not every temporary staging removal.
* **Failed CAS:** private D metadata is discarded with the failed proposal.
  It did not remove its expected view from current and proves no death.

## 6. Full cost and the reverse regime

Let D be new death descriptors, C the pending death count, R the number of
known Root certificates, and B the new owner arrivals in this pass. A simple
implementation pays for:

* Writer computation of exact D and its `hash + pointer` stores. A Vec-based
  first prototype also adds a header and usually a separate allocation per
  nonempty edge. Removed metadata can survive in a held view after its edge
  was consumed.
* Root-descriptor lookup maintenance and participant-slot scans. A map that
  makes matching fast is another charged index, not a free directory.
* B insertions into the owner index and candidate-index insertions for D;
  these involve hashes/probes, capacity growth, memory and cache-line writes.
* Candidate tests roughly proportional to
  `C * R * (log N + collision fibre)` in the straightforward query order.
  A long-held Root can keep many candidates pending and make the same tests
  repeat at every collection.
* Each final owner-index deletion, death-record deletion, and actual native
  destructor/deallocation. Large payload destruction and allocator behavior
  remain on the complete execution path.

By contrast, the current tracing pass pays to enumerate current and protected
root supports and scan an owner pool. The two methods evaluate the same
historical-root/native-object incidence relation in different directions.
When deaths are sparse and the current state is large, exact edge evidence
can avoid repeatedly revisiting unrelated live entries. During mass
replacement or a large retained snapshot, per-candidate historical membership
can be more expensive than one linear support traversal. Constant-hash keys
can make the candidate rule especially poor. This is a preserved reverse
regime, not an assurance that an adaptive switch will be cheap or optimal.

The proposed mathematics identifies what can be omitted **without changing
semantics**: current-support marking for proven-dead candidates and whole
live-owner scans. It does not prove that the new metadata/index cost is lower.

### A limited information cost that cannot disappear

Fix a known predecessor support of N identities, no births or held guards,
and allow an arbitrary set of exactly d identities to disappear. Suppose a
collector must reclaim all and only those identities in the next quiescent
pass. If it does not inspect the successor support, the other information
available to that pass must distinguish all `binomial(N,d)` possible removed
sets. Otherwise two different removed sets produce the same observation;
the pass makes the same destruction decisions for both and is either unsafe
or incomplete for one. Thus the distinguishing information requires at least
`log2(binomial(N,d))` bits in the worst case.

This is a counting proof under the stated exact-one-pass requirement, not a
lower bound of one heap allocation, RMW or descriptor per death. Information
can reside in compact metadata, prior indexes or additional queries; queries
and omitted successor reads must be counted in their own costs. The explicit
D vector is one executable way to supply that information. It trades repeated
positive-support examination for charged negative-support evidence rather
than eliminating the need to distinguish native lifetimes.

## 7. Next executable discriminator and current evidence

After a separate source freeze, implement one minimal variant with exact D,
one-shot cuts, a persistent pending-death set, and a collector-local owner
index. Keep the present all-SC and Release-narrowing code as controls. Compare
sparse partial replacement, whole replacement, a long-held Root, a long-held
Entry, all-key hash collisions, and delayed owner arrival. Charge edge-vector
allocation and the final drain in every case; also report retained metadata.

`../model/edge_support.py` independently checks the support/cut/owner-token
rules and keeps the failure witnesses above. It is not an implementation of
the Rust variant, a weak-memory checker, or hardware performance evidence.
The earlier acquisition/ordering models remain necessary separate inputs.

**Finite verification, not a general proof:** the executed configuration
enumerates 345 histories of four published views, each with at most three
native identities. For each history it enumerates the cut position, up to
two held Root views, and zero or one Entry guard. Its 73,568 cases execute
220,704 collection passes, checking current, cut-root and held support,
unique native owner tokens, eventual drain after releasing guards, and no
redelivery on a repeated cut. No positive-case violation was observed. The
model fixes each publication history before choosing the first cut; it does
not claim exhaustive interleavings of publication, first-use acquisition or
weak-memory operations. A separate explicit two-cut witness includes native
address reuse between cuts.

Its negative controls deliberately violate individual premises: repeated
delivery of the prior-cut boundary reclaims a currently published new object
at a reused address; retaining a death after owning return produces the same
failure even with one-shot edges; discarding a death before its birth owner arrives leaks
that dead object; resurrection defeats future-absence; hash-only membership
falsely retains a colliding object; and physical-slot removal can falsely
declare a still-supported identity dead. Private staging and failed-CAS
exclusions are stated protocol assumptions here, not independently explored
execution cases in this small model.

## 8. Independent composition review of the first C3 source

Reviewed `../prototype/src/lib.rs`, SHA-256
`7435062d7a81a78229844fdbdeca1b062db295d5153b904fd8835e43003a372d`,
with `edge-support` alone and with the ordering selected by
`release-narrowing`. This is a source-level proof-composition review, not
machine verification or a substitute for the separate execution receipts.
No correctness blocker was found under the stated API and ordering premises.

* **Exact emitted deaths.** `commit` starts from the expected directory and
  removes an inherited descriptor at most once. It emits that descriptor only
  when its pointer is absent from private `births`. Private superseded owners
  survive staging until the final private cleanup, so address reuse cannot
  turn them into an inherited identity during that test. No API can reinsert
  an old descriptor. `remove_owned` emits the located inherited descriptor;
  failed proposals drop their private metadata without publishing deaths.
  Cached hashes are copied from old descriptors, not recomputed for them.
* **One-shot edge delivery.** The cut consumes its own `removed` only after
  obtaining a non-null previous pointer. The newly detached walk applies the
  same test before consuming each node's `removed`. The retained-view loop
  never traverses historical previous pointers. The current-chain and known
  detached-view ownership partition therefore supplies the exact edge rule.
* **Unknown roots and final use.** The scan turns raw certificates into
  addresses, never dereferencing a sampled unknown Root. Candidate membership
  reads only retained collector-owned directories. The death lemma excludes
  the cut root and its successors; the admission and narrowing proofs exclude
  a late old-root grant or an unobserved continuing use. A known view retained
  because of a stale matching address can only overprotect. Entry certificates
  never authorize a subsequent layout access.
* **Owner and death persistence.** Unprotected birth views move raw Owner
  tokens into the address index before their metadata is dropped. Root-held
  views remain intact. A pending death survives both protection and missing
  owner arrival. At most one live owner can occupy an address; the fact that
  `HashMap::insert` would replace a duplicate is not used as a repair rule.
  Its uniqueness follows from fresh allocation, the owning-chain partition
  and one transfer from each birth view.
* **Owning return.** `try_recover` first collects with the ticket protected,
  requires both an indexed Owner and a delivered death, then scans other
  permissions. It removes the death and Owner before dropping the ticket and
  forming the unique Box. The source uses the original Owner pointer to form
  that Box, not an integer reconstructed from the address index. Acquisition
  similarly returns the confirming root pointer, and Entry tagging uses
  `map_addr`; address equality never supplies dereference provenance.

### Panic boundary checked in the actual code

The collector's classification loops execute pointer/hash comparisons and
standard-container operations, not user `K::Hash`, `K::Eq` or native `Drop`.
Reconstituted View boxes have their birth Owners drained before destruction.
Retained views, indexed Owners and pending deaths are back in Domain state,
and the collector Root guard is released, before `dead_objects` invokes native
destructors. Therefore an unwinding native destructor is post-removal and
cannot leave a successfully freed identity's death pending for future address
reuse. Rust unwind cleanup may drop the other already-proven-dead Owners;
a second destructor panic can abort as usual.

If `try_recover`'s preliminary collection panics in an unrelated destructor,
the ticket unwinds and clears its permission. Its still-indexed Owner and
pending death remain available for a later collection; the call did not
return native ownership and did not undo the logical removal. This review
does not claim a transactional recovery guarantee for allocation failure,
process termination, arbitrary asynchronous cancellation or unsafe user code.

The model was rerun into `../results/edge-model.json` with the exact finite
scope in section 7, including both ownership-return address-reuse controls.

## 9. Conditional use for Q physical regions and residual publication

The useful next unit is an **allocation identity**, not a logical key or a
physical slot position. A published Q version may support both region
allocations and separately allocated native entries. Its support must contain
the whole query interpretation closure: route geometry, exclusion and
continuation certificates, full descriptors and native objects reachable by
an admitted query. The closure conditions and negative examples are in
`COMPATIBILITY.md`; a region that merely stores the final successful hit is
not a sufficient closure for a negative query.

**Conditional region corollary.** Suppose a successful immutable root
publication introduces fresh region versions, inherits existing region and
native identities only from its exact predecessor, and never resurrects an
excluded identity. Give each physical allocation one independent Owner and
emit the exact removed allocation support on each publication edge. If Root
guards cover that complete closure and projected guards cover their physical
backing allocations, the edge-death argument applies separately to region
and native-owner candidates. This is a direct specialization of sections
1--5, not a verified Q implementation.

For example, a split may replace region allocation A by fresh B and C while
preserving every separately allocated native Entry. It emits A's region death
but no native death for those survivors. An old Root keeps A and its relevant
native entries; a projected Entry guard can allow A's descriptor storage to
disappear only because its pointee has independent storage and the guard
never revisits A. If native values are inline in A instead, that projection
must continue to protect A: an interior pointer does not manufacture a
separate allocation lifetime. Removing just one routing alias to A likewise
does not prove A absent from the complete support.

This gives a concrete first experiment: two immutable region versions with
independent descriptor and native ownership, an atomic split/merge root,
and separate exact region/native death inventories. Keep an old negative
query Root and a projected native borrow across replacement. All copies of
route and certificate metadata, edge evidence, owner indexing and final
destruction remain charged. C3's current flat-directory implementation does
not execute this experiment.

### What Local Seal and Release-prefix still have to prove

The parent Local Seal theorem supplies a decoder for its admitted fixed
representation; Release-prefix supplies a coherent installation prefix under
one ordered writer, whole-cell Release installation and nonrepeating packed
values. Neither observes a borrow's last use or proves that a pointer reached
through changing routing metadata remains authorized. Conversely, an edge
death proves absence from later supported roots, not coherent intermediate
word/owner association, commit-marker coverage or multi-region atomicity.

The two proofs can therefore be composed only with an explicit boundary.
Inside an admitted region lifetime, the scalar decoder must keep its fixed
footprint and installation-order premises. Replacing that region must publish
one coherent new routing/identity closure and stop or correctly coordinate
all old-region installations. Root publication alone does not provide that
coordination to writers already modifying old cells. Preparing fresh regions
privately is one simple way to satisfy the boundary; mutating shared regions
requires an additional protocol and its costs.

A conditional route around finite local tags is to stop modifying a region
before its tag budget exhausts, finish its admitted repair, publish a fresh
region allocation initialized with a fresh local budget, and retain the old
allocation for old guards. A paused reader then validates within its own
unchanged allocation identity. This renews a finite budget by physical
replacement; it does not justify wrapping tags in place, free coordinated
writer admission, or bounded retained bytes under arbitrary pauses. The
stopped old region cannot later be resurrected or reset and reused while
old interpretation permissions exist.

### Necessary information versus this implementation's coordination

The silent-borrower indistinguishability result in
`../../local-residual-publication/theory/LIFETIME_INFORMATION.md` still
requires some observed lifetime event, restricted borrow scope, or retained
ownership when arbitrary pauses and reclamation progress are demanded. It
does not impose an Arc RMW or a fresh announcement per every native field
access. C3 pays an admission/exit protocol; edge evidence only changes the
collector's query direction.

Successful publications through this one root necessarily share that
atomic's modification order, and two different CAS proposals against the
same predecessor cannot both win. These are costs of this concrete common
root and conditional-update contract. Dependent noncommuting updates require
a compatible abstract decision order, but that does not prove a universal
global cache-line bottleneck for disjoint updates. Local Seal's serial writer
and Release-prefix's installation order also cannot be silently replaced by
uncoordinated multiwriters.

By contrast, whole-current-support marking and whole-live-owner rescanning
are not necessary in this restricted representation: exact consumed deaths
replace those observations. Section 6 charges the distinguishing information
and the replacement indexes. No claim follows that slot scanning, arbitrary
layout rebuilding, hashing, native destruction or synchronous persistence is
free, or that a volatile cut supplies a durable transaction decision.
