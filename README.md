<div align="center">
  <h1>NazoState</h1>
  <p>An embedded Rust database that also speaks RESP.</p>
  <p>
    <a href="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml"><img src="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml/badge.svg?branch=main" alt="Code quality"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2563eb" alt="Apache License 2.0"></a>
    <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/Rust-1.100.0-2563eb" alt="Rust 1.100.0"></a>
    <a href="docs/protocol/redis-compatibility.md"><img src="https://img.shields.io/badge/RESP-2%20%2F%203-2563eb" alt="RESP 2 and 3"></a>
  </p>
  <p>
    <a href="#quick-start">Quick start</a> ·
    <a href="#one-counter-two-apis">One counter, two APIs</a> ·
    <a href="docs/protocol/redis-compatibility.md">Command support</a> ·
    <a href="docs/operations/reliability.md">Durability</a> ·
    <a href="docs/README.md">Docs</a> ·
    <a href="README.zh-CN.md">简体中文</a>
  </p>
</div>

NazoState runs inside a Rust application or as a standalone database for Redis clients. Both use the same on-disk format. You can write a counter in Rust, close the database, then open it with the server and increment it with `redis-cli`.

<div align="center">
  <p>
    <a href="https://nazozero.github.io/benchmarks/resp/#results"><img src="https://img.shields.io/badge/Benchmarks-2563eb" alt="Benchmarks"></a> ·
    <a href="https://nazozero.github.io/benchmarks/correctness/">Correctness</a> ·
    <a href="https://nazozero.github.io/benchmarks/guide/">Reproduce</a>
  </p>
  <a href="https://nazozero.github.io/benchmarks/resp/#results"><img src="https://nazozero.github.io/benchmarks/resp/measurements/readme.svg" width="800" alt="In-memory RESP2 throughput and P99 latency across shared workloads. Open the interactive results."></a>
</div>

## Quick start

From the checkout root, build the server with the [pinned Rust toolchain](rust-toolchain.toml). Run it without arguments for an in-memory server on `127.0.0.1:6379` with a limit of 10,000 connections. Pass a directory such as `./data` to enable the WAL. The server chooses the I/O worker count at startup.

```sh
cargo build --release --locked -p nazo-state-server
target/release/nazo-state-server
```

