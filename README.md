# Nazo-State

Nazo-State stores binary keys and values in process and serves the same data model over TCP. Rust applications can borrow bytes directly or open a typed view. The memory, Write and Sync modes use the same physical table. The optional Linux `sharded-bytes` deployment has an independent asynchronous recovery contract.

[Data and access contract](docs/DATA_CONTRACT.md)

[Redis command compatibility and architectural boundaries](docs/REDIS_COMPATIBILITY.md)

[Architecture](docs/architecture/README.md) · [Contributing](CONTRIBUTING.md) · [Acceptance tools](acceptance/README.md)

## Workspace

The root is a virtual Cargo workspace. By default, `cargo test` and `cargo build --release`
select [the embedded crate](crates/nazo-state/). Build the [server](crates/nazo-state-server/)
with `cargo build --release -p nazo-state-server`. See the [module map](docs/architecture/README.md)
and [test layout](docs/architecture/testing.md). [中文指南](README.zh-CN.md)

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

Use `nazo_state::DecimalI64` for the canonical ASCII representation accepted by RESP counters. A named memory collection can use `db.collection::<str, DecimalI64>("counts")`. On a persistent store, `db.typed::<str, DecimalI64>()` can read and update the same counter bytes that the TCP service opens from that directory. On a hit the callback receives the decoded integer, and an update can publish `Change::Put { value: DecimalI64(next), expires_at }`. The primitive `i64` codec writes eight little-endian bytes. [Wire contract](docs/DATA_CONTRACT.md)

Use `db.bytes(name)` for raw access and `db.collection::<K, V>(name)` for a typed collection. The typed handle reports encoding and decoding errors through `io::Result`. Open handles during initialization. Each handle shares its collection directly, so operations skip the name registry. Each named collection accepts one declared Rust codec pair and grants explicit access to its raw bytes. A standalone `ByteStore::default()` offers the same byte operations. Callbacks borrow under shard locks and must finish before re-entering the same store.

Integer codecs use fixed-width little-endian bytes. Strings use UTF-8 and validate on typed read. Byte sequences use their contents verbatim. Enable `postcard-codec` and use `Postcard<T>` for Serde records. It decodes an owned `T` on each selected read. Implement `Codec` for custom key identity, borrowed fields or application-specific versioning. A codec may return an owned buffer, a stack array, or a view borrowing the input. A typed read invokes the decoder only for a hit. Multi-key snapshots support decoding just the selected positions. A write through the raw interface can create bytes that a typed reader rejects.

Rust object addresses, capacity, custom destructors and application-defined equality have no persisted representation here. A record is identified by its encoded key, including its length. Formats that admit several encodings for a logically equal key must canonicalize keys before writing. Applications control their schema on reopen and across host languages.

## Numeric databases and native commands

```rust
use nazo_state::NazoState;
let state = NazoState::new();
state.set(b"language", b"Rust")?;             // DB 0
let queue = state.select(1_000_000);
queue.rpush(b"jobs", &[b"index", b"compact"])?;
assert_eq!(queue.lpop(b"jobs")?.as_deref(), Some(&b"index"[..]));
assert_eq!(state.key_type(b"jobs")?, "none");
```

`select(u64)` opens an independent handle. A TCP connection starts in DB 0 and `SELECT` changes its own selection. TCP defaults to the 16 Redis standalone databases (0–15). Append `--databases N` to the server command line to configure 1 through 2,147,483,647 databases, or `--databases unlimited` to accept sparse IDs through `u64::MAX`. Rust handles always accept the full range. An empty selection creates no per-database table, shard, worker, journal or file. One physical namespace covers all numeric databases. Ordinary DB 0 keys retain their bytes. Nonzero database keys and DB 0 keys starting with `0xff` carry a nine-byte prefix. Use `Keyspace::select(&store, id)` over a `WriteStore`, `DurableStore` or `PublishFirstStore` to access the same keys and formats from Rust after closing the server. Named Rust codec collections remain application-owned handles.

