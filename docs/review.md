# Independent implementation review

This records the source reviews performed during the research, including a final
read-only pass over `src/` and `tests/`. The final pass found no blocking
correctness defect under the documented collection, callback and persistence
contracts. It added only the explicit callback re-entry rule to
`PreparedRead::read` rustdoc. This is source analysis supported by executable
tests, not a formal proof or a claim of correctness under arbitrary user-code
panics, hostile storage corruption, or untested filesystem behavior.

## Findings that changed the implementation or its claims

| Finding | Why it mattered | Resolution and evidence |
| --- | --- | --- |
| Initial callback-panic wording was too broad for generic native values. | An immutable `&V` may contain interior mutability or external aliases. A callback can change those without returning a staged `Change`. | The API, README and [contract](semantics.md) now limit rollback to staged engine mutations. Logical writes must use the store API. [`callback_panic_leaves_all_values_unchanged`](../tests/state.rs) checks the supported guarantee and continued use after unwinding. |
| An early sweep used an operation that dropped expired values while holding the shard lock. | An expensive destructor unnecessarily blocked other keys in the same shard, even after the entry was logically removed. | Sweep now extracts retired records, releases the shard guard, and then drops them. [`expiration_drops_values_after_releasing_the_shard`](../tests/state.rs) blocks a destructor and proves a same-shard writer still completes. |
| A proposed shard selector used hash bits also consumed by SwissTable fingerprints. | Within a shard, fingerprints would lose entropy, making probing more expensive. | The engine uses bits starting at 32 for routing; table bucket selection and the highest seven tag bits retain independent entropy for the tested capacities. This is an established hash-layout constraint, not a new table algorithm. [Research details](concurrency-research.md). |
| A shard-count cleanup budget could be mistaken for a strict latency bound. | A due shard may have many entries or a large sparse table. | `sweep` rustdoc explicitly states O(capacity of due shards). `SweepStats.shards` counts visited shard positions; it does not promise bounded elapsed time or a fixed entry count. |
| The prepared-query API needed its own visible callback rule. | A user reading only the handle documentation could overlook the originating store's lock/re-entry contract. | `PreparedRead::read` now explicitly states that its callback runs under the shard read lock and must not re-enter that store. |

Measurement review also changed which performance evidence is admissible:

| Finding | Resolution |
| --- | --- |
| Version 1 of the complete-engine workload initialized workers one SplitMix step apart, creating shifted copies of the same key stream. | Worker initialization was corrected and a regression check added. Old rows remain marked superseded; `harness_version = 2` identifies corrected results. The reporting script groups versions separately and does not make comparison figures from version 1. See the [benchmark documentation](../benchmarks/README.md). |
| Sparse paced requests could finish before the requested observation window, inflating reported throughput. | The runner now keeps the full nominal window and resource sampling alive, using the later of nominal end and actual worker completion. Scheduled arrivals and unissued arrivals remain explicit. |
| Periodic candidate sampling could align with periodic memory reclamation. | Earlier candidate tail estimates are labelled diagnostic. Complete-engine and read-path follow-ups use an independent random sampling stream. |
| The initial Papaya default-feature write result encouraged an unsupported algorithmic attribution. | A supported SeqCst-barrier A/B changed throughput substantially. The key results and profiling limitation are documented. No allocation/reclamation CPU percentage is claimed without samples. |
| Report unit labels called every hit read borrowed, and the Markdown generator section could inherit a storage-read description despite the CSV's no-storage unit. | Hit units are now logical operations independent of transport; embedded borrowing and Valkey TCP are stated separately. Markdown sections use each row's actual operation unit, including the generator diagnostic. |

A later static report pass confirmed complete-config/source/binary grouping,
medians of per-run sampled quantiles, per-run CPU-nanoseconds-per-logical-operation
calculation, and separate pipeline-batch and paced/unissued interpretations; no
report execution or plotting accompanied that pass.

## Hashing, borrowing and prepared queries

The production path computes one `RandomState` hash, selects a shard, and passes
the same hash to `hashbrown::HashTable`. Records retain that hash so growth does
not invoke user hashing again. A fingerprint match is only a candidate: lookup
still compares keys. The implementation relies on the usual `Hash`, `Eq` and
`Borrow` consistency rules; a custom hasher must also fit the application's key
trust model. It does not silently replace keyed hashing with the reference
engine's unseeded hash.

