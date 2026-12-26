# Embedded Rust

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

Use `nazo_state::DecimalI64` for the canonical ASCII representation accepted by RESP counters. A named memory collection can use `db.collection::<str, DecimalI64>("counts")`. On a persistent store, `db.typed::<str, DecimalI64>()` can read and update the same counter bytes that the TCP service opens from that directory. On a hit the callback receives the decoded integer, and an update can publish `Change::Put { value: DecimalI64(next), expires_at }`. The primitive `i64` codec writes eight little-endian bytes. [Wire contract](data-contract.md)

Use `db.bytes(name)` for raw access and `db.collection::<K, V>(name)` for a typed collection. The typed handle reports encoding and decoding errors through `io::Result`. Open handles during initialization. Each handle shares its collection directly, so operations skip the name registry. Each named collection accepts one declared Rust codec pair and grants explicit access to its raw bytes. A standalone `ByteStore::default()` offers the same byte operations. Callbacks borrow under shard locks and must finish before re-entering the same store.

Integer codecs use fixed-width little-endian bytes. Strings use UTF-8 and validate on typed read. Byte sequences use their contents verbatim. Enable `postcard-codec` and use `Postcard<T>` for Serde records. It decodes an owned `T` on each selected read. Implement `Codec` for custom key identity, borrowed fields or application-specific versioning. A codec may return an owned buffer, a stack array, or a view borrowing the input. A typed read invokes the decoder only for a hit. Multi-key snapshots support decoding just the selected positions. A write through the raw interface can create bytes that a typed reader rejects.

Rust object addresses, capacity, custom destructors and application-defined equality have no persisted representation here. A record is identified by its encoded key, including its length. Formats that admit several encodings for a logically equal key must canonicalize keys before writing. Applications control their schema on reopen and across host languages.

## Atomic operations and expiration

`update` runs the callback with the current live value under the shard write guard. `transaction` locks its distinct keys in shard order, observes one time after acquiring the locks, and publishes all staged changes together. For runtime key lists, `ByteStore::transaction_dyn` and `PersistentStore::transaction_dyn` allow up to 64 distinct keys; the callback returns one change per key or an error. On persistent stores this produces one recoverable write set. A rejected or panicking callback preserves the previous state. `replace_many_slice` accepts up to 64 submitted positions and uses the last value for a repeated key. `read_many_dyn` preserves input order and repeated positions.

`ttl` distinguishes a missing key, a permanent key, and a remaining lifetime. Deadlines are exclusive. Reads immediately respect expiration. `sweep_budget` reclaims expired resident entries from a bounded number of shard positions, and `shrink_to_fit` releases excess table capacity after sustained deletion. Each store has independent state.

## Embedded command sessions

The server package exposes `EmbeddedCommands::memory`, `::write` and `::sync` over a host-owned native store. Independent connections created by `connect` share command semantics, stored values and waiter notifications. Connections keep their own selected database and WATCH/MULTI state. In-process callers can pass binary command arguments with `command` or a borrowed wire frame with `request`. Both calls share session dispatch with TCP and return encoded RESP replies. TCP owns socket I/O, pipeline scheduling and backpressure. For native values and borrowed reads, call the store directly. Native calls bypass the command session, including its ACL and protocol accounting. Native database identifiers remain sparse 64-bit values.

## Platforms and browser WebAssembly

The memory engine requires Rust std and 64-bit atomics. Its indexes and logical
counts can exceed the addressable memory of a 32-bit host. Keep individual
allocations within the target's limits. Persistence and the RESP server still
require 64-bit targets. Cross-compilation checks cover Android, iOS and
OpenHarmony on ARM64. Test filesystem durability on the deployment device.

For a browser, compile a Rust application for `wasm32-unknown-unknown`.
The core uses Web Crypto for hash seeds and web-time for clocks on this target.
Use `web_time::Instant` for absolute deadlines. Keep each store in a single
window or worker with Web Crypto and performance.now available. Data lives
only for the lifetime of the instance. The JS example copies bytes across the
WebAssembly boundary. Rust callbacks can still borrow values inside Wasm.

Run the [example](../../crates/nazo-state/examples/browser.rs) from the repository
root with a wasm-bindgen CLI matching the wasm-bindgen version in Cargo.lock.

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked -p nazo-state --example browser --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/web target/wasm32-unknown-unknown/debug/examples/browser.wasm
cp crates/nazo-state/examples/browser.html target/web/
python3 -m http.server 8789 --bind 127.0.0.1 --directory target/web
```

Open [the smoke test](http://127.0.0.1:8789/browser.html). It checks binary
values, deletion and expiry. See the [JS calls](../../crates/nazo-state/examples/browser.html)
for the synchronous put, get and delete API after asynchronous initialization.
