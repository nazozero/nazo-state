# C4 candidate: native ownership is a publication partition

**Status: conditional derivation and independent finite interleaving model;
section 8 reviews the subsequently implemented first C4 source.** No C4
hardware result is asserted here. C3 remains a separate measured control.
The change removes the persistent birth-Owner index by changing where
destruction responsibility resides. It preserves the existing snapshot,
projected borrow, conditional publication and delayed owning-return contracts.

## 1. A concrete ownership invariant without a birth index

Keep C3's exact publication supports S_i, fresh births B_i, and exact deaths
`D_i = S_(i-1) minus S_i`. A View contains an immutable directory, immutable D,
and its atomic predecessor pointer. It has **no birth-Owner vector**. Historical
directories contain raw borrowing descriptors only; their presence does not
constitute another native owner.

Require the same strict identity premises:

* Every current directory contains each native allocation identity at most
  once. General aliasing representations must use an exact support set, not
  count physical descriptor occurrences as independent native owners.
* A proposal inherits only from its protected exact CAS predecessor, adds
  only fresh native allocations, and cannot resurrect an excluded identity.
* D contains only published predecessor identities, each once. Superseded
  private births and failed proposals emit no death.
* One collector owns the predecessor cuts. Only still-owning chain edges,
  not historical raw previous words, can deliver D.
* Acquisition, same-slot projection and last-use ordering satisfy the prior
  reviewed protocols. Raw native pointers retain allocation provenance.
  Keep the nonzero-sized, aligned Entry envelope so simultaneously live
  allocations have distinct usable addresses even when K or V is zero-sized.

At a public operation boundary, the Domain's still-owned native allocations
have the **disjoint multiset partition**

\[
\mathcal{A}_D
 = S_{\rm current}
   \;\uplus\;\left(\biguplus_{i\in J}D_i\right)
   \;\uplus\;C,
\]

where J is the set of unconsumed owning publication edges reachable from
current, and C is the collector's pending death inventory. Equality includes
multiplicity: each live Domain-owned allocation has exactly one destruction
responsibility, not just at least one pointer occurrence.

For intermediate steps, include collector-local work L as another disjoint
term. L includes an atomically taken cut bundle not yet appended to pending,
and eligible deaths moved into a local destruction batch. Private staging
allocations F have a separate writer responsibility until publication or
private cleanup. A returned native allocation moves to an external owner E.
Leaving these temporary locations out would make the advertised three-part
invariant false between cut and append, or pending removal and native Drop.

The occurrence of a pointer in a directory or in already-consumed immutable
D bytes is not an ownership token. The owning edge and collector transition
determine which occurrence currently carries responsibility. This is the
same distinction already necessary for historical previous pointers.

## 2. Partition preservation

**Conditional theorem.** Under the premises above, publication, cut, pending
classification and owning extraction preserve the unique native partition;
no separate birth-owner lookup is needed before consuming a valid pending D.

**Initialization.** Fresh initial entries have private owners during fallible
construction. Once the fully prepared Domain becomes available, its current
support S_0 receives those responsibilities. No other published bucket exists.
An implementation must keep ordinary private cleanup active until this
initial transfer, including across fallible initialization work.

**Successful publication.** Write the old current support as the disjoint
union `I + D`, where I is inherited. The new support is `I + B`. At one
successful root CAS, the responsibilities of I move collectively to the new
current support, D moves to the new owning predecessor edge, and private
fresh B moves into current support. No native allocation moves. Existing
older edge/pending responsibilities are disjoint from old current support
by no-resurrection, and B is fresh, so no duplicate responsibility appears.
The new root simultaneously owns the predecessor chain. A publisher paused
immediately after the CAS therefore does not hide a required retirement
enqueue or a required birth-owner registration.

**Failed publication.** Current support and all published edges are unchanged.
The proposal's D is non-owning private metadata, and its fresh allocations
remain private until explicitly destroyed. A failed proposal cannot deliver D.

**Cut.** Taking a non-null r.previous transfers the edge above the detached
suffix, including D_r, and the suffix's still-owning edges to the collector's
local cut bundle. D_r remains physically stored in protected r until copied;
its responsibility already belongs to the collector. Traverse only this new
suffix, skipping D at its prior-null boundary. Moving those records into C
changes representation, not the set of owned allocations. Previously retained
View descriptors contribute no new native responsibilities.