| Family | TCP command coverage | Representative native calls |
|---|---|---|
| Key and String | `TYPE`, `GET`, `SET` with options, `SETNX`, `GETSET`, `GETDEL`, `GETEX`, `SETEX`, `PSETEX`, `STRLEN`, `GETRANGE`, `SETRANGE`, `APPEND`, `MGET`, `MSET`, `DEL`, `EXISTS`, `INCR`, `DECR`, `INCRBY`, `DECRBY` | `get`, `set`, `read`, `set_nx`, `mread`, `mget`, `mset`, `incr(key, delta)` |
| Expiration | `TTL`, `PTTL`, `EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT`, `PERSIST` | `ttl`, `pttl`, `expire`, `pexpire`, `persist` |
| Hash | `HSET`, `HMSET`, `HGET`, `HEXISTS`, `HDEL`, `HLEN`, `HGETALL` | `hset(key, field, value)`, `hread`, `hgetall` |
| List | `LPUSH`, `RPUSH`, `LPOP`, `RPOP`, `LLEN`, `LINDEX`, `LRANGE` | `lpush`, `rpop`, `lrange` |
| Set | `SADD`, `SREM`, `SCARD`, `SISMEMBER`, `SMEMBERS` | `sadd`, `sismember`, `smembers` |
| Sorted set | `ZADD` (score/member pairs), `ZREM`, `ZCARD`, `ZSCORE`, `ZRANGE` by rank with optional `WITHSCORES` | `zadd(key, member, score)`, `zscore`, `zrange_withscores` |
| Stream | `XADD`, `XLEN`, `XRANGE`, `XREVRANGE`, nonblocking `XREAD [COUNT n] STREAMS`, `XDEL` | `xadd`, `xrange`, `xread`, `xdel` |
| Bitmap | `GETBIT`, `SETBIT`, `BITCOUNT` over the complete string | `getbit`, `setbit`, `bitcount` |
| Pub/Sub | `SUBSCRIBE`, `UNSUBSCRIBE`, `PUBLISH` on literal channels shared across DBs | `subscribe`, `publish`, `Subscription::try_recv` |
| Vector set | `VADD`, `VREM`, `VSIM`, `VCARD`, `VDIM`, `VEMB`, `VINFO`, `VLINKS`, `VGETATTR`, `VSETATTR`, `VISMEMBER`, `VRANGE`, `VRANDMEMBER` | `vadd_with`, `vsearch`, `vemb`, `vlinks` |

`XREVRANGE` visits the existing forward-packed stream in reverse ID order. It skips field data while scanning and retains at most the requested number of borrowed records for a positive `COUNT`. It does not provide an indexed backward seek.

For nonblocking `XREAD`, the special ID `+` reads the last surviving entry in that stream, regardless of `COUNT`.

TCP `SCAN cursor [MATCH pattern] [COUNT count] [TYPE type]` uses an opaque cursor for the selected logical DB. Scan until it returns `0`, even if intermediate pages are empty. A continuously live key is not skipped when a table grows, shrinks or changes its physical representation; repeats are possible. Cursor values are instance-local and invalid after restart. COUNT is a hint capped at 64 hash prefixes per call. MATCH accepts binary glob patterns up to 1,024 bytes. Oversize replies or a pattern that exhausts the per-call work budget fail explicitly rather than advancing past unreturned keys.

TCP `BLPOP`, `BRPOP`, `BLMOVE`, `BLMOVEM`, `BRPOPLPUSH`, and `BLMPOP` in Memory and strict Write/Sync modes park the connection rather than blocking an I/O worker. They accept up to 16 keys (4 KiB each), use left-to-right key priority and FIFO wakeup on a shared key, and accept a finite timeout in seconds or zero for no timeout. Each pop or move is one atomic store operation. A move preserves the source deadline when both keys are the same and does not consume the element if the destination has the wrong type. `BLMPOP COUNT` accepts at most 256 elements and respects the response size limit. The service bounds parked requests to 4,096 and 16 MiB of accounted waiter state. Inside MULTI these commands try once at EXEC, see earlier staged operations, and return null when no source has an item. They never park the connection inside a transaction. Nonblocking LMOVE, LMOVEM, and RPOPLPUSH use the same atomic move, without registering a waiter. Publish-first is not supported.

