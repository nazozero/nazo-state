<div align="center">
  <h1>NazoState</h1>
  <p>可嵌入 Rust 应用，也能独立运行的 RESP 数据库。</p>
  <p>
    <a href="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml"><img src="https://github.com/nazozero/nazo-state/actions/workflows/ci.yml/badge.svg?branch=main" alt="Code quality"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2563eb" alt="Apache License 2.0"></a>
    <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/Rust-1.100.0-2563eb" alt="Rust 1.100.0"></a>
    <a href="docs/protocol/redis-compatibility.md"><img src="https://img.shields.io/badge/RESP-2%20%2F%203-2563eb" alt="RESP 2 and 3"></a>
  </p>
  <p>
    <a href="#快速开始">快速开始</a> ·
    <a href="#同一个计数器">同一个计数器</a> ·
    <a href="docs/protocol/redis-compatibility.md">命令支持</a> ·
    <a href="docs/operations/reliability.md">持久化</a> ·
    <a href="docs/README.md">文档</a> ·
    <a href="README.md">English</a>
  </p>
</div>

NazoState 可以嵌入 Rust 应用，也可以独立运行，供 Redis 客户端通过 TCP 访问。两种方式使用相同的磁盘格式。你可以在 Rust 里写入一个计数器，关闭数据库，再用服务端打开同一目录，通过 `redis-cli` 给计数器加一。

<div align="center">
  <p>
    <a href="https://nazozero.github.io/benchmarks/resp/#results"><img src="https://img.shields.io/badge/%E6%80%A7%E8%83%BD%E5%9F%BA%E5%87%86-2563eb" alt="性能基准"></a> ·
    <a href="https://nazozero.github.io/benchmarks/correctness/">正确性验证</a> ·
    <a href="https://nazozero.github.io/benchmarks/guide/">复现测试</a>
  </p>
  <a href="https://nazozero.github.io/benchmarks/resp/#results"><img src="https://nazozero.github.io/benchmarks/resp/measurements/readme.zh-CN.svg" width="800" alt="各数据库在共同负载下的 RESP2 内存吞吐量和 P99 延迟对比，点击查看交互报告。"></a>
</div>

## 快速开始

在仓库根目录使用[项目指定的 Rust 工具链](rust-toolchain.toml)构建服务端。无参数启动时，服务端使用内存模式，监听 `127.0.0.1:6379`，连接上限为 10000。传入目录（如 `./data`）即可启用 WAL。服务端在启动时自动选择 I/O 工作线程数。

```sh
cargo build --release --locked -p nazo-state-server
target/release/nazo-state-server
```

