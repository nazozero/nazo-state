# nazo-state

A native typed embedded state engine in Rust. Borrow values directly, update
keys atomically, attach monotonic deadlines, and commit changes across a declared
set of keys. Optional `DurableStore` persistence syncs complete transactions before returning
success. Explicit `WriteStore` instead writes complete transactions to the OS
before publication and offers a separate durable prefix barrier.

The crate does not require an async runtime, server framework, Redis protocol or
application-specific data model. It forbids `unsafe` in its own implementation.

Nazo-State requires a 64-bit address space. The primary targets are x86_64 and
AArch64. Other 64-bit architectures require separate qualification.

## Named in-memory collections

Create one engine, declare the key and value types, and share each handle with workers.

```rust
use nazo_state::NazoState;
struct User { name: String }
struct Session(u64);

let db = NazoState::new();
let users = db.open::<u64, User>("users");
let sessions = db.open::<String, Session>("sessions");
let cache = db.open::<[u8], [u8]>("cache");
users.insert(7, User { name: "Ada".into() });
sessions.insert("browser".into(), Session(7));
cache.set(b"ready", b"yes");
assert!(users.read(&7, |u| u.is_some_and(|u| u.name == "Ada")));
assert_eq!(sessions.remove("browser").unwrap().0, 7);
```

Use `[u8], [u8]` when keys and values are binary content. Use native types when
their Rust representation matters. For example, `Vec<u8>, Vec<u8>` stores the
original vectors, exposes `&Vec<u8>` on reads and transfers ownership on removal.
The compiler selects the concrete handle at declaration. Existing `collection`
and `bytes` calls share the same named handles as the corresponding `open` calls.

Both collections support `insert`, `read` and `remove`. Insert returns the
previous live value. Read borrows under the shard lock. Remove returns ownership.
A repeated declaration in the same engine
reuses the collection. Conflicting declarations panic. Atomic operations apply
within one collection. Registered types must be Send + Sync + 'static. Standalone
Store remains available for local and borrowed types. Use MemoryMap for code
generic over the two representations. Read callbacks must not re-enter the store.

For binary content, each shard selects a record width while its table is small. Narrow records fit
in a bucket. Wider records use one allocation per live key. Large values own
a separate buffer that can be moved out. Deadlines remain exact monotonic
instants. Use `replace_many` or `read_many_dyn` when several keys must be
published or observed atomically.

## Sharded byte storage

For **single-key byte state on Linux**, enable the `sharded-bytes` feature
and open a dedicated local directory with `nazo_state::sharded_bytes::open(path)`.
This entry point defaults to eight independent shards. A successful put or delete
has updated memory and entered its shard's bounded queue. Handle `WriteError::Full`
before treating a write as accepted. Independent live shards can recover to
different points after a crash. To recover a single whole-store cut, use
`save_checkpoint` and `Engine::restore_checkpoint` with a fresh destination.
Live recovery can discard the suffix beginning at a damaged WAL record.
Under the default OS-managed policy, a shard flush synchronizes the current WAL
and any snapshot it publishes during that call. Earlier OS-managed snapshot
generations retain their original durability. Use the explicitly saved archive
when an application requires a verified whole-store recovery point.
Typed values, TTLs and multi-key transactions use the typed store APIs described below.
See the [byte-store contract and example](crates/nazo-shard-persistence/README.md).

## Native memory store

```rust
use nazo_state::{Change, Store};
use std::time::{Duration, Instant};

let state = Store::<String, u64>::new();
state.insert("counter".into(), 0);

let count = state.update("counter".into(), |entry| {
    let next = entry.map_or(1, |e| *e.value + 1);
    (Change::set(next), next)
});
assert_eq!(count, 1);
assert_eq!(state.read("counter", |value| value.copied()), Some(1));

let deadline = Instant::now() + Duration::from_secs(30);
assert!(state.insert_if_absent("claim".into(), 7, Some(deadline)));
assert!(!state.insert_if_absent("claim".into(), 8, Some(deadline)));
assert_eq!(state.remove("claim"), Some(7));
assert_eq!(state.remove("claim"), None);

// Physical cleanup can be driven by any host. Logical expiration is immediate
// whether or not this is called. The budget is shard positions, not elapsed time.
let reclaimed = state.sweep(16);
```

