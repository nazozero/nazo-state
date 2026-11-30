# nazo-state

A native typed embedded state engine in Rust. Borrow values directly, update
keys atomically, attach monotonic deadlines, and commit changes across a declared
set of keys. Optional persistence syncs complete transactions before returning
success.

The crate does not require an async runtime, server framework, Redis protocol or
application-specific data model. It forbids `unsafe` in its own implementation.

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

For an atomic observation that cannot change any key, use `read_many`:

```rust
use nazo_state::Store;
let balances = Store::<String, u64>::new();
balances.insert("left".into(), 90);
balances.insert("right".into(), 10);
let total = balances.read_many(["left", "right"], |entries| {
    entries.into_iter().map(|entry| *entry.unwrap().value).sum::<u64>()
});
assert_eq!(total, 100);
```

The callback borrows one consistent observation under shared shard locks, with a
common expiration instant. Queries may repeat and do not transfer key ownership.
Use `read` for a single key and `transaction` when the callback may change state.
`DurableStore::read_many` checks journal health before and after the observation;
it does not append a journal record. A queued writer can still delay new readers.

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

Persistent keys and values require Serde. Reads remain native. A successful
mutation has written and synced one complete journal record before publication.
Concurrent callers can share one sync through caller-driven group commit: each
waits until its own complete record has been synchronized. No background writer,
flush timer or enqueue-only acknowledgment is used.
Recovery rejects corrupt complete records and discards only an incomplete final
append. Checkpoints atomically replace history with a synced live snapshot.

A journal append or checkpoint I/O error makes the handle unusable until reopened;
the failed operation may already be durable. Encoding errors before append do
not poison the journal. One writer owns a directory. Persisted TTLs use absolute UTC
deadlines across restarts and require a trustworthy wall clock. Persistence has
been exercised on Linux/ext4; other platforms must support file and directory
sync plus atomic replacement to meet the same contract.

## Research and measurements

[Benchmark results](docs/results.md) retain the key measured outcomes, including
the ordinary-read and synchronous-write deficits. The full-engine benchmark
and research programs use pinned dependencies. Frozen research campaigns retain
their source-bound plans, raw results and audit evidence under `research/`;
each handoff states its completed scope, rejected candidates and reproduction
limits.

- [Engine design](docs/design.md) and [semantic contract](docs/semantics.md)
- [Reference source study](docs/reference-engines.md) and [concurrency research](docs/concurrency-research.md)
- [Benchmark reproduction](benchmarks/README.md) and [candidate experiments](experiments/README.md)
- [Implementation review](docs/review.md) and [persistence review](docs/persistence-review.md)
- [Read-only coordination study](research/33-read-intent-round10/COORDINATION.md)

## Build and test

```sh
cargo test --no-default-features --locked
cargo test --all-features --locked
cargo clippy --all-targets --all-features --locked -- -D warnings
```

The project uses Rust 1.100.0, as pinned in `rust-toolchain.toml`. The lockfiles
record the exact dependencies used in the experiments.

Correctness checks include a sequential model, real concurrent history
linearizability checks, competing single-use claims and consumption, multi-key
isolation, callback panics, expiration races, torn journal tails, checksum
failures, I/O errors, checkpoint replacement and acknowledged child-process
commits recovered after forced termination. Process-kill tests do not simulate
hardware power loss.
