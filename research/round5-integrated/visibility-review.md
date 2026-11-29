# Visibility, native lifetime and lifecycle continuation review

Research #37, 2026-11-29 (Asia/Shanghai). This review separates what can share a
physical witness from obligations that cannot be removed by a logical quotient.
It supplies a concrete lifecycle replay kernel and counterexamples for two
tempting broader unifications. It does not claim a new general concurrency or
reclamation algorithm, physical durability, or worldwide priority.

## 1. Fixed evidence read

| Source | Fixed commit | Relevant inherited result |
|---|---|---|
| Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` | Native borrowed reads, owned removal, exactly-once staged callbacks, one transaction observation time, shard reservations through synchronous logging |
| #21 | `4662232a24f5dddaa9c056c5cea6d7eb23076feb` | Observable factorization and closure are separate requirements; finite constructions are not complete-engine claims |
| #25 | `35379f847c97405391c0cd38ada2b287a19476a8` | Local Seal coverage; finite generation; silent-borrow indistinguishability; protected multiset information |
| #29 | `286d1a54f1ae5d2bee0e42585e72e1dbc4adb9a0` | Generated width-two certificates, stable original identities, complete-prefix replay; sparse ideal restart remains open |
| #33 | `f0c662d9da699985c03b158c7d0ae39c21e8d9f7` | Release-prefix collection, star groups, paid native bridge, sync-before-repair and fail-stop I/O |

The key source files are baseline `src/{store,durable,journal,commit}.rs`;
#25 `theory/LIFETIME_INFORMATION.md`; #29 `certificates/{THRESHOLDS,SPARSE_RECOVERY}.md`;
and #33 `theory/{INDEPENDENT_REVIEW,NATIVE_LIFETIME,DURABILITY,LINE_GROUP}.md`.
All claims below remain at these fixed parents; later P/Q/I work must be
rechecked before extending the contract.

## 2. The required quotient is a continuation congruence

Let a complete state be `s=(D,B,P,W)`:

- `D` contains exact logical keys, native payload identities and deadlines,
  including expired residents that have not yet been reclaimed.
- `B` contains authorized unfinished native borrows and acquisition obligations.
- `P` contains any staged, not-yet-published operation and its reserved footprint.
- `W` contains the recoverable log effects/evidence and the I/O health state.

An action includes its actual input and sampled time. Observable outputs include
read callback results, success/absence, returned native ownership, completion
order, destruction eligibility and restart effects. Hash/Eq/destructor panics
and mutation through external aliases are excluded exactly as in the baseline.

**Theorem V1 (deterministic quotient criterion).** An abstraction `a(s)` admits
an exact deterministic implementation of the declared actions precisely when
all concrete states in each fiber have the same admitted actions, the same
observable result for each such action, and successors in the same new fiber.

**Proof.** Necessity: the reduced implementation receives the same abstract
state/action, so cannot select different admission, output or abstract successor.
Sufficiency: define the reduced transition and output using any representative;
the three conditions make these definitions independent of that choice. Induct
on the length of a future action sequence. This is the usual transition-system
congruence argument, specialized here to the engine's observable contract. It is
not asserted as a novel abstract theorem. The useful research step is choosing
an admissible fiber that removes physical work without losing these conditions.

A quotient sufficient for today's point query can fail V1. Equal current minima
do not determine the next minimum after deletion; equal visible scalar handles
do not determine outstanding borrows; equal reachability certificates do not
make effect bytes durable. Those are three instances of the same failure.

For the first integrated prototype, a region reservation can legitimately serve
several obligations at once: exact directory access, one-time live observation,
native borrow exclusion, no-retry user preparation, and atomic installation.
The reservation is established synchronization, not a new publication result.
The novel representation must earn its benefit through work inside that already
paid boundary; adding a Local Seal beneath it does not supply independent value.

## 3. Why scalar publication cannot supply native ownership

Take two histories with identical directory words, payload bytes and writer
transitions. In A a reader retains `&V`; in B it has finished. If ending a borrow
causes no observable event, the writer cannot distinguish A and B. Returning
owned `V` to a caller that may immediately move/drop it is legal only in B.
An exact current-value quotient therefore merges states that fail V1's next
action condition. This is the inherited #25 indistinguishability argument,
applied to the integrated engine; it is not a lower bound requiring one RMW per
read. A surrounding guard/session can supply the missing evidence.

Acquisition must precede dereference. Loading a scalar handle, allowing its
object to be removed, dereferencing it, then failing a validation test is not
safe speculation. The invalid access already occurred. Linux's sequence-counter
documentation explicitly warns about following invalidatable pointers; Rust's
atomic model forbids conflicting unsynchronized non-atomic accesses. See the
primary sources below.

The #33 native bridge is a useful negative design control: its registry lock
already makes the handle group atomic and safe to acquire. Its Local Seal and
Arc clones are additional charges, not evidence that scalar publication solved
native ownership. Owned `V` removal also differs from returning an `Arc<V>`.

### Generation and layout reuse

An exclusive region guard can justify both moving descriptor words and reusing
private bookkeeping generations if every prior attempt in that region has ended
and no externally retained handle depends on the generation. It does not justify
wrapping a generation used by silent paused readers. Native heap addresses are
not restart identities. For the lifecycle log below, monotone transaction IDs
do not wrap; reaching `u64::MAX` leaves the domain exhausted.

## 4. A restricted TTL/lifetime quotient, and its exact obstruction

Suppose every object i has a fixed deadline `d_i` during all borrows, and every
reclaim query is exactly the prefix `E_h={i:d_i<=h}`. Let B be the identities of
currently borrowed objects and define `m(B)=min_{i in B} d_i`, with empty minimum
infinity.

**Theorem V2 (prefix protection).** `B` intersects `E_h` iff `m(B)<=h`.

**Proof.** Both sides assert the existence of a borrowed object with deadline
at most h. Thus a single minimum answers all current expiry-prefix intersection
queries exactly. When deadlines only increase, the old acquisition deadline
still gives a conservative sufficient condition `h<m(B)` for safety, though
the converse need no longer hold.

This creates a real mathematical connection between the physical expiry
certificate and lifetime queries. It does **not** give a free mutable reclaimer:

1. Borrow sets with deadlines `{1,2}` and `{1,3}` have the same current minimum.
   Releasing the object at 1 leaves different minima. Hence minimum-only state is
   not closed under release; the next minimum needs retained borrower information,
   an indexed residual, or a scan. The minimum is a query quotient, not V1's
   continuation quotient.
2. A borrow acquired at deadline 10, subsequently shortened to 5, can still be
   active at horizon 7. An old-only minimum 10 incorrectly authorizes reclamation.
3. Arbitrary owned removal may target a borrowed object outside any expiry
   prefix. It needs identity-sensitive lifetime evidence.
4. Borrow registration and the grant-to-first-use interval still need a safe
   protocol; the theorem assumes the correct B and does not construct it.

The integrated prototype therefore retains its single region guard. V2 remains
a restricted research lead for immutable-deadline/session workloads, together
with its obstruction. No claimed speedup depends on an unimplemented borrower
minimum. The elementary minimum identity itself is not claimed original.

## 5. Payload-origin and lifecycle-residual replay

For a key k, represent the persistent resident as `(p,P,d)`: p is the payload's
installation transaction ID, P is its opaque encoded payload or stable offset,
and d is the current deadline. Put replaces all three; a successful Renew
changes only d while naming p; Delete removes the resident. The pair `(k,p)` is
the exact incarnation identity. Multiple keys in one transaction may share p.

This is a concrete continuation-sufficient factorization of stored payload and
lifecycle history. It lets a TTL renewal avoid a value clone/serialization, and
allows recovery to select final live payloads before native materialization.
TTL-only operations and redo coalescing are established ideas; the scope here is
their exact integration proof and an executable residual interface, not a claim
that either operation is a new invention.

### The admitted log contract

The input consists of complete framed/authenticated transactions in strictly
increasing nonzero ID order. Keys in a transaction are distinct. A renewal was
accepted against a live matching incarnation at its original execution time;
replay does not re-decide that historical predicate using restart time. All
frames and operation metadata must be validated even when their payloads are
obsolete. The schema/codec is unchanged and successful writers produced valid
payload bytes. Encoding, hashing, equality and destruction obey the baseline's
non-reentrant/nonpanicking assumptions where applicable.

Skipping obsolete payload decoding can change rejection behavior for an
arbitrary codec-invalid historical payload with a valid outer checksum. To claim
equivalence over such malformed inputs, add format validation without native
materialization or retain eager decoding. The lazy theorem here is over the
admitted valid-log domain, not arbitrary bytes or schema migration.

**Theorem V3 (lifecycle replay).** On every admitted complete-frame prefix, the
state after applying Put/Renew/Delete without expiry filtering stores exactly
the last unremoved payload origin per key and its last assigned deadline. After
all frames, filtering once at restart time t returns exactly the visible map
defined by that complete durable history at t.

**Proof.** Induct over frames. Distinct keys make per-frame effects independent
after validation. Put establishes a new origin/deadline, Delete removes it, and
Renew changes only the matching origin's deadline. A rejected origin would
violate the admitted-log premise and is rejected before any frame effect. These
are exactly the three defining transitions. Applying the exclusive predicate
`t<d` only at the end yields the required observation, without erasing evidence
that a later lifecycle transition may still need. QED.

Two minimal controls are essential:

- Put `V` with deadline 10, successfully renew at time 5 to deadline 20, then
  reopen at 15. Filtering the Put at restart time loses V before the renewal;
  V3 retains V. The baseline has no Renew operation, so this is a warning for the
  new operation, not a defect in its existing replay.
- Put immortal `V0`, then replace it with `V1` expiring at 10, reopen at 10.
  The result is absence; filtering the replacement must never expose V0.

### Executable kernel and cost

`prototype/src/lifecycle.rs` implements `Replay<K,P>` without requiring K or P
to implement Clone. `apply_frame` validates monotone ID, distinct keys and all
renewal origins before mutation. It invokes no payload codec. `into_live(t)`
hands final surviving P values to the caller for one decode per live key. P may
be bytes or a stable offset; no free log-offset index, mapped-file lifetime or
zero-copy file read is claimed. Hashing/allocation/drop work is paid normally.

Expected replay work is O(number of operation metadata records), with O(number
of distinct physically resident keys) current index entries and whatever memory
the chosen P representation owns. It does not remove WAL I/O or checksum work.
Decoder work can decrease from all historical Put payloads to final live payloads
under the admitted codec contract. Metadata-only Renew avoids value encoding but
still pays record framing, synchronization, reservation and deadline repair.

## 6. Publication, callbacks and crash boundaries

For a transaction with declared footprint F, reserve all regions in a global
order and obtain all native borrows/one observation time while reserved. Run the
user callback exactly once, prepare all fallible payload/metadata work, persist
the complete effect, then install it and release reservations. No callback retry
is admitted. A panic during preparation applies no staged change. Native drops
occur only after all effects are installed and reservations released.

For the simple irrevocable-intent grammar, the essential event order is:

`prepare -> append complete frame -> successful sync -> install -> unlock -> ack`.

No visible committed effect may depend on missing recovery bytes. A crash after
sync but before installation may recover the pending invocation. A failed sync
has uncertain disk outcome and retires the live domain; treating it as known
rollback would be false. Do not put fallible sync inside a finish-on-Drop repair:
#33 already retained the counterexample that publishes after failed sync.

The lifecycle replay module alone proves none of those I/O events happened.
The integrated `durable.rs` wrapper now reuses the pinned baseline journal by
source path. It acquires the commit mutex only after footprint reservations,
serializes a frame, successfully synchronizes it, assigns the resulting origin
to staged Put values, then returns to the still-reserved installation path.
Disjoint-region frames may finish installation in a different order after
releasing the commit mutex; their effects commute. Overlapping operations hold
the common region through append and installation, so cannot reorder this way.
The wrapper checks its fail-stop I/O flag before append and before successful
API return. No reverse commit-mutex-to-region lock acquisition was found in
this reviewed wrapper. File tests on tmpfs are not power-loss evidence.

### Why the width-two certificate is not inserted here

The #29 stamp has generated-domain and width-two premises; arbitrary state-engine
transaction dependency graphs need not satisfy them. Its two numeric coordinates
do not prove record availability. Complete serial-log prefix recovery already
provides the ordering needed by V3; adding a second dependency certificate there
would duplicate work. A future independent-stream design must first solve the
documented sparse-ideal continuation gap with stable retained identities.

## 7. Executed evidence and limits

- `rustc +1.100.0 --edition 2024 --test -D warnings .../lifecycle.rs` passed seven
  focused tests: original-deadline renewal, expired replacement, stale/missing
  origin, duplicate-key frame rejection, whole-frame prefixes, no wrap, and
  non-Clone payload destruction/materialization counts.
- `python3 models/visibility_lifecycle.py` independently searched 41,371 runtime
  prefixes through four actions on two keys, checking 82,742 restart observations
  against a backwards-history origin/last-lifecycle oracle. This is finite
  equation evidence, not an exhaustive check of the Rust implementation.
- The same model checked 20,480 immutable-deadline prefix-protection cases and
  retains negative controls for shortening, arbitrary removal, minimum-only
  release maintenance, eager expiry and silent borrowing.
- Seven independent integration tests in `tests/semantic_audit.rs` passed:
  paused non-Clone borrowing versus owned extraction and destruction;
  callback panic, exactly-once preparation and duplicate rejection; complete
  hash collisions with growth, stable pointees and stale positive hints;
  expired renewal; 2,000 conflicting cross-region commits with atomic snapshots;
  unrelated-region progress during a paused transaction; and 30,000 mixed
  operations checked against a BTreeMap across three FUSED/CACHED modes.
- Five real-file controls in `tests/durable_audit.rs` passed. Every one of 42
  final-frame byte cuts recovered an atomic prefix and accepted subsequent
  renewal/transaction/reopen. Complete checksum damage was rejected without
  truncation. A valid historical renewal fixture survived its original expiry,
  while an expired replacement did not expose an older payload. TTL-only renewal
  invoked the value serializer zero additional times; a four-Put history decoded
  only its one final live origin. Codec failure left the complete transaction
  and WAL unchanged, and a subsequent successful transaction reopened correctly.
  These tests exercise real files and parsers, not process-kill or power-loss
  durability. The private wrapper additionally contains an actual read-only-file
  append-failure test; its source was reviewed here, while its whole-suite
  execution receipt belongs to the integrating reviewer's validation log.
- No timing, native lock-free proof, weak-memory model coverage, physical crash
  injection or PMU result is attached to these checks.

Reproduce from the repository root:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition 2024 --test -D warnings \
  research/round5-integrated/prototype/src/lifecycle.rs \
  -o /tmp/nazo-round5-lifecycle-tests
/tmp/nazo-round5-lifecycle-tests
python3 research/round5-integrated/models/visibility_lifecycle.py
/home/agent/.cargo/bin/cargo +1.100.0 test \
  --manifest-path research/round5-integrated/prototype/Cargo.toml \
  --test semantic_audit
/home/agent/.cargo/bin/cargo +1.100.0 test \
  --manifest-path research/round5-integrated/prototype/Cargo.toml \
  --features persistence --test durable_audit
```

