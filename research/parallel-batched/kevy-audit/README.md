# 官方 Kevy 并行持久化审计与正确性反例

日期：2026-12-01。本目录整理官方源码审查、已执行的进程崩溃反例及与 Nazo 的语义对照，不包含新的性能测量。

**结论：独立日志的并行同步、每日志的自然合批、按持久覆盖范围独立 ACK 可以共存。** Kevy Embedded 与 Kevy server 为这些机制提供了不同层面的源码证据；它们的事务和错误合同必须分别核对，不能仅凭产品名称认定与 Nazo 完全相同。

## 固定对象与证据身份

| 对象 | 固定身份 | 本目录用途 |
|---|---|---|
| 官方 Embedded | crates.io `kevy-embedded = 7.0.0`，`default-features=false`，`core,persist`；registry VCS `e756b61f68c90f889757914eed4ebe608e1ea0dd` | 普通 Always 写、`atomic`、`atomic_all_shards` 的实际库实现与反例 |
| 官方完整源码/server | `goliajp/kevy`，`c9ab549dad6970f1ab4816b97e5ef306cb5aef16` | server writer lane、io_uring、水位门控与合批窗口的静态审查 |
| Nazo serial | `af3f425c13d345e168eddb91dec60ee53baee237` | 原有单日志 Group Commit 合同 |
| Nazo S3 | `828c736c8e73a80f69ba1bb2c41c1189484290e5` | 两条完整事务日志、共享 pending、各 lane 独立完成的实验实现 |

两个 Kevy commit 身份不同。反例实际链接的是 registry 的官方 7.0.0；已核对的 12 个 Embedded/Persist 源文件与 c9ab549 checkout **逐字节相同**。该等价关系只覆盖列出的文件，不能扩大为两个完整源码树相同，更不能把 server 的 offload 路径算入 Embedded 的被测路径。

`source-manifest.json` 固定上述身份、相关源码 SHA-256 和原始小回执的指纹；`probe/source-fingerprints.json` 保留最初的逐文件对照。源码位置及固定 GitHub 链接见 [SOURCE_MAP.zh_CN.md](SOURCE_MAP.zh_CN.md)。

## 独立语义对照

[SEMANTICS.zh_CN.md](SEMANTICS.zh_CN.md) 将四个对象分别比较：日志与同步范围、合批、事务边界、成功 ACK、崩溃恢复、错误后的可见性及可迁移条件。

关键区分是：

- Embedded 的普通 Always `set` 在目标 shard 锁内逐调用同步。不同 shard 的 AOF 可以并行，同 shard 的普通调用不会因 server 的 writer lane 自动合批。
- server 的 Always offload 将回复与该日志的持久水位关联；一个文件最多一个 sync 在飞，多个追加可以由同一次 sync 覆盖。它还明确区分“fsync 合批窗口”和“事务 BEGIN/COMMIT”。
- Embedded `atomic_all_shards` 成功返回前会同步各 shard，但文件各自拥有事务括号。未 ACK 事务的跨文件崩溃原子性，与“成功返回前所有文件已同步”是两个独立命题。
- Nazo serial/S3 将声明的跨 shard 事务完整装进一条校验帧。S3 可以在两条日志之间选择该完整帧的位置；不把一个事务拆成多个日志参与者。

## 已执行反例：仅针对未 ACK 的跨 shard 事务

`probe/` 是一个独立 correctness probe。它不修改 Kevy 源码，不改变 AOF 格式，也不伪造校验和。

1. 用官方 Embedded 7.0.0、两个 shard、Always、手动 TTL 维护初始化两键为 `0`，等待各自成功返回。
2. `atomic_all_shards` 将两键都改成 `1`。
3. LD_PRELOAD 调用真正的 shard 0 `fdatasync`；成功后、返回 Rust 之前 `_exit(88)`，没有事务 ACK，也没有析构器清理。
4. 原库重开目录，完整读取两键。

```text
transaction child exit = 88
transaction ACK = absent
recovered shard0 = 1
recovered shard1 = 0
```

原始小回执在 [probe/results.json](probe/results.json)，包括每次子进程退出码、stdout/stderr 及恢复前各文件的大小和哈希。shard 0 AOF 为 180 B，shard 1 为 62 B。这证明该配置下未 ACK 的跨 shard 事务可能部分恢复；**没有证明成功 ACK 丢失**，也没有执行硬件断电实验。