The cached bucket index in `Store::mutate` is local to one write-locked table.
Between finding it and reusing it, the implementation invokes the staged update
and the optional pre-publication hook, but does not insert, remove, resize or
release that table. Other writers cannot invalidate the index. A transaction
does **not** reuse indices across its apply loop: an earlier insertion could
resize a shared table, so each later change looks its entry up again. All table
operations use safe public hashbrown APIs.

Borrowed reads run a closure while retaining the appropriate guard. They do not
clone the value or expose an entry lease. The public `read` compile-fail example
checks that a borrowed value cannot escape through the callback result.
[`native_values_need_neither_clone_nor_serialization`](../tests/state.rs)
checks a non-Clone native value and its unchanged payload pointer. Collision
tests deliberately use a constant hasher, and the sequential model test checks
insert/update/remove behavior across table growth.

`PreparedRead` has private fields containing a borrowed shard, a borrowed query,
and its keyed hash. There is no API accepting a second store, so a handle cannot
accidentally apply one store's hash to another store. The borrow prevents using
the handle after the originating storage/query ceases to exist. Copying the
handle copies these borrows and the hash, not an entry or value.

Every prepared read reacquires the shard lock and performs a fresh lookup and
TTL check. It retains neither a bucket index nor a pointer to an old entry;
deletion, replacement, reinsertion and resizing do not create an ABA-style
stale-entry path. The query's Hash/Eq identity must remain stable for the
handle's use, including through interior mutability. A shared reference alone
does not establish that logical property.

The ordinary read delegates to the same prepared-read implementation, avoiding
two different TTL/borrowing paths. Tests
[`prepared_reads_follow_growth_replacement_expiry_and_reinsertion` and
`prepared_queries_hash_once_without_bypassing_collision_checks`](../tests/state.rs)
cover changing live state, an absent key becoming present, another store with
the same key, forced collisions, and the absence of repeated query hashing.

The durable wrapper keeps its inner prepared handle private and checks journal
health on every read, after acquiring key protection. It does not offer a
memory-only bypass after a journal failure. The
[`checkpoint_failure_poisoning_is_visible_to_every_api`](../tests/persistence.rs)
case now checks a prepared handle created before the failure as well.

The measured prepared-query benefit is documented separately in
[read-paths.md](../experiments/read-paths.md), with preparation time and handle
storage included explicitly. Reuse changes the caller's workload; it must not
replace ordinary reads in the main engine comparison.

## Atomic mutation, transactions and user-code boundaries

Single-key updates hold the shard's write lock while observing the current live
entry, calling the update closure once, and applying its returned `Change`.
The callback does not receive an unrestricted mutable reference to stored
state. Its staged change is not installed before the callback returns.

Transactions reject duplicate logical keys before invoking the update callback. They sort
and deduplicate shard indices and acquire every affected shard in increasing
order before observing any value. Ordinary reads, writes and cleanup use these
same locks. There is no transaction-only gate that ordinary operations could
bypass. The transaction uses one expiry instant after obtaining the complete
lock set, builds all changes, performs the optional durable hook, then applies
the changes while retaining every lock.

Although entries are updated one at a time internally, another operation cannot
observe a partial transaction through the store API. Different transaction key
orders therefore cannot create an opposite-order lock cycle. The test
[`opposite_order_transactions_are_isolated_from_read_transactions`](../tests/state.rs)
checks opposing transfer orders and conservation observations. The
[`linearizability` history checker](../tests/linearizability.rs) additionally
records actual invocation/response boundaries for read, write, claim, consume,
conditional update and two-key operations. It searches for a legal sequential
history respecting real-time precedence. It runs 192 small concurrent histories
over one, four and 256 shards, and its own negative examples reject stale reads
and fractured transactions. This complements the lock argument; it does not
exhaust every possible schedule.

Replaced values and removed records on successful publication are retained until
all transaction locks have been released. The single-key path similarly releases
its table before dropping retired records/values. This avoids making successful
publication depend on a slow retired-value destructor.

