# Running the RESP server

Build the separate `nazo-state-server` workspace member for the RESP2 and RESP3 service. Pass a loopback address and connection limit. A third
argument selects synchronous storage in a trusted state directory. Port zero
lets the kernel choose a port. The process prints the bound address when ready.

```sh
cargo +1.100.0 build -p nazo-state-server --release --locked
target/release/nazo-state-server 127.0.0.1:6380 128
# For appendfsync always, start the service with a durable directory:
target/release/nazo-state-server 127.0.0.1:6380 128 ./state
```

## Service features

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
load preference when capacity permits.

Memory and WAL-backed connections use the worker pool. Concurrent writes may share a WAL sync. The [acknowledgement policy](reliability.md#loopback-service) determines which prefix must be complete before a reply. A read alone does not confirm durability.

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

## Capacity and shard selection

At open, the native store and loopback service use eight lock shards when the
process has one available CPU. Both use 256 lock shards when more than one CPU is available
or when the CPU budget is unknown. Explicit shard
constructors keep the requested count.
The byte backend with per-shard files keeps its separate on-disk layout.

The Memory service stores short key/value pairs inline when they fit the active row width. Larger values can retain their own buffer, and long keys use the long-row representation. Removing a key releases its row. Allocator retention can keep process PSS above the live dataset size.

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