Stream consumer groups are supported for nonblocking `XREADGROUP` (up to 16 streams in Memory and strict Write/Sync; one stream in publish-first), with `COUNT`, `NOACK`, new entries (`>`) and a consumer's pending history. The service also supports `XGROUP CREATE [MKSTREAM] [ENTRIESREAD n]`, `DESTROY`, `CREATECONSUMER`, `DELCONSUMER`, `SETID id|$ [ENTRIESREAD n]`, `XACK`, `XACKDEL` and `XDELEX` (KEEPREF, DELREF, ACKED; up to 256 IDs), summary/range `XPENDING`, `XCLAIM`, and cursor-based `XAUTOCLAIM` with optional `JUSTID`. `XAUTOCLAIM` reports deleted message IDs, accepts `COUNT` up to 256, and examines at most ten times the count in pending records. Group progress, consumer ownership and the pending list are journaled atomically with the stream. `XDEL` does not implicitly acknowledge a pending entry. Limits: 32 groups per stream, 256 consumers and 4,096 pending entries per group, 256-byte names, 4 MiB encoded group metadata and 256 deliveries per stream per call. A multi-stream read publishes its delivery state as one atomic update; a failed reply cannot advance one stream without the others. `XREADGROUP BLOCK` parks the TCP connection in Memory and strict Write/Sync, using millisecond timeouts (zero means no deadline). A request containing a pending-history ID returns immediately. New entries wake each waiting group independently and group destruction wakes affected readers with `NOGROUP`. Wait state is bounded to 4,096 requests and 16 MiB separately from blocking lists. Committed deletes (including transaction and grouped pipeline deletes), replacement with another type, and TTL expiry also wake blocked readers for revalidation. The waiter observes only its keys and their current deadlines, including TTL edits and PERSIST; there is no periodic scan for blocked streams. `XCLAIM` accepts `FORCE`, `IDLE`, `TIME`, `RETRYCOUNT`, `LASTID` and `JUSTID`. Publish-first blocking is not supported.

`XINFO GROUPS`, `XINFO CONSUMERS`, and `XINFO STREAM [FULL [COUNT n]]` expose stream, group, and consumer statistics from a single snapshot in RESP2 and RESP3. The stream uses a packed layout rather than Redis's radix tree, so it omits radix-tree and unsupported Redis idempotent-producer diagnostics. `SETID` moves the group's read cursor without acknowledging pending entries; the read counter and lag are null when unknown. Stream metadata uses the current pre-release packed format; older pre-release stream values are not compatible.

Vector sets store normalized FP32, per-vector int8 (`Q8`, the default), or bit-packed sign vectors in a persisted HNSW graph. `VADD` accepts binary FP32 and textual VALUES, REDUCE, M, EF, CAS and SETATTR. `VSIM` accepts vectors or a stored member, graph EF, an exact TRUTH scan, EPSILON, attribute FILTER expressions, FILTER-EF, WITHSCORES and WITHATTRIBS. The TCP and embedded paths share the index and the transaction backend. Each key has a 64 MiB encoded-size limit and supports up to 65,536 dimensions. Searches borrow nodes under the shard read guard. Edits rebuild the packed value, retaining its TTL, so write cost grows with the set size. CAS and NOTHREAD use synchronous execution. Redis Query Engine vector fields have their own schemas and distance metrics.

The `search` feature indexes matching HASH and JSON documents in DB 0. TCP and the embedded command session share `FT.CREATE`, `FT.ALTER SCHEMA ADD`, `FT.SEARCH`, `FT.TAGVALS`, the alias commands, `FT._LIST` and `FT.DROPINDEX` without DD. `FT.INFO` reports index definitions, attributes, indexed document count and indexing status. Source documents, schemas and aliases share the persistence contract. The search cache builds from consistent source snapshots, checks changed shards and expiration deadlines, and reconstitutes secondary indexes after restart. Each index has a 256 MiB estimated working-set budget and an 8 MiB source-document limit.

Vector fields implement FLAT, multilayer HNSW and single-layer SVS-VAMANA with COSINE, squared L2 and inner product. HNSW SQ8 trains per-coordinate means and quantizes each centered document. SVS compression requests use the open-source GlobalSQ8 fallback, with a shared scalar range across training coordinates. Search supports KNN, standalone VECTOR_RANGE, PARAMS, simple text, tag unions, inclusive numeric ranges, projection, sorting and result limits. More complex query syntax, aggregation, cluster-wide search, asynchronous query execution, disk-based vector indexes and Redis-specific diagnostic counters have outstanding compatibility gaps. Approximate results depend on graph construction, calibration and floating-point evaluation.

