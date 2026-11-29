# Native ownership, acquisition and finite reuse

This is a compatibility boundary for the fourth-round scalar experiments. It
inherits the parent's `LIFETIME_INFORMATION.md` and its silent-reader argument.
It does not propose a new general-purpose reclamation algorithm.

## 1. Publication and lifetime are distinct obligations

A local seal can make an exact scalar handle observable at a linearization
point. It cannot, by itself, keep the referenced allocation alive. A reader
that decodes an address, dereferences it and validates afterward can already
have accessed freed storage before detecting its stale sample. Validation
cannot undo undefined behavior. Likewise, loading a naked pointer, allowing
removal/free, and then attempting to increment an Arc count has an acquisition
gap. The protection must precede unsafe access to the referent or its count.

This follows the distinction between removal and reclamation documented by
[Linux RCU](https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html), and the
pin-before-pointer-access rule in
[Crossbeam epoch](https://docs.rs/crossbeam-epoch/latest/crossbeam_epoch/).
The Rust [atomic memory model](https://doc.rust-lang.org/std/sync/atomic/) also
forbids treating concurrent non-atomic payload access as harmless speculation
that a later version check repairs.

## 2. A minimal paid bridge

`prototype/src/native.rs` has one writer and cloneable readers. It stores native
objects behind `Arc<T>` and holds two fixed banks of optional registry roots.
The existing SC fixed-group Local Seal contains exact `u16` slot identities.

Reader transition:

1. Acquire the registry read lock.
2. Decode the complete group of scalar handles.
3. Clone each identified Arc while the lock prevents slot removal/reuse.
4. Release the registry lock and return the owned Arc array.

The returned guards can retain `&T` references while new publications proceed.
No payload clone is required: constructor/update values are moved into their
allocations, and reads duplicate ownership of those allocations.

Writer transition:

1. Run the user preparation closure and allocate the new Arcs.
2. Acquire the registry write lock and verify that the inactive bank is empty.
3. Prepare the scalar group repair, rejecting generation exhaustion before any
   registry mutation.
4. Install the new roots; finish the prepared scalar publication.
5. Take old registry roots out without destroying T, update the active-bank
   state, release the lock, then drop the removed roots.

The reader lock spans acquisition and the writer lock spans registry/seal
changes. Therefore every returned handle maps to a live root from one group
state. Slot identities can alternate between banks without confusing an old
returned guard: it owns the old allocation directly, not a mutable registry
lookup. Payload addresses remain stable for the lifetime of their Arcs.

**The registry lock already provides group atomicity.** The Local Seal is
redundant in this bridge. Its purpose is to exhibit compatible ownership and
an honest cost baseline, not to show a new native concurrency advantage.
A direct `RwLock<[Arc<T>; K]>` is expected to remove that redundant work and
must accompany any eventual timing of this bridge.

Each read pays one read-lock acquisition/release and K Arc clones; each write
pays K allocations, one write-lock critical section, registry changes, scalar
publication and K root removals. Guard drops and object destruction are extra
work. These costs cannot be omitted from a claim about native values.

## 3. Pauses, pressure and retention

A reader paused **inside** the registry read-lock region can delay the writer.
The bridge does not promise lock-free acquisition or publication under that
pause. A reader paused **after** the owned Arc array is returned does not hold
the registry lock and therefore does not block subsequent publications.

Let K be group width and r the number of retained returned arrays. Outside a
publication, the registry has K roots and the arrays retain at most rK additional
distinct objects. During a writer's preparation/installation/removal, at most
another K objects arise from one next version; the old roots overlap objects
already counted as the preceding current version. Thus a conservative count
for this one-writer/full-group-replacement API is `(r+2)K` live native objects
during publication, and `(r+1)K` when idle. Multiply by actual payload sizes and
add all Arc/array/registry/allocator overhead; this is not a byte bound when T
can own arbitrarily large data. Pending user preparation can itself allocate
additional memory and is outside that bound.

If the application retains an unbounded number of arrays, r is unbounded.
No finite-generation trick can reclaim an object to which one of those arrays
still provides a valid reference. The API chooses explicit paid ownership
instead of silently invalidating a borrow.

Tests keep one old version through many two-bank reuses, verify unchanged native
and nested payload addresses, count final drops, and pause a real reader after
acquisition while the writer publishes hundreds of versions. This is finite
evidence for the bridge, not a proof of low memory use under every application.
The focused command `cargo +1.100.0 test --lib native::tests` passed all four
native tests on the implementation written in this round. The eventual
checkpoint/result manifest must bind that receipt to its exact source hash.

## 4. Panic policy and exactly-once preparation

The preparation closure executes once before any shared mutation. Its panic
leaves the previous group visible and consumes no generation. The fixed group
repair itself has no user callback/allocation during installation; once that
repair is started, the scalar type finishes publication on drop.

Native destructors are user code and may panic. Removed roots are dropped only
after the new group has committed, after the writer records its new bank, and
after releasing the registry lock. A destructor panic at this point is a
postcommit failure; it does not imply that the replacement was rolled back.
The test verifies the new group remains readable and another replacement can
proceed without a poisoned registry lock. An API requiring no panic after an
acknowledged commit would need a separately specified destruction/error policy.

## 5. A sufficient finite-generation reset rule

For the *scalar* no-wrap protocol, a reset can be safe when it has exclusive
access to the representation and all pre-reset read attempts are finished or
cancelled with no possibility of validating afterward. At that quiescent
boundary, decode the completed state, rebuild base-only cells with generation
zero, and restart generation allocation. No old collected tuple may survive
and later compare equal to a reused tuple.

This is a sufficient reset construction, not a new cheap detection mechanism.
It needs paid admission/quiescence information. A writer cannot infer this
boundary from silent, possibly paused readers. For the bridge above, all
scalar read attempts occur while holding the registry read lock; exclusive
registry ownership can provide such a boundary **if** reset is added only
inside that protected regime and every reader is forced to use the current
representation. The present bridge does not implement reset; its underlying
generation budget is still finite and exhaustion is returned before mutation.

An already returned Arc can remain alive across a scalar reset because its
referent lifetime is governed by Arc ownership, not by the scalar generation.
This does not authorize recycling raw addresses held by an unprotected reader.
Dynamic replacement of the encoding also requires preventing a reader from
resuming on an old layout; a locked registry is one paid way to do so, not a
lock-free solution.

## 6. What remains open

The research problem is to reduce the paid acquisition protocol without losing
its ordering and retention proof. Candidate measurements must separate short
loads, held native guards, request preparation, object allocation/destruction,
paused acquisition and steady retained memory. ArcSwap's current source
[`c88f8bf`](https://github.com/vorner/arc-swap/blob/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55/src/lib.rs)
is a strong reference point for native immutable snapshot publication; scalar
Local Seal numbers alone are not an equivalent comparison.
