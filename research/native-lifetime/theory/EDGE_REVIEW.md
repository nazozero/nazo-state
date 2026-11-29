# Independent review of publication-edge support

**Verdict:** the reviewed edge-certificate construction and the actual Rust
`edge-support` feature have no confirmed safety blocker under the restrictions
below. They are suitable for a separately frozen experiment against the C2
controls. This review does not establish a general tracing replacement,
lock-free allocation or collection, bounded extraction latency, or hardware
superiority. It does not authorize merging the main branch.

The central mathematical distinction is sound: an arbitrary old birth Owner
may still belong to the current state, while an exact, already consumed death
certificate proves permanent absence from the cut root and every successor.
Only the latter permits omission of current-support marking. The new indexes
and writer metadata remain real costs.

## 1. Reviewed bytes and scope

C2 remains fixed at commit
`3735ee5edc9f3f38eb509809f3f60a2baf134159`. This review concerns the subsequent
working-tree feature, independently of its implementation/model authors:

| Artifact | SHA-256 at review |
| --- | --- |
| `prototype/src/lib.rs` | `7435062d7a81a78229844fdbdeca1b062db295d5153b904fd8835e43003a372d` |
| `theory/EDGE_SUPPORT.md` | `840c82cfbf76e1a1793c4061b0cda6767089051e3b9d4ccc58700fd7bd7bb2b1` |
| `model/edge_support.py` | `0bbfb2d6e28bb3f2260a4a3023a843f67908382c4d40bd2717477b05354c5464` |
| `prototype/tests/edge_review.rs` | `0e2dc6c8ffb68d2f7a3317bb1b98ff39fa1edf3bc7470efe1cbaed9f6f70708c` |

The proof/model review includes the added ownership-return reuse negative
control, immutable cached-hash condition, limited counting bound, and the
subsequent source/region-composition sections. Rust source review covers the
feature's writer staging, cut traversal, raw-owner index, pending vector,
historical membership tests, normal destruction, ownership return, and their
interaction with Root/Entry narrowing. Any later source change needs a recorded
follow-up rather than silently inheriting this byte-specific verdict.

## 2. Exact edge consumption and unknown Roots

For a successful publication `v -> w`, `w.removed` must represent exactly the
inherited Entry identities absent from `w`. Under expected-predecessor-only
inheritance and fresh allocations, each identity has at most one such death
edge. Every descendant of `w` then excludes that identity.

The collector's cut consumes the **edge above the first detached View** as
well as edges within the new suffix. The reviewed source correctly processes
the protected cut root's `removed` vector only if `previous.swap(null)` returns
non-null. It then processes a newly detached node's removed vector only when
that node's predecessor is non-null. A null predecessor marks initialization
or an earlier cut. Retained Views are not traversed again as owning chains.

The cut root can remain published after its edge has been consumed. Its
removed vector can consequently contain raw pointers to already freed native
Entries. These bytes are safe immutable non-owning metadata, but they must
never be redelivered or dereferenced as native objects. The source only copies
them on first edge consumption and compares pending pointers without native
key access. View destruction drops this vector as plain descriptor metadata.

For an already consumed death at a fresh cut, every valid Root that could
still expose the target is an old ancestor. Such an ancestor is either newly
owned by the cut, retained in the collector inventory, or already proved
unusable before its metadata was reclaimed. Valid unknown Roots are the cut
root or its successors and cannot contain the candidate. Unvalidated stale
announcements permit no View access. This justifies ignoring unknown addresses
for **death candidates**, without inspecting the whole current support.

This inference would be invalid for every arbitrary Owner in the new map.
The source correctly examines only the pending-death vector and new owner
arrivals; it does not classify all indexed live Owners as absent.

## 3. Pointer identities, reuse and membership hashes

