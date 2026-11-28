# Fixed-baseline source audit: space, time, visibility, and reclamation

Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903` in
[`nazozero/nazo-state`](https://github.com/nazozero/nazo-state/tree/306d40af3cbf2fa591ddc7735064078ce2000903).

Scope: `src/`, `tests/`, `Cargo.toml`, `Cargo.lock`, and the root `README.md` at
this commit. No other research branch, issue, candidate document, `docs/`, or
`experiments/` was read. This is source evidence, not a new benchmark result.
The repository manifest requires Rust 1.95; the requested research toolchain is
Rust 1.100.0. Reproductions should retain the baseline commit and lockfile while
selecting that toolchain explicitly.

## 1. What the baseline actually implements

The baseline is a single-version, native typed, sharded hash table. It already
shares each record's TTL between lookup and physical cleanup, and shares shard
locks between pointer lifetime, mutation isolation, and reclamation. It does
not implement separate per-key timer nodes, MVCC versions, hazard pointers,
epochs, or a global memory publication timestamp.

| Concern | Actual representation / operation | Baseline evidence |
| --- | --- | --- |
| Arbitrary key identity | `K: Hash + Eq`, randomized `RandomState` by default; borrowed queries use `Borrow<Q>` | `src/store.rs:142–198, 211–232` |
| Spatial placement | `hash >> 32` selects one power-of-two shard; `hashbrown::HashTable<Record<K,V>>` locates the full key | `src/store.rs:69–106, 174–198` |
| Record | Cached `u64` hash, owned native `K`, owned native `V`, `Option<Instant>` deadline | `src/store.rs:69–88` |
| Logical validity | No deadline, or the sampled monotonic time is strictly less than the deadline | `src/store.rs:75–89` |
| Physical expiry search | One conservative `next_expiry` lower bound per shard; scan the whole table when due | `src/store.rs:92–102, 465–505` |
| Borrow lifetime | Closure-scoped `&V` under the shard read lock | `src/store.rs:129–139, 201–217` |
| Mutation / transaction isolation | Exclusive shard locks; distinct affected shards acquired in ascending order | `src/store.rs:305–362, 381–462` |
| Physical reclamation | Unlink while holding write locks; destroy retired values after releasing locks | `src/store.rs:348–360, 419–461, 489–504` |
| Durable ordering | Global FIFO commit tickets and a caller-driven group-sync queue | `src/commit.rs:9–75` |
| Durable atomicity | One length/checksum-framed WAL payload per transaction, containing its complete operation list | `src/durable.rs:188–216`; `src/journal.rs:102–119, 168–176` |
| Restart TTL | Persist absolute `SystemTime`; reconstruct a monotonic deadline at open | `src/durable.rs:77–116, 294–328` |

The default shard count is 256 and shards are aligned to 128 bytes. A
`PreparedRead` stores a query reference, its precomputed hash, and a reference to
the originating shard lock. It stores neither the current value nor a bucket
address, and does not retain a lock between calls (`src/store.rs:105–139,
152–164, 219–232`). Thus table resize cannot invalidate a prepared handle.

## 2. Ordinary reads and what "zero copy" means here

The ordinary path is:

1. Hash the supplied query and choose its shard.
2. Acquire the shard's read lock.
3. Probe the table, using full-key equality after the hash lookup.
4. If the record has a TTL, sample `Instant::now()` and test `now < deadline`.
5. Invoke the caller's closure with the original `&V`, then release the lock.

Prepared reads omit only step 1's repeated hash and routing; the table lookup,
read lock, identity comparison, and TTL test remain. Non-TTL records do not
call `Instant::now()` through `Record::live` because `Option::is_none_or`
short-circuits (`src/store.rs:77–80`). Any study claiming a clock-free read path
must distinguish non-expiring entries from exact-TTL entries.

No `Clone`, serialization, or per-read value allocation is required by the
memory API. The pointer-preservation test covers a `Box<[u8]>` payload and a
non-`Clone` native value (`tests/state.rs:12–33`). The compile-fail example
forbids returning a borrowed value out of the read closure
(`src/store.rs:201–209`). This does **not** promise address stability of an inline
`V` between calls: table growth can move records while no read lock is held.
An application may also return an owned clone of an `Arc` or another explicitly
shared owner; its externally retained allocation is not reclaimable merely
because the store removes its own value.

Concurrent readers can share a shard, but these are lock-based reads. The
baseline does not provide a read path without shared lock-state coordination.
A slow closure delays every writer and sweeper needing that shard, including
operations on unrelated keys hashing to the same shard. It does not delay
operations on independent shards.

### TTL is a visibility test, not revocation of an existing borrow

A read that acquires the lock before its deadline may keep its borrow while its
closure runs past the deadline. A later read checks time after acquiring its
own lock and sees absence. The sweeper cannot unlink the record while that
earlier borrow is protected by a read lock. The source and
`waiting_reads_check_expiry_after_acquiring_the_lock`
(`tests/state.rs:212–229`) support this interpretation.

Consequently, an exact TTL deadline alone cannot be a safe physical free time.
The distinct conditions are:

\[
\operatorname{visible}(r,t) = \operatorname{resident}(r) \land
   (d_r=\infty \lor t<d_r),
\]

and, for store-owned storage after unlinking,

\[
\operatorname{reclaimable}(r) \Rightarrow
   \text{no protected store borrow of }r\text{ remains}.
\]

Here the write-lock acquisition supplies the second condition. No time estimate
about callback duration is needed. A replacement mechanism must preserve that
guarantee or state a different borrowing contract explicitly.

## 3. TTL, renewal, and sparse expiration

### The existing shared summary and its invariant

For shard `j`, let `D_j` be the multiset of deadlines of resident expiring
records, and let `b_j` denote `next_expiry`. Interpret `None` as infinity. The
implemented invariant is:

\[
b_j \le \min D_j, \qquad \min\varnothing=\infty.
\]

Insertion / replacement assigns `b_j = min(b_j, new_deadline)` when the new
record has a deadline. Deletion, deadline removal, or extension leaves `b_j`
unchanged. Therefore the bound may become unnecessarily early but cannot
become later than a newly inserted earlier deadline. Full cleanup recomputes
the exact minimum among surviving deadlines under the shard write lock. These
steps directly establish the invariant (`src/store.rs:92–102, 327–343,
436–454, 479–502`).

If `now < b_j`, no record can be due and skipping the shard is sound. A due
bound does not imply that any record actually expires: the old minimum may
have been renewed, overwritten without TTL, or deleted. The baseline already
uses lazy conservative maintenance rather than an exact timer index.

### Sweep work and latency

`sweep(budget)` visits at most `min(budget, shard_count)` shard positions, using
a relaxed atomic cursor. It captures one monotonic time before visiting those
shards. Each shard first gets a read lock for the bound check, then a write lock
and a repeated check if due. A due shard is scanned using `extract_if`; expired
records are collected into a temporary vector and dropped after unlocking.

The source explicitly defines the work bound as capacity of due shards, not
elapsed time (`src/store.rs:465–505`). If a sweep waits for a lock, it retains
its earlier time sample; records that expired after that sample may remain
resident until a future sweep. Reads still enforce their own current TTL.

`SweepStats.examined` counts **resident entries in scanned shards**, not actual
empty buckets, control bytes, probes, or cache lines visited
(`src/store.rs:486`). A capacity-based analysis cannot use this counter as a
literal memory-access count. `resident_len` includes expired records and is a
sum of observations across separately locked shards, not an atomic snapshot
(`src/store.rs:513–516`).

### Counterexample family already implied by the implementation

Put many long-lived or non-TTL values in one shard. Let one short-TTL value
repeatedly extend its deadline before expiry. Sweep just after each previous
deadline. Each former minimum can trigger a full scan while removing no
records. Over `R` such cycles, cleanup can cost `Theta(R * C)` table-slot work
for shard capacity `C`, even though every renewal itself is expected constant
work and there is no stale timer backlog.

Likewise, one actual expired value in a large shard causes inspection of the
other resident entries in that shard. With a few expired values scattered
across every shard, essentially the whole resident store can be examined.
This is a structural sparse-expiry cost, not a demonstrated correctness bug.
The existing renewal test confirms no deletion of the renewed value and no
timer-record accumulation, but does not measure the repeated-scan family
(`tests/state.rs:64–77`).

### Fair renewal comparisons require equal APIs

There is no standalone `renew`, `expire`, or metadata-only change variant.
`Change<V>` is exactly `Keep`, `Put { value, expires_at }`, and `Delete`
(`src/store.rs:23–48`). `update` only lends an immutable `&V`. Therefore a
caller retaining a non-`Clone`, nontrivially reconstructible `V` cannot merely
change its deadline through the current public API. It must supply a new `V`,
or deliberately use an application representation such as `Arc<V>`.

A candidate with an in-place deadline-only operation is adding an API
capability. Benchmark it against a baseline given the same capability, or
separate avoided value construction / serialization from improvements in the
expiry structure. For durable renewal, the current API journals the full `Put`
key and value again; there is no deadline-only WAL record.

## 4. Atomic mutations, declared-key transactions, and batch invalidation

A single mutation hashes once, acquires one shard write lock, finds the bucket
once, checks the current TTL, and calls its `FnOnce` callback. `Keep` exits
without applying a change. `Put` updates the existing record or inserts a new
one; `Delete` unlinks it. The old value and deleted key are destroyed outside
the lock (`src/store.rs:305–362`). Overwriting an expired resident record does
not return its old value as live.

A multi-key transaction:

1. Hashes all `N` declared keys.
2. Rejects duplicate keys using pairwise comparisons gated by equal hashes.
3. Sorts the shard IDs and exclusively locks every distinct involved shard in
   increasing order.
4. Samples one `Instant::now()` after all locks are held, then resolves every
   declared key at that single time.
5. Calls the callback once, obtaining all staged changes.
6. Runs the pre-publication hook, applies every change while all locks remain
   held, unlocks, then destroys retired values and records.

Evidence: `src/store.rs:381–462`. Fixed lock order excludes cycles among
transactions that obey the no-reentrancy contract. No ordinary read or mutation
on an involved shard can observe partial publication. Two separate ordinary
reads are not a multi-key snapshot: use `transaction` to compare snapshot
semantics. Even a read-only transaction that returns all `Keep` uses exclusive
locks. Callback panics before change application apply none of the staged
changes; interior mutability, external aliases, panicking/reentrant `Hash`,
`Eq`, and destructors are excluded by the stated API contract.

There is no application-defined group, prefix, region, epoch, or generation
invalidation API. Batch invalidation is possible only by supplying known keys
and returning `Delete` changes in a transaction. It must identify those keys
and visit the corresponding table records. Introducing `invalidate(group)`
is another added capability whose membership and reinsertion semantics must
be included in an equivalence test.

The baseline avoids stale-reference ABA problems for asynchronous timers by
not having asynchronous per-record timer handles. Any new timer / slot index
must either preserve this property or prove that old events cannot delete a
new record occupying a reused address or slot.

## 5. Persistence is a separate ordering coordinate

`DurableStore` reuses `Store::mutate` / `Store::transact`. The pre-publication
hook serializes a complete operation list using borrowed `&K` and `&V` into an
owned Postcard byte vector; source values are not cloned, but encoding and
byte output are unavoidable on this path (`src/durable.rs:188–216, 260–280`).

The caller still holds all affected shard write locks when it queues those
bytes. `Committer` assigns an increasing ticket under a global mutex. One
caller temporarily owns the journal, takes the entire pending queue, writes
each complete transaction frame, and calls `sync_data` once for that batch.
Other callers wait until their own ticket is covered by `completed`. Only
then can the normal mutation code publish memory changes and release its
shards (`src/commit.rs:40–75`; `src/journal.rs:102–119`).

An acquire load checks the global failed flag on durable reads. Failures store
that flag with release ordering, wake followers, and require reopen. Encoding
errors before append do not poison the journal. A failed I/O operation can
already be durable, so recovery may include unacknowledged complete records.

The commit ticket is a **durable-prefix** coordinate. It is not a TTL timestamp,
an object age, or a global visibility version. After the common sync, disjoint
callers may publish to their own shards in a different scheduling order; the
locks prevent conflicting observations, but no global MVCC snapshot frontier
is exposed. Thus unifying TTL and commit tickets as one scalar would require
additional invariants, not just reusing the same integer field.

Recovery validates complete length/checksum frames and decodes every operation
before applying that frame. It truncates an incomplete final frame; complete
corruption is an error (`src/journal.rs:178–222`). Replay happens before the
store is returned to readers, so per-operation reconstruction does not expose
a partial recovered transaction.

### Clock bridge and expiration persistence

Each persisted write samples wall time and monotonic time, then encodes
`wall + max(deadline - monotonic, 0)`. A deadline already elapsed at encoding
becomes a `Delete` record, which prevents an older value from returning during
recovery (`src/durable.rs:294–328`; `tests/persistence.rs:49–66`). At reopen one
wall/monotonic pair translates absolute deadlines back to monotonic deadlines;
already expired puts remove any earlier replayed value. Sweep writes no
separate delete records because the persisted original deadline suffices under
the trustworthy-wall-clock assumption.

This clock conversion has a sampling assumption: the two clock reads are not
atomic, and restart semantics rely on a trustworthy wall clock. No bound on
the gap between samples or wall-clock adjustment is enforced in this code.
That is a condition for future exactness claims, not a reproduced bug in this
audit. Benchmarking monotonic in-memory TTL against persisted UTC TTL must
state which semantics are being compared.

### Checkpoint cost and global exclusion

`checkpoint` acquires every shard write lock in the same order as transactions,
samples time, gathers all live values, serializes a full snapshot, and retains
the locks while writing and synchronizing the replacement. The journal writes
and syncs `checkpoint.tmp`, renames it to `state.wal`, and syncs the containing
directory (`src/durable.rs:218–247`; `src/journal.rs:133–154`). This is a global
pause and additional snapshot memory proportional to the live encoded state.
It is not an incremental persistence frontier or background compaction model.

## 6. Cost ledger for fair prototype experiments

Let `L` be query hashing cost, `N` the declared transaction key count, `m` its
distinct shard count, `C_j` shard capacity, `n_j` its resident count, `X` the
number of removed records, and `B` serialized payload bytes. These are source
derived asymptotic costs, excluding caller callback/destructor time and lock
waiting. Hash-table expectations assume a suitable hash distribution.

| Operation | Main work | Retained / temporary metadata |
| --- | --- | --- |
| Ordinary read | `O(L + 1)` expected; one read lock; clock read only for TTL | No per-read retained node |
| Prepared read | `O(1)` expected lookup; same lock / TTL test | One query reference, shard reference, hash per stored handle |
| Single update / replacement | `O(L + 1)` expected, amortized resizing; one write lock | Per-record deadline; constant shard lower-bound update |
| Sweep with no due bound | `O(min(budget,S))` lock / bound checks | One shared sweep cursor |
| Sweep due shards `J` | `O(sum(C_j for j in J) + X)` plus destructors | Temporary `Vec` of removed records; no renewal backlog |
| Known-key transaction | `N` hashes; `O(N^2)` duplicate check; `O(N log N)` sort; lookup and apply passes; `m` write locks | Lock / retirement vectors sized from `N` |
| Durable mutation | Above plus serialization/checksum of `B`, WAL writes, and shared batch sync | Owned encoded record in pending queue |
| Checkpoint | Scan all shard capacities, encode live state, write/sync/rename/sync | Global write locks, operation references and encoded snapshot |

All-hash-collision lookup can degrade to linear work; arbitrary user-defined
hashing, equality, serializers, and destructors can dominate the table cost.
Avoid reporting expected hash-table bounds as unconditional worst-case bounds.

## 7. Reproduction and existing validation

No compiler/test execution was performed by this source-audit worker. The
parent session manages toolchain provisioning and experiments. From a checkout
of the fixed SHA with Rust 1.100.0 and the locked dependencies available:

```sh
cargo +1.100.0 test --no-default-features --locked
cargo +1.100.0 test --all-features --locked
cargo +1.100.0 clippy --all-targets --all-features --locked -- -D warnings
```

Relevant focused invocations:

```sh
cargo +1.100.0 test --locked --test state
cargo +1.100.0 test --locked --test linearizability
cargo +1.100.0 test --all-features --locked --test persistence
cargo +1.100.0 test --all-features --locked --test crash
```

Existing tests cover non-`Clone` native payloads, logically absent expired
entries, renewal without a stale timer backlog, panic-before-publication,
duplicate transaction keys, competing claim/consume, opposite-order
transactions, a blocked read crossing expiry, hash collisions, growth against
a sequential model, destruction after sweep unlock, and prepared-read behavior
(`tests/state.rs`). The real-history checker uses 3 threads, two keys, 64 seeds,
and shard counts 1/4/256; it models ordinary reads, puts, claim, consume,
compare, swap, and read-pair transactions, **without TTL**
(`tests/linearizability.rs:10–19, 169–227`). It is a finite sampled history
check, not exhaustive weak-memory verification.

Persistence tests cover reopen, expired overwrite, checkpoint state and
poisoning. Journal/committer tests cover torn tails, corrupt complete frames,
real write failures, group sync, ownership release, and acknowledgements that
survive forced child-process termination. The process-kill tests do not emulate
hardware power loss (`tests/crash.rs`; root `README.md`).

## 8. Conclusions for the research boundary

The directly demonstrated optimization opportunity is reducing cleanup work
for sparse expirations without worsening high-frequency renewal, non-TTL reads,
native-value layout, or the no-stale-timer-space property. The baseline's
per-record deadline plus conservative shard minimum is already a limited
space/time unification and must be included in the comparison, not described
as a fully separate timer subsystem.

The remaining coordinates have different meanings:

- Key identity chooses which record is requested.
- Deadline determines whether that record can be observed at a sampled time.
- Lock ownership guarantees borrow lifetime and isolation during replacement.
- Commit tickets certify a durable WAL prefix.
- Group membership, generation invalidation, historical snapshots, and
  metadata-only renewal are absent capabilities, not baseline optimizations.

A shared mathematical predicate may describe these together, but the source
does not support assuming their maintenance operations are interchangeable.
No confirmed correctness defect was found in this bounded audit. The scan
amplification, write-lock span during sync, missing deadline-only update, and
all-shard checkpoint pause are concrete costs / scope limitations supported by
the inspected implementation.

## Fixed-source links

- [Store implementation](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs)
- [Durable store](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/durable.rs)
- [Group committer](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/commit.rs)
- [Journal](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/journal.rs)
- [State tests](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/tests/state.rs)
- [History checker](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/tests/linearizability.rs)
- [Persistence tests](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/tests/persistence.rs)
- [Process-kill tests](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/tests/crash.rs)