## 8. Primary platform references

Consulted 2026-11-29; live Rust documentation reports 1.100.1, while all compiled
research above uses exactly 1.100.0.

- [Rust atomic memory model](https://doc.rust-lang.org/std/sync/atomic/): atomic
  operations do not legalize conflicting unsynchronized native accesses.
- [Linux sequence counters](https://docs.kernel.org/locking/seqlock.html): the
  documented pointer invalidation restriction supports the acquisition warning.
- [Linux RCU overview](https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html):
  removal and reclamation are distinct, and old reference holders constrain
  reclamation. RCU is credited prior art, not a proposed new mechanism here.
- [Rust File synchronization](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data):
  the wrapper must identify its actual persistence operation and domain; closing
  a file alone is not an explicit synchronization receipt.

No worldwide novelty or full-engine benefit follows from this review. The
principal experimental question is whether the joint physical representation
reduces total lookup/TTL/update cost while this full native contract remains in
force; lifecycle encoding and ordinary synchronization are separate controls.

## 9. Independent integrated review at fixed C1

Reviewed source commit: **`ab9e82515015ee72a8666e3de815ec739bd75397`**. The reviewer
authored the lifecycle kernel and independent integration tests, and did not
author the region map, guarded store, joint cell or durable wrapper. Thus the
store/durability audit is independent of those implementations; the lifecycle
kernel itself still requires another reviewer's independent source review.

SHA-256 bindings, paths relative to `prototype/` unless stated:

| File | SHA-256 |
|---|---|
| `src/store.rs` | `ca15092821cc9c6801adaa54ebbeffe21f59e354666549a9437ee38d2f7d238d` |
| `src/map.rs` | `81eecbc81189be2d10000e1ddaae47d003e081f7093ae39c27237def72dbec12` |
| `src/joint_cell.rs` | `9c6cd162c65cfeba84c5fa9134b35b99b4eb0600b171ec3962a6b5cf52ccea25` |
| `src/durable.rs` | `bbb4b92b6d3e15850cb44214a46f6568ab10ee26a92feb7005ea3530f5cbe683` |
| `src/lifecycle.rs` | `b8352e8726892c5229a65bb3081bc9c9e072ecb359e9cecaef457771c3d54b83` |
| `tests/semantic_audit.rs` | `c09c616785b0c8595d4f5ec84702b9bad184d6233dba4a4d625a1188b8d2196d` |
| `tests/durable_audit.rs` | `9459b2d85a942a7aedd821f34c656a56c2cf76a68fa92793667208ce195569cd` |
| baseline `src/journal.rs` at `306d40af...` | `24b4544f0ef929ca688fe9eb210716809c1e836a78d1a7de12f3f4968a311a45` |

**Finding: no correctness blocker found for the declared guarded prototype
contract.** This is a source review plus bounded tests, not a proof of the
complete implementation or approval to merge main. The accepted reasoning is:

1. Every public native read acquires the current region guard before resolving
   even a cached hint, and the callback cannot escape its borrow. Owned removal
   takes the exclusive guard. The paused-borrow test confirms the writer cannot
   obtain/drop the owned value during that active borrow. This derives from the
   actual guard code, not the scalar Local Seal proof.
2. All declared transaction regions are acquired in ascending unique order.
   Entries share one sampled time, the callback runs once, and all staged changes
   remain private until it returns. Every change installs before any reservation
   is released. Destruction of old values/records happens after releases. The
   unrelated-region test directly checks the footprint boundary.
3. Reserve/rehash can move descriptors but preserves boxed record addresses.
   Later per-key effects revalidate old positions by hash plus full key and fall
   back to full lookup. Thus earlier mutations in a transaction cannot turn a
   stale slot into authority over a different key. All-hash-collision tests
   specifically exercise this rule, rather than relying on unlikely collisions.
4. Live/expired classification is independent of physical residence. Renew is
   ignored for an absent/expired observed entry; ordinary Put may create a new
   live incarnation. Sweep uses a single horizon and reconstructs conservative
   region expiry state after removal. Mixed tests compare physical residence and
   logical visibility separately.
5. The durable append hook runs with the same region guards still held. Frame
   synchronization succeeds before staged Native origins are assigned and before
   installation. A failed codec runs before WAL mutation; failed journal writes
   mark the domain failed. Replay binds Renew to the exact origin and never
   filters payload origins early. The complete-frame cut test checks all final
   frame byte positions, not just a clean close/reopen.

The following limits are part of acceptance, rather than hidden improvements:

- Keys require stable, consistent, nonpanicking `Ord` as well as Hash/Eq. This is
  narrower than the baseline's key bound and is documented in the store.
- `overflow` counters are retained per cell to maintain routing continuation
  under deletion. The implicit cell bit does not eliminate that update state.
- Box allocation, exact-key collision loads, pointer-dependent deadline reads,
  cache-line padding and physical slack are real costs. A 64-byte descriptor is
  not a one-line complete operation.
- The positive coordinate hint is a separate optimization; it cannot by itself
  substantiate the joint certificate's performance contribution.
- DurableStore is a minimal wrapper, with no new group-commit, checkpoint or
  arbitrary-stream recovery mechanism. Native addresses are not durable IDs.
- Lazy decoding equivalence is limited to the stated stable-codec admitted log;
  malformed historical payload validation is not silently claimed equivalent.

### Reviewed next refinement, outside C1 source

For an update to deadline d at index i, capture the old deadline before changing
it. Use `None=infinity`. With a valid first-pair witness, a complete minimum scan
is potentially necessary only when `i<2`, `old_d<other_pair_d`, and `new_d>old_d`.
For every first-pair decrease/no-op, a pair minimum survives. Extending a tied or
non-minimum witness leaves the other global minimum. For a tail update, the pair
is unchanged: compare the new deadline with its two-owner minimum and swap it
into the oriented pair only if strictly earlier. Each transition restores the
invariant before a later transaction member is re-resolved.

In the strict-minimum extension case, `old_d` is a lower bound on every unchanged
deadline. Finding another owner exactly at `old_d` therefore proves an optimum
and allows a scan to stop. This additional early termination is sound, but not
required for the simpler refinement. Old/other deadline loads and identity
comparison costs must be counted even on paths that skip the complete scan.
The new rule needs its own source-bound checks and measurements; C1 timings
must not be attributed to it.

## 10. Fifth-round P support cuts: exact compatibility after fixed publication

This follow-up reads P's actually published fifth-round work, rather than
treating the earlier issue-body checkpoint as current. Inputs are data commit
`fe55efb4384404f890d3439da1e720752330c47c` and its measured source
`eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b`, on
`research/33-native-lifetime-round5`. The reviewed primary files are
`research/native-lifetime/theory/{LIFETIME_CUTS,COMPATIBILITY,INDEPENDENT_REVIEW}.md`,
`research/native-lifetime/RESUME.md`, and the measured `prototype/src/lib.rs`.
P's own independent source review and measurements remain separately
attributed; this section neither reruns nor independently certifies its
hardware campaign.

### What P now supplies

P has progressed beyond the earlier registry-lock bridge. Its current
prototype publishes an immutable directory with one SC root CAS. The private
successor contains its predecessor pointer before CAS; success therefore
transfers retirement-chain ownership in the same event as visibility. A
writer stopped immediately after success need not enqueue the old root.

A single collector protects a current cut root r, detaches its predecessor
chain, and owns the resulting retirement inventory. Exact native objects
have separate unique destruction responsibilities; sharing pointers between
immutable directory versions does not duplicate these owners. The critical
inheritance premise is

\[
S_{i+1}\subseteq S_i\cup B_{i+1},
\]

where S is exact native allocation support and B consists of fresh births.
For all old candidate identities born by cut k, future support is contained
in the cut root's support. That permits the collector to cover unknown later
roots by marking S_k, without dereferencing an unvalidated announced pointer.
Old roots known to the collector and exact Entry certificates supply the
remaining support evidence.

Same-slot Root-to-Entry narrowing is a separate useful result. Its permission
cover shrinks from all objects accessible through the immutable directory to
one exact object. A one-pass collector scan sees either a cover including the
object or the object itself. Moving that protection between independently
scanned slots would not have this property. Root acquisition, slot ownership,
SC ordering, no resurrection, single collection ownership, and the confirming
load's pointer provenance all remain premises.

This supplies a native publication/lifetime path without the earlier registry
lock. It does not make native lifetime free, provide mutable cell publication,
or identify the durable winning commit.

### A compatible origin/deadline factorization

P currently stores `(key, value, deadline)` together in one immutable Entry.
Its Change API has Put, PutUntil, and Remove; there is no payload-preserving
Renew operation. With a general non-Clone V, renewal cannot be implemented by
reading `&V` and manufacturing a replacement owned V.

A concrete conditional extension is to make native origins and mutable
logical deadlines different objects:

\[
R_i(k)=(o,d),\qquad \operatorname{native}(o)=(k,V).
\]

The native origin remains immutable and uniquely owned. Each immutable view
descriptor contains its origin pointer and its deadline. A new view can
inherit o from the protected predecessor while replacing only d. The native
support used by P is the set of origins, independent of deadline metadata.
The lifecycle replay kernel uses the corresponding logical origin and final
deadline, independent of the payload bytes. Thus the two mechanisms can share
the **meaning of origin identity**, and renewal need not clone, move, or
serialize V.

**Conditional preservation lemma.** Suppose an immutable view update inherits
native origins only from its protected CAS predecessor or fresh births. Moving
deadline metadata into the view descriptor and changing only that metadata
preserves P's support-cut premise. If public Renew additionally checks that
the predecessor's exact key/origin is live at the operation's admitted time,
expired renewal remains a no-op. Filtering final recovered deadlines only
after applying the complete accepted log preserves the renewal replay result
from §3.

Proof. A deadline-only update does not add any native identity to S. Therefore
it cannot violate the support inclusion or create a previously removed native
identity. The live-at-admission condition independently excludes reviving an
expired logical incarnation. Replay follows the last valid residual for that
same origin, including extensions beyond its original deadline. These three
claims use different premises; none implies either of the others. QED.

This is a proposed composition, not a claim that P already implements it.
The public read must consult the descriptor deadline while its view remains
protected, before narrowing to the native origin. A completed borrow can
remain usable after its original TTL deadline: the deadline controls whether
the operation obtains the borrow, while its certificate controls the lifetime
of the obtained reference. Existing native references cannot be invalidated
merely because wall time advances.

### Why the TTL minimum is not the support cut

P's actual SnapshotGuard permits physical iteration and `get` without TTL;
`get_at` uses an explicit caller-provided time. Consequently a Root guard's
permission cover includes physically resident expired entries. A projected
Entry guard also remains valid until released. The collector cannot drop
those objects merely because the current clock exceeds their deadlines.

An expiration minimum answers whether any current descriptor might be due.
The support cut answers whether a native origin is still reachable by an
admitted current or historical capability. Equal expiration minima can coexist
with different protected native supports. Equal native supports can coexist
with different expiration minima. They are not interchangeable sufficient
statistics under this API.

Active expiry may publish a successor omitting expired descriptors. The
support-cut collector then handles the removed origins by its ordinary rule.
This shares the normal removal path and avoids a second native ownership
scheme, but old guard evidence remains necessary. A root permission could be
narrowed further only by narrowing its future API rights and separately proving
the acquisition/scan transition.

### FnOnce and owned-return boundaries

P's `SnapshotGuard::commit` returns `Result<(), Conflict>`. A losing proposal
drops its private changes. It does not invoke a callback again, return owned
old values, or offer the current Store's unconditional update contract.

For an arbitrary state-dependent FnOnce update, evaluating against R and then
losing the CAS cannot be repaired by applying the already computed result to
an unrelated successor R'. Re-running the closure is not available, and its
external effects may already have occurred. An implementation matching the
current Store therefore needs admission covering snapshot selection, callback,
and publication, or another independently proved mechanism providing equivalent
semantics. An explicitly conflicting API is also coherent but is a different
operation contract.

Even with admitted publication, removing a native origin from new roots is
weaker than returning unrestricted owned V. An older Root/Entry guard may
still use `&V`. Immediate ownership would permit movement, mutation, or
destruction during that borrow. A matching owned-return implementation must
wait for those rights to end before transferring the unique owner. P's source
correctly leaves that API absent. The present guarded Store pays that wait
through the affected region's exclusive lock; the pause test exercises it.

Writer exclusion alone is insufficient if reads are changed to ignore it and
several region roots are published independently. If a transaction publishes
A then B, a read of new A can finish before a later read returns old B. There
is then no common transaction linearization point compatible with both reads.
A shared root, common commit interpretation, or equivalent complete-read
validation is still necessary. P's single root supplies this for its own
directory, at the cost of global publication conflicts and copied metadata.

### Persistence shares an origin, not a physical completion event

Two proposals from the same root can both reach a complete synchronized
intent log, while only one wins the volatile root CAS. The same prepared-log
bytes are consistent with opposite winners. Replaying the latest intent
cannot distinguish them and can install a proposal that reported Conflict.
P preserves this counterexample explicitly; its current prototype has no WAL.

A serial admitted writer can avoid competing durable proposals: stage the
logical delta, synchronize its complete frame, then publish the prepared root
while admission remains held. The collector modifies predecessor links, not
the current root, and does not itself invalidate that expected-root decision.
This is one minimal compatible experiment, still requiring actual origin
encoding, failure poisoning, crash-prefix tests, and an owned-return policy.
Other concurrent durable decision protocols require their own proofs.

Native addresses must never become recovery identities. The logical origin
can be an exact `(key, transaction identity)` while recovery constructs fresh
native allocations. Recreating old logical content after rollback must also
create fresh native identities; importing an old raw pointer from an arbitrary
historical guard violates P's no-resurrection premise.

Q's suggested `(hash, stable Box address)` order is compatible as an ephemeral
cell certificate under the present region guard. It orders simultaneously
live nonzero-sized Record allocations without requiring K:Ord. It grants no
lifetime, historical incarnation, or persistence authority. On recovery,
fresh addresses may induce a different physical order, and ordinary cell
insertion must rebuild the continuation certificate from logical contents.
The same caution applies if such a cell becomes a private immutable-view
builder: old published layouts cannot be mutated by moving their descriptors.

The next integration target is therefore precise: immutable descriptor
deadlines over native origin owners, with admitted FnOnce publication and
explicit ownership drain. It remains an experiment to build and measure,
rather than a reason to add P's hazard machinery on top of the current guarded
cell without removing an equivalent paid obligation.

## 11. Later fixed P update: owned-return tickets and exact death candidates

The newer published P source is
`952fc56362fba0abbf2261f271c47c6ad1fcaac6`. This section reads its actual
`research/native-lifetime/prototype/src/lib.rs` and the fixed
`OWNERSHIP_RETURN.md`, `RELEASE_NARROWING.md`, `EDGE_SUPPORT.md`, and
`EDGE_REVIEW.md`. It supersedes the *current-capability* limitation in §10
without changing what its earlier C1 source implemented. This review ran no
P builds or measurements and does not independently certify P's timing rows.

### Actual ownership return is now implemented, with a delayed contract

P now supplies `SnapshotGuard::remove_owned` and
`Collector::try_recover`. A successful removal CAS omits the exact physical
Entry, then narrows the same protected Root slot to a non-Clone removal
ticket. The ticket carries an Entry borrow and a linear request for its
unique owner; it is not another owner.

Recovery first performs normal collection while counting the ticket as live.
It then finds the unique raw owner and performs another SC scan, excluding
only the consumed ticket's slot. A continuing old Root containing the target
or a matching Entry guard blocks extraction. If the old borrow has narrowed
to an unrelated Entry, that permission need not block this target. On success,
the collector removes ownership from its inventory, clears the ticket, and
only then forms a unique Box and moves out `(K,V)`. Nested native allocations
remain the originals; the outer returned K/V may move normally.

This closes the earlier missing *ability* to recover owned values. It does
not provide bounded waiting or the current Store's exact public removal
contract automatically. P's removal is physical and can return an expired
Entry. Its `Missing` result means missing in the consumed snapshot, without
an absence-validation CAS. A pending ticket is an explicit result; an
unrelated destructor panic during preliminary collection may unwind it after
logical removal. Adapting these outcomes to the guarded engine's live-only
owned return remains an explicit operation design.

The fundamental obstruction is unchanged: unrestricted owned V cannot be
returned while an older admitted `&V` may still be used. P now implements a
mechanism that pays for that permission drain instead of omitting the API.

### Mixed ordering has a separate admission proof

The optional `release-narrowing` feature changes only same-slot projection
and final clear to Release. Initial Root announcements, root validation/CAS,
collector scans and slot handoff remain SC. The fixed proof uses the SC
announcement as a floor in that slot's modification order. A later SC scan
cannot read a pre-admission modification; a later Release exit observed by
the scan orders the previous ordinary accesses before reclamation.

The normative constraints were checked against frozen C++20 N4861
[`atomics.order`](https://timsong-cpp.github.io/cppwp/n4861/atomics.order)
and [`intro.races`](https://timsong-cpp.github.io/cppwp/n4861/intro.races).
They distinguish same-object SC coherence from the stronger, invalid
assumption that mixed-order SC order respects every ordinary happens-before
edge. This supports the stated floor/exit reasoning; it is not a complete
Rust provenance or weak-memory verification of P. Release-only initial
admission, relaxed exits and Acquire-only collector scans are not authorized
by this proof. Neither Local Seal nor the older Release-prefix result is
being used as a substitute.

### Death evidence changes which incidence questions are asked

The `edge-support` feature stores the exact removed native support

\[
D_i=S_{i-1}\setminus S_i
\]

on the successful publication edge. It excludes superseded private births;
failed proposals publish no death. Expected-predecessor-only inheritance and
fresh births imply that an identity in D_i is absent from every successor.

The collector consumes a death vector only with its still-owning predecessor
edge. The cut root's vector is delivered only when its `previous.swap(null)`
returns non-null. A newly detached ancestor's vector is delivered only while
its predecessor link remains non-null. A prior-cut null boundary is not a new
event, even if its immutable vector bytes remain allocated. Retained old
views are never retraversed as owning chains.

Consequently every pending death is already known absent from the cut root
and all successors. The collector need not enumerate current support to prove
that absence, and need not classify every live owner on every pass. It checks
only death candidates against Entry permissions and known old Root supports.
Unknown valid roots are successors and exclude these candidates; unknown
unvalidated addresses are never dereferenced.

The replacement costs are explicit: an address-to-raw-Owner index, a pending
death vector, writer-produced death descriptors, slot scans and historical
membership searches. Owner arrival and death arrival are separate streams.
A missing owner does not erase its death; a blocked death remains pending.
Before either destruction or successful owned return, both records leave
their inventories. Otherwise a stale death could select a new allocation
after address reuse. The source implements this paired removal in both paths.

Historical lookup uses the cached full hash to find a range and the exact
native pointer to establish membership. The cached hash for one inherited
identity must remain unchanged across those views. Hash reseeding or a
different historical routing projection needs a translation or a different
exact membership search; a current fingerprint is insufficient evidence.

This is a stricter candidate-domain certificate. Arbitrary old birth owners
do not have the permanent-absence premise. The result therefore does not
justify dropping current-support marking for an arbitrary owner inventory,
replacing borrower admission with TTL, or installing P's collector on top of
the existing guarded engine without removing an equivalent paid duty.

### Conditional sharing with lifecycle effects

There is a precise potential common input with the lifecycle log. Let a
physical resident association be `R(k)=(origin, deadline)`, including physically
resident expired entries. For an admitted logical mutation delta, define

\[
E^-(R,\delta)=\{(k,o):R(k).\mathrm{origin}=o\ \land\
                    R'(k).\mathrm{origin}\ne o\}.
\]

Suppose each such origin has exactly one immutable native payload owner, its
process-local allocation map alpha is injective over live origins, and a
replacement uses a fresh origin. Then the mutation's native death set is
exactly `alpha(E^-)`. This follows pointwise: an old origin remains supported
precisely when its resident association survives; all new native origins are
fresh births. Aliases or shared multi-key payload ownership need a full
support-set difference instead.

An admitted effect record can therefore identify an old `(key, origin)` once
and feed both the runtime death descriptor and the logical durable effect.
For the existing sequential complete-prefix journal, the predecessor origin
of a Delete/Put can already be derived from the accepted prefix. Explicitly
adding that old origin to every frame is not automatically useful; the
shared record can be an in-memory staging fact, with each consumer storing
only what its own proof needs. This is an unimplemented sharing opportunity,
not a claim that the present WAL already replaces a candidate collector.

The cases do not have a one-to-one correspondence:

| Change | Native-origin death | Durable logical requirement |
|---|---|---|
| Replace a resident origin | Old origin dies; new origin is fresh | Persist the new payload and deadline/identity |
| Delete a resident origin | Exact old origin dies | Persist logical deletion in the accepted order |
| Delete an absent key | No native death | May be an accepted logical no-op/delete record |
| Metadata-only Renew | No death if the payload origin is inherited | Persist origin-bound deadline change |
| Reclaim a physically expired resident | Physical origin dies | Its already durable deadline can establish restart absence |
| Rehash or move surviving descriptors | No native-origin death | Rebuild physical metadata; no logical value change |

The old origin for an expired resident is a physical-state fact. A callback
that observes only live entries has already filtered it out and is not by
itself a sufficient source of runtime death evidence. The current guarded
engine obtains the actual removed Box directly and has no pending native
death index to maintain.

Shared effect meaning also does not merge the completion events. A logical
WAL decision must be durable before acknowledgement; a runtime death becomes
eligible only after the successful publication that removed its support.
Borrow permissions must then drain before destruction or extraction. Native
addresses never enter the durable record, and replay does not redeliver old
runtime death vectors into a new allocation domain.

### FnOnce deltas can have a restricted rebase path

There is a conditional way to avoid rerunning a prepared closure when only
disjoint writers win the shared root CAS. It requires all of the following:

1. The operation declares its complete logical read/write key footprint F
   and acquires its reservations before selecting the callback's snapshot.
   Every competing mutation of F, including expiry removal and renewal,
   obeys those reservations.
2. Every predicate and returned value used from that snapshot remains valid
   until publication. Native identity stability alone is insufficient; TTL
   can change visibility without a competing writer.
3. A losing attempt retains the already staged native inputs. It acquires a
   newly protected current root, applies only the prepared delta on F to that
   current root, and preserves all current entries outside F. Reusing the
   entire old proposed directory would lose disjoint committed changes.
4. Inherited pointers in each new proposal come only from that proposal's
   current expected root. Private births remain privately and uniquely owned
   across failures and transfer exactly once on success. Each failed proposal
   discards only its private layout, not the staged FnOnce payloads.
5. The successful CAS is the common visibility event. The operation still
   pays for fresh-root acquisition, metadata construction, conflicts and
   lifetime bookkeeping. No starvation bound follows.

For non-expiring protected inputs, these premises give a short proof: the
restricted state on F is unchanged across competing disjoint commits, so
the same staged delta and return value remain applicable; applying it to the
fresh current root preserves both that action and all intervening disjoint
actions. The closure is evaluated once. Current P `commit` drops private
inputs on Conflict, so this ownership-preserving retry path is **not** the
implemented P API. Durability additionally needs a proven decision/order and
post-decision completion path; this volatile lemma does not supply it.

### Counterexample: writer reservations alone do not preserve TTL predicates

Let k expire at time 10. A renewal operation reserves k and invokes its
FnOnce callback at time 5, observing the live origin and staging renewal to
time 20. Pause it before root publication. An immutable read that ignores
the writer reservation starts and finishes at time 11 and returns absence.
The renewal publishes at time 12 and reports that the live renewal succeeded.

There is no linearization point matching the guarded engine's live-renewal
contract. If renewal is ordered before that completed absent read, the read
should see the extension. If renewal is ordered after it, the old deadline
has already expired and renewal must fail. No competing writer or CAS failure
is needed for this counterexample. A general state-dependent FnOnce callback
can have the same problem when its result depends on the old entry's liveness.

Possible premises include time-independent observations, a read-admission or
helping protocol that hides the pending interval, or a deliberately different
snapshot/conflict contract. Simply replaying the delta after another root CAS
does not establish any of them. The current guarded engine blocks that read
through the affected region guard; P's existing conditional snapshot API does
not claim the proposed unconditional Renew contract. Thus the example limits
the integration proposal rather than reporting a defect in either source.

## 12. Later P C3 measurements and the next ownership question

The later published fixed-count data checkpoint is
`666b5077a90808df71d96b3d487ede3555fbac27`; the concurrent data checkpoint is
`5216c659a09fe9cc7c2a4bfaef2274644466763d`. Both bind the same implementation
source `952fc56362fba0abbf2261f271c47c6ad1fcaac6` reviewed in Section 11.
This addendum read the fixed `RESUME.md`, `EXPERIMENTS.md` and
`sources/C3_MEASUREMENT_REVIEW.md`; it did not rebuild P, run its experiments
or independently recompute its new numerical results.

The checkpoints report 72 fixed-count processes / 72 raw rows / 24 summaries,
then 144 concurrent processes / 432 raw rows / 144 summaries. Source/binary
bindings, workload gates and checksums were reported to pass. At the later
fixed checkpoint the independent **result** audit is still finishing.
`C3_MEASUREMENT_REVIEW.md` is an independent premeasurement source review,
not that missing completed numerical audit. Those two kinds of review must
not be merged into a claim of independently accepted final performance.

The fixed-count path performs real 4KiB native allocations, exact current and
old identity checks, regular collections and per-allocation destruction
verification. It distinguishes rotating sparse replacements from full
multi-key replacements and held Root from held Entry permissions. The
concurrent path instead has all writers update key zero; its genuine conflicts
are not evidence of disjoint-key scalability. It uses separate throughput
and sampled-latency processes and reports completed writes through final
drain, validation and Domain destruction, in addition to writer-window rates.

The published conclusions explicitly preserve the important counter-results:
constant-hash 16,384-key old-Root membership is slower, and edge support does
not uniformly improve four-writer contention or final drain. Logical
elimination of whole-current marking does not establish lower total collection
cost. Historical membership work, owner-index/death metadata, allocation,
directory copying, root contention and actual destruction remain paid. The
marker and historical-query counters count different logical events; neither
is measured instructions, cache misses or memory traffic.

The next proposed P representation partitions unique ownership among current
membership, unconsumed death edges, pending deaths and a destruction batch,
with the aim of removing persistent birth-owner indexing. At `5216c659` this
is explicitly a separate theory under review; the proposed completed
`OWNERSHIP_PARTITION.md` is not present in that fixed tree. No implementation
or result from it is inherited into this integrated engine.

One new adversarial schedule is already material to that proposal. A publisher
wins the root CAS and then pauses. A later publisher can remove the fresh
Entry and another collector can reclaim both that Entry and the original
proposed View before the first publisher resumes. Success cleanup must
therefore neither dereference that View nor inspect its fresh Entries. Private
owning staging must be disarmed before publication, with failure recovery
still proved, and the resumed success path may touch only publisher-local
metadata. Merely delaying disarm until after a successful CAS leaves a
double-ownership/use-after-free obligation unresolved. This is a constraint
on the proposed ownership transfer, not a defect asserted in the reviewed
C3 index-based implementation.

The guarded arena direction is a separate consequence of the complete-engine
contract: see `audit/native-address-contract.md`. Its writers exclude all
callback borrowers before relocating an outer native value; it does not
inherit the concurrent immutable-root proposal's reclamation obligations or
its performance conclusions.