The address index is safe only as a lifetime-scoped identity map. Published
Entries are nonzero allocations, so simultaneously live Entries cannot share
an address. While a pending candidate remains owned, that address cannot be
allocated to a different live Entry. Before its allocation is freed or
ownership is extracted, both the pending death and indexed Owner must leave
the inventories. One-shot edge consumption then prevents an old record from
reappearing after address reuse.

Two distinct mistakes violate this argument:

* Reconsuming the old cut-boundary vector can deliver an old death a second
  time and select the new Owner at a reused address.
* Retaining the pending death after `try_recover` can do the same even when
  every publication edge was consumed only once.

The reviewed source avoids both. Stale Entry announcements from an ended
borrow may conservatively match a later allocation at the same address; they
cannot cause that allocation to be freed. Unknown Root words are never used
as dereferenceable pointers. Actual pointer provenance used for destruction
comes from the unique raw Owner, not the address-map key or death descriptor.

Historical membership queries use a cached hash range followed by exact Entry
pointer comparison. Equal hashes are insufficient. The cached hash must also
be the same for a given Entry in every historical View. The present source
copies complete inherited descriptors without rehashing, uses one Domain
hash state, and copies the descriptor itself into death metadata. Therefore
the premise holds even though future fresh identities may receive other
hashes. The collector does not invoke user `Hash` or `Eq`.

A future layout that reseeds hashes, changes a stored fingerprint, or uses
region-local routing words cannot directly reuse that binary-search premise.
It needs a stable per-identity search coordinate, a sound view-specific
translation, or an exact pointer scan of the historical support. Otherwise it
can miss the same protected pointer under its older hash and free it early.

## 4. Writer staging and exact deaths

The implemented small change records a descriptor when the existing private
directory `retain` removes it, provided its pointer is absent from the private
birth-owner list. This is correct for the current API because:

* Every native Entry appears at most once in a directory.
* The private birth-owner list retains every fresh allocation until staging
  finishes, including fresh entries already superseded by later changes.
* A removed inherited Entry cannot be inserted again by subsequent changes;
  a Put creates a fresh Entry instead.
* The protected expected View keeps every inherited Entry allocated while
  staging; a fresh allocation cannot reuse one of those live addresses.

Thus repeated changes at one key record the old published identity once and
never record a superseded private birth as a published death. No second full
set-difference pass or per-Entry generation is needed. `remove_owned` records
the exact removed descriptor from the protected expected directory.

All removed metadata, directory allocation/sorting, user hashing/equality,
and private-birth destruction happen before CAS. A failed proposal drops its
private birth Owners and non-owning metadata; its removed vector is not linked
into the published predecessor chain and therefore delivers no death.
Successful publication exposes the initialized directory, birth owners and
death metadata at the same SC CAS. No post-CAS notification by a paused writer
is needed.

The unique-membership restriction is necessary for this small staging rule.
If another physical slot or key can still point to the same Entry, removing
one occurrence is not its death. Such an extension must compute a real support
set difference or prove that the final occurrence was removed.

## 5. Owner arrival, narrowing and panic state

The minimal chosen representation is sufficient: `HashMap<address, Owner>`
plus `Vec<Descriptor>` pending deaths and the existing retained-View vector.
One-shot delivery and unique membership eliminate the need for another pending
deduplication index. Inserting a birth Owner never creates a native Box alias;
it moves a unique raw destruction token. The one-owner and one-View partition
must exclude duplicate index insertion: `HashMap::insert` would otherwise drop
the previous token and could free a still-supported Entry. The reviewed cut
and birth rules provide that exclusion; the map alone does not.

A Root-protected birth View retains all of its Owners. Its native support
includes every published birth, so a candidate born there is also protected.
When that View is unprotected, the collector reconstructs only the View Box,
drains its raw Owners into the index, and then frees pure View metadata. Entry
guards still borrowing those native allocations are unaffected.