**Reclamation.** The death lemma excludes a candidate from cut and successor
supports. Exact Entry protection and membership in known protected historical
Roots determine whether old uses continue. A blocked D stays in C. An eligible
D moves to a temporary raw Owner, then out of the live partition at destruction.
There is no independent owner-arrival stream and no search for an Owner in a
birth view. A Root-held birth view still protects its support, but need not
release a separate ownership container before D becomes a usable token.

**Owning return.** After the removal edge is delivered, successful recovery
moves its one pending D to E instead of destroying it. All other relevant
permissions must have ended before the ticket is cleared and a native Box
is formed. A failed attempt retains D and the ticket. Subsequent caller Drop
or reuse cannot meet a valid old pending death, because none remains.

These cases prove the invariant inductively. They do not prove the separate
hazard-acquisition, memory-order or historical-support lemmas anew.

## 3. Publishing private births without a post-CAS ownership gap

Private entries should already use the raw-pointer Owner representation:
their native Boxes were converted to raw pointers before publication. Merely
wrapping published `Box<Entry>` values in ManuallyDrop is not a substitute for
the raw representation; do not move or reconstruct unique Boxes while shared
native borrows may exist.

One sufficient, easily audited implementation shape is:

1. Run all user hashing/equality, allocation, private replacement cleanup and
   exact D construction while ordinary private Owner cleanup is active.
2. Prepare the complete raw View pointer. Immediately before the root CAS,
   put the private `Vec<Owner>` in ManuallyDrop. From this point through the
   CAS outcome handling, perform no fallible user operation.
3. On failure, destroy the unpublished View metadata and explicitly drop the
   private Owner Vec. It contains only never-published native allocations.
4. On success, erase the private Vec length, then explicitly drop only its
   now-empty Vec storage. For example, `set_len(0)` followed by destruction
   of the empty Vec is a local metadata operation. Do not cast a Vec between
   different element layouts. Do not subsequently move or use a manually
   dropped container.

The pre-CAS ManuallyDrop step changes automatic cleanup behavior; it does
not declare the births published early. The CAS outcome determines whether
their logical responsibility moved into the Domain or remains private for
the failure branch.

The semantic requirement is that no reachable path after successful
publication can still run those private native destructors. Pre-CAS arming
is a sufficient construction, not a general theorem about where a particular
Rust operation must appear. An ordinary Vec followed on success by a strictly
non-panicking, metadata-only `set_len`/forget path could also satisfy that
requirement. Such a design must justify the absence of every intervening
unwind or alternate cleanup path; the current candidate chooses pre-arming.

### A real finite schedule forbids touching the new View after success

The model finds this execution:

1. W0 protects old R0 and publishes R1 containing fresh x, then pauses.
2. W1 acquires R1, replaces x with fresh y in R2, completes and clears its
   R1 protection.
3. The collector cuts below R2. It can destroy R1's metadata and, after the
   ordinary support checks, x itself. W0 still protects R0, which never
   contained x.
4. W0 resumes its success branch.

Its local private Vec still contains raw pointer bytes for x. That is safe
only if the success branch erases metadata without dereferencing x, reading
R1, or invoking Owner::drop. Reconstituting the proposed View to remove a
birth vector, or permitting a post-success path to invoke automatic native
cleanup, is unsafe. Even a disjoint second update can reclaim R1's metadata
before W0 resumes, although x then survives in R2.

## 4. Collector destruction and panic

A valid D is now a unique destruction token, so an eligible descriptor can
construct an ephemeral raw `Owner(d.entry)`. This does not require a global
owner index and does not yet form a native Box. Restore retained Views and
pending deaths, release the collector Root guard, and only then drop a local
`Vec<Owner>` as in the earlier collector's destructor boundary.

**Counterexample: naked descriptor batch.** Remove two deaths from C into a
plain Vec<Descriptor>. The first native destructor panics. Ordinary cleanup
of that Vec releases its metadata but does not destroy the second native
allocation or return its death to C. The allocation remains live with no
remaining destruction responsibility. Thus a bare direct-Box loop is not a
correct exact-ownership implementation under unwinding.

Two minimal valid choices are a local owning RAII batch, or consuming one D
at a time while all remaining D stay in persistent collector state before
each call into native Drop. The former preserves cleanup of the remaining
eligible objects during an ordinary unwind; a second destructor panic can
abort as usual. Neither choice adds per-birth persistent indexing.

