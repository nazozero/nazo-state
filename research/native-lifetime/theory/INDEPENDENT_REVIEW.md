# Independent native-prototype correctness review

Scope: `prototype/src/lib.rs`, SHA-256
`7eee42e48f1d26742518802bbda8a736a873dde2e5ac77812fb7f125a4ea3372`.
Reviewed independently of the implementation and mathematical-model authors.
Rust 1.100.0 / Edition 2024. This is a source/argument review with two added
executable adversarial tests, not a machine-checked Rust or weak-memory proof.

**Verdict:** no confirmed memory-safety or linearization blocker found for the
declared immutable-entry, SC-atomic, bounded-participant, one-collector API.
The argument depends on the no-resurrection and single-collector invariants
below. It does not establish a general-purpose reclamation scheme, lock-free
allocation/collection, a Q-region implementation, or synchronous durability.

## 1. Acquisition, projection, and slot ownership

`Participant::snapshot` uses a standard hazard-pointer acquisition shape:
sample the root, publish that address in the participant's slot, confirm the
root, and only then dereference. All these operations are SC. It retains the
**confirming** pointer's provenance, which matters when a sampled allocation
was freed and the address reused before successful confirmation.

A participant owns exactly one slot. The registration CAS excludes a second
participant with that index, while the `&mut Participant` borrow prevents safe
code from producing overlapping guards in the same slot. A guard cannot
outlive its Domain. Leaking a guard is not by itself unsafe: it either retains
a conservative certificate, or leaves no usable borrowed reference when the
participant is subsequently reused. The returned references are tied to the
guard's borrow; moving/dropping the guard while such a reference is later used
is rejected by Rust's ordinary borrowing rules.

Projection locates the object while full-Root protection is active, then
overwrites the **same atomic slot** with the tagged Entry address. There is no
intermediate null and no transfer between independently scanned slots. A
collector observing the old Root protects its entire support; observing the
new Entry protects the projected object. The Entry support is a subset of the
Root support, and after the store the function and returned ValueGuard do not
access the former View. This is the required monotone handover. A version
using two independent slots would need a different proof.

Entry has explicit eight-byte alignment. View's fields provide at least
two-byte alignment on the measured x86-64 target; the root/entry tag uses only
the low bit. Pointer tagging uses `map_addr` and collectors treat untrusted
announcements as addresses, not as authority to dereference an allocation.
An additional target with different alignment rules needs this condition
rechecked. No bounded generation counter appears in the protocol.

## 2. Publication, predecessor cuts, and unknown roots

Each proposal copies descriptor metadata, inherits entries only from its
protected expected root, and supplies freshly owned allocations for new
entries. The only successful publication is a root CAS from that expected
root. Therefore a stale writer cannot reintroduce an earlier root or attach
an entry that disappeared between its preparation and the current state: its
CAS fails. Concurrent requests may prepare in parallel, but successful root
modifications remain ordered and disjoint updates can still conflict there.

The proposal's `previous` points to the expected root before publication. The
successful CAS thus transfers the predecessor chain at the same event as
publication. Failure destroys only private births and proposal metadata; the
previous pointer is not recursively destroyed. A paused winning writer is
not responsible for a later retirement enqueue.

One Collector owns the reserved final slot. It protects root r and atomically
cuts `r.previous`, transferring that chain to its private garbage inventory.
Concurrent writers never traverse or modify previous links and therefore do
not race on this ownership bookkeeping. Future cuts cannot rediscover the
detached chain, because the cut link is null; detached View destructors never
traverse their previous fields. This excludes duplicate View ownership.

After a cut, known retained ancestors are in `garbage.views`. Any other
successfully validated root is r or a later descendant. For every old object
eligible for this cut, a later descendant can retain it only by inheritance
from r: fresh births cannot recreate that exact live allocation. Thus the
collector may conservatively mark all of r's support, inspect only roots it
actually owns, and avoid dereferencing an unknown root announcement.

This condition is stronger than merely using immutable roots. Exposing an API
that can insert an old raw entry identity from an arbitrary historical guard
would invalidate it. Internal payload references are opaque user data; the
algorithm neither traces nor transfers external ownership graphs stored in V.

## 3. Why a one-pass slot scan is sufficient here

Consider an old candidate object e and one participant at its slot load:

- Root at a known ancestor: its immutable directory adds every reachable e.
- Entry: its exact address adds e directly.
- Root at r or an unknown descendant: the already marked support of r covers
  every old candidate e the reader can inherit.
- Idle or unvalidated announcement: a subsequent successful acquisition uses
  r or a descendant, or an address-reused fresh root. It cannot obtain an
  unprotected detached identity from an older version.

An already admitted Root-to-Entry transition is safe whichever value the scan
observes. Clearing a certificate means its borrow ended. A subsequent guard
cannot acquire the earlier detached identity. SC ordering supplies the usual
hazard acquisition-versus-scan exclusion. A stale, never-confirmed address may
cause conservative retention; it cannot authorize a collector dereference.