After this pass the only retained Views are exactly those matched by the slot
scan. Candidate membership checks therefore inspect only collector-owned,
allocated, immutable directories. Another collector cannot mutate that list.
The SC admission/scan proof and the independently reviewed Release-narrowing
proof continue to order every last View/native access before the relevant
reclamation. The feature weakens no additional atomic operation.

A death stays pending if blocked or if its Owner is not indexed yet. Under
the present full unbudgeted cut and owner pass, an actually unblocked death's
birth owner should already be indexed. Preserving a missing-owner record is
nevertheless the correct stream discipline; discarding it would lose the only
future reclamation notification. Future budgeted traversal needs a new durable
collector-owned continuation for detached, unprocessed suffixes. It cannot
simply stop walking a cut and forget the remaining ownership/edge obligations.

In normal collection, dead Owners are first moved into a local destruction
batch. Retained Views, indexed Owners and pending deaths are restored before
any native destructor runs. The new independent panic test confirms that an
unrelated destructor panic does not erase another pending death or its Owner.
View metadata and address hashing in this phase execute no user `K/V` code.

No recoverable allocation-failure guarantee has been added. Vec/HashMap
capacity growth is charged implementation work; the existing ordinary
allocation behavior remains in force. A future fallible allocator or an early
return after a cut would need to preserve all detached ownership and consumed
death records before returning. This review does not infer such a guarantee
from the mathematical set model. Existing exclusive Domain-drop panic leak
limitations also remain.

## 6. Ownership-return composition

The feature's `try_recover` still runs ordinary collection with the ticket
protecting its target. It then requires a corresponding pending death and an
indexed Owner, scans all other slots, and retains the original ticket on any
blocker. A full Root in a View that inherited the target still blocks return
even if the target's birth View is already gone.

On success it removes the pending descriptor and the Owner while it holds the
exclusive collector, creates `ManuallyDrop<Owner>`, clears the ticket, and only
then reconstructs the Entry Box and moves out `(K,V)`. There is no user callback
or fallible staging step between removing those inventories and transferring
responsibility. The normal collection has already consumed the removal edge,
so no later cut can recreate that pending record.

The second ownership-return scan still uses exact pointer membership in known
retained Roots and remains SC. The initial implementation keeps its linear
directory search, which is correct; applying cached-hash acceleration there
would require preserving the same immutable-hash condition. The core API's
snapshot-only `Missing` result and panic semantics remain those documented in
`OWNERSHIP_RETURN.md` and `C2_REVIEW.md`.

## 7. Independent executable checks

The set model was reread and independently rerun after the ownership-return
negative control was added. It checked 345 four-View histories, 73,568 cut and
guard cases, and 220,704 collection passes without a positive-case violation.
It also produced the expected explicit address-reuse failures for repeated
edge delivery and a death left behind after owned return, together with the
declared missing-owner, resurrection, collision and alias controls.

The model fixes each publication history before choosing a cut; collection
within one pass is modeled sequentially. It does not enumerate Rust writer
failure, private staging, non-atomic aliasing, acquisition interleavings or
weak memory. Those are supplied by the separate proof/source arguments and
tests, not secretly established by the finite case count.

Six independently authored Rust tests in `tests/edge_review.rs` passed under
both `edge-support` and `edge-support,release-narrowing`, on Rust 1.100.0 / Edition
2024. The test target also passed Clippy with both features and `-D warnings`.
They cover:

1. Superseded private births and failed proposals never delivering deaths.
2. A pending death surviving a paused birth Root and delayed Owner arrival.
3. An earlier cut root later entering a suffix without redelivering its old D.
4. Owned return deleting its pending death before the Entry can be reused.
5. Constant-hash historical membership requiring the exact native identity.
6. A native destructor panic leaving another pending death and Owner usable.

The tests inspect native destruction counts and exact pending/processed-death
statistics. The reuse-sensitive tests do not depend on the system allocator
happening to recycle a particular address: they directly require the stale
record to be absent. Actual reused-address witnesses are explicit in the
independent identity/address model. No allocator-reuse or weak-memory result
is claimed for these Rust unit tests.