User callbacks must not run while an extracted cut bundle or raw death batch
has no unwind-safe owner. This theory does not promise rollback of successful
publication, recovery after process termination, or transactional behavior
for allocator failure/asynchronous cancellation. Safe Rust user panics before
the arming boundary leave private cleanup intact; native destruction after
the restored-state boundary is post-removal.

## 5. Exclusive Domain destruction and provenance

When no usable guard/participant remains, enumerate native responsibilities
from current.directory, each D on the **current still-owning predecessor
chain** whose previous is non-null, and pending. Any local collector work has
already finished or been restored. These lists are disjoint by the theorem.
Every known detached View is metadata only: do not enumerate its D as native
ownership and do not traverse its historical previous words. The null-boundary
rule also applies to the current root's retained removed bytes.

The exclusive destructor should preserve ownership of all not-yet-destroyed
natives across a user Drop unwind, for example by first collecting raw Owners
into a local RAII batch. Charge that final enumeration and any batch storage.
Freeing historical metadata is independent of native ownership and requires
its own once-only View partition, as in the existing cut protocol.

A pending D's Entry has not been freed or returned, so its provenance remains
valid until that token is consumed. Use its original typed raw pointer to
form the unique Box after permission checks. An address integer, a stale D
whose edge was consumed earlier, or a historical directory occurrence is not
an alternative provenance source. After owning return, an unprotected old
View retained until a later pass may still contain dangling Entry descriptors;
historical membership must inspect only cached hash and raw pointer values,
never the native key/value through such descriptors.

Native address reuse is safe only after the active death token has left the
Domain. Reconsuming old D or retaining it after owning return can apply dead
allocation provenance to a newly reused address. The finite address controls
expose that violation; they do not model Rust pointer provenance internally.

## 6. Costs removed and costs retained

Compared with C3's particular inventory design, C4 can remove the persistent
birth Owner Vec in every View, the collector owner HashMap, every live birth
insertion into that map, each native death lookup/deletion there, and the
missing-owner branch. A writer still stages private Owners and may retain
their Vec storage while paused after success, even if all those native
allocations have already been reclaimed. That retained metadata is charged.

The exact D Vec, one-shot edge bookkeeping, historical Root membership
queries, participant scans, protected metadata retention, private allocation,
native Drop and final drain remain. Temporary RAII destruction batches remain
too. The current flat-directory construction still copies metadata and uses
one root CAS, so it retains that root's writer contention and conditional
conflicts. No speedup or asymptotic change in total update work is inferred.

The useful counterpoint to a cost lower-bound claim is precise: C3's owner
index is an implementation choice, not information mandated separately from
the exact death evidence. The ownership partition can make the same D carry
both future-absence evidence and unique destruction responsibility.

## 7. Evidence and limits of novelty

`../model/ownership_partition.py` is independent of the Rust implementation
and the prior owner-index model. It explicitly interleaves two one-shot
writers, one reader that may retain a Root or narrow to an Entry, and at most
two collector passes. It distinguishes the CAS from success cleanup, the cut
bundle from pending delivery, and pending from local destruction ownership.
It checks the native multiset partition, View partition, current/guard safety
and exclusive final enumeration at each reachable state. Same-key and
different-key writer cases are explored separately. Private preparation can
also unwind before arming. Acquisition is a prevalidated abstract grant;
this is not another weak-memory or full Rust verifier.

The executed replacement-only configuration has two initial native entries
and one fresh entry per writer:

| Writer targets | Reachable states | Transitions | Terminal Domain enumerations | Violations |
|---|---:|---:|---:|---:|
| Same key | 13,372 | 46,708 | 105 | 0 |
| Different keys | 11,989 | 42,785 | 84 | 0 |
| Total | 25,361 | 89,493 | 189 | 0 |

Its classification step samples all valid capabilities together. Actual
per-slot scanning and mixed memory orders are separate proof obligations
already addressed by the prior acquisition/narrowing arguments, not newly
exhausted here. Membership uses exact mathematical identities; cached-hash
acceleration additionally retains C3's immutable-hash premise. Final Domain
enumeration checks unique tokens, not a Rust destructor's unwind machinery.

