# #75 独立 RESP2 服务候选

最新研究是 [有界持久执行、完成回传与自然合批](round78/README.md)。候选已实现并实测，保留为研究补丁；以下默认服务仍为已接收的 `49d1cd59`，没有默认启用执行池。原生核心固定 `af3f425`，使用 Rust 1.100.0、Edition 2024；不合并 main。

[新 Checkpoint](CHECKPOINT.md) · [新增逐轮对照表](round78/TABLES.md) · [源码身份、环境及证据](round78/evidence/) · [复现命令](round78/README.md#最小复现) · [默认服务已接收成果](round77/README.md)

一个 Linux、loopback、单库、level-triggered epoll reactor，使用公开 `Store<Vec<u8>, Vec<u8>>` / `DurableStore<Vec<u8>, Vec<u8>>`。参数借用接收缓冲；普通 GET 在 core guard 内形成独立回复字节，socket 发送前释放 guard。SET 交付拥有的键值；默认安全哈希，64 分片，既有 TTL 扫除与持久化合同。

支持二进制键值、RESP2 数组/bulk 请求、PING/ECHO、GET/SET（条件与 TTL 选项）、GETSET/GETDEL/GETEX、SETEX/PSETEX、STRLEN、单键 DEL、多参数 EXISTS、INCR/DECR/BY、TTL/PTTL/PERSIST、EXPIRE/PEXPIRE/EXPIREAT/PEXPIREAT（NX/XX/GT/LT）、CLIENT SETINFO、SELECT 0、QUIT，及非事务 Pipeline。MULTI/WATCH 明确拒绝并关闭，后续事务子命令不会执行。RESP3、事务、多键写、丰富数据类型、AUTH/TLS、集群等仍未实现。

每连接最多 64 命令/轮、32 KiB 加一个完整回复的输出批次；待发输出未排空时暂停该连接的读取和执行。每参数最多 512 KiB、每帧 1 MiB+4 KiB、64 个参数；连接预算 1–512。部分帧和停滞输出限时 10 s，在 50 ms 维护 tick 检查；单次执行/同步阻塞可能推迟检查，不能承诺硬实时。KV 数据集没有 maxmemory/驱逐，Vec 容量与内核 socket 内存必须另计。

Sync 实例在完整命令之间检查 250 µs 的连接轮转预算；同步后发布与 ACK 顺序不变，单次同步仍阻塞全部连接。内存实例的逐命令时间检查被静态消除。后台清理依然执行在 reactor 内。条件 EXPIRE/PERSIST 的两步调用依赖单执行线程，扩展并行调度前必须处理这一边界。

```sh
cargo +1.100.0 build --locked --release --manifest-path research/75-service/Cargo.toml
research/75-service/target/release/nazo-service-research 127.0.0.1:6379 512
# 最后追加一个目录，启用现有严格 Sync DurableStore。
```

`study` feature 只用于本轮同 ELF 消融和有限跨度记录，保留旧 poll 路径及测试环境变量。正式部署构建不启用。`bench` feature 单独提供开放负载工具。

上一阶段 246 进程和 1484 项差分的原始报告保持在 [RESULTS.md](RESULTS.md) 与 [evidence/](evidence/)；其实现、命令及旧校验清单应以 [48e6661 原文](https://github.com/nazozero/nazo-state/blob/48e666153c42611b50ded1d9c625835c86e2167a/research/75-service/README.md) 为准，不能把旧性能数字当成当前构建的新验收。当前源码及新增实验校验清单见 [round77/SHA256SUMS](round77/SHA256SUMS)。