Set `wal-dir ./values disk` in `server.conf` and start with `--config server.conf`. Disk reads values from disk on demand without an engine-level value cache. Keys and file offsets remain in memory. To cache up to 64 MiB of hot values, use [`wal-dir ./values tiered 64mb`](docs/operations/server.md#disk-and-tiered-storage).

[Flutter and Dart](packages/nazo_state/README.md) support native and Web targets. With `nazo-state-flutter.tar.gz`, Flutter Web automatically bundles the included Wasm modules and workers.

[Release archives](https://github.com/nazozero/nazo-state/releases) cover Linux (AMD64, ARM64, ARMv7 hard-float and i686), macOS and Windows (AMD64 and ARM64). On Linux choose the regular glibc build or the static `-musl` build. Both include TLS. The 32-bit builds omit Vector Sets and Search (FT.*), which both require 64-bit DiskANN. See [32-bit builds](docs/integration/embedded.md#linux-32-bit-server).

On Linux, run the [multi-platform container](docs/operations/reliability.md#container) on host loopback with `docker run --rm --network host ghcr.io/nazozero/nazo-state:latest`. It listens on port 6379. For bridge networking, [choose a listener address and transport](docs/operations/reliability.md#container).

Linux GNU server binaries use jemalloc by default. At startup these binaries request that Linux disable transparent huge pages for this process to reduce memory use by sparsely populated worker arenas. Building them requires a C compiler and GNU Make. The embedded crate uses the host allocator. For a system-allocator server with the same command set, append `--no-default-features --features replication,cluster,sentinel,vector,timeseries,probabilistic,json,search,disk`.

In another terminal, write over RESP2 and read over RESP3.

```sh
redis-cli SET language Rust
redis-cli -3 GET language
# Rust
```

## One counter, two APIs

Stop the in-memory server. On a 64-bit host, start with a fresh directory. The [Rust example](crates/nazo-state/examples/shared_counter.rs) creates a durable counter, prints it and closes the store. Start the server with the same directory.

```sh
cargo run --locked -p nazo-state --features persistence --example shared_counter -- ./counter-db
# jobs:done = 41

target/release/nazo-state-server ./counter-db
```

Increment the Rust counter from another terminal.

```sh
redis-cli INCR jobs:done
# 42
redis-cli -3 GET jobs:done
# 42
redis-cli NZSYNC
# OK
```

After `NZSYNC` confirms the write on disk, stop the server with Ctrl+C. Run the example again to read the updated value in Rust.

```sh
cargo run --locked -p nazo-state --features persistence --example shared_counter -- ./counter-db
# jobs:done = 42
```

Only one instance can own the directory at a time. The example uses `DecimalI64` so the stored bytes work with `INCR`. The [default codec for `i64`](docs/integration/data-contract.md) stores eight little-endian bytes.

## Embed in Rust

Run `cargo add nazo-state` to install the [core crate](https://crates.io/crates/nazo-state). It works without a socket or server runtime. Use `cargo add nazo-state --features persistence` for WAL support.

```rust
use nazo_state::NazoState;

fn main() -> std::io::Result<()> {
    let db = NazoState::new();
    let users = db.collection::<u64, str>("users");
    users.set(&7, "Ada")?;
    assert!(users.read(&7, |name| name == Some("Ada"))?);
    Ok(())
}
```

- **Typed and byte views** share keys. Inspect a value in place, take an owned copy or update it atomically. [Embedded guide](docs/integration/embedded.md)
- **Native collections** include hashes, lists, sets, sorted sets and streams. Compact and resident representations share expiration and transaction semantics. [Command examples](docs/protocol/commands.md)
- **[TLS 1.3](docs/protocol/tls.md)** is optional. Use mutual authentication for node links and choose preferred or required X25519MLKEM768 hybrid key exchange.
- **RESP sessions** can run in process or over TCP. The server also offers optional JSON, search, vector and time-series features. Check [Redis compatibility](docs/protocol/redis-compatibility.md) before switching clients. Lua scripting and Function libraries are available with the opt-in `lua` feature; default builds do not include an interpreter.

## Durability

A data directory enables the binary write-ahead log (WAL). Choose when a TCP write can return success.

| Server policy | What a successful write confirms |
| --- | --- |
| No directory | The change is visible in memory. |
| `--appendfsync everysec` (directory default) | The change is visible in memory and queued for writing. The server syncs dirty data about once a second. |
| `--appendfsync always` | The WAL prefix through this write has been synchronized. |
| `--appendfsync no` | By default the OS has accepted the write. Use `NZSYNC` for an explicit durability barrier. |

**The default has changed.** With `everysec`, `--ack-after-write no` is now the default. A process crash can lose acknowledged writes still in the queue. Use `--ack-after-write yes` to wait for the OS write or `--appendfsync always` to keep the previous directory default. TCP readers may see pending writes before synchronization. The embedded `DurableStore` synchronizes before publication.

Development builds support the current storage format only. See [recovery guarantees](docs/operations/reliability.md) and [deployment settings](docs/operations/server.md).

[Server operations](docs/operations/server.md) covers configuration rewrites and backup restore. See [cluster operations](docs/protocol/redis-compatibility.md#cluster-operations) for node management and native slot transfers.

## Development

The virtual Cargo workspace builds the core by default. Run `cargo test --workspace --all-features --locked` to test every crate. The [official Linux build](tools/pgo/README.md) uses profile-guided optimization and LLD. Standard Cargo builds skip training.

[Architecture](docs/architecture/README.md) · [Performance and evidence](docs/performance/results.md) · [Contributing](CONTRIBUTING.md) · [NazoAuth](https://github.com/nazozero/NazoAuth)

## Community

Thanks to the [LINUX DO Community](https://linux.do) for providing a space for discussion and feedback.

## Project history and credits

[@bymoye](https://github.com/bymoye) [started this repository](https://github.com/nazozero/nazo-state/commit/a4192c5763048dffc83d34c3df4245621d84f812) on November 28, 2026. [The first pull request](https://github.com/nazozero/nazo-state/pull/1) introduced the Rust storage engine and a benchmark suite.

@bymoye sets the project direction, makes architectural decisions and reviews changes before merging. Gemini assisted with prototyping, performance analysis and code review. OpenAI’s GPT and Codex helped implement and refactor the engine, run benchmarks and verify crash recovery.

## License

NazoState is licensed under the [Apache License 2.0](LICENSE). Bundled third-party code and data retain their own licenses. [Server archives](tools/pgo/README.md#distribution) include `THIRD_PARTY_NOTICES`.