This is an argument for this exact transition grammar, not a general claim
that scanning several arbitrary changing roots gives an atomic snapshot.

## 4. Native aliasing and destruction

Owner stores a NonNull pointer as the unique destruction responsibility. It
does not reconstruct a Box each time ownership bookkeeping moves. This avoids
creating an exclusive Box access path while a live guard holds shared `&T`.
Views likewise remain raw-owned while a full-Root certificate may still refer
to them. A View is reconstructed as Box only after its Root protection is
absent and it can no longer be acquired. Entry guards do not revisit that View.

Objects from a freed birth View move into the collector's owner inventory if
another guard or the current cut root still needs them. This handles the
shared-survivor counterexample; object lifetime is not simply the birth
View's lifetime. Each Owner remains in exactly one birth vector, garbage
object vector, or local private staging/destruction vector.

`Domain`'s unsafe Send/Sync bounds require both K and V to be Send + Sync.
Published metadata and entries are immutable except the atomic predecessor.
The UnsafeCell garbage is accessed through the exclusive Collector capability
or exclusive Domain destruction. Guards themselves are currently !Send/!Sync
because they contain NonNull; retained borrows work within their owning
participant/thread. This is an API limitation, not cross-thread guard support.

## 5. Panic boundaries and independently executed tests

All user Hash/Eq calls, allocation, sorting, and removal of superseded private
births happen before CAS. If one of those user operations panics, the proposal
has not been published, private owners unwind, and the expected guard clears
its slot. After a successful CAS, no user callback runs before the guard is
released. A failed proposal can run native destructors while unwinding; that
does not turn it into a successful publication.

Collector installs its retained Views and Owners back in the Domain and drops
its guard before invoking any discarded native destructors. Therefore a
single destructor panic is postcommit and does not leave dangling ownership
in the garbage inventory. Allocation failure handling is not a recoverable
progress guarantee; ordinary global-allocator OOM behavior remains in force.

Independent tests in `prototype/tests/review.rs` add two non-mirroring cases:

1. A user Hash panic occurs after an earlier fresh native allocation in the
   same transaction. All keys intentionally hash alike. Private objects are
   destroyed exactly once, publication remains unchanged, a retained projected
   Entry stays at its original nested allocation address, and a later
   replacement/collection succeeds.
2. A superseded private value's destructor panics during transaction staging.
   The current root remains unchanged, both private values are destroyed
   exactly once, a preexisting full-Root guard retains its original query
   rights across a later removal, and collection completes after that guard
   ends.

The payload is deliberately neither Clone nor Copy and owns a 257-byte boxed
slice; these are native-ownership tests, not scalar handle tests.

Executed commands:

```sh
PATH=/home/agent/.cargo/bin:$PATH cargo +1.100.0 test \
  --manifest-path research/native-lifetime/prototype/Cargo.toml --test review
PATH=/home/agent/.cargo/bin:$PATH cargo +1.100.0 clippy \
  --manifest-path research/native-lifetime/prototype/Cargo.toml \
  --test review -- -D warnings
```

Both tests passed and focused strict Clippy passed. The test file was formatted
using rustfmt 1.100.0 / Edition 2024. No timing campaign ran during this review.

### Explicit remaining panic limitation

If an arbitrary native destructor panics during **Domain::drop**, the raw
predecessor traversal can unwind before visiting its remaining nodes; their
owners then leak. The same issue can affect unvisited detached raw Views.
This is not a use-after-free or double-free finding, but it means the current
prototype does not guarantee complete final destruction after a Domain-drop
panic. Exact final drop counts are established only on normally completed
Domain destruction. Multiple destructor panics during unwinding can abort,
as with ordinary Rust collection destruction. The report must retain this
qualification rather than claiming arbitrary-panic cleanup.

## 6. Scope that must remain visible in results

- Metadata directories are copied on each proposal; lookup uses sorted hashes
  plus complete key equality. Q's implicit certificate layout is not present.
- Native values are borrowed immutably; interior-mutability effects inside V
  retain their own synchronization/semantic contract.
- `get_at` applies the caller-supplied TTL time. `get` and `iter` deliberately
  include physically present expired entries. There is no active expiry.
- Removal returns a commit result, not owned T. General ownership extraction
  after pending borrows and arbitrary object-graph reclamation remain open.
- The collector scans configured participant slots and uses allocated HashSets.
  Whole roots can retain broad support; projected guards can retain one object.
- There is one root CAS contention point. Mutex-free publication is not proof
  that all conflicting writers avoid serialization or that all operations are
  lock-free under the allocator, collector, or scheduler.
- No journal is integrated. The synchronized-losing-intent counterexample in
  `COMPATIBILITY.md` remains applicable to a future multiwriter durable wrapper.

Changing memory order, adding resurrection, making directory fields mutable,
moving protection between slots, adding ownership extraction, or integrating
durability requires renewed proof and review. None is authorized by these
SC-source results alone.
