<div align="center">
  <h1>NazoState</h1>
  <p>A Rust key-value database for servers, native apps, and browsers.</p>
  <p>
    <a href="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml"><img src="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
    <a href="https://github.com/nazozero/nazo-state/releases"><img src="https://img.shields.io/github/v/release/nazozero/nazo-state" alt="Release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License"></a>
    <a href="https://crates.io/crates/nazo-state"><img src="https://img.shields.io/crates/v/nazo-state" alt="crates.io"></a>
  </p>
  <p>
    <a href="https://nazozero.github.io/benchmarks/resp/">Benchmarks</a> ·
    <a href="https://github.com/nazozero/nazo-state/releases">Releases</a> ·
    <a href="docs/README.md">Documentation</a> ·
    <a href="README.zh-CN.md">中文</a>
  </p>
</div>

Connect with a Redis client on a server, call Rust directly from Flutter on a phone, or keep a browser app working offline with WebAssembly and OPFS. The embedded paths run without a database server.

**How much needs to fit in RAM?** Keep the full dataset in memory with an optional write-ahead log, or keep just the index and metadata resident and fetch values from disk. A bounded cache lets you reserve memory for hot values.

[![From clients to storage](docs/architecture/storage.svg)](docs/architecture/README.md)

Browser builds support memory and OPFS. Disk and Tiered are native options. Each instance owns its data independently.

## Performance

NazoState v0.2.4 handled **1.86 million operations per second** at **111 µs P99** on an AMD EPYC 9255. The RESP2 MIX workload uses equal shares of GET and SET, 256-byte values, and one outstanding request per connection (P1).

| Configuration | Throughput (ops/s) | P50 | P99 |
| --- | ---: | ---: | ---: |
| Memory · 16 vCPU | 1,862,126 | 71 µs | 111 µs |
| Everysec · `--ack-after-write no` | 1,869,154 | 71 µs | 111 µs |

The rows come from separate test suites and show medians over 12 runs. Everysec can acknowledge a write once its log record is queued. Neither test measures Disk or Tiered.

The chart normalizes each shared in-memory workload against its highest throughput and lowest P99, then takes geometric means. Open the report for per-command measurements in absolute units.

Across 42 shared in-memory workloads, v0.2.4 delivered roughly **2.28×** the geometric mean throughput of Redis and **2.89×** that of Valkey. The report identifies the comparison builds by digest prefix, Redis `30c1fa6651f1` and Valkey `b6d0c81d2caf`.

