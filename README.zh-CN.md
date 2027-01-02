<div align="center">
  <h1>NazoState</h1>
  <p>用 Rust 编写的键值数据库，可独立部署，也可嵌入应用和浏览器。</p>
  <p>
    <a href="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml"><img src="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
    <a href="https://github.com/nazozero/nazo-state/releases"><img src="https://img.shields.io/github/v/release/nazozero/nazo-state" alt="Release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License"></a>
    <a href="https://crates.io/crates/nazo-state"><img src="https://img.shields.io/crates/v/nazo-state" alt="crates.io"></a>
  </p>
  <p>
    <a href="https://nazozero.github.io/benchmarks/resp/">性能基准</a> ·
    <a href="https://github.com/nazozero/nazo-state/releases">下载</a> ·
    <a href="docs/README.md">文档</a> ·
    <a href="README.md">English</a>
  </p>
</div>

在服务器上，用 Redis 客户端连接 NazoState。在手机上，Flutter 通过 FFI 直接调用 Rust。在浏览器里，WebAssembly 把数据写进 OPFS，断网后仍能读写。后两种用法都不需要运行数据库服务。

**数据放在哪里，取决于工作集有多大。** 如果整个数据集能放进内存，就让读写留在内存中，按需开启 WAL。若只有键和索引放得下，可以从磁盘按需读取值，再给最常访问的值分配缓存。

[![从客户端到存储后端](docs/architecture/storage.zh-CN.svg)](docs/architecture/README.md)

浏览器支持内存与 OPFS。Disk 和 Tiered 用于原生平台。各入口复用存储核心，每个实例独立管理自己的数据。

## 性能

在 AMD EPYC 9255 上，NazoState v0.2.4 的混合读写吞吐量约为 **186 万次/秒**，P99 为 **111 µs**。下表采用 RESP2，读写各半，值大小为 256 B，每个连接一次发送一条命令（P1）。

| 测试配置 | 吞吐量（ops/s） | P50 | P99 |
| --- | ---: | ---: | ---: |
| Memory · 16 vCPU | 1,862,126 | 71 µs | 111 µs |
| Everysec · `--ack-after-write no` | 1,869,154 | 71 µs | 111 µs |

两行来自不同测试组，均取 12 轮中位数。Everysec 在日志入队后即可回复。这组结果不覆盖 Disk 和 Tiered。

下图按每项负载的最高吞吐量和最低 P99 归一化，再对共同负载取几何平均。点击可查看各命令的原始单位和结果。

在 42 项共同内存负载上，v0.2.4 的几何平均吞吐量约为 Redis 的 **2.28 倍**、Valkey 的 **2.89 倍**。对照版本为报告中的 Redis `30c1fa6651f1` 和 Valkey `b6d0c81d2caf`。

