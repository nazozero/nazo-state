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
at a reused address; discarding a death before its birth owner arrives leaks
that dead object; resurrection defeats future-absence; hash-only membership
falsely retains a colliding object; and physical-slot removal can falsely
declare a still-supported identity dead. Private staging and failed-CAS
exclusions are stated protocol assumptions here, not independently explored
execution cases in this small model.
