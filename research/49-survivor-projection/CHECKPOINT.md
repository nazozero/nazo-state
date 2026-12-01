# #49 研究检查点 · 幸存状态、回收证据与触发间隔

生产参照 af3f425。研究分支直接继承 27456852，在新目录 research/49-survivor-projection 内独立编译。协议、完整生命周期表、故障语义见 [研究报告](README.md)。成熟源码和原始论文见 [对照](SOURCES.md)。

## 同一实现，只改变何时清理

63 个 4 KiB 冷值，12,288 笔 32 B 热更新，轮转三个文件。每笔 64 B；每 16 笔清理等于仅增长 1,024 B 就扫描全部文件，每 4,096 笔清理等于容许增长 262,144 B，约等于初始存活编码量。两个面板各有三组三臂进程，每组顺序交错；触发间隔的两个面板顺序执行，墙钟和 CPU 可能受时段影响。两组都在第 6,144 笔重开；最后排空并严格重开、逐键核对。单位为实际应用字节和成功同步调用。

| 每次完整轨迹，使用前缀截断 | 每 16 笔 | 每 4,096 笔 |
| --- | ---: | ---: |
| 前台写入 / 文件同步 | 786,432 B / 12,288 | 786,432 B / 12,288 |
| 定期维护轮数 | 768 | 3 |
| 定期维护读 / 写 | 200,562,272 / 66,625,536 B | 1,564,352 / 260,256 B |
| 每笔热更新分摊维护写 | 5,422 B | 21.18 B |
| 维护文件 / 目录同步 | 2,304 / 768 | 9 / 3 |
| 生命周期读 / 写（含种子和重开） | 201,602,784 / 67,670,832 B | 2,735,136 / 1,305,552 B |
| 高峰实际分配 | 360,448 B | 618,496 B |
| 中途重开读 / 最终重开读 | 260,128 / 260,128 B | 390,400 / 260,128 B |
| 全进程 CPU 中位 | 826.457 ms | 104.911 ms |
| 单次定期维护耗时中位 | 0.887 ms（2,304 次） | 2.338 ms（9 次） |

延后维护实测用更高峰值空间和更长单次停顿，将维护写降低 256 倍。以两臂都付费的前台与维护写计，较长间隔为 85.18 B/热更新。种子另收费，不能把 85.18 B 当作设备写入量。较长间隔只有九个维护样本，不能推断其 P99 或 P99.9。这里没有实现自动选择间隔。通用策略需约束两轮之间容许的追加字节、可接纳的最坏暂存空间和停顿，值大小或删除分布改变时要重新核算。[短间隔账本](evidence/dense-16.json) · [长间隔账本](evidence/dense-4096.json)

## 生产参照

在独立导出的 af3f425 上通过公开 DurableStore API 运行相同的 63 个冷值、初始三笔 21 键事务和 256 次热更新。其实际热帧为 57 B/笔。生产每 16 笔 checkpoint 的 16 次维护从已驻留的类型化表重编码，文件读取为零，另写 4,135,408 B，各付 16 次文件和目录同步。仅留 WAL / 定期 checkpoint 的最终开库分别读 273,061 / 258,463 B。研究原型的 dense fold 维护写较少，同时产生数 MiB 的严格扫描读以及更多文件同步。两套程序的编码、文件数、开库封存和显式 drain 次数不同。这是对具体工作量和保证的核查，不能用跨程序的绝对耗时直接排名。[生产驱动、计数、命令和限制](production-control/README.md)

## 决定与交接

