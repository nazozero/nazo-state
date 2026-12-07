# Nazo-State

Nazo-State stores binary keys and values in process and serves the same data model over TCP. Rust applications can borrow bytes directly or open a typed view. The memory, Write and Sync modes use the same physical table. The optional Linux `sharded-bytes` deployment has an independent asynchronous recovery contract.

## Embedded Rust

```rust
use nazo_state::NazoState;

fn main() -> std::io::Result<()> {
    let db = NazoState::new();
    let users = db.collection::<u64, str>("users");
    users.set(&7, "Ada")?;
    assert!(users.read(&7, |name| name == Some("Ada"))?);

    // A second interface to the same bytes, in the same named collection.
    let raw = db.bytes("users");
    assert!(raw.read(&7u64.to_le_bytes(), |value| value == Some(&b"Ada"[..])));
    Ok(())
}
```

Open handles during initialization. Each handle shares its collection directly, so operations skip the name registry. Each named collection accepts one declared Rust codec pair and grants explicit access to its raw bytes. A standalone `ByteStore::default()` offers the same byte operations. Callbacks borrow under shard locks and must finish before re-entering the same store.

Integer codecs use fixed-width little-endian bytes. Strings use UTF-8 and validate on typed read. Byte sequences use their contents verbatim. Enable `postcard-codec` and use `Postcard<T>` for Serde records. It decodes an owned `T` on each selected read. Implement `Codec` for custom key identity, borrowed fields or application-specific versioning. A codec may return an owned buffer, a stack array, or a view borrowing the input. A typed read invokes the decoder only for a hit. Multi-key snapshots support decoding just the selected positions. A write through the raw interface can create bytes that a typed reader rejects.

Rust object addresses, capacity, custom destructors and application-defined equality have no persisted representation here. A record is identified by its encoded key, including its length. Formats that admit several encodings for a logically equal key must canonicalize keys before writing. Applications control their schema on reopen and across host languages.

## Atomic operations and expiration

`update` runs the callback with the current live value under the shard write guard. `transaction` locks its distinct keys in shard order, observes one time after acquiring the locks, and publishes all staged changes together. A rejected or panicking callback preserves the previous state. `replace_many_slice` accepts up to 64 submitted positions and uses the last value for a repeated key. `read_many_dyn` preserves input order and repeated positions.

`ttl` distinguishes a missing key, a permanent key, and a remaining lifetime. Deadlines are exclusive. Reads immediately respect expiration. `sweep_budget` reclaims expired resident entries from a bounded number of shard positions, and `shrink_to_fit` releases excess table capacity after sustained deletion. Each store has independent state.

## Recovery and deployment

| Entry point | When a mutation returns successfully |
|---|---|
| `ByteStore` and memory-backed typed handles | The change is visible in memory. |
| `WriteStore` | The full transaction frame has reached the operating system and the change has been published. `written_prefix()?.sync()?` confirms a completed prefix. |
| `DurableStore` | The complete transaction is synchronized before publication. Reads on independent shards may proceed during a commit. |
| Linux `sharded_bytes::open` | The single-key update is visible and admitted to its bounded per-shard queue. Independent shards may recover different prefixes. A saved checkpoint represents a whole-store cut. |

For Write and Sync, enable `persistence` on a 64-bit target. Open one directory per instance and use `Arc::new(WriteStore::open(path)?).typed::<K,V>()` when typed access is needed. Both modes recover byte operations from complete checksummed frames. Absolute persisted deadlines assume a trustworthy wall clock across restarts. A terminal journal I/O error requires closing and reopening the handle. An operation returning an I/O error may already have reached durable storage. Checkpointing holds the shard guards through replacement of the journal. [Reliability contracts](docs/RELIABILITY.md)

**Existing directories.** A directory created with the previous byte key/value WAL schema can be reopened with the same byte schema. Previous generic directories have no reliable type identifier in the WAL. For any other schema, open the directory with the original binary and types, export the logical records and deadlines, then write their new encodings to a fresh directory. An application that must coordinate multiple keys should preserve transaction boundaries during switchover.

Python and Node.js can run the volatile byte table in process using the same `wasm32-wasip1` reactor. Its current bindings implement get, set and delete. Their host/guest copies and ownership rules are documented with working examples. [Embedded WASI hosts](crates/nazo-state-wasi/README.md)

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

The Memory service stores short key/value pairs inline when they fit the active row width. Larger values can retain their own buffer, and long keys use the long-row representation. Removing a key releases its row. Allocator retention can keep process PSS above the live dataset size.

[Architecture, measurements and adoption review](research/encoded-engine/README.md)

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