在 `server.conf` 中设置 `wal-dir ./values disk`，再用 `--config server.conf` 启动。Disk 将值存到磁盘，按需读取，不设引擎级值缓存。键和文件偏移索引常驻内存。若要额外缓存最多 64 MiB 的热点值，改用 [`wal-dir ./values tiered 64mb`](docs/operations/server.md#disk-and-tiered-storage)。

[Flutter 与 Dart](packages/nazo_state/README.md) 支持原生平台和 Web。使用 `nazo-state-flutter.tar.gz` 时，Flutter Web 会自动打包随附的 Wasm 和 Worker 文件。

[发行包](https://github.com/nazozero/nazo-state/releases)覆盖 Linux（AMD64、ARM64、ARMv7 硬浮点和 i686）、macOS 和 Windows（AMD64、ARM64）。Linux 可选常规 glibc 版或静态链接的 `-musl` 版。两者均提供 TLS，32 位版本不含依赖 64 位 DiskANN 的向量集合和搜索命令（FT.*）。参见 [32 位构建说明](docs/integration/embedded.md#linux-32-bit-server)。

Linux 上可用 `docker run --rm --network host ghcr.io/nazozero/nazo-state:latest` 启动[多架构容器](docs/operations/reliability.md#container)，默认监听本机回环地址的 6379 端口。桥接网络需使用双向 TLS。

Linux GNU 独立服务默认使用 jemalloc，启动时会请求 Linux 仅对本进程禁用透明大页，以降低 Worker 分配区稀疏使用时的内存占用。构建需要 C 编译器和 GNU Make。嵌入式库沿用宿主分配器。若要保留相同的命令集并使用系统分配器，在构建命令后追加 `--no-default-features --features replication,cluster,sentinel,vector,timeseries,probabilistic,json,search,disk`。

在另一个终端用 RESP2 写入，用 RESP3 读取。

```sh
redis-cli SET language Rust
redis-cli -3 GET language
# Rust
```

## 同一个计数器

先停掉上面的内存服务。在 64 位系统上，选一个全新的目录。[Rust 示例](crates/nazo-state/examples/shared_counter.rs)会创建一个持久化计数器，打印数值并关闭数据库。随后启动服务端，打开同一目录。

```sh
cargo run --locked -p nazo-state --features persistence --example shared_counter -- ./counter-db
# jobs:done = 41

target/release/nazo-state-server ./counter-db
```

在另一个终端用 `redis-cli` 把 Rust 写入的计数器加一。

```sh
redis-cli INCR jobs:done
# 42
redis-cli -3 GET jobs:done
# 42
redis-cli NZSYNC
# OK
```

等 `NZSYNC` 确认写入已刷盘后，按 Ctrl+C 停止服务端，再运行 Rust 示例，确认它读到了更新后的值。

```sh
cargo run --locked -p nazo-state --features persistence --example shared_counter -- ./counter-db
# jobs:done = 42
```

同一时刻只能有一个实例打开这个目录。示例使用 `DecimalI64`，让存储的十进制字节可以直接用于 `INCR`。普通 Rust `i64` 编解码器使用 8 字节小端表示。详见[数据与编码契约](docs/integration/data-contract.md)。

## 嵌入 Rust 应用

运行 `cargo add nazo-state` 安装 [nazo-state](https://crates.io/crates/nazo-state)，即可在进程内读写。需要 WAL 持久化时，使用 `cargo add nazo-state --features persistence`。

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

- **类型化视图与字节视图**共享同一组键。可以借用数据、取出副本，或原子地更新一个值。[嵌入式指南](docs/integration/embedded.md)
- **原生集合**支持哈希、列表、集合、有序集合和流。无论底层采用紧凑编码还是原生容器，过期与事务语义都一致。[命令示例](docs/protocol/commands.md)
- **[TLS 1.3](docs/protocol/tls.md)** 可按需编译。节点间支持双向证书认证，可优先或强制使用 X25519MLKEM768 混合密钥交换。
- **RESP 会话**可在进程内执行，也可通过 TCP 访问。服务端还可选用 JSON、搜索、向量与时间序列功能。Lua 脚本和 Function 库可通过可选 `lua` 特性启用，默认构建不包含解释器。接入前请核对 [Redis 兼容范围](docs/protocol/redis-compatibility.md)。

## 持久化

指定数据目录后，服务端启用二进制预写日志（WAL）。下表说明 TCP 写入返回成功时，数据已经到达哪一步。

| 服务端策略 | 成功回复的含义 |
| --- | --- |
| 不指定目录 | 变更已在内存中可见。 |
| `--appendfsync everysec`（指定目录时的默认值） | 变更在内存中可见，日志已进入写入队列。服务端约每秒刷盘一次。 |
| `--appendfsync always` | 本次写入及之前的所有 WAL 记录均已刷盘。 |
| `--appendfsync no` | 默认等待操作系统接收写入。需要明确的刷盘屏障时调用 `NZSYNC`。 |

**升级时请留意默认值变化。** `everysec` 现在默认使用 `--ack-after-write no`。进程崩溃时，仍在队列中的已确认写入可能丢失。要等操作系统接收写入后再回复，请设置 `--ack-after-write yes`。要保留原先指定目录时的同步刷盘保证，请设置 `--appendfsync always`。其他 TCP 连接可能在刷盘前读到新值。嵌入式 `DurableStore` 在刷盘后才发布变更。

开发版本仅支持当前存储格式。详见[恢复保证](docs/operations/reliability.md)和[部署配置](docs/operations/server.md)。

[服务端运维](docs/operations/server.md)介绍配置写回和备份恢复。[集群操作](docs/protocol/redis-compatibility.md#cluster-operations)说明节点管理、原生槽迁移和跨引擎限制。

## 参与开发

虚拟 Cargo 工作区默认构建存储核心。运行 `cargo test --workspace --all-features --locked` 测试所有包。[官方 Linux 构建](tools/pgo/README.md)使用 PGO 和 LLD，普通 Cargo 构建无需训练。

[架构](docs/architecture/README.md) · [性能测试](docs/performance/results.md) · [贡献指南](CONTRIBUTING.md) · [NazoAuth](https://github.com/nazozero/NazoAuth)

## 社区

感谢 [LINUX DO 社区](https://linux.do) 提供交流与反馈的平台。

## 开发历程与分工

2026 年 11 月 28 日，[@bymoye](https://github.com/bymoye) 在仓库中完成[首次提交](https://github.com/nazozero/nazo-state/commit/a4192c5763048dffc83d34c3df4245621d84f812)。[首个 PR](https://github.com/nazozero/nazo-state/pull/1) 引入了 Rust 存储引擎和基准测试。

@bymoye 负责产品方向、架构取舍和合并前的验收。Gemini 协助开发原型、分析性能和交叉评审代码。OpenAI 的 GPT 和 Codex 协助实现和重构引擎、运行基准测试并验证崩溃恢复。

## 许可证

NazoState 采用 [Apache License 2.0](LICENSE)。随仓库分发的第三方代码和数据保留各自的许可证。[服务端发行包](tools/pgo/README.md#distribution)内附 THIRD_PARTY_NOTICES。