`K` and `V` are native Rust types. Memory storage does not require `Clone`, Serde,
or a conversion to bytes. Reading a large value through `read` borrows its original
allocation for the closure's duration. Mutations move a new value into the store;
they do not serialize it. An application can choose an enum for heterogeneous
values.

Value layout is also native. For example, `Store<[u8; 16], [u8; 64]>` keeps a
fixed-size payload directly in its table record, whereas `Store<[u8; 16], Vec<u8>>`
keeps an owned dynamic allocation. Both use the same engine and ordinary read
API. The fixed-size representation can avoid a payload allocation and pointer
indirection; its measured benefit is reported separately because applications
with variable-length values cannot assume that representation.

For repeated reads of a known key, prepare the query once:

```rust
use nazo_state::Store;
let state = Store::<String, u64>::new();
let counter = state.prepare_read("counter");
state.insert("counter".into(), 7);
assert_eq!(counter.read(|value| value.copied()), Some(7));
state.insert("counter".into(), 8);
assert_eq!(counter.read(|value| value.copied()), Some(8));
```

The handle keeps the randomized hash and a reference to its originating shard;
it does not cache the value, retain a lock, register a key or allocate a map node.
Every read still checks the current entry and expiration. The query's identity
must remain stable. `DurableStore::prepare_read` also checks journal health.
Preparation and handle storage have a cost, so prepared reuse is measured
separately from ordinary lookup and is not substituted for it in comparisons.

For a runtime-sized list of keys, `read_many_dyn` makes one atomic observation.
The callback receives 0–64 borrowed positions in request order, including misses
and duplicates. Use `transaction([..], ...)` for statically declared read/write
transactions. Single-key reads and prepared handles retain their direct path.

For an atomic write over 0–64 owned positions, use `replace_many_owned` or
`remove_many_owned`. Replacement takes the last value for each equal key and
clears its TTL. Removal counts each distinct live key once.

```rust
use nazo_state::Store;
let db = Store::<String, u64>::new();
db.insert("a".into(), 7);
let count = db.read_many_dyn(&["a", "missing", "a"], |entries| {
    entries.iter().flatten().count()
}).unwrap();
assert_eq!(count, 2);
```

## Multi-key transactions

```rust
use nazo_state::{Change, Store};

let balances = Store::new();
balances.insert("left", 100u64);
balances.insert("right", 0u64);

let transferred = balances.transaction(["left", "right"], |entries| {
    let left = *entries[0].unwrap().value;
    let right = *entries[1].unwrap().value;
    if left < 10 {
        return ([Change::Keep, Change::Keep], false);
    }
    ([Change::set(left - 10), Change::set(right + 10)], true)
}).unwrap();
assert!(transferred);
```

All declared keys are protected together, including against ordinary reads and
writes. Only affected shards are locked, in a fixed order. Duplicate keys are
rejected. Callbacks run once and return staged changes; a callback panic applies
none of those changes. Updates through interior mutability or external aliases
are outside that guarantee.

Callbacks must not re-enter the same store. A blocking callback keeps its locks
for that duration. `Hash`, `Eq` and destructors must not panic or re-enter. See
the full [semantic contract](docs/semantics.md).

## Optional synchronous persistence

Enable the `persistence` feature:

```toml
[dependencies]
nazo-state = { git = "https://github.com/nazozero/nazo-state", features = ["persistence"] }
```

```rust,ignore
use nazo_state::{Change, DurableStore};

let state = DurableStore::<String, Vec<u64>>::open("./state")?;
state.insert("work".into(), vec![1, 2, 3])?;
state.transaction(["work".into(), "done".into()], |entries| {
    let output = entries[0].map(|e| e.value.clone()).unwrap_or_default();
    ([Change::Delete, Change::set(output)], ())
})?;
state.checkpoint()?;
# Ok::<(), std::io::Error>(())
```