Each collection is one typed, packed value. Reads can inspect its cardinality or visit only the requested fields. Collection mutations replace its encoding atomically under the existing key lock, preserving its deadline. The cost of modifying a large collection includes rewriting its packed bytes. Bitmap commands operate on ordinary strings. Binary-safe string escaping distinguishes raw data from every collection tag. Applications can select owned results or read through borrowing callbacks.

## Atomic operations and expiration

`update` runs the callback with the current live value under the shard write guard. `transaction` locks its distinct keys in shard order, observes one time after acquiring the locks, and publishes all staged changes together. For runtime key lists, `ByteStore::transaction_dyn` and `PersistentStore::transaction_dyn` allow up to 64 distinct keys; the callback returns one change per key or an error. On persistent stores this produces one recoverable write set. A rejected or panicking callback preserves the previous state. `replace_many_slice` accepts up to 64 submitted positions and uses the last value for a repeated key. `read_many_dyn` preserves input order and repeated positions.

`ttl` distinguishes a missing key, a permanent key, and a remaining lifetime. Deadlines are exclusive. Reads immediately respect expiration. `sweep_budget` reclaims expired resident entries from a bounded number of shard positions, and `shrink_to_fit` releases excess table capacity after sustained deletion. Each store has independent state.

## Recovery and deployment

Before the first release, only the current Nazo-State API, configuration and storage formats are supported. Development builds provide no backward compatibility or automatic migration. Use a fresh data directory when the format changes. Recovery rejects unrecognized WAL headers without rewriting the data.

| Entry point | When a mutation returns successfully |
|---|---|
| `ByteStore` and memory-backed typed handles | The change is visible in memory. |
| `WriteStore` | The full transaction frame has reached the operating system and the change has been published. `written_prefix()?.sync()?` confirms a completed prefix. |
| `DurableStore` | The complete transaction is synchronized before publication. Reads on independent shards may proceed during a commit. |
| Linux `sharded_bytes::open` | The single-key update is visible and admitted to its bounded per-shard queue. Independent shards may recover different prefixes. A saved checkpoint represents a whole-store cut. |

For Write and Sync, enable `persistence` on a 64-bit target. Open one directory per instance and use `Arc::new(WriteStore::open(path)?).typed::<K,V>()` when typed access is needed. Both modes recover byte operations from complete checksummed frames. Absolute persisted deadlines assume a trustworthy wall clock across restarts. A terminal journal I/O error requires closing and reopening the handle. An operation returning an I/O error may already have reached durable storage. Checkpointing holds the shard guards through replacement of the journal. [Reliability contracts](docs/RELIABILITY.md)

