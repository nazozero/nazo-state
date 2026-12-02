# Native Sync 同 ELF 消融

[后续完整引擎四 WAL 与官方对照](witness) · [宽度单变量](witness/width) · [最终采用决定](../engine-kevy/DECISION.md)

**采用决定：保留 726dd6b3 的单 WAL 路径。** 直接提交和复用缓冲区都未取得稳定综合收益。四调用者 4 KiB 下，普通 Nazo 的吞吐为 Kevy Embedded 7.0.0 的 0.639 倍，CPU/op 为 0.773 倍。用同一 Nazo ELF 把负载分成四个独立库可达 1.603 倍吞吐。保留单库原子性和恢复顺序的四 WAL 版本只有 1.218 倍，CPU/op 增加 25.0%。独立计数把新增 CPU 定位到合批变少后实际增加的 fdatasync 工作。[四库因果对照](BRIDGE.md) · [四 WAL 实现及决定](LANES.md)

生产参照为 `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63`。实验只检验正常单键覆盖的提交排队分配和序列化分配，保留当前强同步合同。候选补丁仅供重现。版本、主机与程序摘要见 [环境](environment.txt) 与 [收据](receipt.json)，七项指标、配对范围及调用计数见 [数据表](TABLES.md)，逐进程证据见 [CSV](rounds.csv)。

## 实验变量

- Plain 保留现有排队和 Postcard 新建缓冲区的做法。补丁只变更同 ELF 用于分流的方法签名和代码布局。单调用者 64 B 用原提交的独立 ELF 作额外校验。
- Direct 在持有提交状态锁、等待队列为空且这名调用者可立刻取得 journal 时，给本帧分配正常票号，从调用者借用序列化字节直接写入。存在更早待处理帧或当前不能取得 journal 时，沿用原有拥有型队列。同步、完成票号和失败收束复用同一个路径。
- Reuse 在 Direct 上添加每线程最多 16 KiB 的 Postcard 缓冲区。序列化前把 Vec 从线程局部缓存取出。用户代码和 I/O 期间无缓存借用。进入队列时转移所有权。成功的直接提交才归还适合缓存的分配。格式、CRC、写入位置和同步位置沿用原路径。

同一 ELF 的三种 Nazo 形态以 `NAZO_SYNC_PATH` 选择。公开入口、用户类型的序列化步骤、分片锁、默认安全哈希和事务原子性均相同。每轮使用相同种子的键序列与请求数据，进程内哈希保留正常随机种子。延迟和吞吐分开测量。每次测量重新填充 1024 键，先预热 0.25 s，吞吐窗 1 s，逐笔计时窗 2 s。核心三格各 5 轮，固定轮换启动次序。读数窗期只用覆盖请求。每进程比对 1024 个完整键值并正常关闭重开。RSS/PSS 是同进程的采样峰值，完整进程耗时和 CPU 另载于 CSV。

Kevy Embedded 7.0.0 使用官方 Rust 包和公开 `Store::set`，配置 256 分片、手动 TTL 维护、全新目录、`AppendFsync::Always` 与默认 `ReplayMode::Strict`。覆盖时先在分片写锁内更新值，再将借用的参数编码成分片 AOF 帧，刷新并等待 `sync_data`。该锁保持至调用返回。物理写入失败时，此处没有回滚已经发生的内存修改。本研究只比较成功 ACK 和正常重开。Kevy 的分片 AOF、错误可见性和恢复合同需要分列。[官方嵌入式 SET](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L31) · [AOF 写入和同步](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs#L333) · [分片恢复](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard_restore.rs#L145)

主机是 CNB RTE 的 x86-64 AMD EPYC 9K65、KVM、8 CPU 配额、`/workspace` overlay。CPU 182/184/186/188 是四个拓扑核所选线程，183 是试验 CPU 集中的额外线程。每个过程序列串行，复用采样锁。无法验证宿主 SMT 排他、guest 时钟之外的 steal、块后端和物理掉电持久性。本机没有 perf 命令。诊断另开进程，通过 glibc `LD_PRELOAD` 仅截取工作窗内分配和 `write`、`writev`、`fsync`、`fdatasync`。累计同步阻塞可包含调度，文件描述符并行调用只证明用户态在飞的系统调用重叠。七项指标主表未移入诊断时序。

## 正确性检查

- 原 ELF 与三种实验形态写入相同的八种边界值、多键事务和 owned delete，产生相同 WAL SHA-256。原实现可重开各实验文件，实验实现可重开原文件。序列化返回错误时验证 WAL 无变化且键未发布。[字节与重开收据](wal-proof.txt) · [验证摘要](correctness.json)
- 三种实验形态各运行 121 项 `cargo +1.100.0 test --locked --offline --release --workspace --all-features` 验证。独立的 owned-many 故障脚本对每个候选探测 put/delete 的六个点。覆盖 ENOSPC（头部和部分写入）、真实同步后 EIO，以及部分写入、同步后、ACK 后的 SIGKILL。成功后恢复与故障后的完整事务边界均按原有断言验证。[Direct](fault-direct.json) · [Reuse](fault-reuse.json)

## 复现

在独立 Linux 目录放置 `git archive --format=tar --output=nazo-native-sync-726dd6b3.tar 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63` 生成的源码归档、下方脚本和 Rust 1.100.0。使用锁定依赖预填充 Cargo 缓存后运行 `bash reproduce.sh`。该脚本保留正式计划的目录和 CPU 编号。迁移到其他主机时需在 `run.py` 调整 CPU 选择，并生成新计划与新收据。[重现脚本](reproduce.sh) · [源码消融](study.patch) · [统计](report.py)

字节实验把 [wal-probe.rs](wal-probe.rs) 放到两个源码树的 `examples/wal-probe.rs`，分别以 `cargo +1.100.0 build --locked --offline --release --example wal-probe` 构建。程序接收 `write|open DIR`，对原目录和 Direct、Reuse 目录配对运行 `open`，再以 `sha256sum */state.wal` 比较。用修改后源码运行 `cargo +1.100.0 test --locked --offline --test owned_many_durable --no-run` 后，以相同 `NAZO_SYNC_PATH` 运行 `python3 tools/acceptance/check_owned_many_faults.py`，传入 --test-binary TEST_ELF --data-root FRESH_DIR --output RECEIPT_JSON。

## 既有反例

现有 Journal 每帧按实际完成写入 CRC、头部和载荷，不移除 CRC。历史 writev/PreparedFrame 已固定分组四调用者 4 KiB 吞吐退化，原样添加没有新收益依据。[PR 55](https://github.com/nazozero/nazo-state/pull/55)

多文件并发同步锁定的是受控成功路径收益，S1/S2 完整候选要同时解决发布和恢复依赖。预分配、同 inode 长度边界、原子设备能力及新局部持久布局已经有独立研究。本次只验证当前合同下真正删除的两项工作。[并行实证](https://github.com/nazozero/nazo-state/issues/64) · [候选对照](https://github.com/nazozero/nazo-state/issues/66) · [恢复](https://github.com/nazozero/nazo-state/issues/67) · [物理写入边界](https://github.com/nazozero/nazo-state/issues/74) · [上一代强同步结论](https://github.com/nazozero/nazo-state/issues/78)

