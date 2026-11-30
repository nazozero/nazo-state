# State and durability contract

This document defines the behavior that implementations and benchmarks must preserve.
Performance results are valid only for the contract they actually exercise.

## Scope

A store holds native Rust keys and values. The application chooses its value type;
no command parser, byte serialization, executor, service framework, or network is
required for memory operations. Persisting a native type requires an encoding.
The engine does not implement a Redis-compatible service or distributed consensus.

## Visibility and ownership

* A single-key operation is linearizable. Conditional insertion, update, and removal
  are indivisible with respect to all other operations on that key.
* Borrowed reads execute a closure while the value remains protected. References
  cannot escape the closure. Reading a large value does not copy its payload.
* Update callbacks see an immutable reference and produce a replacement, deletion,
  or no-op. They run once. A callback panic applies none of its staged changes.
  Changes through interior mutability, external aliases, or callback side effects
  are outside this guarantee. For isolation and durability, all logical changes
  to stored state must go through the store's mutation methods.
* Transactions declare their complete key set. All their reads and writes are
  isolated from both other transactions and ordinary operations on those keys.
  All changes publish together. Duplicate declared keys are rejected.
* `read_many` declares a read-only key set and borrows one atomic observation.
  Its callback runs once under the complete shared lock set. Duplicate queries
  are allowed and preserve input order. Queries may borrow the stored key type;
  neither keys nor values need to be cloned. Interior mutations remain outside
  the isolation guarantee. Lock acquisition still waits for conflicting writers.
* A callback must not re-enter the same store. A callback that blocks keeps its
  keys protected for that duration. Destructors and Hash/Eq implementations must
  obey Rust's normal collection contracts and must not panic or re-enter.
* A read callback may return an owned result or inspect part of a value. It does
  not acquire an application-visible lease that outlives the call.
* An occupied-key `insert_if_absent` destroys its unused candidate after the
  shard lock is released. The call still waits for that destruction before
  returning `false` or `Ok(false)`; it does not enqueue deferred reclamation.

## Expiration

* A deadline is exclusive: an entry is absent at or after its deadline.
* Expired entries are absent to reads, conditional inserts, updates, removals,
  and transactions even before their storage is reclaimed.
* Expiration is observed after acquiring the relevant protection. A waiting
  operation cannot revive an entry using a timestamp taken before it waited.
* Memory deadlines use a monotonic clock. A non-expiring read need not read a clock.
* Cleanup is explicit and can be scheduled by any host. Logical expiration does
  not depend on a background thread or on cleanup running on time.
* Cleanup and renewal must serialize. Cleanup may not delete a renewed value.
* Transactions use one expiration instant after acquiring their complete key set.
  `read_many` follows the same common-instant rule.
* A sweep observes shard positions independently. An insertion or deadline change
  overlapping that shard's observation may be reclaimed by a later sweep. This
  does not delay logical expiration, which ordinary operations check exactly.

## Persistence

* Memory mode does not promise survival across process termination.
* Synchronous persistent mode acknowledges a mutation only after its entire
  transaction has been written and synced. Publication to concurrent readers
  follows the successful sync while affected keys remain protected.
* An interrupted transaction may be present or absent after recovery. It must
  never recover a subset of its writes. Every acknowledged transaction survives
  under the operating system and device's documented sync guarantees.
* A complete record with an invalid checksum is corruption and is rejected.
  Only an incomplete final record may be discarded as an interrupted append.
* An I/O failure makes the writer unusable until it is reopened. An error does
  not mean that the transaction is guaranteed absent from the durable file.
* Durable `read_many` checks journal health before and after its observation,
  like a transaction returning all `Keep` changes. It does not write or sync a
  new record. A concurrent failure after the first check can allow the callback
  to execute and cause the final check to return an error; checks do not reserve
  future journal health.
* One live writer owns a directory. Recovery, checkpointing, and normal writes
  must share that ownership.
* Recovered TTLs use recorded absolute UTC deadlines. Correct downtime accounting
  requires a trustworthy wall clock; running memory deadlines remain monotonic.
* Checkpoint replacement must sync the new file and directory before later
  mutations can be acknowledged against the replacement.

## Benchmark equivalence

Report memory and synchronous durability separately. A no-sync or once-per-second
sync configuration is not a substitute for synchronous acknowledgment. Compare
borrowed reads with Kevy's borrowed API as well as owned reads when useful. A bare
concurrent map is an algorithm experiment, not an equivalent state engine. Report
Valkey's process boundary and include its server resources. Never describe removal
of sockets or parsing as evidence of a new hash-table algorithm.

Saturation tests measure closed-loop service latency; an independently paced
test is required for fixed-arrival latency. Label sampled percentiles and record
their sample counts. Repetitions, source versions, seeds, payloads, key space,
thread counts, maintenance, and CPU affinity belong with the raw results.
