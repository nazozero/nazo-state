# Engine design

The current Rust candidate uses a byte record contract and typed accessors. The implementation and physical alternatives are documented with their measurements. The sections below preserve the earlier native design used by the historical benchmarks. [Data contract](../integration/data-contract.md) · [Physical design and adoption review](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-engine/README.md)

## Historical native candidate

The candidate retains F9's production architecture. Source selection and
performance qualification are separate; see [convergence](../convergence/README.md),
[results](../performance/results.md), and acceptance (`nazozero/benchmarks`, `nazo-state/`).

## Lookup and native ownership

`Store<K,V,S = RandomState>` owns a fixed power-of-two array of independently
locked inline `hashbrown::HashTable<Record<K,V>>` tables. Each record has its
cached 64-bit hash, native key/value and optional monotonic deadline. Defaults
are 256 shards and `ahash::RandomState`. The process obtains seed material
from the operating system and derives keys for each store. The table uses
hashes for routing and still checks key equality. Applications with an
explicit `std::hash::RandomState` type can supply it to
`Store::with_hasher_and_shards`. WAL records contain logical operations,
so recovered keys are hashed by the instance that opens the store.

An ordinary lookup hashes the query once, routes using bits starting at bit 32,
takes one shard read lock, checks full key equality, and reads the clock only
for an entry with a deadline. A callback borrows the native value. There is no
transaction registry, global gate, clone, serialization, or per-read Arc update.

`prepare_read` retains the query, hash and originating shard reference, not an
entry pointer or lock. Every call checks the current entry and TTL. Its setup
and handle memory are separate costs. Keys and queries must keep stable Hash/Eq
identities. Native values can contain arrays, Vec, Box or other owned types;
their allocation, movement and destruction costs remain real. Structural table
changes do not preserve value addresses.

## Mutations and transactions

Single-key mutations reuse their safe lookup index. Transactions hash declared
keys once, reject duplicates, sort/deduplicate affected shards, take their write
locks in increasing order, and then observe one TTL instant. The FnOnce callback
returns staged changes. Publication retains the complete lock set.

Saved indices remain valid only until insertion/removal in that shard; later
changes re-probe after such a structural mutation. The staged Change array
retires replaced values, while actual removed records use a lazily allocated
vector. Normal publication releases every lock before synchronous retirement.
Rejected `insert_if_absent` values also drop after unlock. Unwind/commit-error
paths have a narrower contract: user Hash/Eq/Drop must not panic or re-enter.

Ordinary operations lock only their shard. Read-only transactions keep the
existing exclusive declared-key path. No rejected read-intent, prefix-release,
reverse-release, outline, alternate-hash or other candidate is included.

## TTL and explicit maintenance

Logical expiration is exact under the relevant lock. Each shard's atomic
earliest-deadline summary is conservative; finite timestamps saturate below
a distinct no-expiry sentinel. Write locks serialize lowering and upward repair.
Renewal/deletion may leave an early summary, causing extra scans, never delayed
logical expiry.

An unready sweep observes only the scalar. A due shard takes its write lock,
rechecks, scans exact deadlines, recomputes the survivors' minimum, unlocks and
destroys removed owners synchronously. Cost is O(shard positions + capacity of
due shards); the budget is not a time limit. There is no stale timer queue.

`set_expiration` changes a live value's deadline without cloning/moving it.
It never revives expired entries. Persistent changes encode a complete Put, or
Delete for an already elapsed new deadline. `WriteStore` completes the OS write
before publication; `DurableStore` additionally synchronizes it. Write success
alone is not stable-storage confirmation; see [Reliability contracts](../operations/reliability.md).
`shrink_to_fit` explicitly shrinks each table using cached hashes; it can block,
allocate, move records and make later growth costly. It is not automatic or
globally atomic and does not remove expired residents.

## Persistence

Embedded stores and the TCP service use one commit coordinator per WAL.
Writers reserve frame order under the affected shard guards. Each checksummed
frame advances the sequence by one. The I/O leader commits a contiguous prefix
and releases the coordinator lock during I/O so later writers can queue.

Embedded callers publish after the OS write for `WriteStore` and after sync
for `DurableStore`. The TCP service can publish before I/O and gate replies
on the selected acknowledgement policy. On Linux, overlapping permanent
puts can form a group before taking the same shard guard.

An online checkpoint records a WAL position under each stripe's read guard.
It projects newer operations from the WAL onto the corresponding stripes
before publishing the snapshot. See [Reliability contracts](../operations/reliability.md).

Append/checkpoint I/O errors poison the coordinator. Leader unwinding returns
ownership, marks failure and wakes followers. Encoding errors before append do
not poison it. Recovery rejects invalid complete frames and truncates only an
incomplete final append; no partially recovered Store is returned. A stable lock
inode protects directory ownership across WAL replacement.

Persisted deadlines use absolute UTC across restarts and monotonic time during
operation. The wall clock and key/value schema must remain trustworthy. CRC32
detects accidental damage; it does not authenticate a hostile file editor.
Open, WAL initialization and checkpoint replacement synchronize the necessary
directory entries. The final open-path repair also resynchronizes parent names
after an earlier failed directory-creation attempt.

## Assurance boundaries

The core crate forbids unsafe code. The Linux support crate confines the OS calls for checkpoint writeback and anonymous page population. When allocating a large byte payload, it samples the residency of one interior page and can ask Linux to populate the full pages about to be initialized. The caller still initializes every byte. The store retains no page pool.
Blocking, callbacks, allocation, growth and destruction are actual costs.
Correctness tests include finite concurrent histories and process-kill recovery;
they are not weak-memory proofs, wait-free guarantees or physical power-loss
certification. See [semantics](../milestones/native-semantics.md) and [audit](../convergence/AUDIT.md).