**原始反例实际编译器为 Rust 1.100.1 (20ddd0171, 2026-11-25)。它严格只作正确性证据，不属于 Rust 1.100.0 的吞吐、CPU/op、RSS/PSS 或尾延迟对比。** 不可用本目录原始 probe 的构建时间、运行时间或内存数字作性能比较。

## 从这些实现中可以迁移的最小机制

单个事务需要完整可识别的恢复单位，以及在返回成功前覆盖该单位的持久证明。它不天然需要独占一次 sync；多个独立事务的完整记录可共享同步。把整个事务放在一条日志中，也不天然需要跨日志的每事务两阶段提交。[E2–E5、S1–S4；见源码索引。]

每条日志只由一个 owner 顺序追加并同步，解决同一文件的覆盖范围与提交顺序；不同日志可以并行。完成状态必须表示**实际已被同步覆盖的记录集合**。仅使用最大的完成序号，会把另一条慢日志中的较早记录误判为持久。[S1、S2、N2。]

S3 的依赖证明还需要 Nazo 原有的顺序：持声明 shard 锁，计算/编码，持久成功，然后发布并解锁。这样，真正依赖前驱状态的后继不会在前驱持久前入队。恢复允许独立日志之间的全局 LSN 缺口，同时严格校验单日志顺序、跨日志重复及每笔完整事务。如果后续 P 研究改变“持久后发布/解锁”的前提，必须重新证明依赖闭包，不能直接沿用当前结论。[N1、N2。]

这些机制建立了并行与合批共存的正确性基础。实际 batch 大小、sync/op、CPU/op、等待和吞吐仍需以完整引擎及隔离负载测量；本文没有把源码可行性当作性能收益。

## Nazo 的实验格式与验证边界

S3 初版 lane 身份头为 **40 B**；补入 checkpoint `base_cutoff` 后为 **48 B**。两个实验格式**不可互开**，没有隐式迁移。新 decoder 拒绝旧长度，旧 decoder 同样拒绝新长度。magic 当前仍相同，因此实验版本必须绑定源码/构建指纹；若将来成为稳定格式，需要明确的版本演进合同。

新 base cutoff 在 checkpoint 的权威 snapshot/cutoff 已持久后写入被清理的 lane，恢复据此拒绝缺失或落后的控制快照。这是冷路径格式完整性规则，不增加每事务 sync。前后成本比较须由每个版本分别生成相同逻辑历史，不能交叉打开数据来“测性能”。[N3。]

[REVIEW.zh_CN.md](REVIEW.zh_CN.md) 保留完整审查推导、S3 的错误传播/依赖反例及已执行的七模式故障结果。那些结果绑定其指定二进制，不自动覆盖后来的格式修改。冷路径方法位于 `research/parallel-cold/`；最初静态准备阶段结束后，固定 Rust 1.100.0 的 baseline/S3 已完成 16 次准备和 144 个冷路径观测进程，随后独立核对所有回执、完整值 oracle 和 RSS/PSS 样本，见 [AUDIT_COLD.md](../AUDIT_COLD.md)。针对源码中确认的完整 control snapshot 副本，另以原 prepared snapshot 和原 ELF 完成有界的 12 次 checkpoint/memory，见 [AUDIT_CHECKPOINT_MEMORY.md](../AUDIT_CHECKPOINT_MEMORY.md)。这些是单独的 Nazo 冷路径证据；不改变本目录 Kevy 原始 probe 的 Rust 1.100.1、correctness-only 身份，也不构成 Kevy server 的测量。

## 目录内容与重现

- `README.md`：结论、范围与原始证据身份。
- `SEMANTICS.zh_CN.md`：可独立阅读的四方语义表。
- `SOURCE_MAP.zh_CN.md`：符号、源码行号和固定官方链接。
- `REVIEW.zh_CN.md`：完整审查与验证记录。
- `source-manifest.json`、`artifact-manifest.json`：固定来源与文本制品指纹。
- `probe/`：Rust/C/Python 源码、Cargo manifest/lock、原始构建命令和小回执。

没有复制 `target`、可执行文件、共享库或数据库文件。`probe/build.py` 与 `build-command.json` 是最初 cache-link 构建的历史来源，含原机器路径；它们不作为可移植构建入口。常规 Cargo 重现方法见 [probe/README.md](probe/README.md)。所有重现都应在正式性能窗口结束后单独执行。