The panic guarantee has specific limits. A callback panic before publication
applies none of its returned/staged engine changes. Serialization errors also
occur before journal append. That does not imply rollback of arbitrary interior
mutations, external side effects, or a panic from a user-defined `Eq` during the
apply phase. Hashing, equality and destructors have the documented non-panic,
non-re-entry contract. During error unwinding, caller-owned staged temporaries
may still be dropped while protection is held; moving successful retired-value
destruction outside locks is not a promise that every possible destructor runs
outside every lock. No catch-and-continue mechanism claims to repair arbitrary
user-code failures after partial application.

## Expiration and reclamation

Read/update expiry observations occur after acquiring the relevant protection.
`None` deadlines skip the clock. An entry is logically absent at or after its
deadline, regardless of whether cleanup has reclaimed its memory. A long-running
callback uses the observation made while it held its keys; the callback is not
silently rerun when time advances.

The table's `next_expiry` is a conservative lower bound. Adding or shortening a
deadline lowers it. Renewal/deletion may leave it too early, which causes an
extra scan but cannot postpone a required scan. Sweep rechecks the bound under
the write lock, extracts due records, recomputes the next bound from retained
entries, and drops removed data after unlocking. Renewal and cleanup therefore
cannot race into removing a newly renewed value.

Sweep's timestamp can become older while waiting for locks; that only defers
some physical cleanup until a later sweep. It does not make expired entries
visible to reads. There are no stale per-renewal timer records to accumulate.
The tests for expiration across all operations, renewal without timer backlog,
and a read waiting across a deadline are in [tests/state.rs](../tests/state.rs).

The remaining cost is concrete: a due shard's scan is O(table capacity), and
retired records require temporary storage until that shard is unlocked. A shard
budget is not a time budget. Applications scheduling cleanup must account for
shard size and for the cost of their own destructors. `resident_len` includes
unreclaimed expired entries and is explicitly not a global atomic snapshot.

## Durable tickets, batch handoff and failure

[`Committer`](../src/commit.rs) assigns a ticket and appends its payload to the
pending queue under one mutex. Tickets have no gaps in that queue. A leader
takes exclusive ownership of the journal, takes the complete pending queue,
and captures the corresponding last ticket. Other callers may enqueue while
that leader performs I/O, but they cannot take journal ownership concurrently.

Each transaction remains one checksummed frame. `Journal::append_batch` writes
the selected frames and performs one `sync_data` before success. Only then does
the committer advance its completed watermark. Waiting callers check that their
own ticket is covered; a notification alone is never treated as an
acknowledgement. Single journal ownership makes the watermark monotonic.

The leader finishes only the batch containing its own call, returns journal
ownership and wakes followers, then returns to its caller. It does not retain
its business shard locks while indefinitely draining later writers' queues.
That distinction matters because queued callers also hold their affected
shards. The coordinator never acquires a business shard while holding its state
mutex, so it does not introduce an inverted shard/coordinator lock order.

Callers from the same committed batch can publish in a different order from the
WAL frames. Their affected shard sets were already protected before queueing;
overlapping writers could not be in that queue together. Those disjoint changes
commute, while conflicting operations remain serialized by shard locks. Thus
batch handoff does not expose part of a multi-key transaction or acknowledge
unsynced state.

On batch/checkpoint I/O failure, the committer marks itself failed, releases
pending payloads and wakes followers. They return errors instead of advancing
the watermark or publishing their staged changes. The `Leadership` guard also
restores the journal ownership slot, marks failure and wakes followers on
unwinding. `Release`/`Acquire` access to the failure flag carries the fail-stop
state to public readers and later operations. Serialization errors before queue
entry do not poison a journal that has not been touched. Ticket exhaustion is
checked before queueing; it neither wraps nor writes a frame.

The executable evidence in [src/commit.rs](../src/commit.rs) covers eight queued
callers sharing one real sync, 8 × 32 successful frames replayed exactly once,
a real read-only file descriptor causing batch failure and waking every follower,
leader unwinding, checkpoint/progress handoff, ticket exhaustion, and concurrent
acknowledgements followed by process kill. The tests do not substitute an
in-memory mock for the journal's sync boundary.

## Checkpoint and recovery ordering

`DurableStore::checkpoint` acquires every shard in the same increasing order as
transactions, then encodes and replaces the journal. Any active/queued append
still owns at least one affected shard; obtaining all shards therefore implies
that no such append remains in flight. All-Keep and empty transactions enqueue nothing.
The coordinator also checks that its journal is present and its queue empty.

