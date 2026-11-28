# Independent baseline audit — concurrency and transaction research

Status: first-round findings frozen before reading peer candidates. This report
read only baseline source, baseline semantic/design documentation, baseline tests,
and the cached source of its exact `parking_lot 0.13.0` dependency. No parallel
research branch, issue body, experiment result, or peer report was read.

Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
All source paths below refer to that revision. No production source was modified.

## 1. Contract that must survive the research

The baseline is a generic, native, owned-key/value Rust store with borrowed
single-call reads. It does not require `V: Clone`, serialization in memory mode,
`Arc<V>`, a permanent participant registry, or a runtime. Updates and declared-key
transactions invoke a `FnOnce` callback exactly once. That callback observes
immutable references and stages replacements/deletions. A callback panic applies
none of the staged mutations; interior mutability and external side effects are
explicitly excluded. `insert` and `remove` return the old value as owned `V`.

Every transaction declares its full key set. It is isolated against ordinary
reads/writes as well as other transactions on that key set. TTL is evaluated
after protection is acquired. A transaction uses one common time sampled after
all its key protection is acquired. Ordinary non-expiring reads need no clock.

Synchronous durability requires the complete write set to reach a successful sync
before any new state becomes visible. The journal persists one complete frame per
transaction and may group several complete frames under one sync. Acknowledged
writes must survive recovery under the OS/device sync guarantee. I/O errors leave
outcome uncertain and make the handle unusable until reopen. These are materially
stronger obligations than a map benchmark, optimistic `FnMut` update loop, or
flush-later store.

Source: [`docs/semantics.md`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md),
[`src/lib.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/lib.rs),
[`src/store.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs).

## 2. Synchronization structure and cost ledger

The engine uses ordered strict two-phase locking over a fixed array of independent
hash-table shards. The default is 256 shards. Each shard is `repr(align(128))` and
contains a `parking_lot::RwLock<Table<K,V>>`; records reside directly inside a
`hashbrown::HashTable`. Hashing uses `RandomState` unless a caller explicitly
chooses a custom hasher. Shard selection consumes bits beginning at bit 32.

| Path | Coordination and work | Scope of interference |
|---|---|---|
| `Store::read` / `PreparedRead::read` | Hash unless prepared; shared lock acquire; one table lookup; conditional clock; callback; shared unlock | Every reader on the same shard writes its lock word, including readers of different keys |
| `Store::mutate` | Hash; exclusive acquire; bucket lookup; optional clock; exactly-once callback; optional persistence hook; replace/insert/delete; release | Different keys in the same shard serialize |
| `Store::remove` | Hash; exclusive acquire; table removal; TTL observation; release; return/drop owned value | Same shard |
| `Store::transact` | N hashes; O(N²) duplicate check; sort shard IDs; allocate guard vector; acquire distinct shard locks in order; map positions; common clock; N lookups; once callback; durability hook; up to N second probes; retirement vectors; unlock | Union of affected shards, even if callback later returns all `Keep` |
| `sweep` | One relaxed `fetch_add` on shared sweep cursor; shared lock per visited shard; write lock if due; due-table scan; collect removed entries | Sweep callers share cursor; due shard blocks its readers/writers |
| Durable read | Same memory path plus an Acquire load of global `failed` flag while shard lock held | Flag is normally read-only; lock word still written |
| Durable mutation | Memory exclusive protection retained during encoding, global commit enqueue, WAL writes, sync, wakeup, memory apply | Affected shards plus commit queue mutex; all writes share one journal |
| Checkpoint | Acquire all shards in normal order; serialize live state; sync replacement; rename; sync directory | Entire store |

The exact cached `parking_lot 0.13.0` source confirms the uncontended reader fast
path performs `state.load(Relaxed)` followed by
`compare_exchange_weak(..., Acquire, Relaxed)`; read unlock executes
`fetch_sub(ONE_READER, Release)`. The exclusive fast path also has an Acquire CAS
and Release `fetch_sub`. Thus the important baseline read coordination is two
RMWs, not merely two loads. Failed CAS retries and parking add work under
contention. The lock state shares one coherence location between otherwise
independent readers. Aligning shards avoids neighboring-lock false sharing but
does not avoid sharing within one shard. Hardware time per RMW is not inferred
from these source counts; it needs measurement on the actual topology.

