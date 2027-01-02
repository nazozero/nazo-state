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

## Disk-resident values

Enable the optional `disk` feature on Unix or Windows. Open one dedicated
directory per store and share the handle between typed and native callers.

```rust
use nazo_state::{DecimalI64, DiskStore, TypedStore, native::Native};
use std::sync::Arc;

fn main() -> std::io::Result<()> {
    let store = Arc::new(DiskStore::open("counts.disk")?);
    let counts = TypedStore::<str, DecimalI64, _>::from_bytes(Arc::clone(&store));
    let db = Native::new(store.as_ref());
    counts.set("visits", &DecimalI64(40))?;
    assert_eq!(db.incr(b"visits", 2)?, 42);
    assert_eq!(counts.read("visits", |n| n)?, Some(42));
    Ok(())
}
```

Keys, offsets, lengths, checksums and deadlines stay in memory. With
`DiskStore::open`, selected values come from the file, which the OS may cache.
`DiskStore::open_tiered("counts.disk", 64 << 20)` uses the same file format and
adds a 64 MiB read cache. Zero disables it. Both choices require an exclusive
directory. Close one handle and all its clones before changing modes or
opening the directory with the [TCP service](../operations/server.md#disk-and-tiered-storage).

The cache retains verified encoded values. A repeated hit gives the entry a
second chance during eviction. Replacing a hot key updates its cached version.
Larger-than-budget values and scans bypass admission. `cached_bytes()` counts
payload only. `memory_usage()?.allocated_bytes` estimates the index, keys,
cache allocations and cached payload in constant time. Allow extra space for
allocator overhead, watches, outstanding snapshots, temporary buffers and
filesystem pages. In both modes overlapping point reads of a value of at
least 64 KiB can share its read and checksum. This does not retain an
oversized value after the readers finish. Purging with `purge_cache()?`, restarting
or compacting leaves a cold cache.

A blind SET or MSET skips the previous value. A TTL change records only
metadata. A typed field edit loads a private copy and appends the replacement
with its prior deadline. Encoded collection edits can rewrite the entire value.
In-place allocation guarantees apply only to resident stores. Finish each
transaction or scan callback before re-entering the store.

One writer appends and syncs each changed batch before publication. Readers
can use the previous index during blind appends. Read-modify-write operations
hold exclusive access through publication. After an append or sync failure,
close all handles and reopen to resolve the last batch. Recovery verifies
each frame and trims only an incomplete tail. Budget temporary memory for
the largest frame.

The embedded handle starts no maintenance thread. Call `store.sweep()?`
periodically off latency-sensitive paths. A sweep checks up to 128 buckets
for expired keys and services up to 128 scheduled hash, set or stream keys.
It checks whether estimated live data occupies less than
half the log on removal of expired rows, on the first sweep after reopening
a nonempty log, or after log growth (at least 64 MiB between growth checks).
Idle expiry can therefore trigger a rewrite even in small databases.

`store.compact()?` forces a rewrite. It snapshots the index, copies the live
prefix, then catches up concurrent writes before switching files.
Up to two additional passes copy large deltas outside the writer guard.
Writers still pause for the index snapshot, final catch-up, sync and
installation. Reserve room for a second file and index. Top-level expiry is
independent of the sweep. The TCP service runs maintenance automatically.

The disk format reserves `state.wal`, `disk.tmp` and `.lock`. Use a separate
directory from memory-backed persistent stores. There is no automatic
migration. The [contract tests](../../crates/nazo-state/tests/disk_contract.rs)
exercise both views, recovery and failure handling. With this feature enabled,
other byte backends can use `EntryRef::borrowed` for the duration of a callback.

With `disk,search`, embedded stores also support hash and JSON indexes.
The durable catalog and document projections share each source update's
commit. Query accelerators use additional RAM and rebuild on demand.
An indexed directory requires a Search-enabled embedded reader. Drop its
indexes before switching to the standalone disk TCP service.

See the [Flutter and Dart package](../../packages/nazo_state/README.md) for native and browser bindings.

### Dart releases

The [release workflow](../../.github/workflows/release.yml) stages
[`nazo_state`](https://pub.dev/packages/nazo_state) and the optional
[`nazo_state_generator`](https://pub.dev/packages/nazo_state_generator) outside
the checkout. Both take the Cargo workspace version. The generator tests
use a local override for the matching runtime. Pub omits the override from
the published package. The runtime bundles its Rust sources, lockfile and the JS, Worker and Wasm
assets from the same browser build as the npm package.

For each package, enable [GitHub Actions publishing](https://dart.dev/tools/pub/automated-publishing)
in its pub.dev admin page for `nazozero/nazo-state` with tag pattern
`v{{version}}`. No stored pub.dev credentials are needed. Pull requests and manual runs with a blank
release tag only validate the packages. Push a matching tag or enter the
exact tag in the release workflow on main after correctness CI passes.
The manual path creates a new tag without moving existing tags and starts
the release workflow on that tag. Both paths publish the tested packages
after the GitHub release succeeds. The final job
checks both versions on pub.dev.

## Atomic operations and expiration

`update` runs the callback with the current live value under the shard write guard. `transaction` locks its distinct keys in shard order, observes one time after acquiring the locks, and publishes all staged changes together. For runtime key lists, `ByteStore::transaction_dyn` and `PersistentStore::transaction_dyn` allow up to 64 distinct keys; the callback returns one change per key or an error. On persistent stores this produces one recoverable write set. A rejected or panicking callback preserves the previous state. `replace_many_slice` accepts up to 64 submitted positions and uses the last value for a repeated key. `read_many_dyn` preserves input order and repeated positions.

`ttl` distinguishes a missing key, a permanent key, and a remaining lifetime. Deadlines are exclusive. Reads immediately respect expiration. `sweep_budget` reclaims expired resident entries from a bounded number of shard positions, and `shrink_to_fit` releases excess table capacity after sustained deletion. Each store has independent state.

## Embedded command sessions

The server package exposes `EmbeddedCommands::memory`, `::write` and `::sync` over a host-owned native store. Independent connections created by `connect` share command semantics, stored values and waiter notifications. Connections keep their own selected database and WATCH/MULTI state. In-process callers can pass binary command arguments with `command` or a borrowed wire frame with `request`. Both calls share session dispatch with TCP and return encoded RESP replies. TCP owns socket I/O, pipeline scheduling and backpressure. For native values and borrowed reads, call the store directly. Native calls bypass the command session, including its ACL and protocol accounting. Native database identifiers remain sparse 64-bit values.

## Platforms and browser WebAssembly

The memory engine needs Rust std and 64-bit atomics. Native persistence
supports 64-bit hosts and 32-bit Linux with threads and file locking. WASI remains memory-only. On 32-bit systems keep
the live dataset, recovery buffers and each allocation within the address
space. WAL file offsets and list indices retain their 64-bit disk representation.
An individual WAL frame must fit usize and a single decoded operation must fit
a host buffer. Oversized images may require a 64-bit host for recovery.

For 32-bit Linux and WebAssembly use `--no-default-features`, adding
`--features persistence` for Linux. The default DiskANN engine requires a
64-bit native target. The browser build includes persistence, time series and
probabilistic structures. Pass `--search` to `tools/build-browser.sh` to add
JSON and non-vector Search. Use WAL files without vector records for portable recovery.

### Linux 32-bit server

The `linux-armv7` (hard-float) and `linux-i686` release archives use glibc,
jemalloc, TLS and the same server defaults as 64-bit Linux except Vector Sets and Search (FT.*).
The service uses 64-bit DiskANN for vector sets and vector search. Embedded browser and ARMv7 Flutter builds can use text, numeric, tag and geo indexes without DiskANN.
Use the matching archive or install the target standard library and GNU cross
compiler, configure Cargo's target linker and run one of these commands.

```sh
python3 -B tools/pgo/release.py --single-tls --target armv7-unknown-linux-gnueabihf
python3 -B tools/pgo/release.py --single-tls --target i686-unknown-linux-gnu
```

For direct Cargo builds of `nazo-state-server` use
`--no-default-features --features server-jemalloc,replication,cluster,sentinel,timeseries,probabilistic,json,disk,tls`.
The release network backend is epoll. The optional io-uring crate has no
prebuilt bindings for these targets. Keep Vector Sets and search indexes out of shared stores,
backups and replication streams when mixing 32-bit and 64-bit servers.

### Cross-platform recovery

The [round-trip check](../../tools/acceptance/cross-recovery.sh) exchanges WAL,
checkpoints and subsequent writes between x86_64, i686 and ARMv7 Linux. It uses
the target linkers and runners configured in [CI](../../.github/workflows/ci.yml).
Android, iOS and OpenHarmony on ARM64 have compile checks. The
[mobile tests](../../tools/acceptance/mobile.sh) run Rust test executables on
an x86_64 Android emulator and an ARM64 iOS Simulator. Both run the tiered
cache tests, including eviction, checkpoint and concurrent replacement.
The recovery tests exchange complete resident store
directories (including checkpoint generations) with the host in both directions
and reopen after a process exits immediately after sync without dropping the store.

On Android and iOS, place the store below an existing, durable app directory.
Opening a writer syncs the immediate parent and all newly created names. It
continues up the accessible ancestor chain until the sandbox denies opening
a higher directory. All sync failures propagate. Android checkpoints require
atomic file exchange (`RENAME_EXCHANGE`) for the first WAL switch because the
sandbox may forbid hard links. The disk format is unchanged. The simulator checks run
standalone Rust binaries. Verify app permissions and power-loss durability
on the deployment device.

Install `@nazozero/nazo-state` with npm. Its single ESM entry includes TypeScript
declarations for windows and dedicated workers. The browser package includes `wasm32-unknown-unknown` and `wasm64-unknown-unknown`.
Both use Web Crypto for hash seeds and web-time for clocks.
Use `web_time::Instant` for absolute deadlines. Keep each store in a single
window or worker with Web Crypto and performance.now available. A plain Store lives
only for the lifetime of its instance. The JS example copies bytes across the
WebAssembly boundary. Rust callbacks can still borrow values inside Wasm.

The [build script](../../tools/build-browser.sh)
uses stable Rust for wasm32 and builds the wasm64 standard library from source
with pinned nightly Rust. Only the wasm64 final module supplies the getrandom
0.3 custom backend, using the same Web Crypto API as wasm32. No dependency
patch or global compiler flags are required. Memory64 enables wider addressing,
but available memory still depends on the browser and device.

Run the [example](../../crates/nazo-state/examples/browser.rs) from the repository
root with Node 24, npm, Python 3.11+ and a wasm-bindgen CLI matching the wasm-bindgen version in Cargo.lock.

```sh
rustup target add wasm32-unknown-unknown
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
tools/build-browser.sh
cp crates/nazo-state/examples/browser.html crates/nazo-state/examples/browser/check.js target/web/
python3 -m http.server 8789 --bind 127.0.0.1 --directory target/web
```

Open [the smoke test](http://127.0.0.1:8789/browser.html). It runs the
[same checks](../../crates/nazo-state/examples/browser/check.js) in a window and
a module worker with independent instances. To self-host, import `./index.js`
from `target/web` with both subdirectories intact. The loader
validates a minimal Memory64 module before importing only the matching bindings.
Unsupported engines select wasm32. A download or initialization failure is
reported to the caller. `NazoState.open()` initializes Wasm on
first use in the database owner. To construct a standalone PubSub in a
page without an in-memory store, await the default export `init()` first. Keep the generated
`snippets/` directory under each architecture. Both widths use the same WAL and OPFS directory.

Run `npm pack ./target/web` to reproduce the `nazo-state-browser` CI archive.
Install the resulting `.tgz` directly with npm to test a pending release.
The [release workflow](../../.github/workflows/release.yml) uses the server's
`v<workspace version>` tag. After the server release succeeds it publishes the
same archive verified in Chromium. Stable versions use `latest`, prereleases use
`next`. Pull requests and manual runs never publish.

For the first publication, set a temporary GitHub Actions secret `NPM_TOKEN`
with publish access to the `@nazozero` scope and permission for unattended
publishing. Then register `nazozero/nazo-state` and workflow `release.yml` as an
[npm trusted publisher](https://docs.npmjs.com/trusted-publishers/) before the
next release and revoke and remove the bootstrap token. The publish job has
OIDC permission and needs no stored token once trusted publishing is configured.

The automatic loader shares one 8 KiB input buffer across Store and WalStore
instances in the same module. For synchronous set, get and delete it stages
the key and any value together. Larger inputs and nested calls use temporary
wasm-bindgen allocations. They cannot enlarge the reusable buffer. WebAssembly
linear memory can stay at its high-water mark even after allocations are freed.
After memory growth the adapter recreates detached views on the next access.
Returned byte arrays are independent copies and remain valid after writes,
memory growth and store disposal. Direct imports of an architecture's bindings
support `initSync` and use the ordinary input path.

Open an in-memory database in a window or worker. A miss returns `undefined`.
The optional third argument to `set` is the TTL in milliseconds.

```js
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open();
db.set("user:1", { name: "Nazo" }, 60000);
console.log(db.get("user:1"));
db.delete("user:1");
db.close();
```

String keys use UTF-8. Values follow JSON.stringify and JSON.parse by default.
In TypeScript, `open<User>()` supplies the expected value type without runtime
validation. Use `open({ encoding: "utf8" })` for plain strings or pass a codec
with `encode(value): Uint8Array` and `decode(bytes)` as the encoding.
`open({ encoding: "bytes" })` takes Uint8Array keys and values directly.
The encoding is local to the handle. Match the original format when reopening
a database, including WAL files produced by native applications.

```js
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open();
const { PubSub, utf8, json } = NazoState;
db.set("user:1", { name: "Nazo" });
const key = utf8.encode("events");
const body = json.encode(db.get("user:1"));
const id = db.xadd(key, [utf8.encode("user"), body]);
const [[, fields]] = db.xrange(key, id, id);
console.log(json.decode(fields[1]));

const bus = new PubSub();
const sub = bus.subscriber(65536, () => {
    let msg;
    while ((msg = sub.tryRecv()) !== undefined) console.log(json.decode(msg[1]));
});
sub.subscribe(key);
bus.publish(key, body);
await Promise.resolve(); // Let this publication's queued callback run.
sub.free();
bus.free();
db.close();
```

- Stream keys, group names, consumers, fields and values are bytes. IDs are
  decimal strings to preserve full precision. Alternating names and values
  preserve order and duplicate field names. Reads are synchronous and
  nonblocking. Use xread(keys, ids, count) for a multi-key snapshot and
  xtrim(key, maxLen) for exact trimming.
- Create a group with xgroup_create(key, group, "0", true). Use xreadgroup
  with ">" for new messages or "0" for the consumer's pending messages.
  A deleted pending record has null fields. Use xpending_count, xautoclaim
  and xack to track, transfer and acknowledge deliveries. See browser.d.ts
  for argument and result types.
- Each PubSub owns its routes. subscribe and psubscribe register channels and
  byte patterns. tryRecv returns [channel, payload, matchedPattern] or undefined.
  The optional callback runs as a microtask when the queue becomes nonempty.
  Drain it fully. Exceeding the byte budget closes the queue and tryRecv throws.
  Free subscriptions after any queued callback has run.

### Shared databases in pages

Pages with the same origin, storage partition and worker URL can open the
same name concurrently. Named page handles return promises for KV, Stream,
Pub/Sub and maintenance operations. An unnamed store remains local and
synchronous. Use the DOM declarations for pages and WebWorker declarations for
dedicated workers.

```js
import * as NazoState from "@nazozero/nazo-state";

const db = await NazoState.open("app");
const stop = await db.subscribe("login", user => console.log(user));
// Another page can perform these two operations.
await db.set("user", { name: "Nazo" });
await db.publish("login", await db.get("user"));
await stop();
await db.close();
```

Subscribe before publishing. Channels are exact strings scoped to the database.
Messages use the handle's value codec. Publish returns the number of matching
subscriptions sent a message, without waiting for callbacks. These messages
are transient. Use XADD and consumer groups for recoverable deliveries. Stream
arguments and results keep the same binary format as direct handles.

Each page handle allows 512 pending calls and 512 undelivered notifications.
The worker admits up to 2,048 concurrent requests per database. Close remains
available at capacity. Excess calls reject with `Shared database busy` before
execution. A publish that would overflow any subscriber rejects before sending
to anyone. Each page acknowledges receipt in batches of 64 and schedules
a timer for 8 ms to cover partial batches. This does not wait for async
listeners. Background timer throttling can delay acknowledgements. Use
smaller batches for large values. The limits count messages, not bytes.

A named SharedWorker orders commands and routes notifications. One connected
page starts a dedicated worker that holds the Wasm instance and OPFS writer.
Other pages use message ports. They do not load a separate copy of the database.
Connections must agree on durability. An explicit close releases that client's
subscriptions and flushes pending writes. If the hosting page leaves, a remaining
client starts a new writer on demand and recovers the same WAL. A read interrupted
by owner loss can be retried once. A rejected mutation may have already committed.
The adapter never retries it automatically. This includes consumer-group delivery.
After a persistence failure, close the affected handle and reopen the database.
Any page can reopen it, even if the original host is still connected. The new
connection retires the failed writer before recovering the WAL. Other pages
keep their subscriptions and use the recovered writer for subsequent commands.

### Direct browser persistence with OPFS

In a dedicated worker, `await NazoState.open("app")` opens the file directly
and KV and Stream calls stay synchronous. Direct access and page sharing
cannot own the same file simultaneously. The [OPFS adapter](../../crates/nazo-state/examples/browser/opfs.js)
protects the name through checkpoint replacement with a Web Lock. It uses
an exclusive FileSystemSyncAccessHandle for I/O. Named stores require a secure
context and never fall back to memory. Pages also require module SharedWorker
support. With Vite use `worker: { format: "es" }` for dynamic imports.

Keep the handle open for a batch. Every mutation appends a native WAL frame
before publishing the change. Close waits for any pending checkpoint, flushes
writes and releases the lock. Where supported, use `await using db = await NazoState.open("app")`
for automatic asynchronous cleanup, or `using db = await NazoState.open()`
for a memory store.

| Mode | Acknowledgement |
| --- | --- |
| write (default) | Complete OPFS write. Call `db.flush()` for an explicit barrier. |
| sync | Flush after every frame before returning. |
| everysec | Complete write and schedule a flush every second while dirty. Browser scheduling and a busy worker can delay this timer. |

Select a mode with `NazoState.open("app", { durability: "sync" })`.
Use `await db.checkpoint()` to compact a growing WAL between operations.
It streams live rows using the native checkpoint encoder into a temporary file
and replaces the WAL using OPFS move(). Allow room for both files and memory
for a block or the largest row. Compaction requires move() support. A failed
temporary snapshot leaves the original writer usable. A WAL write or flush
failure (including the everysec timer), or a failure during writer replacement,
stops further reads and writes. Close reports the failure and releases the
handle. Reopen to recover. Recovery trims only an incomplete final frame and rejects
bad checksums and unknown headers, including the earlier NZWEB001 prototype.

#### Moving data between native and browser stores

Close the writer before copying. The OPFS file under `nazo-state/<name>` is
an ordinary NZSTLOG1 journal. The browser uses native DB 0 for application
keys, including binary keys beginning with `0xff`. Use
`Keyspace::select(backend, 0)` from Rust. Copy the journal as `state.wal` into an empty native
directory. In the other direction, copy a closed ordinary journal or call
`store.export_wal(&mut output)?` with an exclusive store and a fresh file.
Export returns `Unsupported` for live resident vectors. Use a native checkpoint
for those databases. Discard partial output on any error. Flush and close a
successful export before transfer. After a native online checkpoint,
`state.wal` can be a generation root (NZSTFIX1) referencing sibling files.
Use export_wal in that case. The [exchange test](../../tools/acceptance/browser_recovery.py)
covers both directions, including TTL, lists, streams and pending group messages.
Pub/Sub queues remain transient.

Browser quotas, eviction and clearing site data still apply. Applications can
request navigator.storage.persist() separately. A successful flush cannot
guarantee survival of device power loss.