[![Throughput and P99 across shared in-memory workloads](https://nazozero.github.io/benchmarks/resp/measurements/readme.svg)](https://nazozero.github.io/benchmarks/resp/#results)

[Full benchmark report](https://nazozero.github.io/benchmarks/resp/) · [Correctness tests](https://nazozero.github.io/benchmarks/correctness/) · [Reproduce](https://nazozero.github.io/benchmarks/guide/)

## Quick start

### Server

Download a binary from [GitHub Releases](https://github.com/nazozero/nazo-state/releases), or use Docker on Linux:

```sh
docker run --rm --network host ghcr.io/nazozero/nazo-state:latest
```

The server listens on `127.0.0.1:6379` by default. Connect with any compatible Redis client:

```sh
redis-cli SET hello world
redis-cli GET hello
# world
```

After stopping the container, run `./nazo-state-server ./data` from the extracted Linux archive to enable the WAL.

### Rust

```sh
cargo add nazo-state
```

Use the database directly in your application, without running a separate server.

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

[Embedded Rust guide](docs/integration/embedded.md) · [Reopen a Rust database with the server](crates/nazo-state/examples/shared_counter.rs)

### Browser

```sh
npm install @nazozero/nazo-state
```

```typescript
import { open } from "@nazozero/nazo-state";

const db = await open("notebook");
try {
    await db.set("draft:1", { text: "Hello, NazoState" });
    console.log(await db.get("draft:1"));
} finally {
    await db.close();
}
```

Named databases persist to OPFS and can be shared across same-origin tabs. The npm package includes TypeScript declarations and automatically selects wasm32 or wasm64. Run on HTTPS or localhost in a browser supporting OPFS, Web Locks, and module SharedWorker.

[Browser guide](crates/nazo-state/examples/browser/npm/README.md)

### Flutter / Dart

```sh
flutter pub add nazo_state
```

```dart
import 'package:nazo_state/nazo_state.dart';

Future<String?> saveDraft(String directoryOrName) async {
  final db = await NazoState.open(NazoOptions(
    mode: NazoMode.persistent,
    path: directoryOrName,
  ));
  try {
    await db.set('draft', 'hello', ttl: const Duration(hours: 1));
    return await db.get<String>('draft');
  } finally {
    await db.close();
  }
}
```

[nazo_state](https://pub.dev/packages/nazo_state) supports Android, iOS, macOS, Windows, Linux, and Web. Native apps use Dart FFI. Starting with 0.3.0, Flutter Web bundles Wasm and worker scripts automatically for memory and OPFS storage.

With Dart 3.13+, optionally install [nazo_state_generator](https://pub.dev/packages/nazo_state_generator) to generate model adapters.

```sh
flutter pub add dev:nazo_state_generator
dart run nazo_state_generator
```

[Setup and requirements](packages/nazo_state/README.md) · [Model definitions](packages/nazo_state_generator/README.md)

## Capabilities

| Category | Capabilities |
| --- | --- |
| Data structures | String, Hash, List, Set, Sorted Set, Stream |
| Documents | JSON |
| Search | Full-text and vector search |
| Time series | TimeSeries |
| Probabilistic structures | Bloom filters, HyperLogLog |
| Data operations | Transactions, atomic operations, expiration, blocking commands |
| Messaging | Pub/Sub, stream consumer groups |
| Programmability | Lua, Functions |
| Distribution | Replication, Cluster, Sentinel |
| Persistence | WAL, snapshots, online compaction |
| Protocol | RESP2, RESP3 |
| Security | ACL, TLS 1.3, mTLS, hybrid post-quantum key exchange |

Lua is an optional build feature, disabled by default. Feature availability varies by runtime and CPU architecture.

[Command reference](docs/protocol/commands.md) · [Redis compatibility](docs/protocol/redis-compatibility.md)

## Build from source

On native Linux x86-64 GNU, use `cargo xtask pgo`. It trains the server locally on in-memory, WAL, Disk, and Tiered workloads, merges LLVM profiles, optimizes code layout, and checks the final binary. This build requires neither Python nor an external Redis instance.

Install rustup, a C compiler, and GNU Make. Allow loopback TCP connections and leave room for two release builds and a linker archive.

```sh
git clone https://github.com/nazozero/nazo-state.git
cd nazo-state
rustup component add llvm-tools-preview
cargo xtask pgo
```

Run `target/official/nazo-state-server` to start the server. The PGO command fails on unsupported hosts or if `rust-lld` or `llvm-profdata` is missing.

<details>
<summary>Standard builds and release packaging</summary>

On other platforms, or to skip training, run the following command from the repository root. Standard and PGO builds use the same default server features.

```sh
cargo build --locked --release -p nazo-state-server
```

For release archives and third-party notices, run `python3 -B tools/pgo/release.py` with Python 3.12+. The packaging script invokes xtask where supported and uses a standard Cargo build for cross-compilation and other fallback cases.

</details>

[Build and release guide](tools/pgo/README.md) · [Server checks](tools/redis_compat/README.md) · [Contributing](CONTRIBUTING.md)

## Storage modes

| Mode | What stays in memory | Durability |
| --- | --- | --- |
| Memory | Entire dataset | Data disappears on exit |
| Memory + WAL | Entire dataset | Recover from checkpoints and the log |
| Disk | Keys, file offsets and metadata, no value cache | Sync each changed batch before replying |
| Tiered | Keys, offsets, and a bounded cache of hot values | Same format and sync policy as Disk |

### Memory and WAL

Without a directory, the server runs in memory. Supplying a directory enables `everysec` by default, with a sync roughly once per second. The default `--ack-after-write no` allows a reply as soon as the log record is queued. A process crash can lose acknowledged writes.

Use `--ack-after-write yes` to wait for the OS to accept the write. This is the default acknowledgment point for `--appendfsync no`, which leaves syncing to the OS. With `--appendfsync always`, the server syncs this and all preceding WAL records before replying. Use `NZSYNC` for an explicit sync barrier.

### Disk and Tiered

Both modes store data on disk. Disk reads values on demand without an engine-level value cache. Tiered also caches hot values. Both keep the index in RAM, and the OS may cache file pages.

Default server builds include the `disk` feature. The server still starts in memory unless configured otherwise. Embedded Rust applications must enable `disk` explicitly.

To store values on disk, put this line in `server.conf`.

```text
wal-dir ./values disk
```

Start the PGO binary built above. For a standard Cargo build, use the executable under `target/release/`.

```sh
target/official/nazo-state-server --config ./server.conf
```

To cache up to 64 MiB of hot values, stop the server, replace the line with the following setting, and restart with the same command. The budget excludes the index and does not cap process memory.

```text
wal-dir ./values tiered 64mb
```

Keep this directory separate from resident WAL stores. A maintenance thread sweeps expired keys and compacts the log online. Request compaction with `NZCHECKPOINT`. Writes may pause briefly during the file switch.

Disk and Tiered servers run standalone. Replication, Cluster, Sentinel, Lua, Search indexes, and `maxmemory` key eviction are unavailable. See [mode limits](docs/operations/server.md#disk-and-tiered-storage) and [embedded disk storage](docs/integration/embedded.md#disk-resident-values).

## Platforms

| Platform | Architecture | Runtime |
| --- | --- | --- |
| Linux | AMD64, ARM64, ARMv7, i686 | Server / Embedded |
| macOS | AMD64, ARM64 | Server / Embedded |
| Windows | AMD64, ARM64 | Server / Embedded |
| Browser | wasm32, wasm64 | JS / TS / Flutter Web |

Linux binaries are available in glibc and statically linked musl variants. ARM64 targets for Android, iOS, and OpenHarmony are compile-checked. Vector collections and search are unavailable in 32-bit server builds.

[Download binaries](https://github.com/nazozero/nazo-state/releases) · [Platform details](docs/integration/embedded.md#platforms-and-browser-webassembly)

## Documentation

| Guide | Contents |
| --- | --- |
| [Server deployment](docs/operations/server.md) | Installation, configuration, operations |
| [Embedded Rust](docs/integration/embedded.md) | Rust API and platform integration |
| [Browser integration](crates/nazo-state/examples/browser/npm/README.md) | WebAssembly, OPFS, cross-tab sharing |
| [Command reference](docs/protocol/commands.md) | Data structures and command examples |
| [Redis compatibility](docs/protocol/redis-compatibility.md) | Protocol, command and cluster compatibility |
| [Persistence and recovery](docs/operations/reliability.md) | Durability policies and recovery guarantees |
| [TLS](docs/protocol/tls.md) | Encrypted transport and certificate authentication |
| [Architecture](docs/architecture/README.md) | Storage engine and system architecture |
| [Benchmarks](https://nazozero.github.io/benchmarks/) | Performance, correctness, reproducibility |

NazoState is currently in the 0.x series. Persistence formats may change between versions. Back up your data and read the [release notes](https://github.com/nazozero/nazo-state/releases) before upgrading.

## About the project

I started NazoState on November 28, 2026, and lead its development in my spare time.

The project follows first-principles engineering: minimal correct implementations, a unified storage architecture, and a pursuit of Pareto-optimal throughput, latency, and resource efficiency.

Development involves cross-model collaboration with Gemini, GPT-6 Pro, Astra 6.2, and Astra 6.3. I am responsible for project direction, architectural decisions, and final acceptance of changes before merging.

[First commit](https://github.com/nazozero/nazo-state/commit/a4192c5763048dffc83d34c3df4245621d84f812) · [First pull request](https://github.com/nazozero/nazo-state/pull/1)

Related project: [NazoAuth](https://github.com/nazozero/NazoAuth)

## Community

Thanks to the [LINUX DO](https://linux.do) community for providing a space for discussion and feedback.

Issues and pull requests are welcome.

## License

NazoState is licensed under the [Apache License 2.0](LICENSE). Third-party code and data distributed with the project retain their respective licenses.
