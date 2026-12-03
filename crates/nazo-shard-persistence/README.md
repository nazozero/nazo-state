# 分片异步持久化

这个 Rust 库为单键字节 KV 提供内存写确认、后台增量 WAL 和分片快照。主 crate 启用 `async-persistence` 后即可通过 `nazo_state::shard_persistence` 使用全部公开接口。每个持久化分片有自己的表、双缓冲队列、文件线程、序号和目录。文件线程使用缓冲顺序写，CRC32C 在该线程计算。直接依赖只有项目已有的 `parking_lot`。

## 接入

对新的独立数据目录调用 `Engine::open(path, Config::default())`。通过 `try_put(key, value)`、`try_delete(key)` 写入，通过 `read(key, |value| …)` 借用值。读回调持有当前分片的锁，应保持简短，禁止重入引擎。可运行的示例演示保存、关闭和重新打开。

```sh
cargo run --locked -p nazo-shard-persistence --example basic
cargo test --locked -p nazo-shard-persistence
```

| 模式 | 普通写成功的条件 | 后台工作 |
|---|---|---|
| `AsyncWalAndSnapshot`（默认） | 单分片内存修改与 WAL 入队均已完成 | 合批顺序写增量，分片 WAL 达到字节阈值后生成快照 |
| `SnapshotOnly` | 分片内存已修改 | 分片定时保存有变化的表，主动 drain 或有序关闭也会保存 |
| `Disabled` | 分片内存已修改 | 全程纯内存，打开和关闭都无需数据目录或 I/O 线程 |

默认使用 8 个分片，每分片最多 4,096 个待处理事件、16 MiB 键和值缓冲，WAL 阈值 64 MiB，每次扫描最多 64 个槽位。`SnapshotOnly` 的默认周期为 60 秒。每条 Put/Delete 的 WAL 开销为 21 字节加键和值的字节数。Put 写入被替换的完整值。分片数必须是 2 的幂，打开已有目录时须使用相同分片数和模式。文件格式、截断规则和 CRC 的逐字节定义见 [FORMAT.md](FORMAT.md)。

## 准入和排空

同一分片的业务线程复用保护内存表的锁。后台从该锁下交换两个向量，释放锁后再写盘。队列的项数和字节限额同时覆盖已交换出去、尚未写完的批次。无空间时 `try_put` 或 `try_delete` 返回 `WriteError::Full`，业务状态与分片序号均保持在原值。调用方可以丢弃请求或等待后重试。`try_put_shared` 接受共享键值，便于重试时复用分配。单次请求自身超过字节预算会返回 `TooLarge`。同分片锁竞争、哈希表扩容和调度仍会反映在前台延迟中。

若某分片空闲队列空间为 B 字节，业务以 λ 字节/秒入队，文件线程以 μ 字节/秒持续排空，λ > μ 时，队列约在 B/(λ−μ) 秒后用尽。快照期间同一文件线程流式输出镜像，后续 WAL 写暂时积在队列内。缩小快照阈值或扩大单分片活集会增加触及队列上限的机会。可通过 `stats(id)` 观测队列项数、字节峰值、Full 次数和错误，通过 `snapshot_tick(id)` 观察快照窗口。

`OsManaged` 是默认策略，自动 WAL 批次和快照只提交给操作系统。`EverySec` 在后台约每秒同步有变化的 WAL，`BatchSize(n)` 按新增 WAL 字节触发后台同步。后两种策略还会同步每个新快照代的发布。三种策略的普通写均在内存准入后返回。

- `drain_shard(id)` 等待调用前已准入的本分片写入提交给 OS。`SnapshotOnly` 会为有变化的数据发布快照。
- `flush_shard(id)` 还同步当前 WAL，若本次操作发布新镜像，也同步该代文件。此前按 `OsManaged` 发布的镜像只保有当时的保证。
- `close()` 通知各分片独立排空并回收线程，返回首个后台错误。`OsManaged` 有序关闭仅要求提交给 OS。显式排空和关闭可以等待磁盘。

## 快照与恢复

适配器实现 `ShardState` 的 `get`、`apply`、`begin_snapshot`、`snapshot_chunk` 和 `end_snapshot`，通过 `EngineWith::<MyTable>::open_with_state` 使用。`apply` 必须原子、不可失败。同一分片的回调串行执行，每个分片同时最多一个快照。每步扫描限额按已检查的槽位计，返回拥有键值引用的 `SnapshotRow`。协议和参考实现见 [memory.rs](src/memory.rs)。

`MemoryShard` 开始快照时只记录游标和当前长度。覆盖或删除尚未扫描的槽位时，只保留第一次修改前的键值引用。删除把尾行移入空槽，两个受影响位置分别保护。文件线程分段提取切点时存活的每一个键，在分片锁外计算校验和并写盘。并发修改足够密集时，旧值保留量可达切点时整个分片的活集，另有当前扫描批次及容器容量。

各分片在打开时并行校验自身的 manifest 和选中快照，再重放连续的 WAL 前缀。发现坏 CRC 或残帧会从该帧起截断到文件末尾，丢弃量见 `stats(id).repaired_bytes`。已发布快照或 manifest 损坏时，聚合的 `open` 返回错误。运行中后台失败只关闭该分片的写准入，已准入的内存状态仍可读取。进程被杀可能丢失尚未提交给 OS 的数据，各分片可恢复至不同序号。

根目录内的 `state.wal/` 在创建时固定分片数和模式，也阻止旧版引擎误开目录。各分片的数据位于 `shard-N/`。现有 `WriteStore` 和 `DurableStore` 调用保有原来的写确认和文件格式。新入口支持字节键值单键操作。实测负载、恢复校验和延迟分布见 [性能结果](../../research/shard-async-bench/RESULTS.md)。

## 正确性验证

- [公开接口测试](tests/autonomy.rs) 在快照切点后插入、删除、覆盖数据，复制实际发布的文件并重开，逐键核对切点状态。Linux FIFO 测试暂停一个分片的文件线程，检查该分片拒绝超额写入，并验证另一分片仍可独立保存。
- [磁盘格式测试](src/disk.rs) 逐字节截短最后一帧，翻转中间帧的 CRC，再次打开验证截断位置和序号。子进程分别在 manifest 改名前后被终止，验证重开时选中的代。
- [后台故障测试](tests/worker_failure.rs) 让外部表在快照清理时 panic，检查等待者收到错误、已准入值可读、目录所有权一直保持到关闭。[初始化测试](tests/autonomy.rs) 覆盖同时首次打开时的配置竞争，以及部分分片已建立时以错误模式重试。