[![内存共同负载的吞吐量与 P99](https://nazozero.github.io/benchmarks/resp/measurements/readme.zh-CN.svg)](https://nazozero.github.io/benchmarks/resp/#results)

[完整性能报告](https://nazozero.github.io/benchmarks/resp/) · [正确性验证](https://nazozero.github.io/benchmarks/correctness/) · [复现测试](https://nazozero.github.io/benchmarks/guide/)

## 快速开始

### 服务端

从 [GitHub Releases](https://github.com/nazozero/nazo-state/releases) 下载发行包，或在 Linux 上使用 Docker：

```sh
docker run --rm --network host ghcr.io/nazozero/nazo-state:latest
```

默认监听 `127.0.0.1:6379`，可直接使用 Redis 客户端连接：

```sh
redis-cli SET hello world
redis-cli GET hello
# world
```

停止容器后，也可以在解压目录运行 `./nazo-state-server ./data`，启用 WAL。

### Rust

```sh
cargo add nazo-state
```

直接在应用进程内使用数据库，无需启动独立服务。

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

[嵌入式开发指南](docs/integration/embedded.md) · [Rust 与服务端先后打开同一目录](crates/nazo-state/examples/shared_counter.rs)

### 浏览器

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

命名数据库通过 OPFS 持久化，支持同源标签页之间的数据共享。npm 包内置 TypeScript 类型声明，并自动选择 wasm32 或 wasm64 构建。请在支持 OPFS、Web Locks 和模块 SharedWorker 的浏览器中，通过 HTTPS 或 localhost 运行。

[浏览器开发指南](crates/nazo-state/examples/browser/npm/README.md)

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

[nazo_state](https://pub.dev/packages/nazo_state) 支持 Android、iOS、macOS、Windows、Linux 和 Web。原生平台通过 Dart FFI 调用 Rust。自 0.3.0 起，Flutter Web 会自动打包 Wasm 和 Worker，支持内存和 OPFS，无需手动复制文件。

使用 Dart 3.13+ 时，可选装 [nazo_state_generator](https://pub.dev/packages/nazo_state_generator) 生成模型适配器。

```sh
flutter pub add dev:nazo_state_generator
dart run nazo_state_generator
```

[运行环境与接入指南](packages/nazo_state/README.md) · [模型定义](packages/nazo_state_generator/README.md)

## 功能

| 类别 | 支持能力 |
| --- | --- |
| 数据结构 | String、Hash、List、Set、Sorted Set、Stream |
| 文档 | JSON |
| 检索 | 全文检索、向量检索 |
| 时间序列 | TimeSeries |
| 概率数据结构 | Bloom Filter、HyperLogLog |
| 数据操作 | 事务、原子操作、键过期、阻塞命令 |
| 消息 | Pub/Sub、Stream 消费者组 |
| 可编程性 | Lua、Functions |
| 分布式 | Replication、Cluster、Sentinel |
| 持久化 | WAL、快照、在线压缩 |
| 网络协议 | RESP2、RESP3 |
| 安全 | ACL、TLS 1.3、mTLS、后量子混合密钥交换 |

Lua 为可选构建特性，默认不启用。不同运行环境与 CPU 架构的功能支持范围可能有所不同。

[命令参考](docs/protocol/commands.md) · [Redis 兼容性](docs/protocol/redis-compatibility.md)

## 从源码构建

在原生 Linux x86-64 GNU 环境，推荐使用 `cargo xtask pgo`。它会在本机训练内存、WAL、Disk 和 Tiered 工作负载，合并 LLVM 性能数据，优化代码布局并验证最终产物。整个过程无需 Python 或外部 Redis 实例。

安装 rustup、C 编译器和 GNU Make，允许本机回环 TCP 连接，并预留两次发行构建和链接归档所需的磁盘空间。

```sh
git clone https://github.com/nazozero/nazo-state.git
cd nazo-state
rustup component add llvm-tools-preview
cargo xtask pgo
```

运行 `target/official/nazo-state-server` 即可启动。若平台不受支持或缺少 `rust-lld`、`llvm-profdata`，PGO 构建会报错。

<details>
<summary>普通构建与发行打包</summary>

在其他平台或无需训练时，从仓库根目录运行以下命令。普通构建与 PGO 构建使用相同的服务端默认特性。

```sh
cargo build --locked --release -p nazo-state-server
```

生成发行归档与第三方许可清单时，使用 Python 3.12+ 运行 `python3 -B tools/pgo/release.py`。打包脚本在支持的环境中调用 xtask，交叉编译等场景则使用普通 Cargo 构建。

</details>

[构建与发行](tools/pgo/README.md) · [服务端验证](tools/redis_compat/README.md) · [参与开发](CONTRIBUTING.md)

## 存储模式

| 模式 | 内存中保留什么 | 持久化方式 |
| --- | --- | --- |
| Memory | 全部数据 | 进程退出后丢失 |
| Memory + WAL | 全部数据 | 从日志与检查点恢复 |
| Disk | 键和文件偏移等元数据，不缓存值 | 每批变更同步刷盘后回复 |
| Tiered | 键、索引和有容量上限的热点值缓存 | 与 Disk 共用格式及刷盘策略 |

### 内存与 WAL

不指定目录时仅用内存。指定目录后默认使用 `everysec`，约每秒刷盘一次。`--ack-after-write no` 允许日志入队后就回复，进程崩溃时可能丢失已确认的写入。

使用 `--ack-after-write yes` 等待操作系统接收写入。`--appendfsync no` 默认等到这一步，刷盘时机交给操作系统。`--appendfsync always` 等待本次及之前的 WAL 记录刷盘。也可用 `NZSYNC` 显式等待刷盘。

### Disk 与 Tiered

Disk 与 Tiered 都将数据写入磁盘。Disk 按需读取值，不设引擎级值缓存。Tiered 额外缓存热点值。两种模式都使用内存索引，操作系统也可能缓存文件页。

服务端默认构建已包含 `disk` 特性，启动时仍使用内存模式。嵌入式 Rust 库需显式启用 `disk`。

要让值存放在磁盘上，在 `server.conf` 中写入以下配置。

```text
wal-dir ./values disk
```

使用上面构建的 PGO 产物启动服务端。普通 Cargo 构建的可执行文件位于 `target/release/`。

```sh
target/official/nazo-state-server --config ./server.conf
```

要为热点值分配 64 MiB 缓存，停止服务端，将配置替换为下行，再运行同一启动命令。缓存预算不限制索引或进程总内存。

```text
wal-dir ./values tiered 64mb
```

两种模式使用独立于内存 WAL 的目录。后台线程清理过期键并执行在线压缩，`NZCHECKPOINT` 可主动请求压缩。切换文件时写入可能短暂等待。

Disk 和 Tiered 服务端仅支持单机，不能使用复制、Cluster、Sentinel、Lua、Search 索引或 `maxmemory` 键淘汰。详见[模式限制](docs/operations/server.md#disk-and-tiered-storage)和[嵌入式磁盘存储](docs/integration/embedded.md#disk-resident-values)。

## 平台支持

| 平台 | 架构 | 运行形态 |
| --- | --- | --- |
| Linux | AMD64, ARM64, ARMv7, i686 | 服务端 / 嵌入式 |
| macOS | AMD64, ARM64 | 服务端 / 嵌入式 |
| Windows | AMD64, ARM64 | 服务端 / 嵌入式 |
| Browser | wasm32, wasm64 | JS / TS / Flutter Web |

Linux 提供 glibc 与静态 musl 发行包。Android、iOS 和 OpenHarmony 的 ARM64 目标已纳入编译检查。32 位服务端不包含向量集合及搜索功能。

[下载发行包](https://github.com/nazozero/nazo-state/releases) · [平台支持详情](docs/integration/embedded.md#platforms-and-browser-webassembly)

## 文档

| 文档 | 内容 |
| --- | --- |
| [服务端部署](docs/operations/server.md) | 安装、配置与运维 |
| [嵌入式开发](docs/integration/embedded.md) | Rust API 与平台集成 |
| [浏览器开发](crates/nazo-state/examples/browser/npm/README.md) | WebAssembly、OPFS 与跨标签页共享 |
| [命令参考](docs/protocol/commands.md) | 数据结构与命令示例 |
| [Redis 兼容性](docs/protocol/redis-compatibility.md) | 协议、命令及集群兼容范围 |
| [持久化与恢复](docs/operations/reliability.md) | 持久化策略与恢复保证 |
| [TLS](docs/protocol/tls.md) | 加密传输与证书认证 |
| [架构设计](docs/architecture/README.md) | 存储核心与系统架构 |
| [性能基准](https://nazozero.github.io/benchmarks/) | 性能、正确性及复现方法 |

NazoState 目前处于 0.x 阶段，持久化格式可能随版本演进。升级前请备份数据并阅读[发行说明](https://github.com/nazozero/nazo-state/releases)。

## 关于项目

NazoState 始于 2026 年 11 月 28 日，由我利用业余时间发起并主导开发。

项目遵循第一性原则，追求最小正确实现、统一的存储架构，以及吞吐量、延迟和资源效率之间的帕累托最优。

开发过程由 Gemini、GPT-6 Pro、Astra 6.2 和 Astra 6.3 等 AI 模型交叉协作完成，项目方向、架构决策与最终合并验收由我负责。

[首次提交](https://github.com/nazozero/nazo-state/commit/a4192c5763048dffc83d34c3df4245621d84f812) · [首个 PR](https://github.com/nazozero/nazo-state/pull/1)

相关项目：[NazoAuth](https://github.com/nazozero/NazoAuth)

## 社区

感谢 [LINUX DO](https://linux.do) 社区提供交流与反馈的平台。

欢迎通过 GitHub Issues 和 Pull Requests 参与项目。

## 许可证

NazoState 采用 [Apache License 2.0](LICENSE)。随项目分发的第三方代码与数据保留各自的许可证。