TCP runs in memory without a directory. With a directory it defaults to `--appendfsync always`. Use `--appendfsync no --ack-after-write yes` to wait for the OS write without forcing disk synchronization, or `--appendfsync everysec` for periodic synchronization. Concurrent readers may observe pending writes. [TCP visibility and recovery](docs/RELIABILITY.md#loopback-service)

Expiry and fixed-width field edits use value-relative WAL records when recovery can reconstruct the previous value. The writer selects full images for small renewals and other edits that need them. Embedded and TCP stores share the same representation. [WAL representation and recovery](docs/RELIABILITY.md#compact-wal)

## Native loopback service

Build the separate `nazo-state-server` workspace member for the RESP2 and RESP3 service. Pass a loopback address and connection limit. A third
argument selects synchronous storage in a trusted state directory. Port zero
lets the kernel choose a port. The process prints the bound address when ready.

```sh
cargo +1.100.0 build -p nazo-state-server --release --locked
target/release/nazo-state-server 127.0.0.1:6380 128
# For Sync, start the service with a durable directory:
target/release/nazo-state-server 127.0.0.1:6380 128 ./state
```

### Scripting boundary

Neither the standalone service nor the embedded command API ships a Lua
interpreter. There is no Cargo feature for scripting. Applications that rely
on `EVAL`, `EVALSHA`, `FCALL`, their read-only variants, `SCRIPT` or `FUNCTION`
require a scripting-capable server.

### Service features

The server enables `replication`, `cluster`, `sentinel`, `vector`, `timeseries`,
`probabilistic`, `json` and `search` by default. To select a subset, use
`--no-default-features --features <comma-separated list>`.

Omitting `sentinel` excludes its Sentinel runtime,
catalog and per-server resources. A build without this feature rejects Sentinel
startup options before binding a listener or opening a state directory. Its
ordinary data service and native persistence remain available. Replication has its own feature.

Linux uses epoll, macOS uses an owner-local kqueue, and Windows receives socket notifications through AFD and IOCP. Each platform uses ordinary file operations for the WAL. Windows Write and Sync require permission to open and flush the state directory and its ancestors. Other Unix targets use the portable notification backend or a bounded poll table. The Linux `research-uring` server feature enables an explicit `NAZO_NETWORK_IO=uring` comparison. The default build contains only epoll on Linux. [Native I/O comparisons and reproduction](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/native-io/README.md)

The embedded crate is the default workspace member. It has no service or
network dependency. Its default `vector`, `timeseries` and `probabilistic`
features retain the native vector-set, time-series and sketch APIs. The server selects
`fixed-clock`, which enables `persistence` and provides a stable conversion
for absolute deadlines throughout the process lifetime. Connections share one store. Each connection stays on one I/O thread and replies in order.
The service uses up to the smaller of the connection limit and the available
CPU parallelism. On Linux, when workers can be bound to individual CPUs, a worker on the incoming socket's physical core receives a one-connection
load preference when capacity permits. Independent Sync callers can share a WAL sync.
Memory and Sync use worker admission. Write uses one reactor. On the ordinary WAL, worker turns can share I/O across connections. Sync acknowledges a mutation only once its full WAL prefix is durable. A read alone does not confirm durability.

Omitting `vector` from the server disables vector-set commands, metadata,
configuration, algorithms and the vectorset RDB codec. Search vector fields
remain available. A native crate built with `--no-default-features --features timeseries,probabilistic` omits the
vector-set API; its other feature flags retain their existing meaning.
Native recovery, expiration, COPY, RENAME and checkpointing preserve stored
vector bytes even when the vector-set capability is absent. Such a server
rejects a vectorset RDB import, DUMP, RESTORE, SAVE or full replication snapshot
that needs the omitted codec. A failed SAVE preserves the previous snapshot;
opaque native recovery does not imply support for RDB interchange or replication
of that value. Restore the `vector` feature to query or edit these vector sets.

Omitting `timeseries` from the server disables
time-series algorithms, command routes, metadata, query resources and its RDB
codec. The core's corresponding `timeseries` feature owns its native API. Stream
blocking reads, Search topology and shared numeric handling remain available.
Native storage retains opaque time-series bytes, deadlines, no-evict metadata and
captured compaction state through recovery, COPY, RENAME and checkpointing. A
build without the codec rejects RDB import or export of those values before
publishing success; failed RESTORE preserves its destination and failed SAVE
preserves the previous snapshot. Enabling `timeseries` restores access to the
stored series and compaction history.

Omitting `probabilistic` from the server disables the Bloom/Cuckoo filter, Count-Min Sketch, Top-K and t-digest commands,
algorithms, metadata and RDB codecs. Their native APIs belong to the core's
`probabilistic` feature. Shared raw snapshot access remains available to other
native types, replication, MIGRATE and persistence. Opaque native sketches keep
their bytes, absolute deadlines and no-evict metadata through recovery, COPY,
RENAME and checkpointing. RDB operations requiring an omitted codec reject the
value without replacing an existing destination or snapshot. Enabling
`probabilistic` restores access to the retained sketch state. Other server
capabilities currently remain compiled independently of these four feature flags.

In all three service modes, `MULTI`, `EXEC` and `DISCARD` support a bounded queue: up to 64 commands and distinct keys and 256 KiB of queued arguments and metadata. The queue accepts basic string commands (`GET`, `SET`, `SETNX`, `GETSET`, `GETDEL`, `SETEX`, `PSETEX`, `MGET`, `MSET`, `STRLEN`, `APPEND`, `GETRANGE`, `SETRANGE`, `INCR`, `DECR`, `INCRBY`, `DECRBY`), `PING`, `UNWATCH`, `DEL`, `EXISTS`, `TYPE`, `TTL`/`PTTL`, and the supported nonblocking Hash, List, Set, Sorted Set, Bitmap and vector commands. It also accepts `XADD`, `XDEL`, `XLEN`, `XRANGE`, `XREVRANGE`, `XGROUP`'s and `XINFO`'s supported key-based subcommands, `XACK`, `XACKDEL`, `XDELEX`, `XPENDING`, `XCLAIM`, and `XAUTOCLAIM`. The supported blocking List commands run immediately inside EXEC without registering a waiter. BLMOVEM supports COUNT/EXACTLY (up to 256) and OBO/BULK. EXACTLY cannot move a partial batch; a later waiter may proceed when there are too few items for an earlier EXACTLY waiter. Successful queued list pushes and cross-key moves wake parked consumers only after the transaction's commit. A queue-time error aborts `EXEC`; command errors during execution are array elements and do not roll back other commands. The final write set is committed as one record rather than as an ordered pipeline prefix. `WATCH` / `UNWATCH` provide per-key optimistic transactions in those modes. A watched key changing, including a same-value write, or passing its observed deadline makes `EXEC` return null without running queued commands. Watched keys can be from multiple logical databases; those keys and the queued command keys count toward the same 64 distinct keys at `EXEC`. Watched keys are limited to 4 KiB each. Queued `SELECT` switches the database for subsequent operations. The `EXPIRE` family, `PERSIST`, `GETEX`, `EXPIRETIME` and `PEXPIRETIME` see earlier changes in the same EXEC and share its recovery frame. A deadline-only change can use a compact WAL operation. The queue also handles plain and consumer-group Stream reads without parking and support stream trimming.

The server package exposes `EmbeddedCommands::memory`, `::write` and `::sync` over a host-owned native store. Independent connections created by `connect` share command semantics, stored values and waiter notifications. Connections keep their own selected database and WATCH/MULTI state. In-process callers can pass binary command arguments with `command` or a borrowed wire frame with `request`. Both calls share session dispatch with TCP and return encoded RESP replies. TCP owns socket I/O, pipeline scheduling and backpressure. For native values and borrowed reads, call the store directly. Native calls bypass the command session, including its ACL and protocol accounting. Native database identifiers remain sparse 64-bit values.

Connections start in RESP2. `HELLO 2` and `HELLO 3` negotiate per connection, including mid-pipeline. RESP3 replies use native nulls, maps, sets, doubles and Pub/Sub pushes. The public `nazo_state_server::resp_codec` module reads and writes all RESP2 and RESP3 wire types, including attributes associated with the next value and streamed strings and aggregates. Socket requests accept arrays of command arguments as well as quoted Redis inline command lines. The table above describes command support, independently of the wire value codec. Each slow subscriber has a bounded inbox and workers resume partial writes on socket readiness.
The service accepts up to 1,048,576 framed arguments within the command-size bound. Atomic `MGET`, `EXISTS`, `DEL` and `MSET` accept up to 64 distinct keys. Repeated keys retain their command-specific semantics.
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

[Type-aware updates and checkpoint measurements](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/type-aware-costs/README.md) · [Checkpoint, encoded updates and full-path measurements](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-path-costs/README.md) · [Unified storage adoption](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-engine/ADOPTION.md) · [Architecture and experimental history](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-engine/README.md)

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

Native Linux GNU server builds on glibc 2.36 or newer can use packed relative
relocations to reduce startup memory. A binary linked this way requires a
loader supporting `GLIBC_ABI_DT_RELR`. For older deployment targets, build
against the oldest supported glibc and set `NAZO_DISABLE_LAYOUT_SCRIPT=1`
to disable the server layout script and relocation packing.

Correctness checks include a sequential model, real concurrent history
linearizability checks, competing single-use claims and consumption, multi-key
isolation, callback panics, expiration races, torn journal tails, checksum
failures, I/O errors, checkpoint replacement and acknowledged child-process
commits recovered after forced termination. Process-kill tests do not simulate
hardware power loss.