The directory is locked through a separate stable inode, so replacing the WAL
does not transfer ownership to an unlocked new file. Checkpoint writes and syncs
the replacement file, renames it, syncs the directory, and only then uses the
new file for subsequent commits. Errors after a partial filesystem transition
are fail-stop, requiring reopen. Recovery rejects a complete bad checksum and
discards only an incomplete final frame; these are different outcomes.

[Journal tests](../src/journal.rs) exercise torn tails, complete corruption,
lock ownership across replacement, abandoned temporary checkpoints, actual I/O
failures, failed rename, nested-directory initialization and acknowledgement
survival after process kill. [Durable integration tests](../tests/persistence.rs)
check typed multi-key recovery, expired overwrites not reviving prior values,
checkpoint followed by further writes, and health checks after failure.
[Crash tests](../tests/crash.rs) additionally kill child processes around
consume/receipt transactions and after a checkpoint temporary file appears.

These process-kill tests verify recovery from abrupt process termination on the
recorded Linux/ext4 environment. They do not simulate power loss or certify a
device's sync guarantees. Recovered TTLs also require a trustworthy wall clock
across restarts and the same value encoding/schema. CRC detects accidental
damage; it is not authentication of a maliciously edited file.

## Recorded verification and remaining scope

The implementation run recorded:

```sh
NAZO_TEST_DIRECTORY=/workspace/scratch/f24e11454917/journal-test-data cargo test --all-features -j2
cargo fmt --all
cargo clippy --all-targets --all-features -j2 -- -D warnings
```

After group-commit integration, 42 substantive tests and two doctests passed.
Three ignored tests are child-process entry points invoked by the crash tests,
not skipped substantive scenarios. The final source-review pass itself did not
run another performance load; the PR's final verification gate checks the final
tree.

The meaningful remaining limits are the declared fixed key set for transactions,
non-reentrant user code and stable key identity, synchronous filesystem/device
semantics, explicit shard-sized cleanup/checkpoint work, and finite test/soak
duration. These are not waived to improve a benchmark. Longer stability runs,
different operating systems/filesystems and additional concurrency schedules
remain further validation work, rather than conclusions inferred from short
throughput measurements.

## Adversarial memory-path rereview of the frozen revision

This separate read-only pass examined revision
`41c99b45d80a5611ce38c6999885c15463cc3c12`, including
[`src/store.rs`](../src/store.rs), its callers in
[`src/durable.rs`](../src/durable.rs), the existing memory tests and the public
contracts. The reviewed `store.rs` SHA256 was
`802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4`.
No new implementation defect was found within the stated contracts. No source
change, build, test execution or performance load accompanied this pass; the
test references below describe existing evidence, not newly executed checks.

### Linearization uses the protected observation, not callback completion

An ordinary or prepared read acquires its shard guard before lookup and, for an
expiring record, before reading the clock. A miss can be placed at that protected
lookup; an expiring hit or expiry rejection uses its protected deadline check.
The callback can finish after the deadline while still holding the same borrowed
value. This is a read that observed the value before expiration, not a promise
that the reference is revoked when monotonic time advances. A prepared handle is
likewise not an expiry lease: every subsequent call performs a new lookup and
deadline check. The waiting-read and prepared-growth/expiry tests in
[`tests/state.rs`](../tests/state.rs) exercise these distinctions.

Single-key mutation retains one exclusive guard across the initial observation,
callback, optional pre-publication hook and publication. Its saved live/absent
decision is not sampled before waiting for that guard. In `remove`, physical
extraction happens before `Record::live`; the logical removal must be placed
using that later, still-protected expiry observation rather than assuming the
bucket-removal instruction alone determines its return value. No conflicting
operation can observe the gap.

Transactions acquire the sorted, deduplicated shard set before observing any
participating value and use one time for the whole view. The protected observation
provides a consistent placement for the successful operation's logical store
effects, even when the callback takes time and actual writes occur later inside
that same protected interval. Ordinary operations use the same shard locks.
Reversing the declared key order therefore cannot produce a lock-order cycle or
let an ordinary operation enter the middle of publication. This reasoning covers
the store's logical state; callback side effects on other objects are not part
of its atomic history. Two separate ordinary reads are still two operations,
not a multi-key snapshot.

### Structural changes do not retain an old entry address

