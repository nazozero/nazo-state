# Running the RESP server

Run `nazo-state-server` without arguments for an in-memory RESP2 and RESP3
service on `127.0.0.1:6379` with a limit of 10,000 clients. Pass a trusted
directory to enable the native WAL. The process prints the bound address
when ready. Use `--help` for the startup syntax.

```sh
cargo +1.100.0 build -p nazo-state-server --release --locked
target/release/nazo-state-server
# Alternatively, enable the WAL with periodic synchronization
target/release/nazo-state-server ./state
# Wait for synchronization before acknowledging each write
target/release/nazo-state-server ./state --appendfsync always
```

The directory default is now `--appendfsync everysec --ack-after-write no`.
A process crash can lose acknowledged writes still in the queue. See the
[WAL policy and upgrade guidance](reliability.md#loopback-service).

To change the address, run `nazo-state-server 127.0.0.1:6380`. Port zero lets
the kernel choose a port. The legacy form `IP:PORT LIMIT DIRECTORY [sync]`
remains valid. A bare number selects the connection limit. Use `./123` for
a numeric directory. The client limit controls admission. On Unix, budget
two file descriptors per connected TCP client plus headroom for listeners,
workers and storage. Check the process file descriptor limit before serving
10,000 simultaneous clients.

A replica starts as an ordinary client. After a successful SYNC or PSYNC
handoff it releases its client slot and uses a separate worker slot until
the transfer or replication session ends. Allow extra file descriptors
for up to 64 such workers, including one-shot RDB transfers. Disconnecting
a replica removes it from acknowledgement tracking immediately. Its worker
slot remains occupied until the worker exits.

Without a WAL directory, the memory service still
imports an existing `dump.rdb` in its working directory at startup.

For encrypted RESP and node connections, build with the optional [TLS feature](../protocol/tls.md). The default listener stays on loopback. Explicit addresses such as `0.0.0.0:6379` and `[::]:6379` accept plaintext unless you configure TLS. A non-loopback plaintext listener prints a startup warning. Restrict network access and configure ACLs before exposing the service.

Enable the optional Lua 5.5 command service only when required:

```sh
cargo +1.100.0 build -p nazo-state-server --release --locked --features lua
# Include TLS as well:
cargo +1.100.0 build -p nazo-state-server --release --locked --features lua,tls
```

See [the scripting contract and resource boundaries](../protocol/redis-compatibility.md#optional-lua-scripting).


## Disk and tiered storage

Default Cargo builds, official archives and container images include both modes.
Choose one mode for a dedicated directory. The final argument in tiered mode
is a positive byte budget for cached values.

```sh
cargo build -p nazo-state-server --locked --release
target/release/nazo-state-server 127.0.0.1:6380 128 ./values disk
target/release/nazo-state-server 127.0.0.1:6380 128 ./values tiered 64mb
```

Both modes sync each changed batch before replying. They share the
[embedded disk format](../integration/embedded.md#disk-resident-values).
Switch between them after shutdown. Keep the existing WAL directories
for resident stores separate. A dedicated maintenance thread sweeps expired
keys and checks for compaction even when expiry occurs without new writes.
The final log switch can delay writes while the last delta is synced.
`NZCHECKPOINT` requests compaction on the maintenance thread. The calling
connection waits for the file switch before its next command runs. One more
request may wait behind a running compaction. A full queue rejects the
request with `-TRYAGAIN checkpoint already queued`. A storage error closes
the requesting connection and discards its remaining pipeline.

`MEMORY PURGE` drops cached values. `MEMORY USAGE` estimates resident bytes
for a key, excluding filesystem pages. The key index stays in memory in both
modes. Size the cache for the working set and leave disk space for rewrites.

These modes support standalone service only. Replication, Cluster, Sentinel,
Lua, `BLESS` and maxmemory key eviction are unavailable. The service rejects
`OBJECT IDLETIME` because these modes do not track per-key idle time. Use the tiered
byte budget to control cached payload. Run `INFO`, `MEMORY USAGE`, `MEMORY STATS`,
`MEMORY DOCTOR` and `MEMORY PURGE` outside `MULTI`. Inside a transaction the
server rejects these commands and `EXEC` discards the transaction. Keep
snapshot filenames distinct from the store's reserved names.

The disk service rejects Search index commands and refuses to open a directory
with an embedded Search catalog. `CONFIG GET` and `CONFIG REWRITE` omit
Search index settings. With the `search` feature, `FT.SUGADD`,
`FT.SUGDEL`, `FT.SUGGET` and `FT.SUGLEN` remain available. Each suggestion
dictionary lives in one key, works inside `MULTI`/`EXEC` and survives restarts
without a Search index.

## Configuration files

Start with `nazo-state-server --config ./server.conf`. For example, this file
changes the port and enables the WAL while keeping the default connection limit.

```text
listen 127.0.0.1:6380
wal-dir ./data
```

To keep values on disk, use `wal-dir ./values disk` instead. For a bounded
cache use `wal-dir ./values tiered 64mb`. Both modes require synchronous
commits. A later `wal-dir` line or a command-line directory replaces the
entire directory and mode setting. A directory alone selects the ordinary WAL.

The positional address, client limit and directory correspond to `--listen`,
`--maxclients` and `--wal-dir`. Both CLI forms override file settings.
Relative paths use the process working directory. The separate `dir` setting
controls RDB and backup paths and does not enable the WAL.

Use a supported option name without the leading dashes and one directive per line. Lines starting
with `#` are comments. Quoted values, inline ACL users and a two-argument
`replicaof` directive are supported.
Keep the file and its parent directory private. The file can contain credentials.

The client idle timeout accepts 0 through 2147483647 seconds in the configuration
file, on the command line (`--timeout`) and through `CONFIG SET timeout`.
Zero disables idle disconnection.

`CONFIG REWRITE` atomically replaces the selected file with current mutable
settings and inline ACLs, preserving comments and startup-only directives.
It records the effective external `aclfile` path, including a CLI override.
Use `ACL SAVE` separately to persist the contents of that file. Without `--config` the
server returns an error and does not create a file.

## Backups

Set `--dir` to a trusted directory and `--backupdirname` to an empty
subdirectory name (default `backupdir`). The filesystem must support hard
links. Run `BACKUP START` for a consistent base RDB, then `BACKUP SEAL` for
a complete `final.rdb` including writes since START. Both snapshots are
synchronous and can stall clients. Budget space for both. No per-write tracking
is enabled. The native `backup.manifest` is not a Redis AOF manifest.

Use `BACKUP STATUS` and `BACKUP LIST` to check the job and files. Copy the
sealed files to independent storage before `BACKUP CLEANUP` or expiry
(`backup-sealed-ttl` in seconds, zero disables expiry). Use `BACKUP ABORT`
for a job still in progress. The job is process-local. Restarting leaves
files in place and does not adopt or expire an old backup. After a crash,
move the directory aside before starting another backup. A temporary file
is never a restore point. Only treat a backup as sealed if the manifest and
both complete snapshots exist. Otherwise verify and use the published
`base.rdb` if available.

To restore, start a fresh Memory instance with `--dir /path/to/copy
--dbfilename final.rdb` and the original feature set. Memory starts empty
if the snapshot is absent. An existing path must resolve to a readable,
regular RDB file. A broken symlink or an invalid snapshot stops startup.
Verify the data before switching traffic. A durable instance recovers from
its native WAL and checkpoint and does not import an RDB over its state.
In a cluster, back up each node separately. There is no cluster-wide snapshot
barrier.

## Service features

The server enables `replication`, `cluster`, `sentinel`, `vector`, `timeseries`,
`probabilistic`, `json`, `search` and `disk` by default. To select a subset, use
`--no-default-features --features <comma-separated list>`.

Omitting `sentinel` excludes its Sentinel runtime,
catalog and per-server resources. A build without this feature rejects Sentinel
startup options before binding a listener or opening a state directory. Its
ordinary data service and native persistence remain available. Replication has its own feature.

Linux defaults to epoll. macOS uses an owner-local kqueue and Windows receives socket notifications through AFD and IOCP. Other Unix targets use the portable notification backend or a bounded poll table. All platforms use ordinary filesystem operations for WAL and checkpoint files. Windows persistence requires permission to open and flush the state directory and its ancestors.

### Linux socket I/O

Build the optional network backend and select it at startup.

```sh
cargo build --release --locked -p nazo-state-server --features io-uring
NAZO_NETWORK_IO=auto target/release/nazo-state-server
```

| `NAZO_NETWORK_IO` | Behavior |
|---|---|
| unset or `epoll` | Use epoll without opening a ring. |
| `auto` | Each worker tries io_uring at startup. Missing kernel support, sandbox restrictions or setup failure select epoll. A build without the feature uses epoll directly. |
| `uring` | Require the feature and a usable ring. Startup fails if either is unavailable. |

Each worker requires timed waits, no-drop completions, poll, async and synchronous cancellation, send, multishot receive and a registered buffer ring. Startup tests multishot receive on a socket pair before accepting clients. Single-issuer and cooperative/deferred task execution are optional. TLS keeps socket readiness and encrypted I/O in rustls.

Each worker reserves a 1,028 KiB virtual mapping. It publishes 32 shared 4 KiB receive buffers initially and increases the supply with the peer slot high-water mark, up to 256 buffers. The descriptor area uses 4 KiB. Published pages can remain resident until worker shutdown. These limits exclude kernel queues and per-connection buffers. The worker copies completions into the existing RESP decoder buffer, returns receive slots and rearms exhausted requests. When an incomplete request reaches 64 KiB, the worker switches that connection to readiness-driven reads after the terminal receive completion. It submits sends in bursts without waiting for a batch to drain. Each peer has at most one outstanding send. Partial sends resume from the unsent suffix. The existing direct large-reply and durable acknowledgement rules still apply.

Fallback occurs before a worker serves clients. A running worker never retries an outstanding send through another backend. Check the server's file descriptors under `/proc/<pid>/fd` for `anon_inode:[io_uring]` to verify actual ring creation. Compare throughput, CPU, tail latency and resident memory on the deployment kernel before switching.

The embedded crate is the default workspace member. It has no service or
network dependency. Its default `vector`, `timeseries` and `probabilistic`
features retain the native vector-set, time-series and sketch APIs. The server selects
`fixed-clock`, which enables `persistence` and provides a stable conversion
for absolute deadlines throughout the process lifetime. Connections share one store. Each connection stays on one I/O thread and replies in order.
At startup the server reads Rust's `available_parallelism()` estimate, falling
back to one CPU. Memory uses that many I/O workers. WAL uses at least two
so a blocking writer can leave another worker available. The startup client
limit caps both counts. For example, with four available CPUs and a limit of
two clients, either mode uses two workers. Changing `maxclients` at runtime
adjusts admission only. Restart to resize the worker pool.

A single worker accepts connections itself. With multiple workers a separate
dispatcher accepts connections. WAL writing and periodic synchronization
use separate threads. On Linux the server tries to pin one worker per CPU
when the affinity mask contains exactly as many CPUs as there are workers.
When workers are bound, Memory and buffered WAL give a worker
on the incoming socket's physical core a one-connection load preference.
With `always`, locality only breaks ties between equally loaded workers.

Memory and WAL-backed connections use the worker pool. Concurrent writes may share a WAL sync. In `always` mode, if the last sync was faster than the short batching window and there is enough CPU capacity for the connected clients, the WAL worker can drain the queue without waiting for more writes. It still syncs the WAL before replying. The [acknowledgement policy](reliability.md#loopback-service) determines which prefix must be complete before a reply. A read alone does not confirm durability.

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
or when the CPU budget is unknown. Explicit shard constructors keep the
requested count. These shards share one WAL in persistent stores. For legacy
per-shard directories, see the [migration instructions](../releases/v0.2.0.md#embedded-sharded-persistence).

The Memory service stores short key/value pairs inline when they fit the active row width. Larger values can retain their own buffer, and long keys use the long-row representation. Removing a key releases its row. Allocator retention can keep process PSS above the live dataset size.

`INFO MEMORY` reports `mem_allocator:rust-global`. The host application chooses
Rust's global allocator. The standalone Linux GNU binary uses jemalloc when built
with the default `server-jemalloc` feature.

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