Persistent keys and values require Serde. Opening the store replays its journal
into native memory before serving reads. Allow RAM for the full live dataset,
table capacity and temporary replay allocations. Journal size alone does not
predict peak memory. Each `DurableStore` journaled mutation syncs one complete
record before publication.
Concurrent callers can share one sync through caller-driven group commit: each
waits until its own complete record has been synchronized. No background writer,
flush timer or enqueue-only acknowledgment is used.
Recovery rejects corrupt complete records and discards only an incomplete final
append. Checkpoints atomically replace history with a synced live snapshot.

On Linux, embedded `DurableStore::open` and `open_with_shards` create a new directory
with four independent data lanes. Each transaction, including a multikey change,
occupies one frame. Success requires both durable data and a durable certificate
for the contiguous transaction prefix. A caller can therefore wait for an
earlier transaction on another lane. Each active lane reserves data in 1 MiB
increments and maintains a separate proof file. A store with this layout can be
reopened by either persistent handle in a version that supports it. Back up the
entire directory with the writer closed. Older releases cannot read this layout.
Existing directories retain their format. New Write directories, fixed-clock and
explicit byte openers, and the Linux service still create the single journal.
The explicit parallel opener remains available.

With the `fixed-clock` feature, embedded callers with `Vec<u8>` keys and values
can select `open_bytes_with_shards_and_clock` for large checkpoints. It reads
in 64 KiB increments and stages each complete transaction before applying it.
Allow memory for the live state, all operations in the current frame, and the
largest individual operation. Both persistent Linux service modes use the
generic opener.