1. 保留单文件局部决定、同步后确认、跨文件独立确认和不等待的自然合批。无门控 4 / 16 调用者的全部样本平均每次同步覆盖 1.178 / 1.207 笔。强制阻塞一个文件时另一文件先确认，同文件未覆盖的 tickets 等自己的同步。[并发收据](evidence/concurrency.txt)
2. 保留无需书签的前缀判定、保序输出及跨文件旧值覆盖条件。删除的最后一份证据必须持续到旧值退出可恢复集合且命名变更封存。在删除和重新插入之间省略最后一道屏障已有反例。用下一轮原有维护接续这项工作，能够避免单独为每个删除标记同步。
3. 维护拿全部分片，仍会阻塞普通读写；高频扫描宽冷状态，付出的 CPU、读写和到达队列成本足以阻止生产晋级。开放负载三轮中，每轮 4,096 笔，有 1,059–1,068 笔在 fold 的维护区间内完成发送并一直等到维护结束后才进入 API。生产者的唤醒迟到分开记录，P99.9 的排序跨轮变化。[开放负载](OPEN_LOAD.md)
4. TTL 的每句柄单调语义和显式退休另有实际验证。两笔过期键合为一个删除决定收费 44 B 和一次文件同步，之后两次维护均另收费。单笔超过 16 MiB 时显式拒绝；类型化开库逐行验证、生产级事务 API、大集合 TTL 检查点等仍需独立的兼容性工作。[TTL 专项](TTL.md)
5. 维持原有生产选择。C 可直接复用“先去掉跨文件墓碑”与“未封存即从低世代重用键”两项反例，以及同一布局下 1 KiB / 256 KiB 触发的读写、同步和空间收据。该结论无需 C 更换其布局，也没有发起设备面板。进一步决策取决于实际允许的峰值空间、严格重开预算和停顿预算；现有证据未给出一套对所有负载均更优的实现。

## 发布时收到 C 的新检查点

S 的实现和全套原始收据固定在 80cd2b9ed57f1c5dc64ea445fd8d001ea619a59b。发布前再读 #74，C 已完成 14f3672d 的可信提交机制筛选。两站同一向量、帧和队列下，4 KiB 的 RWF_DSYNC / pwritev2+fdatasync 配对中位为 0.977–1.060。八调用者双通道可同时同步两批，每次约 2.14 帧；单通道约 4 帧，XFS 双/单通道吞吐为 2,262 / 2,226 op/s，overlay 为 2,767 / 2,706 op/s。S 的普通文件前台也能并行和合批，其净收益仍须在指定负载及介质上实证。

C 的 SQLite 3.54.1 ATTACH WAL FULL 在首个 WAL 同步后杀进程，两站各三次均恢复为 (2,1)，两个独立库的 integrity_check 都通过。S 将有限多键写放进一个文件的一帧；清理能按文件独立发布，是因为它重写的各个中间像在逻辑上等价。前者的原子性证据不能用后者的目录批同步替代。C 的 Kevy / af3 稳态排名在短程计入打开、重写、重开后反转，进一步支持单列完整生命周期。本轮维持 af3f425，没有新的物理执行资格或额外设备实验。[C 的完整结果](https://github.com/nazozero/nazo-state/blob/14f3672d4fa3801ece69f734b618f4b769557e13/research/74-commit-mechanisms/evidence/RESULTS.md) · [C 的设备及外部 ACK 见证条件](https://github.com/nazozero/nazo-state/blob/14f3672d4fa3801ece69f734b618f4b769557e13/research/74-commit-mechanisms/CHECKPOINT.md)

## 复现

Linux、Rust 1.100.0、Edition 2024。核心 probe 仅依赖标准库。以下在本目录运行。需要 Python 3.11+、C 编译器，以及可放实验数据的 tmpfs。生产对照另按子目录说明从固定版本编译。输出时序会依 CPU 和调度变化。已归档的输入源码、收据及压缩逐笔数据可用清单验证。

```sh
rustc --version --verbose
cargo build --locked --offline --release
TMPDIR=/dev/shm cargo test --locked --offline --release -- --test-threads=1
cargo clippy --locked --offline --release --all-targets -- -D warnings
python3 model.py
python3 faults.py target/release/probe --output /tmp/fold49-faults.json
python3 lifecycle.py target/release/probe --output /tmp/fold49-lifecycle.json --rounds 256 --interval 16 --blocks 6
python3 lifecycle.py target/release/probe --output /tmp/fold49-16.json --scenarios dense --rounds 12288 --interval 16 --blocks 3
python3 lifecycle.py target/release/probe --output /tmp/fold49-4096.json --scenarios dense --rounds 12288 --interval 4096 --blocks 3
python3 open_run.py target/release/open_load /tmp/fold49-open.json /tmp/fold49-open-traces
sha256sum -c SHA256SUMS
```

[并发门控命令](CONCURRENCY.md) · [类型化及 TTL](TTL.md) · [未改动的生产基线驱动](production-control/README.md)