Sources: `src/store.rs` (`PreparedRead::read`, `Store::mutate`, `Store::transact`,
`Store::sweep`), `src/commit.rs` (`Committer::append`), and
`parking_lot 0.13.0/src/raw_rwlock.rs` (`try_lock_shared_fast`, `unlock_shared`,
`lock_exclusive`, `unlock_exclusive`). Dependency version is fixed in
[`Cargo.lock`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/Cargo.lock).

## 3. Linearization, isolation, and memory safety

### Ordinary read

`PreparedRead::read` protects the entire table with a shared guard. An existing
non-expiring value can be linearized at its lookup; a TTL-sensitive result at the
protected expiry observation. The guard lasts through the callback. Writers
cannot replace, remove, resize, or destroy the borrowed value during that call.
A returned owned result cannot borrow from the guarded value.

### Single-key mutation

`mutate` acquires its exclusive shard guard before finding the entry and checking
liveness. It invokes the callback while that guard remains held. Until the callback
and optional `before_publish` hook both succeed, the old entry remains intact.
A non-expiring mutation can use its table mutation as a linearization point. An
all-`Keep` operation can use the protected current-value observation.

For TTL-sensitive mutations, distinguish the logical observation point from
physical publication. The old-value decision is fixed at the protected expiry
check *before* the callback. A callback or WAL sync can span an expiry deadline.
Choosing the eventual table assignment as a universal linearization point would
then be wrong: the callback may legitimately have seen a value that has expired
by assignment time. Because protection spans that interval, the abstract state
transition can be placed at the protected observation, while publication remains
hidden until lock release. This is not evidence that readers may see a durable
write before sync. A proof should state its timed-state specification explicitly.

`remove` removes the record while holding the guard and evaluates its liveness
before unlock. Returning an expired value is suppressed. Destruction of removed
records or replaced values normally happens after release.

### Declared-key transactions

`transact` rejects duplicates, sorts and deduplicates shard IDs, and acquires every
write guard in increasing order. The last successful acquisition marks entry into
a protected full-key interval. Its common TTL time is then sampled. Callback
reads and all subsequent assignments occur while all guards remain live. There
is no path allowing an ordinary operation to observe an intermediate write.

The lock order prevents a cycle among transactions and checkpoints. Interleaving
independent single-key reads is not a multi-key snapshot guarantee; a caller must
use a transaction for a multi-key observation. Even though guards are released
sequentially, all physical assignments have completed before the first release,
and a subsequent transaction cannot obtain its entire lock set prematurely.

For non-expiring state, one may choose any point in the complete protected interval
consistent with callback observations and operation returns. For TTL, the common
sample is the natural logical point. The real-time relation is preserved because
each such point lies between invocation and response. This is a proof outline,
not an executable weak-memory model: the critical safety guarantee is delegated
to the safe lock implementation.

### Reclamation

Direct table ownership and exclusive mutation avoid hazard pointers, epochs,
reference-count traffic, and per-version allocations. Resize may move every
record in a shard, which is safe because every borrower holds its read guard.
Physical cleanup removes records only with exclusive access. Most destruction is
moved outside the protected critical section. The cost is writer waiting and
shard-level interference, not free memory reclamation.

## 4. Durable order and why it is currently correct

The order in `DurableStore::change` and `DurableStore::transaction` is:

1. Health precheck, then acquire affected shards.
2. Observe current state and invoke the callback once.
3. Encode the complete staged change set while protected.
4. Enqueue a complete payload under `Committer.state` and obtain a ticket.
5. A caller takes journal leadership, releases the coordinator mutex, writes the
   current batch of frames, and performs `sync_data`.
6. Leader reacquires the mutex, advances the completed ticket watermark, returns
   journal ownership, and notifies waiters.
7. A caller proceeds only after its own ticket is covered; it applies all changes
   while retaining all affected shard guards, then releases those guards.
8. Final health check and response.

Transactions simultaneously queued for one batch hold disjoint shard sets;
overlapping transactions cannot both reach enqueue. Therefore differing in-memory
publication order among that batch's callers does not change the result. The WAL
order also respects conflicting transactions because the first releases the
conflicting shard only after successful sync and memory apply.

`checkpoint` acquires every shard before the coordinator. By then no mutation can
be queued or active, because every active append caller retains at least one
shard. The empty-key/all-`Keep` path never appends. The journal snapshot writes and
syncs a replacement, renames it, then syncs its directory before allowing later
acknowledgment. The stable directory lock inode is independent of the replaced
WAL inode.

