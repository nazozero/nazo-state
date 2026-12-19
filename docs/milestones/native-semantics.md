# Historical native state and durability contract

This is the native-object contract used by the earlier generations of the engine and their benchmarks. The current candidate preserves single-key linearizability, atomic multi-key publication, scoped borrows, expiry and the requested durability level under a wire-record contract. Current ownership, key equality and schema behavior are specified separately. [Data and access contract](../integration/data-contract.md) · [Instance-level reliability](../operations/reliability.md)

## Scope

A store holds native Rust keys and values. The application chooses its value type;
no command parser, byte serialization, executor, service framework, or network is
required for memory operations. Persisting a native type requires an encoding.
The separate Linux service exposed a bounded RESP2 command set. See the [current service protocol](../protocol/commands.md).

## Visibility and ownership

* A single-key operation is linearizable. Conditional insertion, update, and removal
  are indivisible with respect to all other operations on that key.
* Borrowed reads execute a closure while the value remains protected. References
  cannot escape the closure. Reading a large value does not copy its payload.
* `read_many_dyn` accepts up to 64 borrowed queries. It locks the participating
  shards in ascending order, checks expiration at one protected instant when
  needed, and preserves input positions, including duplicates and misses.
  Empty input invokes the callback once. Excess length fails before the
  callback. The durable variant checks journal health before the callback and
  again after unlock. An error after the callback cannot undo its side effects.
* `replace_many_owned` and `remove_many_owned` take up to 64 submitted positions,
  counting duplicates toward the limit. The last replacement for an equal key
  wins and clears its TTL. Removal counts each distinct live key once at one
  instant under the touched locks. It also removes expired residents, which
  contribute zero. In Sync mode a nonempty batch uses one transaction frame
  with one Put or Delete per distinct key, including Deletes for missing keys.
  An empty batch checks journal health and appends no frame.
* Update callbacks see an immutable reference and produce a replacement, deletion,
  or no-op. An admitted callback runs once. Durable updates and transactions
  check journal health after acquiring all touched shard guards and immediately
  before invoking the callback. A failure already observed by this check
  suppresses the callback. An admitted callback may overlap a later failure
  on a disjoint shard. Its external effects cannot be rolled back. A callback
  panic applies none of its staged changes.
  Changes through interior mutability, external aliases, or callback side effects
  are outside this guarantee. For isolation and durability, all logical changes
  to stored state must go through the store's mutation methods.
* Transactions declare their complete key set. All their reads and writes are
  isolated from both other transactions and ordinary operations on those keys.
  All changes publish together. Duplicate declared keys are rejected.
* A callback must not re-enter the same store. A callback that blocks keeps its
  keys protected for that duration. Destructors and Hash/Eq implementations must
  obey Rust's normal collection contracts and must not panic or re-enter.
* A read callback may return an owned result or inspect part of a value. It does
  not acquire an application-visible lease that outlives the call.
* An occupied-key `insert_if_absent` destroys its unused candidate after the
  shard lock is released. The call still waits for that destruction before
  returning `false` or `Ok(false)`; it does not enqueue deferred reclamation.
* Successful publication retires replaced values and removed records after all
  affected locks are released, before returning. Once an update or transaction
  callback returns its staged changes and result, an error or unwind in the
  pre-publication hook releases all touched shard guards before destroying those
  objects. Locals and captures destroyed inside user code follow its own scopes.
  Destructors must obey the same non-reentrancy and panic requirements.
* `resident_len` observes shards separately and counts expired residents until
  reclamation. It is not a globally atomic live-entry count. Explicit
  `shrink_to_fit` also observes and locks shards separately, can move resident
  records and can make later growth allocate again. It changes no logical value
  or deadline and does not reclaim expired entries by itself.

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
* A sweep observes shard positions independently. An insertion or deadline change
  overlapping that shard's observation may be reclaimed by a later sweep. This
  does not delay logical expiration, which ordinary operations check exactly.
* `set_expiration` modifies only a live current entry. It does not clone or move
  its value. Missing or expired entries return false, cancellation uses `None`,
  and a newly elapsed deadline makes that entry immediately invisible.

## Persistence

* Memory mode does not promise survival across process termination.
* All modes keep the entire live dataset in native memory. Persistent reopen
  decodes successive journal records into the resident tables before returning the
  store. Peak memory also includes intermediate state, table capacity, the
  current frame and its decoded objects.
* `WriteStore` publishes and acknowledges a journaled mutation only after its
  complete transaction frame has been written to the OS. Success alone does not
  confirm stable storage. With the same healthy OS, files and volume surviving
  process termination, the write survives; system failure may lose unsynchronized
  data or leave corruption that recovery rejects.
* A successful explicit Write prefix barrier confirms at least the captured
  completed OS-write prefix; later writes may also reach stable storage. Capture
  alone performs no I/O. See [Reliability contracts](../operations/reliability.md) for the precise
  concurrent boundary, errors and checkpoint guarantee.
* Synchronous persistent mode (`DurableStore`) acknowledges a mutation only after
  its entire transaction has been written and synced. Publication to concurrent
  readers follows the successful sync while affected keys remain protected.
* An interrupted transaction may be present or absent after recovery. It must
  never recover a subset of its writes. Every Sync-acknowledged transaction and
  every Write transaction covered by a successful barrier or checkpoint survives
  under the operating system and device's documented sync guarantees.
* A complete record with an invalid checksum is corruption and is rejected.
  Only an incomplete final record may be discarded as an interrupted append.
* An I/O failure makes the writer unusable until it is reopened. An error does
  not mean that the transaction is guaranteed absent from the durable file.
* Generic Sync reopen remains unqualified for lawful exclusive objects. Replay
  deserializes each Put before replacing its predecessor. A later Put recording
  a TTL renewal can attempt to acquire an OS resource still held by the first
  object and cause open to return `InvalidData`. A later Delete cannot avoid
  this earlier construction. This applies even when the bytes and CRC are valid.
* One live writer owns a directory. Recovery, checkpointing, and normal writes
  must share that ownership.
* Recovered TTLs use recorded absolute UTC deadlines. Correct downtime accounting
  requires a trustworthy wall clock; running memory deadlines remain monotonic.
* Checkpoint replacement must sync the new file and directory before later
  mutations can be acknowledged against the replacement.
* Opening a database synchronizes directory-name dependencies even when an
  earlier failed creation left apparently existing directories behind. Errors
  in this cold path prevent opening; they are not ignored.
* A mutation that returned an error may already be durable. Close and recover
  before deciding whether to retry a business operation. Healthy checks cannot
  promise that an unrelated concurrent failure will not begin immediately after
  a method's final check. The instance's Write-before-publication or
  Sync-before-publication guarantee still applies to every acknowledged mutation.
* The host controls the directory and schema. Lock files and CRCs do not defend
  against a malicious process that edits/replaces directory entries or data.
  Stored data is not encrypted or authenticated. Recovery can allocate memory
  proportional to a complete record and its deserialized objects; untrusted
  journals and hostile user serializers are outside the supported boundary.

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

The service explicitly opens its durable store with a `FixedClock` shared with
protocol deadline conversion. A restart samples a new wall/monotonic mapping.
If wall time moves backward, an old WAL Put may again be live on reopen even
after physical sweep in the previous process. A later persisted Delete or a
checkpoint omitting that entry removes this recovery basis. Native durable opens
without an explicit mapping retain their original clock policy.