The prepared handle owns neither a bucket index nor an entry pointer. Its private
shard/query borrows keep the corresponding storage alive, and its cached hash
cannot be passed to another store through the public API. Deletion followed by
reinsertion, including an intervening resize, therefore causes a fresh lookup
rather than reuse of a retired entry.

The temporary index in `mutate` is reused only while the same exclusive guard is
held and before any table insertion, removal or resize. Changing `next_expiry`
does not change that table's bucket layout. The durable hook encodes and appends;
it does not structurally mutate this table. The transaction apply loop uses a
new lookup for every change, so an earlier insertion or deletion in the same
shard cannot invalidate a later saved index. This matches hashbrown 0.17.2's
documented index-validity condition, which ends at structural changes. Collision,
growth and prepared reinsertion tests provide related executable evidence; this
pass did not claim to exhaust all combined schedules.

### The callback and destructor boundary remains narrower than arbitrary panic rollback

Duplicate detection precedes the **update callback**, not all user code: hashing
and equality have already run. The earlier wording above was corrected on this
point. A duplicate request never invokes that callback; a valid request does not
retry it. Callback panic or a pre-publication error reaches no apply operation.
The common transaction error path therefore leaves engine entries untouched,
although it still has caller-owned changes and a result to destroy.

Successful retired values and removed records are released after the relevant
guards. That does not describe every destructor. In particular, a rejected
`insert_if_absent` returns `Change::Keep` from a closure that captured the proposed
value: the unused proposal is destroyed as that closure finishes, while its
write guard is still held. Caller temporaries during callback unwinding, and
staged values/results discarded after a pre-publication error, can also be
destroyed under the locks. A slow destructor can extend that interval; a
re-entering destructor can deadlock. This is why the documented non-re-entry and
non-panic destructor contract remains necessary even though successful
retirement was moved outside the locks.

Applying a transaction can invoke user equality again after an earlier change
has already been installed. A panic from that equality implementation is not
covered by the staged-callback guarantee. Stored keys, borrowed queries and
prepared queries must preserve their logical identity; `Hash`, `Eq`, `Borrow`
and a custom `BuildHasher` must obey their consistency contracts. Interior
mutability of the key or value does not become an isolated logical write merely
because the caller obtained a shared reference through this API.

### Public claims remain bounded by the operations actually supplied

The reviewed README, design and semantics documents describe payload borrowing
inside a protected read, not end-to-end zero copying. A native value can still
be moved when inserted or when its table grows; moving an inline value may copy
bytes. A caller may explicitly construct an owned read result, and persistence
still encodes values into journal buffers. The fixed-size-array and prepared-read
experiments remain separately labelled representations/workloads.

The transaction promise is for the declared key set and staged store mutations,
with the callback and collection contracts above. It is not a rollback mechanism
for arbitrary external effects, user equality/destructor panics, or separately
executed reads. The benchmark documentation also states its finite retained
window/soak durations and thread restarts; neither it nor this review establishes
multi-day service stability, a latency upper bound or hardware power-loss safety.

## Pre-merge lock-lifetime rereview

The push-triggered release CI for e20504b failed reopening the WAL in
`queued_callers_share_one_real_sync` after all callers had joined and the
committer had been dropped. On Unix, a duplicated file descriptor (including
one transiently inherited by a concurrent fork before exec) can keep the open
file description alive; merely closing one descriptor need not release its
flock. This is a source-backed explanation, not a trace of the original runner.

`DirectoryLock` now owns only successfully acquired locks and explicitly
unlocks on drop, including failed open/replay paths. It adds no per-operation
work. The regression test duplicates the lock descriptor, verifies a competing
writer is rejected while the original journal lives, drops that journal, then
reopens before closing the duplicate and checks both replay and new-writer
exclusivity. No retry, ignored test, or serialization of the crash tests is
used to hide the failure.

The rereview rechecked bucket-index validity under the shard guard, full key
equality after hashing, ordered affected-shard transaction locks, expiry
observation/renewal, and durable ticket and checkpoint ordering. No additional
blocking defect was identified under the documented contracts. Whole-store
checkpoint pauses, callback re-entry restrictions, trustworthy restart wall
clock and filesystem-dependent crash guarantees remain explicit limitations.

Historical benchmark numbers predate the lock-lifetime correction; the
measured read/write hot paths were not redesigned by this change. Generated
research data is intentionally omitted from version control; reproduction
tools and key aggregate results remain.