The `failed` flag is a global exception signal, not the ordinary commit publication
fence. Weakening it is unlikely to meaningfully change x86 read speed; the read
lock RMWs dominate the hypothesis. A source count alone cannot justify removing
health checks, particularly the check made under the read lock.

Sources: [`src/durable.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/durable.rs),
[`src/commit.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/commit.rs),
[`src/journal.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/journal.rs).

## 5. Concrete counterexamples to seductive shortcuts

### C1 — Invisible raw borrow plus eager reclaim

Reader loads pointer P and pauses. Writer swaps in Q and frees P. Reader resumes
and dereferences P. Acquire/Release on the pointer does not protect lifetime;
there is a use-after-free. Keeping a version counter around the dereference does
not repair a data race or invalid dereference that already occurred. With generic
`V`, speculation over ordinary bytes cannot be legalized by later validation.

### C2 — Epoch-retire old value, but still return owned `V`

Reader is actively using `&V` inside its callback. `remove` unlinks the entry.
Returning the same `V` by value can move it, and the recipient can immediately
mutate or destroy it. Deferring only node deallocation does not protect the
reader's borrow. The writer must wait for those borrowers, copy/clone the value,
or change the API to a shared/deferred ownership result. The last two choices
are not equivalent to the current native non-Clone contract.

### C3 — Optimistic retry of a once-only callback

Two callbacks read counter 0 and each compute 1. One commits. Retrying the other
calls a `FnOnce` twice (possibly repeating external work or consuming moved
input). Publishing its old result loses an update. Aborting it introduces a new
failure outcome absent from the API. Arbitrary opaque callbacks therefore need
reservation/exclusion or a different explicit API contract; successful CAS alone
does not provide equivalent updates.

### C4 — Read-lock first, upgrade after callback

Two transactions acquire shared locks on the same declared set and each computes
a write. If both wait for exclusive upgrade while retaining shared access they
can deadlock. If one drops its read locks before write acquisition, the other can
commit, making its once-only callback result stale. The fact that a callback might
return `Keep` cannot be known before running arbitrary user code. An explicitly
read-only API is valid; guessing read-only after execution is not a solution.

### C5 — Release shard protection while waiting for sync

Transaction T1 reads x=0 and stages x=1, releases the shard, and waits for WAL sync.
T2 reads x=0 and stages x=1 too. Both callbacks cannot represent two increments in
any serial order if both return success. Preventing this requires a reservation,
a visible descriptor, version validation with an allowed retry/abort contract,
or another mechanism replacing the released exclusion. Releasing the lock alone
is incorrect. Publishing before sync additionally lets readers consume state
that can disappear on crash, violating this store's specified publication order.

### C6 — Reuse all pre-callback bucket indices

A transaction targets two keys in one shard. Its first change inserts a missing
key and causes the table to grow (or deletes a record affecting table metadata).
The cached bucket index for the second key may now refer to a different location.
The baseline deliberately probes again in its commit loop. Reusing indices is
valid only within a separately proved structural-mutation-free interval, as in
the existing single-key replace path.

### C7 — Move TTL observation before waiting

A thread captures time before acquiring its lock, blocks past a key's deadline,
then tests the old timestamp and returns a logically expired value. Time must be
sampled after protection. Similarly, concurrent renewal and cleanup must share
protection: cleanup may not remove a new value using an earlier expired record.

## 6. Exploitable opportunities, independently proposed

These are research hypotheses, not novelty claims or measured improvements.

### H1 — Eliminate hot reader-reader lock-word sharing

Keep the same borrowed callback and once-only mutation semantics, but distribute
read announcements across participant-owned cache lines or a bounded reader-slot
array. A writer closes admission, establishes the required ordering, waits for
announced readers, and then mutates. Test whether local announcement stores and
writer scans beat two shared RMWs for hot read-mostly shards. This family is known
reader-biased/distributed-indicator locking, not an original result. The hard
research questions are admission races under weak memory, participant registration
cost, false sharing, bounded reader metadata, writer starvation, and small-store
crossover. A no-shared-write reader is a different target from a no-*RMW* reader.
Generic borrowed values and old-value ownership still require safe exclusion.

### H2 — Reduce false conflicts with stable per-key ownership

Separate key discovery/structure maintenance from established-record protection,
so two existing keys sharing a hash-table shard can be updated independently.
A prepared handle might identify a stable record, but then delete/reinsert,
location validity, generation wrap/ABA, resize, and key-lifetime reclamation must
be proved. This is not free: indirection and per-record metadata may cost more
than the avoided conflict. Same-key update and multi-key lock order remain.
Benchmark with controlled *distinct* keys forced into one shard as well as
uniform keys, rather than only a hot-key benchmark.

### H3 — Remove avoidable transaction scaffolding

Use const-generic fixed-size storage for guards/retirements or specialized tiny
transactions, while retaining identical lock order and deferred destruction.
Avoid common-clock sampling if all declared records have no expiry; sample once
lazily if any record has a deadline. Add an explicit borrowed read-only transaction
API that holds ordered shared locks (no speculative upgrade). Measure each change
separately. These are implementation improvements and API specialization, not new
concurrency algorithms. Large generic V can make inline retirement storage costly;
stack usage is part of the decision, not an unbounded default.

### H4 — Separate durable conflict domains without weakening durability

A single WAL and coordinator currently serialize otherwise independent writes.
One could study per-domain append lanes with transaction dependency information
and a recoverable atomic multi-lane commitment certificate, or retain one WAL and
optimize ownership/wakeup handoff. Neither is an automatic improvement: disk sync,
recovery ordering, lane-crossing transactions, checkpoint cuts, and failure
ambiguity must be modeled first. An equivalent implementation still cannot
acknowledge a transaction before every part and its commitment decision is durable.
This is a larger follow-on question, not a production patch justified by this audit.

## 7. Equal-semantics experiment design

First use direct synchronization microbenchmarks as cost decomposition, clearly
labeled as such. Separately test the full baseline store and any candidate meeting
the native borrowed/once-only API contract. Do not compare the full store to a
static array of atomic integers as if they implement equivalent engines.

Use the same compiler, profile, hash function, key and value representation,
capacity, topology/affinity, threads, operation sequence, TTL policy, and hash
seed between paired runs. Initialize outside the timed interval. Check result
invariants and the final state. Record worker count, operations, elapsed time,
throughput, per-operation sampled latency with sample count, CPU, and resident
memory. Run at least three repetitions in interleaved order to limit drift.

Workloads that distinguish mechanisms:

- Read-only same hot key: exposes reader counter coherence contention.
- Read-only many keys in the *same shard*: separates false conflict from key heat.
- Read-only disjoint shards: tests cost floor without sharing; any added
  registration/indirection should appear here.
- One writer plus 1/2/4/8 readers, with short and deliberately delayed read callbacks:
  checks writer waiting, fairness, and reclamation behavior.
- Disjoint updates vs same-key increments vs distinct keys in the same shard.
- Two-key transfers with intersecting and disjoint declared key sets; a read
  transaction must always observe a conserved total.
- Read-only two-key transactions: distinguishes baseline exclusive locking from
  an explicit shared-lock implementation at the same snapshot semantics.
- `insert`/`remove` of non-Clone heap-owning values while borrowers are active;
  demonstrates required ownership behavior, not just atomic integer correctness.
- Expiry/renewal/sweep race and long callback crossing an expiry boundary.
- Durable disjoint and intersecting writes with actual per-ack synchronization;
  batch size, sync count, acknowledged replay, and checkpoint interference must
  be measured separately from memory operation throughput.

Model-check the minimal synchronization protocol before presenting hardware
speedups. Existing `tests/linearizability.rs` checks bounded real-thread histories
against a sequential specification, but it is not exhaustive interleaving or
weak-memory verification. It also uses SeqCst instrumentation timestamps; that
instrumentation is appropriate for test history ordering and must not enter
throughput measurements. Preserve failing schedules and minimal counterexample
traces as first-class results.

## 8. Assessment and next action

No baseline correctness defect was established by this source audit. The most
promising first isolated experiment is the cost of reader-reader RMW sharing,
with full ownership constraints made explicit. The next simplest equivalent
control is a read-only transaction using ordered shared locks, or transaction
scaffolding reduction; either must be credited as conventional engineering.

The audit does not establish a novel algorithm, a universal synchronization lower
bound, or a performance advantage. It supplies the contract, proof obligations,
mechanism-specific cost ledger, and falsifiers needed to investigate those claims.
