# Reference concurrency source study

Scope: independently inspect the pinned dependency source for `papaya 0.2.5`,
`seize 0.5.1`, `scc 3.9.3`, and `parking_lot 0.13.0`; trace scc's actual
synchronization through `saa 5.6.5` and `sdd 4.10.3`. No benchmark was run, no
production source was edited, and no peer candidate implementation was read.
The findings below are source observations, not performance measurements.

## 1. Provenance

The inspected crates were the unpacked registry packages in the available Cargo
cache. Their package manifests and embedded VCS metadata identify these revisions:

| Package | Package VCS revision | Official source project |
|---|---|---|
| papaya 0.2.5 | `92b44993fa149e68f57cb7b143cd0fb908b6e466` | [ibraheemdev/papaya](https://github.com/ibraheemdev/papaya) |
| seize 0.5.1 | `4e746342f6b8a383234b491d3cf4cae697fdad28` | [ibraheemdev/seize](https://github.com/ibraheemdev/seize) |
| scc 3.9.3 | `0225d01d5c809f28da3f7efa80b7bbee85e5fa5d` | [scalable-concurrent-containers](https://codeberg.org/wvwwvwwv/scalable-concurrent-containers/) |
| saa 5.6.5 | `18958609724ad627484e5fc17a98e51b6e758a6f` | [synchronous-and-asynchronous](https://codeberg.org/wvwwvwwv/synchronous-and-asynchronous) |
| sdd 4.10.3 | `8d7d3eadc07d23ebaaaf849e460d2fa718e92480` | [scalable-delayed-dealloc](https://codeberg.org/wvwwvwwv/scalable-delayed-dealloc) |
| parking_lot 0.13.0 | `1a5c3dd5c328b574234082e3ae4d8de078090d87` | [Amanieu/parking_lot](https://github.com/Amanieu/parking_lot) |

scc's manifest specifies `saa = "5.6"` and `sdd = "4.10"`; the patch versions
above are the exact local source versions inspected, rather than a claim that
all resolutions of scc 3.9.3 use these patch versions. Papaya declares seize 0.5
with defaults disabled, then enables `seize/fast-barrier` through its own default
`fast-barrier` feature. Feature selection must be recorded in any experiment.

Public documentation was separately consulted to corroborate API guarantees.
Pinned scc, sdd, seize and parking_lot crate pages were accessible. Some pinned
papaya and saa URLs were not returned by the web retrieval service; papaya's
public current documentation identified version 0.2.5 and corroborated its guard,
removal and retry contracts. Exact low-level claims here come from the inspected
versioned local source, not an assumption about a moving `latest` URL.

## 2. Summary of the actual mechanisms

The table counts logical atomic operations visible in the inspected source.
It does not equate those counts with a fixed number of machine instructions,
cache transfers, or nanoseconds.

| Operation/configuration | Reader lifetime registration | Ordinary lookup while protected | Exit/reclamation | Removal result |
|---|---|---|---|---|
| parking_lot RwLock read | Acquire CAS increments the shared lock word | Ordinary protected payload accesses | Release fetch_sub on same lock word | Lock primitive has no map API |
| papaya get with a newly created local pin | seize outermost enter announces activity in a padded per-thread reservation | Root/entry protected pointer loads are strengthened to SeqCst; metadata loads use Acquire | Last local guard drop does Release swap on its reservation, Acquire fence, possible retired-batch processing | `Option<&V>` or borrowed key/value pair |
| papaya repeated gets under one existing pin | No new registration per get | Same lookup loads | Registration/exit work is amortized over pin lifetime; reclamation is delayed | Same borrowed result |
| scc HashMap read_sync, no existing thread guard | sdd outermost guard pins thread epoch; on x86 an SC swap, otherwise store + SC fence | Shared bucket lock via saa; protected lookup and callback | Release CAS on bucket lock; final sdd guard normally Release-stores inactive | `Option<(K,V)>` owned |
| scc HashMap read_sync with an outer sdd guard | Nested local guard count, avoiding repeated outermost epoch announcement | Still acquires/releases bucket shared lock | Nested local count decrement | Same owned result |
| scc HashIndex peek with existing guard, stable table | Existing sdd registration | Atomic metadata/pointer reads without bucket reader lock | No per-peek guard exit; old nodes/slots await epoch-safe reclamation | `bool` for successful unlink |
| scc HashIndex peek_with | Creates/drops sdd guard around callback | Same lookup; resize can add maintenance work | Outermost guard exit and possible epoch scanning | Same unlink-only result |

These cases demonstrate three separate ideas: remove reader-reader contention on
one common word; amortize participant entry/exit across operations; and replace
immediate ownership transfer with deferred reclamation. None is equivalent to
eliminating all lifetime coordination.

## 3. Papaya 0.2.5: guard-protected immutable entries

### Read path

`src/map.rs::HashMap::pin` creates a `HashMapRef` carrying the map's local guard.
`HashMap::guard` directly calls its collector's `enter`. The raw map stores its
collector in an `Arc`, but obtaining a normal local pin borrows that collector;
there is no `Arc::clone` per get in this path.

`src/raw/mod.rs::HashMap::get` loads the root through `root(guard)`, hashes the key,
then probes metadata with Acquire loads. A matching fingerprint leads to
`guard.protect(entry, Acquire)`, which is actually a SeqCst pointer load because
seize's `raw::Collector::protect` unconditionally strengthens the requested
ordering. A matching live entry returns references to its native key and value.
The reference lifetime is tied to the supplied guard. The `get` loop follows
copied entries into a successor table when required; its ordinary probing path
does not increment a reader counter or clone a per-entry shared pointer.

This makes the statement “steady lookup under an already active guard has no
reader RMW” supportable. It does **not** make `map.pin().get(...)` an operation
with no reader coordination, because entering and leaving the pin are real work.

Exact local sources: `papaya-0.2.5/src/map.rs::{HashMap::pin, HashMap::guard,
HashMap::get, HashMapRef::get}` and
`papaya-0.2.5/src/raw/mod.rs::{HashMap::guard, HashMap::root, HashMap::get}`.

### Replacement, removal, and callback contract

`HashMap::remove` returns `Option<&V>` and `remove_entry` returns
`Option<(&K,&V)>`. Neither transfers the old native value by ownership. Raw
`update_at` performs a guarded CAS, then `defer_retire` for the old entry. In
incremental resize mode, retirement may itself wait until an older table that
still contains the borrowed entry becomes unreachable.

`HashMap::compute` accepts `FnMut`, and its documentation explicitly permits
multiple calls and memoization across retries. Therefore substituting this
mechanism for a once-only, staged transaction callback changes the API contract.
A fast single-key CAS loop is not an equivalent generic multi-key transaction.

Exact local sources: `papaya-0.2.5/src/map.rs::{HashMap::compute,
HashMap::remove, HashMap::remove_entry}`;
`papaya-0.2.5/src/raw/mod.rs::{HashMap::remove_if, HashMap::update_at,
HashMap::defer_retire}`.

Public corroboration: the [papaya HashMap API](https://docs.rs/papaya/latest/papaya/struct.HashMap.html)
identifies version 0.2.5, documents guard-bound results, and shows borrowed removal
results. The [crate documentation](https://docs.rs/papaya/latest/papaya/index.html)
states that update closures may be repeated and aggregate iteration is not a
transactional snapshot. Those are API facts, not external benchmark evidence.

## 4. Seize 0.5.1: Hyaline-1 registration and batched reclamation

The source identifies the core collector as the Hyaline-1 variant and cites its
[paper](https://arxiv.org/pdf/2108.02763.pdf). This study verifies the implementation
paths, not a new proof of the paper.

### Enter and exit

`src/guard.rs::LocalGuard::enter` obtains a thread identifier and a per-collector
reservation. A thread-local non-atomic `Cell<u64>` counts nested guards. Only a
transition from zero to one calls raw `enter`; only the last drop calls raw
`leave`. Reusing a guard, or nesting guards beneath an active one, amortizes
registration rather than removing it.

`src/raw/collector.rs::Collector::enter` stores null into the thread's reservation
head (active) using `membarrier::light_store`, followed by `light_barrier`.
`Collector::leave` swaps the head to INACTIVE with Release ordering. It then
performs an Acquire fence and traverses any linked batches. `refresh` uses an SC
swap. The reservation head is a shared atomic: reclaimers can inspect and CAS it,
but other ordinary readers have different padded reservation heads.

The entry strategy is feature/OS dependent. Under Linux `fast-barrier`, successful
runtime detection selects an expedited membarrier or an mprotect-based process
barrier. Light reader announcement uses a Relaxed store plus a compiler fence;
the retire path pays the heavy barrier. If detection cannot select those methods,
the store is SeqCst and the heavy path uses an SC fence. Without fast-barrier,
the default module also uses SC ordering. None of these strategies authorizes
silently deleting a fence from a different reclamation protocol.

Thread registration itself has a cold path: `src/raw/tls/thread_id.rs::Thread::create`
locks a thread-ID manager, and the collector may allocate its first local slot.
`OwnedGuard::enter` creates a separate owned thread slot; its deferred-retirement
and flush paths use the reservation mutex. This is distinct from ordinary local
guards and should not be conflated in measurements.

### Batch retirement and stalled readers

`Collector::add` appends retired objects to a thread-local batch.
`Collector::try_retire` runs the heavy barrier, scans reservation heads, and
attempts to attach a batch node to each active reader's reservation by Release
CAS. It adjusts the batch reference count. `traverse` decrements batch counts
with Release `fetch_sub`; the last reference uses an Acquire fence and frees the
batch. A batch cannot be distributed until it has enough entries for all active
reservations. The public default batch size is 32.

A long-held guard therefore trades fewer entry/exit operations for retained
retired memory. It can also shift deallocation work onto a later guard drop.
“Reads do not mutate the map's data slots” does not imply “read scope completion
never writes shared metadata or performs reclamation.”

Exact local sources: `seize-0.5.1/src/guard.rs::{LocalGuard::enter,
LocalGuard::drop, OwnedGuard::enter, OwnedGuard::defer_retire}`;
`src/raw/collector.rs::{Collector::enter, Collector::protect, Collector::leave,
Collector::refresh, Collector::add, Collector::try_retire, Collector::traverse}`;
`src/raw/membarrier.rs::{default,linux}`; `src/raw/tls/thread_id.rs::Thread`.

Public corroboration: [seize 0.5.1 Collector](https://docs.rs/seize/0.5.1/seize/struct.Collector.html)
documents reentrant guards, the batch threshold, and delayed reclamation while a
guard stays active. [Linux membarrier documentation](https://docs.kernel.org/scheduler/membarrier.html)
describes the required cross-thread barrier effects. The cost comparison in seize's
docs is the author's characterization; this report does not reuse it as a measured
number on our hardware.

## 5. SCC 3.9.3: distinguish HashMap from HashIndex

### HashMap is bucket locked, with a separate lifetime mechanism

`HashMap::read_sync` calls `HashTable::reader_sync`. That hashes, creates an sdd
`Guard`, loads the current array with Acquire, handles any linked old array, and
acquires `bucket::Reader::lock_sync`. The reader calls `saa::Lock::share_sync` and
holds the shared bucket lock across the user's callback. Its drop calls
`release_share`. Arrays and overflow records are protected by the epoch guard,
while the bucket lock separately protects payload mutation and ownership.

`HashMap::remove_sync` returns owned `(K,V)` via an exclusive bucket writer.
`OccupiedEntry::remove_entry` likewise takes ownership. This is compatible with
returning the old native value because the bucket writer excludes existing
borrowed read callbacks. `update_sync` accepts `FnOnce(&K,&mut V)` and mutates in
place. Its panic contract is memory safety, not nazo-state's staged-change
rollback contract. SCC does not supply the baseline's declared-key atomic
transaction simply by offering a safe per-entry mutable callback.

Exact local sources: `scc-3.9.3/src/hash_map.rs::{HashMap::read_sync,
HashMap::update_sync, HashMap::remove_sync, HashMap::remove_if_sync,
OccupiedEntry::remove_entry}`;
`src/hash_table.rs::{HashTable::reader_sync, HashTable::optional_writer_sync}`;
`src/hash_table/bucket.rs::{Reader::lock_sync, Reader::drop,
Writer::lock_sync, Writer::drop}`.

### saa 5.6.5 lock atomics

The actual `share_sync` fast path proceeds through `share_sync_with` to
`try_share_internal_spin`. It Acquire-loads the state and uses an Acquire CAS
to increment its encoded shared-owner count. `release_share` tries a Release
CAS decrement, falling back to `release_loop` if needed. Thus an uncontended
read lock/unlock pair has two successful RMWs, plus loads and possible retries.

Exclusive acquisition uses an Acquire CAS. `release_lock` uses a Release CAS
when the state matches the uncontended exclusive marker; wait-queue processing
handles other states. These are source-level facts for `saa 5.6.5/src/lock.rs`,
not assumptions based on the word “lock-free” in container descriptions.

### sdd 4.10.3 epoch guard atomics

`Guard::new` calls `Collector::current` and `Collector::new_guard`. On the first
active guard in a thread it loads the global epoch Relaxed and publishes its
per-thread epoch. On ordinary x86/x86_64 builds this publication is a **SeqCst
swap**, intentionally used as a full barrier. Other architectures, Miri, and
Loom use a Relaxed state store followed by a SeqCst fence. Nested guards increment
a local reader count, avoiding another outermost publication.

The last guard normally Release-stores an inactive state. At its configured
cadence, it may instead scan collectors and reclaim retired objects. Epoch
advancement includes an SC fence and a global epoch store. Global collector-list
publication and scanning also have synchronization paths; a bare lookup's memory
lifetime is not free simply because its array pointer load is Acquire.

`sdd::AtomicRaw::load` itself is just the requested atomic load with a lifetime
tied to the guard. It does not add a new per-pointer hazard announcement. A
stalled active guard can prevent further epoch progress needed for reclamation.

Exact local sources: `sdd-4.10.3/src/guard.rs::{Guard::new,Guard::drop}`;
`src/collector.rs::{Collector::new_guard,Collector::end_guard,Collector::scan}`;
`src/atomic_raw.rs::AtomicRaw::load`.

### HashIndex: immutable entries and delayed ownership release

`HashIndex::peek(key,guard)` returns a borrowed `&V` tied to the supplied sdd
guard. `peek_with` creates a fresh guard around a callback. The stable lookup
uses atomic occupied/removed bitmaps, partial-hash words, array/link pointers,
and immutable entry data without acquiring the normal bucket reader lock.

Do not generalize this to every instruction of every `peek`: inspected
`HashTable::peek_entry` calls `incremental_rehash_sync::<true>` when a linked
old array exists. That helper may claim rehash work using CAS, acquire bucket
writers via nonblocking try-lock, migrate records, and decrement rehash metadata.
The source therefore supports a load-only **steady lookup under an existing
guard with no resize work**, not a universal absence of shared writes. This
qualification follows the code even though high-level descriptions summarize
peek operations as not modifying shared data.

`HashIndex::remove_sync` returns `bool`. `mark_removed` records the removal epoch
and tombstone metadata rather than moving the value out immediately. Cleanup
waits for the relevant epoch safety condition; retired arrays may be handed to
the container's `PrivateCollector`. The API also documents that peek references
can point to an older relocated snapshot, with caveats for interior-mutability
observations. These restrictions must be accounted for when choosing an
“equivalent” comparison.

Exact local sources: `scc-3.9.3/src/hash_index.rs::{HashIndex::peek,
HashIndex::peek_with,HashIndex::remove_sync,HashIndex::remove_if_sync,
HashTable::defer_reclaim}`;
`src/hash_table.rs::{HashTable::peek_entry,HashTable::start_incremental_rehash,
HashTable::incremental_rehash_sync,HashTable::end_incremental_rehash}`;
`src/hash_table/bucket.rs::{Bucket::mark_removed,Bucket::peek_entry,
Bucket::search_data_block,Bucket::drop_unreachable_entries}`.

Public corroboration: the [scc 3.9.3 crate page](https://docs.rs/crate/scc/3.9.3)
identifies per-bucket read/write locking for HashMap and separate read-optimized
HashIndex behavior. The [sdd 4.10.3 crate page](https://docs.rs/crate/sdd/4.10.3)
identifies its epoch-based delayed deallocation and managed/raw pointer APIs.
The exact atomics above were read from the pinned package source; public summary
phrases are not substituted for tracing those paths.

## 6. Parking_lot 0.13.0: ordinary lock ownership

`src/raw_rwlock.rs::try_lock_shared_fast` loads the lock state Relaxed, checks
writer bits and overflow, then performs an Acquire weak CAS increment.
`unlock_shared` uses a Release fetch_sub. The exclusive path likewise uses an
Acquire CAS and Release fetch_sub. Contended paths may spin, set parking state,
and sleep; counts for uncontended success cannot describe contention universally.

For completeness, `src/raw_mutex.rs::lock` uses an Acquire weak CAS.
`unlock_inner` uses a Release fetch_sub and enters the wake path if parked state
was set. It is not correct to assume a Release plain store just because a
conceptual spinlock could use one; this lock must preserve its waiter state.

Locks do not reclaim a data structure independently. Their guard lifetime gives
exclusive writers the right to mutate, move, or drop formerly borrowed data
once shared readers have left. This can avoid per-record reclamation machinery
at the cost of waiting and metadata traffic.

Public corroboration: [parking_lot 0.13.0](https://docs.rs/crate/parking_lot/0.13.0)
documents inline uncontended atomics, adaptive contention handling, and its
reader/writer policy. The two-RMW count comes from exact source paths, with no
measured latency inferred.

## 7. Implications for claims and experiment controls

1. **Specify the lifetime boundary.** Measure per-operation guard creation, guard
   reuse for a fixed batch, and long-held guard separately. Report batch length,
   reclamation delay, and retained memory. A benchmark with one pin for millions
   of reads measures a different amortization choice from one callback-scoped
   protection interval per read.
2. **Distinguish location sharing.** A per-thread reservation store/swap is visible
   to reclaimers but is not the same coherence hotspot as every reader updating
   one shard counter. Removing the hotspot can help without eliminating RMWs.
3. **Separate reclamation from owned-value transfer.** Papaya's borrowed removal
   and HashIndex's boolean removal cannot replace an immediate `Option<V>` result
   while readers still borrow that `V`. HashMap's bucket exclusion enables its
   stronger ownership result.
4. **Record architecture and features.** Seize's runtime-selected heavy barrier
   and sdd's x86-specific guard swap affect the instruction path. SeqCst loads
   are not automatically expensive fences; neither are all SC stores merely
   ordinary stores. Inspect generated code if machine cost is the claim.
5. **Account for maintenance.** A stable read microbenchmark excludes resizing,
   batch-reference decrements, epoch scans, and destructors that real churn can
   trigger. Add churn and bounded pin lifetimes before generalizing the result.
6. **Keep update semantics explicit.** Papaya allows callback retries; SCC's
   mutable callback can alter data before a panic; nazo-state stages replacements
   after a once-only immutable callback. A fair experiment can use their common
   subset, but must name that subset and cannot claim full-engine equivalence.
7. **Do not infer originality.** Guard reuse, per-thread announcements, reader
   bias, immutable CAS replacement, epoch reclamation, Hyaline-1, and bucket
   locking are established mechanisms. An original result needs a distinct
   invariant or algorithm with evidence beyond choosing a different combination.

The study establishes actual paths and contract differences. It establishes no
ranking of these implementations and no unconditional lower bound on all possible
concurrent state engines.
