# 泛型 Sync 的可执行合同

实现固定在 [e5bfb1c5](https://github.com/nazozero/nazo-state/commit/e5bfb1c5bb7b57797bd87d3b25bed78ac605990d)，原生产参照为 ce961375。两个决定互相独立：写回调在分片准入时检查健康，执行持久化序列化前再检查；调用者只在其值需要独占资源交接时使用 `set_expiration_releasing_owner`。

## 来源与兼容

普通 `set_expiration` 仍写原有单条 Put。新方法为单条完整续期记录使用 Postcard 长度 1、操作编号 2，后续依次编码 K、V、绝对期限。CRC、长度反码、每个调用的原子帧、真实同步及同步后发布不变。缩短到过去仍编码 Delete。新操作的长度等于对应的旧 Put。恢复先校验完整外层帧，再解码键；仅对显式记录在私有恢复状态中释放该键的旧 V，保留首次驻留的原生 K，然后解码完整 V 与期限并检查尾字节。已过旧期限时也有自包含值。失败或 panic 不会返回部分恢复的 store。

| 输入 | 冻结读者 | 研究读者 |
|---|---|---|
| 普通 Put、事务、历史完整快照 | 沿用原行为 | 沿用原行为，包括 Serde 错误、原生 Eq 与旧 Put 的先后顺序 |
| 独占值，旧式完整 Put 续期，未 checkpoint | InvalidData | InvalidData |
| 独占值，显式交接续期 | 拒绝未知操作 | 重开并取得同一真实文件锁 |
| 显式续期后，已成功创建普通完整 checkpoint | 可读该快照 | 可读该快照 |
| 要求前任仍存活的解码器，普通续期 | 重开成功 | 重开成功 |

旧格式两条相同对象镜像可能来自续期或真正替换；不能从 CRC、键值相等或二次扫描中获得来源。已经打不开且无外部来源信息的旧文件，本研究没有通用迁移器。如果原句柄仍健康，成功的显式 checkpoint 是已验证的旧格式切点。两种接口都保留完整的前台序列化及其失败合同。显式交接针对 V；本研究没有扩展为任意 K 的独占获取协议，也不改变普通 Put 的跨键生命周期。[S 的同字节见证](https://github.com/nazozero/nazo-state/blob/583b0d227f1afd704e3007b7d4437b9366da99a4/research/49-generic-recovery-boundary/README.md) · [V 的真实 OS 文件锁探针](https://github.com/nazozero/nazo-state/blob/43ab6b5fb549203276da8fa051780f8274ca4fb0/research/77-independent-audit/durability/probe.rs)

## 两个否定实验

1. **自动提前释放。** 合法的注册对象要求第二次恢复时仍能找到存活的前任。自动交接版本 b8cd00fa 在相同公开调用下从成功变为 InvalidData，两个进程均完成析构。显式方法使原接口继续满足它，调用者可表达与之相反的独占合同。[反例源码](predecessor.rs) · [实测](automatic/predecessor.txt)
2. **仅写期限。** 在研究导出的完整引擎中将显式记录换成 key + deadline，保留帧、同步、事务、checkpoint 等原代码。两个键同一事务写入后续期，常规情形的解码数从 3 变 2，公开读取得的原生实例序号从 3 变 1。原期限过后才重开时，前一已过期的 Put 正确清除了基底，已 ACK 的取消过期缺少可恢复值；显式完整镜像仍能重开。拒绝序列化的 V 还让原操作 Err、WAL 不变，而仅期限版本返回 ACK 并改写 WAL。含 checkpoint、删除及不同键重新取得的对照也已运行。这些反例排除直接替换，未证明所有新格式都无法实现不同的、明确声明的生命周期合同。[干预](ttl_delta.py) · [十格结果](ttl-delta.json)

成熟字节数据库能在明确的数据单元和快照边界内跳过旧版本。LevelDB 按内部序号与用户键决定可见项，SQLite 使用页号和提交上界。二者都不执行本项目任意用户提供的 V 解码器。WiscKey 将大值与索引分离并承担回收和次序成本，本轮的同步重叠及固定字节证据没有支持增加这套结构。Linux 的 fdatasync 经 VFS 调用文件系统同步回调，系统调用次数不能单独推导物理 SSD 内部操作数。[LevelDB 源码](https://github.com/google/leveldb/blob/1.23/db/db_iter.cc) · [SQLite WAL 源码](https://github.com/sqlite/sqlite/blob/1b571af11a0348773889f45b66d319577026b775/src/wal.c) · [WiscKey 原文](https://www.usenix.org/conference/fast16/technical-sessions/presentation/lu) · [Linux fs/sync.c](https://github.com/torvalds/linux/blob/v6.12/fs/sync.c)

## 故障与生命周期

- 真实 checkpoint.tmp 路径故障先发生，放开原本停在 Hash 的调用后，旧版 update / transaction 各运行一次回调，新版均为 0。普通 read / 动态读取两版均为 0。每一格都检查错误、WAL 原字节及重新打开的 (7, missing)。
- 真实只读 WAL 描述符触发另一写入失败。此前已准入的更新可以返回它自己的 staged change，随后已知失败会阻止新一轮用户序列化。已经执行的外部副作用无法撤销。检查点取得所有写锁后也重新检查健康。
- 单键拒绝以及单键、事务在 codec unwind 时先释放分片锁，再析构引擎已接收的 staged value 和 result。相同的 panic 回归放到 b3a11b7，4 个析构中可重新取得读锁的为 0；保留版本为 4。用户回调内部临时量仍按 Rust 自身的 unwind 顺序处理。没有引入全局读写锁。
- 所有独立进程使用真实文件与同步。V 的 OS 锁、旧/新读写交叉、S 的历史首错/事务/键身份与跨键租约、截断、坏 CRC、用户解码 panic 和目录锁重取分别通过。原有 TTL ACK 后 SIGKILL 与事务 SIGKILL 在工作区回归。进程退出不会模拟物理断电。[结果](explicit/correctness.json) · [代码回归](../../../tests/renew_lifecycle.rs)

## 复现与数据

下例在 Git 对象包含 ce961375、43ab6b5f、583b0d22 以及候选提交的签出运行，需 Python 3.12+、Cargo/Rust 1.100.0、Linux 和普通可同步文件系统。prepare 也可在 Windows 运行，将导出目录复制到 Linux 本地磁盘再执行 run。V 的原始故障门控只修改新版预期计数；独占方法的测试只替换写方调用，不改 serde、锁或读取器。普通 API 另由原封不动的 V 源码运行。

```sh
cd research/c-next/recovery
python3 reproduce.py prepare /tmp/nazo-c78-final
python3 /tmp/nazo-c78-final/run.py run /tmp/nazo-c78-final
python3 ttl_delta.py /tmp/nazo-c78-final
cargo +1.100.0 test --manifest-path ../../../Cargo.toml --workspace --all-features --locked
```

每个工作量按盲于结果的交替顺序配对六轮，每次独立进程，容量与逐笔计时分开。内存取测量后活跃进程的 smaps_rollup，CPU 取单调用线程 schedstat 运行时间，不含磁盘睡眠。Sync 的 512 笔续期、128 笔覆盖只支持定向成本诊断；其中的顺序百分位，尤其 P99.9，不能充作正式长尾验收。open 是同一进程内关闭句柄后的完整重建，文件此前刚被访问，未清操作系统页缓存。关闭/重开、全值校验、checkpoint 与 checkpoint 后重开另计。不同阶段的 PSS 或分位数不能相加。

[七指标配对及范围](summary.json) · [逐轮](explicit/rounds.csv) · [重开、维护及 WAL 字节](explicit/lifecycle.csv) · [编译器与实际 ELF](explicit/identity.json) · [PMU 结果](pmu.json)。两次研究实现换版前的观察保留在 pilot（50bb76ad，更长工作量，中途因缺少序列化准入检查而停止）、automatic（b8cd00fa，自动交接）和 pre-unwind（b3a11b7，显式交接），不混入最终配对。仅 automatic 和最终显式引擎的完整驱动提供 --generation 选择。四核 WSL2 客体没有独占宿主或冷介质凭据。


## 最终源码的成本

六对容量进程中，显式交接/原续期的吞吐比为 64 B 1.009×、4 KiB 1.011×，CPU/op 为 0.984×、0.985×。相同字段的单条编码等长；每轮实际绝对期限不同，Postcard 纳秒 varint 宽度可不同，64 B 容量组两个 WAL 长度相差 512 B（512 次续期），因此不把不同墙钟的文件称为逐字节相同。4 KiB 历史重开的容量组墙钟与 CPU 中位比为 1.168×、1.269×，尾延迟组历史为 1.153×、1.359×。显式交接有真实的重开成本。

原生 Memory 命中、覆盖和两键事务吞吐分别为 0.999×、1.002×、1.007×。命中 CPU/op 为 1.096×，六轮范围 0.920–1.347×，超过 1.05 工程线；单进程命中容量窗口约 12 ms，schedstat 读数只作短窗警戒。该普通读取不执行持久化准入检查，现有输入未定位差异来源，不能给出全格无回退裁决。覆盖和两键事务的 CPU/op 均约 0.999×。
