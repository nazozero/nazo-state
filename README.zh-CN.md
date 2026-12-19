# Nazo-State 中文指南

Nazo-State 提供嵌入式 Rust 存储和 RESP2 / RESP3 服务。两种入口共享键空间、数据类型、过期与事务语义。参见[英文使用说明](README.md)、[数据契约](docs/DATA_CONTRACT.md)与[兼容性说明](docs/REDIS_COMPATIBILITY.md)。

## 构建与运行

根目录是虚拟 Cargo 工作区。默认成员为 [nazo-state](crates/nazo-state/)，在根目录执行 `cargo test` 或 `cargo build --release` 只选择存储核心。服务端需要显式指定包名。

```sh
cargo build --release --locked
cargo build --release --locked -p nazo-state-server
target/release/nazo-state-server 127.0.0.1:6380 128
```

在支持的 Linux 构建机上，`python3 -B tools/pgo/release.py` 运行 PGO 训练与链接校验，优化产物为 `target/official/nazo-state-server`。普通 Cargo 构建无需训练。

## 代码与测试

| 职责 | 入口 |
| --- | --- |
| 统一键空间与原生容器 | [byte_memory](crates/nazo-state/src/byte_memory/) 与 [resident](crates/nazo-state/src/byte_memory/table/resident/) |
| 持久化、恢复与提交顺序 | [durable](crates/nazo-state/src/durable/) 与 [commit](crates/nazo-state/src/commit/) |
| 命令语义与后端视图 | [engine](crates/nazo-state-server/src/engine/) |
| 服务装配、连接状态与收发 | [startup](crates/nazo-state-server/src/startup.rs)、[connection](crates/nazo-state-server/src/connection.rs)、[请求与回复](crates/nazo-state-server/src/connection/) |

各包的私有单测放在 `tests/unit/`，共享夹具放在 `tests/support/`，集成测试放在 `tests/*.rs`。`src/` 保留条件挂载与必要的故障注入点，禁止内联测试实现。运行 `cargo test --workspace --all-features --locked` 验证全部工作区成员。独立夹具和关闭默认特性的检查见[贡献指南](CONTRIBUTING.md)。

更多资料见[架构索引](docs/architecture/README.md)、[持久化与故障边界](docs/RELIABILITY.md)和[验收工具](acceptance/README.md)。