The boundary controls include an actual modeled post-success wrong cleanup,
failed-CAS death delivery, a simulated destructor exception with and without
an owning cleanup batch, and explicit consumed-death/owning-return reuse
witnesses. The latter are hand-specified finite identity/address examples,
not exhaustive allocator executions. The model does not implement C4.

**Prior art overlap is direct.** The frozen WG21
[P2530R3, §2](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2023/p2530r3.pdf)
describes retirement as transferring reclamation responsibility to the hazard
pointer library, retaining protected retired objects for later attempts.
Its proposed wording requires an object to be retired at most once. Thus a
retirement record carrying unique destruction responsibility, without an
independent owner index, is established practice. The same draft excludes
exceptional exits from its deleter, while this candidate explicitly accounts
for Rust native Drop unwinding; that contract difference is not a priority
claim about handling exceptions generally.

The MVGC and precise-version antecedents in `../sources/EDGE_PRIOR_ART.md`
remain relevant. The present claim is the conditional partition and its
implementation consequences for this particular common-root, predecessor-cut,
Root-to-Entry and native owning-return composition. It is not a new universal
reclamation category or proof that these ingredients have no earlier analogue.

## 8. Independent review of the first implemented C4 feature

Reviewed `../prototype/src/lib.rs`, SHA-256
`1cd55f7e01bf80210c3779532e9ec804e24ad114be175506eee7d5d9b7aa25c3`.
The Cargo feature `edge-ownership` enables `edge-support`, so exact D and the
one-shot collector are always present in this variant. This source review
found no blocker under the stated ownership and ordering premises; it is
not a complete mechanized Rust or weak-memory proof.

The code realizes the partition as follows:

* `View` has no `births` field and `Garbage` has no native Owner map when
  `edge-ownership` is enabled. Current directory membership and active D are
  the only published native responsibilities.
* `Domain::new` retains ordinary private birth cleanup through the complete
  Domain construction. Its subsequent length-clear is metadata-only and has
  no intervening user callback. Initial ownership is ready when the Domain
  returns to its caller. The old control features keep their birth vectors.
* `commit` performs private superseded-birth cleanup before arming a
  `ManuallyDrop<Vec<Owner>>`. Its success branch clears only the local length
  and drops the empty Vec via `into_inner`; it neither reads `proposed` nor
  dereferences native pointers. The failure branch frees the unpublished
  View metadata before explicitly dropping the private Owner Vec. The latter
  is not subsequently moved or used if its native cleanup unwinds.
* Collector edge consumption is unchanged from the reviewed one-shot rule.
  Historical directories remain non-owning. An unblocked pending death now
  constructs `Owner(death.entry)` directly, without reconstructing a native
  Box or consulting an owner-arrival index. Retained state is restored and
  the collector Root guard is dropped before the owning batch is destroyed.
* `try_recover` requires a delivered pending death, performs its second
  permission scan, and removes that exact record into a local suppressed
  Owner. It clears the ticket before forming a Box with the record's original
  pointer. No integer-address reconstruction or independent Owner lookup is
  performed. An unwinding unrelated destructor during its preliminary
  collection still leaves the target death owned by pending until the ticket
  clears and a later collection becomes eligible.
* `Domain::drop` first records current support, then walks only its current
  owning chain and takes D only when the next predecessor is non-null. It
  frees known detached View metadata without using its D or historical links,
  then drains pending into the same local Owner Vec. Native user Drop starts
  only after all remaining native responsibilities have entered that batch.
  The exact partition prevents duplicate Boxes even though many historical
  directories still contain duplicate raw pointer occurrences.

The admissions, SC scans, confirming-pointer provenance and optional Release
narrowing are unchanged. The ownership proof therefore composes with those
earlier proofs; it does not weaken their synchronization premises. Native
Drop unwind handling is explicit, while the allocator/process-termination
limits in section 4 still apply.

The model was executed into `../results/ownership-partition-model.json` with
the finite counts in section 7. Its boundary-negative name deliberately
identifies a *reachable native cleanup after successful publication*, not
merely the textual position of ManuallyDrop in Rust source.

One measurement interpretation changes with this representation:
`Collection::retained_objects` counts pending death obligations in C4 and
does not count current native support. C3's corresponding inventory includes
indexed still-live Owners and birth owners in retained Views. Comparing those
numbers alone would not measure a reduction in total live native allocations
or bytes. Actual allocation/destructor and complete-path receipts must carry
that comparison separately.