**Generic Sync reopen for exclusive native objects remains blocked.** During
replay a later Put can deserialize a second owner while the earlier value still
holds the same OS resource. Even a normal TTL renewal can produce that history.
See the [recovery boundary and independent candidate checks](docs/convergence/INTEGRATION.md#20801-follow-up-candidate).

A journal append or checkpoint I/O error makes the handle unusable until reopened;
the failed operation may already be durable. Encoding errors before append do
not poison the journal. One writer owns a directory. Persisted TTLs use absolute UTC
deadlines across restarts and require a trustworthy wall clock. If the clock
moves backward before reopen, an earlier Put can become live again even after a
sweep. A later durable Delete or a checkpoint omitting the key removes that
recovery basis. Persistence has
been exercised on Linux/ext4; other platforms must support file and directory
sync plus atomic replacement to meet the same contract.

For instance-level Write, precise prefix barriers, failure semantics and service
configuration, see [Reliability contracts](docs/RELIABILITY.md). Existing
`DurableStore` and the service directory argument retain their Sync meaning.

## Explicit maintenance

In Memory mode, `Store::ttl(&key)` and `ByteStore::ttl(key)` return the remaining
lifetime under shared protection. A missing or expired key returns `None`, a
permanent key returns `Some(None)`, and a live deadline returns
`Some(Some(duration))`. Use `ByteStore::expiration` for an absolute deadline.
`WriteStore::ttl` and `DurableStore::ttl` accept borrowed keys and return the
same states in an `io::Result`. A failed journal rejects the query.

Use `try_update_expiration` on a memory collection to inspect the live value
and choose its deadline in one atomic operation. The callback borrows the
value and can return an application result. A callback error preserves the
deadline. Native collections keep the original Rust object and its allocation.

`set_expiration(&key, deadline)` changes a live entry's deadline without replacing
its native value; `None` cancels expiration. Missing or expired entries return
false and are never revived. `WriteStore` writes the complete record to the OS
before publication; `DurableStore` additionally synchronizes it. Memory-only
`Store` performs no persistence I/O. Write success alone does not confirm stable
storage; use an explicit prefix barrier or checkpoint when needed.

Both the typed `Store` and `ByteStore` offer `shrink_to_fit()` after a sustained
decrease in key count. For a named byte collection, call
`cache.shrink_to_fit()`. It locks one shard at a time and may
temporarily allocate a smaller bucket array while the old one still exists.
Heap-backed values keep their allocations. Refill can allocate buckets again.
Expiration cleanup uses `sweep()`; the allocator determines when released
pages leave process RSS.

## Linux loopback service

Build the separate `nazo-state-server` workspace member for a bounded RESP2
String/TTL service. Pass a loopback address and connection limit. A third
argument selects synchronous storage in a trusted state directory. Port zero
lets the kernel choose a port. The process prints the bound address when ready.

```sh
cargo +1.100.0 build -p nazo-state-server --release --locked
target/release/nazo-state-server 127.0.0.1:6380 128
# For Sync, start the service with a durable directory:
target/release/nazo-state-server 127.0.0.1:6380 128 ./state
```

The embedded crate is the default workspace member. It has no service or
network dependency. Its default features are empty. The server selects
`fixed-clock`, which enables `persistence` and provides a stable conversion
for absolute deadlines throughout the process lifetime. In Memory and Sync modes, connections
share one store. Each connection stays on one I/O thread and replies in order.
The service uses up to the smaller of the connection limit and the available
CPU parallelism. When workers can be bound to individual CPUs, a worker on the incoming socket's physical core receives a one-connection
load preference when capacity permits. Independent Sync callers can share a WAL sync.
Each caller publishes after its own transaction is covered. Blocking storage work can
delay other connections assigned to that worker. Write uses one inline reactor.

The service supports one database and a bounded RESP2 String/TTL command set.
Atomic `MGET` and `DEL` accept 1–63 keys. Atomic `MSET` accepts 1–31 pairs.
Each RESP bulk string may contain up to 64 MiB. A complete request or encoded
`MGET` reply may contain up to 64 MiB + 64 KiB, including framing. Buffers grow
on demand; a large transfer needs memory on both peers. Connection limits do
not cap dataset memory. The native API has no RESP bulk limit.

At open, the native store and loopback service use eight lock shards when the
process has one available CPU. Both use 256 lock shards when more than one CPU is available
or when the CPU budget is unknown. Explicit shard
constructors keep the requested count.
The byte backend with per-shard files keeps its separate on-disk layout.

The Memory service holds each binary key and value in one owned allocation. Equal-length replacements reuse that allocation. Removing a key releases its row; process PSS can remain high when the allocator retains freed pages.

## Phase-one milestone

The product owner selected the implementation at `726dd6b3` for the main
branch and accepted its disclosed regressions for this engineering milestone.
The final U and V decisions cover `ce961375` (#76). The G1 audit covers the
bounded native writes and their service integration. Full production release
and direct replacement of Kevy Embedded, Redis and Valkey remain unqualified.
The [milestone report](docs/milestones/phase-one.md) records the adopted scope,
independent verdicts, adverse results and outstanding work.

[Performance evidence](docs/results.md) preserves both the CNB near-parity read
result and the separate same-process read deficit, as well as write advantages
and unfavorable tail observations. These are historical results bound to their
own source, executable and measurement protocol, not scores for a rebuilt final
candidate.

- [Engine design](docs/design.md) and [semantic contract](docs/semantics.md)
- [Convergence decisions](docs/convergence/README.md) and [evidence lineage](docs/convergence/INHERITANCE.md)
- [Correctness and security review](docs/convergence/AUDIT.md)
- [Reproducible acceptance](acceptance/README.md) and [Codex/V handoff](docs/convergence/HANDOFF.md)

## Build and test

```sh
cargo +1.100.0 test --no-default-features --locked
cargo +1.100.0 test -p nazo-state --features persistence --locked
cargo +1.100.0 test --workspace --all-features --locked
cargo +1.100.0 test --workspace --all-features --release --locked
cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
```

The candidate is pinned to Rust **1.100.0**, Edition 2024. Retain the lockfiles
and record the actual compiler and executable identities for each new run.

Correctness checks include a sequential model, real concurrent history
linearizability checks, competing single-use claims and consumption, multi-key
isolation, callback panics, expiration races, torn journal tails, checksum
failures, I/O errors, checkpoint replacement and acknowledged child-process
commits recovered after forced termination. Process-kill tests do not simulate
hardware power loss.