## 8. Cost and next experiment boundary

The valid omission is repeated current-support enumeration and whole indexed
live-owner scanning. With sparse deaths and few retained Roots this can reduce
collection work substantially, but the full writer path still copies `O(N)`
directory metadata and contends on one root CAS. Death vectors add allocation,
writes and retained View metadata; owner indexing adds hash/probe/capacity work.
Delayed deaths require repeated checks, and each Root membership query costs
`O(log N + collision-fibre length)` in the present layout. The return path
still performs ordinary collection plus a second slot scan.

Large retained Roots or constant-hash fibres can reverse the comparison with
one support traversal. The mathematical permission to omit one traversal is
not proof that the substituted physical path is faster. Sparse/full updates,
held Root/Entry cases, collisions, allocation/deallocation, final drain, and
retained metadata all belong in the next separately frozen comparison.

## 9. Bounded compatibility note for Q's published R2

After completing the edge safety review, the reviewer read only Q's published
commit `eebc84266b024631b0f0bb3d098c53e8f38a846f`, through fixed-commit GitHub
resources. No live Q worktree, unpublished change, or Q experiment was run.
The relevant primary artifacts are its
[pointer integration argument](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/publication/POINTER_INTEGRATION.md),
[adaptive-cover argument](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/publication/COMPATIBILITY.md),
[map source](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/prototype/src/lib.rs),
and [pointer controller](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/prototype/src/pointer_orbit.rs).
This is an integration-condition review, not a full new audit of that map.

R2's MODE4 ranks unique live native-node addresses within pointer quartets to
carry an immediate future routing bit; its ordinary lookup does not decode
that order. MODE5 carries the same bit explicitly in the same tile geometry.
Both retain full native key equality and a cached full hash. Growth consumes
or refreshes the projection, and overflow remains a separately traversed
owning chain. The source and proof explicitly state sequential mutation.

The smallest composition with the current native protocol would publish an
**immutable complete Q layout** in each View, using non-owning Entry pointers
in its physical slots and maintaining the existing separate unique Owner
inventory. The quartet controller compares address labels, so its identity
logic does not intrinsically require every copied handle to be another Box.
Preparation would transform only a private proposed layout while the expected
Root protects all inherited Entries; one CAS would publish its full capacity,
origin, active/inactive mode, tags, pointer order and overflow interpretation.
This gives a coherent decoder state without claiming that Q's individual
plain field writes have become concurrently atomic.

Three concrete adaptations are required:

* Q's successful replacement currently uses `mem::replace` through `&mut V` in
  the existing Node. An immutable concurrent View instead needs a fresh Entry
  and a death for the previous identity; immediate native return under old
  borrowers must become the delayed ownership-return contract or another
  separately justified API.
* Q's `Node.next: Option<Box<Node>>` is rewritten while draining/rebuilding
  overflow. Multiple historical Views cannot share that mutable owning link.
  Overflow relationships must belong to each immutable layout, for example as
  View-owned pointer metadata. Copying the published owning Boxes or changing
  shared `next` fields is not an adaptation of the current proof.
* Death membership must cover the complete main-plus-overflow support and use
  a canonical cached **full hash**, translated through the historical View's
  own capacity and origin before exact pointer comparison. A retained tag
  window is not a stable identity coordinate across refresh. A pure physical
  move, resize or quartet permutation preserves support and emits no death.

Stable addresses support the physical rank representation and the lifetime
protocol simultaneously, but do not by themselves connect tags, owners,
capacity and overflow into an atomic observation. The immutable-root route
above supplies that connection at the cost of private layout construction and
root publication. It retains the complete-path copying/allocation and root-CAS
questions; it is not evidence that the cost of native concurrent Q has already
been removed. The earlier C9 checkpoint remains the original frozen Q input
to this round, and this later note does not retrospectively change its results.
