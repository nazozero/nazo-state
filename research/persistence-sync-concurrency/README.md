# #49：单 WAL 同步并发研究

研究日期：2026-12-01（Asia/Shanghai）。固定父候选为 PR #63 的
`af3f425c13d345e168eddb91dec60ee53baee237`，完整吸收独立验收 #64。

**采用结论：F 的生产候选保留 af3f425，不采用 S1 或 S2。** 本轮确认了当前设备
的同 inode 同步并发空间，也实现并验证了不放松持久化合同的最小候选；完整引擎
成绩没有支持采用。固定的协议约束、方法、完整正反证据和可复用测试供 F 吸收，
见 [F_HANDOFF.zh_CN.md](F_HANDOFF.zh_CN.md)。本研究没有宣称单 WAL 问题已得到
可采用的生产修复。

## 本轮回答的问题

同一个 WAL 的完整追加顺序，不等于所有调用者必须串行等待设备同步。
本轮先测真实持久文件系统的并发能力，再实现保持原合同的最小候选，最后用完整
引擎检验收益。设备控制、完整路径成绩、协议正确性和生产采用是四个不同结论。

本目录保留两种极小候选：S1 是共享同步句柄、收齐同期结果才确认的
draining epoch；S2 在同一安全协议上限制额外并行批次，检验是否能挽回自然
Group Commit 的摊销。S2 的事前停止规则见 [S2_PLAN.zh_CN.md](S2_PLAN.zh_CN.md)。
S1 固定在本分支根源码，S2 另保留精确 patch 与源码，不自动合并至 F。

## 1. 固定基线与 #64 的证据继承

| 项目 | 固定身份 / 结果 |
| --- | --- |
| 基线 commit | `af3f425c13d345e168eddb91dec60ee53baee237` |
| 基线 tree | `b7ead690d2b0ed4992d55c7a4968af5566a0ee24` |
| 基线 107 文件清单 SHA-256 | `17e7875116e06fa8460788e68b5cf6c40cfd2f58d514e89214353899b6ee9346` |
| #64 方法包 SHA-256 | `f4ebd03c66fdab1aecf719325b825f587c71d8a74096358b1ad4a819bbcbe6ea` |
| #64 结果包 SHA-256 | `bdf32d1e4d9e7078f9ac3f0e7d36af37beacc761101a16dcc8b8c5bce2e3b913` |
| #64，4 callers / 4 KiB，Nazo / Kevy 吞吐 | 五轮配对中位 `0.652364899` |
| 同一格 CPU/op | 五轮配对中位 `0.892056699` |
| #64 原同步控制，并行 / 串行 | 五轮配对中位 `3.114933` |

完整恢复了评论所附分片，验证归档摘要，再从 CSV 独立复算上述数字。
原 3.11× 控制是 **四个独立文件**，比较全局锁覆盖 write+fdatasync 与各文件独立
锁；它没有检验同一 inode 并发，也没有 Group Commit。原样本每过程 4,096 次，
不能报告合格 P99.9。详见 [独立结果复核](REVIEW_RESULTS.md) 与
[设备报告](device/RESULTS.md)。

本轮基线工作树的原 107 个输入逐字节符合清单。候选没有修改 `src/store.rs`、
`src/lib.rs`、根 Cargo.toml / Cargo.lock 或 Rust 工具链；默认 RandomState、
内存表、事务取锁规则和 Drop 生命周期均保留。生产变更只在
`src/commit.rs`、`src/journal.rs`、`src/durable.rs`。

上游来源：[Issue #49](https://github.com/nazozero/nazo-state/issues/49)、
[固定 PR #63](https://github.com/nazozero/nazo-state/pull/63)、
[独立验收 #64](https://github.com/nazozero/nazo-state/issues/64)。

## 2. 最低协调成本

以当前 [持久化合同](../../docs/semantics.md) 为前提，令 A → B 表示 B 使用或覆盖了
A 的结果。需要保留的是下表中的边，不是“每个请求必须独占一次全局同步”。

| 要求 | 最低必要协调 | 本轮保留方式 |
| --- | --- | --- |
| 独立写入 | 帧不能相互覆盖；自己的完整数据得到持久证据 | 短追加临界区；同步允许重叠 |
| 冲突与跨分片事务 | 先锁定声明的完整键集；逻辑修改作为一个原子恢复单元 | 原分片锁序与完整事务帧 |
| 原子发布 | 完整事务持久后，才在受保护键上发布 | 原持久化 hook 与发布位置 |
| ACK 持久化 | durable(T) < publish(T) ≤ ACK(T) | epoch 全部同步结果已分类且成功 |
| 恢复顺序 | A → B 时不能恢复依赖缺失的 B，也不能反序覆盖 | 单 WAL 原追加顺序；冲突前驱持久后才可被后继观察 |
| 不完整写入 | 未 ACK 事务可完整存在或缺失，不能只恢复一部分 | 原长度、逆长度、CRC 与末尾截断规则 |
| I/O 失败 | 失败结果不等于事务回滚；停止使用并重开判断状态 | 原全局 fail-stop，加覆盖在途批次的 RAII |
| checkpoint | 新快照和目录名持久，且不能让旧 inode 的 sync 证明新 inode 的写 | 原全分片排空、文件 sync、rename、目录 sync；之后更新同步句柄 |

跨数据分片不必直接变成跨日志两阶段提交。一个进程仍可把整个事务写进一个
完整帧；只有真的把持久决定拆到独立参与者，才需要相应的 prepare/decision
协议。独立事务之间没有必须串行同步的语义下界，但解除同步独占也不能删掉
错误汇聚、持久覆盖范围和恢复依赖。

### 为什么不能“解锁后各自 fsync 成功就 ACK”

Linux 同一 open file description 上的 writeback 错误观察位置会被推进。
`dup` / `File::try_clone` 共享这个 description。A 的同步已经消费 EIO，但 A
尚未回到用户态发布 failed；此时 B 的同步可以返回成功，普通 atomic 健康检查
仍看不到 A 的错误。更强的内存序不能发布一个尚未发生的用户态写入。

S1 把所有已准入的 write/sync 纳入一个封闭完成期。第一份同步结果被分类后停止
新批准入；只有全部已准入批次都分类成功，才放行这一期的 ACK。计数包含仍处于
write 阶段的批次。完成边界是 `written_through`，不能用包含未写入排队请求的
`next_ticket`。失败或 unwind 使全局失效，并唤醒等待者。

这里保留原合同的并发边界：无关的后续失败仍可能发生在一个方法的最后健康检查
之后；不承诺全局不存在这一竞争窗口。每个已 ACK 修改仍必须先成功同步再发布。

这保留了共享 description 的失败合同，也明确引入等待最慢同期结果的成本。
本轮没有把该成本隐藏在计时边界之外。完整证明、独立预开句柄备选及其文件系统
前提见 [ARCHITECTURE.md](ARCHITECTURE.md)；反例和负控见
[故障复核](faults/REVIEW.zh_CN.md)。机制来源为
[Linux VFS writeback errors](https://docs.kernel.org/filesystems/vfs.html#handling-errors-during-writeback)
与 [errseq](https://docs.kernel.org/core-api/errseq.html)。

## 3. 成熟方案比较后的最小选择

| 路线 | 价值 | 在本项目增加的必要工作 | 本轮决定 |
| --- | --- | --- | --- |
| 调用者 Group Commit | 一次同步服务多个请求 | 基线已经实现 | 必须作为强对照，不能把再加批量称为新方案 |
| 主动等待凑批 | 用排队时间增大批次 | 延迟与尾部成本、负载依赖 | 不引入计时器或固定等待 |
| 单 WAL 并行 sync | 保留格式、短追加序与原恢复程序 | 错误汇聚、完成前缀、checkpoint 句柄生命周期 | 设备门后先做 S1/S2 |
| WAL / 内存发布流水线 | 重叠不同阶段 | 发布顺序与事务锁约束 | 现有独立分片发布已有并行空间；不是本轮已证瓶颈 |
| 完整事务分配到多条日志 | 多 inode 同步，lane 内仍可成批 | 全局序号/依赖、恢复合并、manifest、缺 lane 检测、快照 cutoff 与回收 | 4 KiB 多 inode 未稳定胜过同 inode，不先增加恢复格式 |
| 按数据分片拆事务 + 2PC | 独立参与者共同决定 | prepare/decision、未决恢复 | 当前完整事务可单帧，额外协调没有必要证据 |
| Taurus 式依赖向量 | 弱化全局序列，允许更宽的并行日志/恢复 | 前驱元数据、持久前沿、依赖恢复 | 借用其依赖论证，不复制整套系统 |

RocksDB 的 Group Commit 合并当前合资格请求，不主动延时凑批；其 Pipelined
Write 是 WAL 与 memtable 阶段的重叠，公开示例使用内存文件系统，不能当作本机
持久设备同步并发的成绩。PostgreSQL 对 commit_delay 也要求计入延迟并在设备上
实测。论文/系统的公开倍数均未外推到 nazo-state。

主来源：[RocksDB WAL Performance](https://github.com/meta/rocksdb/wiki/WAL-Performance)、
[Pipelined Write](https://github.com/meta/rocksdb/wiki/Pipelined-Write)、
[PostgreSQL 18 WAL Configuration](https://www.postgresql.org/docs/18/wal-configuration.html)、
[Taurus 原文](https://db.cs.cmu.edu/papers/2020/p189-xia.pdf)、
[Gray / Lamport transaction commit](https://lamport.azurewebsites.net/video/consensus-on-transaction-commit.pdf)。

## 4. 设备门：并发空间存在，不能直接兑换为引擎收益

本机数据目录在 `/workspace`，文件系统为 `/dev/vdb` / ext4。`/tmp` 是 tmpfs，
只用于协调锁，没有用来测持久数据。可见 CPU 0–8，实验按记录的 CPU 集执行。
物理独占、隐藏祖先配额与设备掉电行为未知。本机不同于 #64 的 CNB overlay / EPYC
环境；这里的结果不能替代原 CNB 或用户实际生产设备复测。

四模式（同 inode 串/并行、分文件串/并行）× 1/4 调用者 × 64 B/4 KiB × 五轮，
80/80 完成。每线程 1,024 次真实 fdatasync，合计 204,800 条记录经过完整字节、
身份、线程内顺序、总数和长度核验。同 inode 控制采用各线程独立 open。

| 四调用者，配对比值 | 64 B | 4 KiB |
| --- | ---: | ---: |
| 同 inode 并行 / 串行吞吐 | 2.2967×，5/5 更快 | 2.3034×，5/5 更快 |
| 分文件并行 / 串行吞吐 | 3.0360× | 2.6382× |
| 分文件并行 / 同 inode 并行吞吐 | 1.2497×，5/5 更快 | 0.9441×，2/5 更快 |
| 同 inode 并行 / 串行 CPU/op | 0.8987× | 0.8152× |
| 同 inode 并行 / 串行 P95 | 1.8807× | 1.6652× |
| 同 inode 并行 / 串行 P99 | 0.8280× | 0.6113× |

4 KiB 平均在途同步中位从 0.956 增至 3.529。P95 在两种尺寸下五轮都变差，不能
概称尾延迟改善。这个控制每操作一次同步，没有基线已有的成批优势。

## 5. S1 完整路径结果

### 原 PR #63 定时闭环程序：主要目标对照

原 acceptance 源码不变；baseline、S1、Kevy 7.0.0，吞吐与延迟独立过程，三轮，
共 36/36 完成。计时 3 秒、预热 0.25 秒、1,024 keys、256 shards；每次写实际
改变值，live 与 clean-reopen 完整值 oracle 均通过。以下先逐轮求候选/基线，再
求配对比值中位，不能混合 throughput 和 latency pass。

| 场景 / pass | 吞吐比 | CPU/op 比 | P95 比 | P99 比 |
| --- | ---: | ---: | ---: | ---: |
| 1 caller / 64 B，throughput | 1.065 | 0.969 | — | — |
| 1 caller / 64 B，latency | 0.918 | 1.049 | 1.117 | 1.113 |
| 4 callers / 4 KiB，throughput | **0.978** | **1.168** | — | — |
| 4 callers / 4 KiB，latency | 0.925 | 1.370 | 0.988 | 1.087 |

主目标 throughput 比值三轮为 1.02953、0.97816、0.69309；对应 CPU/op 比值
1.15884、1.16769、2.08105，CPU 三轮都更高。S1 没有通过整体采用门；没有修复
#64 的 0.652 差距。样本不足的 P99.9 仍为空。

### 同一 ELF 的独立同步诊断

另行加载计数器，记录真实 fdatasync/fsync；计数端点精确匹配原程序 process CPU
窗口。该轮只解释机制，插桩吞吐不进入正式排名。

| 4 callers / 4 KiB，三轮中位 | 基线 | S1 |
| --- | ---: | ---: |
| 同步调用 / operation | 0.41295 | 0.65812 |
| 平均在途同步数 | 0.91963 | 2.07283 |
| 同步错误 | 0 | 0 |

并发确实发生了；同时每个同步服务的操作数减少。它支持继续检查批次摊销损失，
不能单独证明所有 CPU/尾部代价的唯一因果，也不能把系统调用墙钟累计相除当成
互斥的耗时百分比。

### 全负载固定工作短程矩阵

基线/S1 比较 three workloads × 1/4 callers × 64 B/4 KiB × 吞吐/延迟两 pass ×
三轮；Kevy 只比较成功单键写与 mixed50，不能把其事务失败/恢复合同视为相同。
合计 192/192 过程 data_valid。混合事务每四调用含两读、一单键原子增量、一双键
事务；最终逐键版本及完整 payload 与 clean reopen 都核验。

| 工作量 | callers | 大小 | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| changing_write | 1 | 64 B | 0.994 | 1.067 | 1.002 | 1.002 |
| changing_write | 1 | 4 KiB | 0.846 | 1.041 | 1.000 | 1.000 |
| changing_write | 4 | 64 B | 1.051 | 1.468 | 1.005 | 1.007 |
| changing_write | 4 | 4 KiB | 1.034 | 1.282 | 0.999 | 0.999 |
| mixed50 | 1 | 64 B | 1.119 | 0.739 | 1.000 | 1.000 |
| mixed50 | 1 | 4 KiB | 1.093 | 1.045 | 1.000 | 1.000 |
| mixed50 | 4 | 64 B | 1.110 | 1.359 | 1.022 | 1.030 |
| mixed50 | 4 | 4 KiB | 0.997 | 1.424 | 1.000 | 1.000 |
| mixed_tx | 1 | 64 B | 0.969 | 0.838 | 1.002 | 1.002 |
| mixed_tx | 1 | 4 KiB | 1.070 | 1.043 | 0.999 | 0.999 |
| mixed_tx | 4 | 64 B | 1.004 | 1.409 | 0.997 | 0.996 |
| mixed_tx | 4 | 4 KiB | 1.165 | 1.083 | 0.972 | 0.971 |

本表全部来自 throughput pass，RSS/PSS 为各过程实际计时窗口内的采样峰值比。
单线程波动与局部胜负完整保留，没有选择最好重复。逐角色 request/API 的 P95/P99
及所有原始配对值另见结果复核；这一短程矩阵没有合格 P99.9。

**固定工作量的口径限制：** 每 worker 做完 N 次便退出，四线程基线的并发下降尾段
中位占总时长 34.773%，范围 10.483–50.439%；S1 中位 0.730%，Kevy 中位 0.818%。
这是实际 worker-end 收据，不能据此直接断言锁调度的唯一原因，也不能把这些
吞吐值称为恒定四调用者稳态。原 3 秒闭环程序继续承担主目标比较；长尾另行保持
调用者到共同停止点，保留最后在途请求的真实 drain。

### 合格长尾：共同停止、每角色独立达标

v2 的 24/24 过程正常完成，累计 5,771,202 个真实成功请求。每个调用者达到最低
工作量后仍继续发真实请求，直到所有调用者达标再共同停止；额外请求也进入 CPU
分母、角色计数、HDR 和完整恢复 oracle。96 个非空 role × request/API 人群各自
至少 100,000 个样本，全部具有 P99.9 资格。方法、逐进程身份与完整分位数见
[TAIL_V2.md](TAIL_V2.md)、[TAIL_RESULTS.zh_CN.md](TAIL_RESULTS.zh_CN.md) 和
[独立原件复核](TAIL_INDEPENDENT_AUDIT.zh_CN.md)。

本轮每来源/场景只有一个过程，是预注册的探索性长尾测量。下表的吞吐和 CPU
来自同一 **latency pass**，不能当成另一次无直方图开销的 throughput pass，也
不与前两种 harness 或跨轮样本合并。全部比值为 S1 / baseline。

| 工作量 | callers | 大小 | 同 pass 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| changing_write | 1 | 64 B | 1.003 | 1.027 | 1.000 | 1.000 |
| changing_write | 1 | 4 KiB | 1.082 | 0.914 | 0.999 | 0.999 |
| changing_write | 4 | 64 B | 0.895 | 1.651 | 0.994 | 0.994 |
| changing_write | 4 | 4 KiB | 1.183 | 1.259 | 1.007 | 1.007 |
| mixed50 | 1 | 64 B | 1.070 | 0.858 | 0.983 | 0.980 |
| mixed50 | 1 | 4 KiB | 1.013 | 0.983 | 0.998 | 0.998 |
| mixed50 | 4 | 64 B | 0.965 | 1.464 | 0.983 | 0.982 |
| mixed50 | 4 | 4 KiB | 0.939 | 1.344 | 1.001 | 1.001 |
| mixed_tx | 1 | 64 B | 1.003 | 1.048 | 1.001 | 1.001 |
| mixed_tx | 1 | 4 KiB | 0.864 | 1.035 | 1.007 | 1.007 |
| mixed_tx | 4 | 64 B | 1.003 | 1.342 | 1.002 | 1.003 |
| mixed_tx | 4 | 4 KiB | 0.983 | 1.407 | 0.941 | 0.939 |

四调用者 4 KiB 的正向持续写格完整保留：同 pass 吞吐增加 18.3%，request P99.9
从 18.022 ms 降至 12.485 ms；同时 CPU/op 增加 25.9%。其余混合负载没有延续
这组收益，四调用者六格的 CPU/op 全部增加，范围 25.9%–65.1%。这些结果不能
支持以增加同步并发为由直接采用 S1。

四调用者、4 KiB 的 request 分位数如下，单位 ms，均为 baseline → S1：

| 工作量 / 实际角色 | P95 | P99 | P99.9 |
| --- | ---: | ---: | ---: |
| changing_write / write | 3.510 → 2.722 | 5.521 → 4.690 | 18.022 → 12.485 |
| mixed50 / write | 2.744 → 2.599 | 4.592 → 4.858 | 12.550 → 14.172 |
| mixed_tx / write | 3.437 → 3.860 | 5.661 → 6.500 | 15.499 → 17.187 |
| mixed_tx / transaction | 3.693 → 4.041 | 5.870 → 6.849 | 15.311 → 17.547 |

读人群、64 B、单调用者与 API 边界的完整绝对值和比值均另表保留，没有合并
角色或只展示最好的人群。RSS/PSS 保留逐次原值并独立重建采样峰值；它仍不是
连续监测，不能覆盖观察点之间的瞬时峰值。

## 6. S2：只做一次有停止规则的最小调整

S2 不改变 S1 的原子性或失败协议，仅令第一批立即执行，额外并行批次需要至少
两个已排队请求，最多两批在途；归还 writer 时 notify_one，完成/失败仍 notify_all。
没有新增计时器、线程、配置、格式或恢复机制。事前指定吞吐、CPU、单线程保护和
sync/op 门，未在查看结果后调整阈值。

| 同轮 S2 / baseline | 三轮配对值 | 中位 | 结论 |
| --- | --- | ---: | --- |
| 4 callers / 4 KiB，throughput | 0.931738 / 0.731244 / 0.895178 | 0.895178 | 3/3 更慢，拒绝 |
| 同格 CPU/op | 1.240036 / 1.616073 / 1.832076 | 1.616073 | 3/3 更高，拒绝 |
| 1 caller / 64 B，throughput | 0.980779 / 0.995533 / 0.789275 | 0.980779 | 中位保护门通过 |
| 同格 CPU/op | 0.958127 / 0.962448 / 1.003957 | 0.962448 | 中位保护门通过 |

同 ELF 诊断的 S2 sync/op 中位为 0.559283，高于同期基线的 0.409400，也未达到
事前 ≤0.50 的机制门；平均在途同步 1.533783。独立 latency pass 的主目标 P95 / P99
比分别为 1.274929 / 1.111654，P99.9 仍不合格。36 个 screen、8 个 diagnostic 和
三个新增准入活性测试全部完成。完整计划、源码、原件与机器门判定见
[S2_RESULTS.zh_CN.md](S2_RESULTS.zh_CN.md)。未因局部结果失败而丢弃其他预定过程。

唯一 sync owner 与独立 append owner 的流水线在语义上仍可能成立，但它必须
捕获同步开始前的完整前缀，后续写仍要下一次覆盖自身的成功同步。基线同步占窗
约 0.92；在同步成本与批次行为不变的条件下，仅隐藏全部非同步工作，粗上界是
1/0.92≈1.087。后续同步是否经常没有实际 I/O 尚无本轮设备证据；这不是全局性能
上界，也不是该路线已被证明无效。为保持本轮有限，不新增第三个实现或参数网格。
详见 [PIPELINE_DECISION.zh_CN.md](PIPELINE_DECISION.zh_CN.md)。

## 7. 故障恢复与回归

新增协议验证通过 13 种故障：反序完成、延迟合成 EIO、短写、EINTR、零进展、
部分写 EIO、sync EIO、checkpoint 临时写/同步/rename/目录同步失败、checkpoint
后复制句柄失败及 open 时复制句柄失败。checkpoint 后的 EMFILE 使现有实例
fail-stop；关闭该实例后可重开替换后的完整状态。open 时的 EMFILE 返回 Err
并释放本次 open 的目录所有权，禁用注入后可恢复并继续写。提前 ACK 负控正常
构建后，被目标断言明确拒绝。

五场四调用者 SIGKILL 保留完整 START/ACK ledger 和恢复字节。共 574 START、554
完整 ACK、561 个完整恢复事务；额外 7 个均来自真实未 ACK 在途请求。竞争
checkpoint 完成 33 次。每事务使用两工作键加两唯一见证键，检查全部 ACK、双
见证原子性、每键前驱链、跨键依赖闭包、无分叉/无环、完整 payload 和 resident
数量。独立 Python 从原件拓扑重放后逐字节核对，五场全部通过。

SIGKILL 没有认证物理掉电；延迟 EIO 是在真实同步后控制其返回结果的协议负控，
没有冒充真实内核 writeback/介质故障。完整 CRC 错误仍拒绝，只有不完整最终帧
可截断；TTL、目录同步重试、原生生命周期等原回归合同继续保留。

根库 fmt、严格 Clippy、no-default、all-features debug/release、真实目录同步
失败/重试，以及原 acceptance 的 Rust/Python 门均已执行。准确计数和命令见
最终正确性收据；故障主表、元数据更正、源身份及紧凑原件说明见
[faults/REVIEW.zh_CN.md](faults/REVIEW.zh_CN.md)。

十项门全部 exit 0：no-default 为 40 普通测试 + 2 doctest；all-features debug /
release 各 83 普通测试 + 2 doctest，另 7 个 ignored helper；acceptance Rust
19 passed / 3 ignored，Python 11 tests OK。没有把 ignored 计作普通通过。
Rust 1.100 将 doctest 分成两个结果段导致的初步计数分类已从原始日志离线纠正，
最终引用 `evidence/final-correctness-v1/count-review.json`；原始收据没有改写。

## 8. 复现与审查入口

- [ARCHITECTURE.md](ARCHITECTURE.md)：第一性原则、成熟方案、共享错误游标反例与状态机证明。
- [AUDIT_BASELINE.md](AUDIT_BASELINE.md)：固定基线合同与修改边界审查。
- [BENCH_AUDIT.md](BENCH_AUDIT.md)：benchmark 参数、所有权成本、CPU 窗和样本资格审查。
- [REVIEW_RESULTS.md](REVIEW_RESULTS.md)：从收据/HDR/事件重算的独立数字复核。
- [TAIL_RESULTS.zh_CN.md](TAIL_RESULTS.zh_CN.md)：24 个合格长尾过程的完整资源与逐角色分位数。
- [TAIL_INDEPENDENT_AUDIT.zh_CN.md](TAIL_INDEPENDENT_AUDIT.zh_CN.md)：第二份独立原件、HDR、内存与身份复核。
- [device/README.md](device/README.md)：真实文件系统四模式控制。
- [bench/README.md](bench/README.md)：精确编译、完整路径基准与长尾人口门。
- [faults/README.md](faults/README.md)：故障控制、并发崩溃与独立恢复 oracle。

所有编译、正确性运行及性能过程共用 `/tmp/nazo-state-round5-timing.lock`；相邻
配对 block 不被其他受控实验插入。Rust 固定 1.100.0，edition 2024，未降级工具链，
未修改基线依赖。完整源码、实际 ELF、方法脚本和环境均各自保留身份，历史程序
后续增加打印不反向改写旧测量身份。失败不覆盖，不重试到排名满意。

完整原始收据保存于 [evidence.tar.xz](evidence.tar.xz)，逐文件摘要在
[evidence-index.json](evidence-index.json)；常用摘要另作为可读文件保留。运行
`python3 research/persistence-sync-concurrency/package_evidence.py unpack` 可校验后
恢复所有 `evidence/` 路径，已有文件只有字节相同才接受。主测量 ELF 以原构建收据
和实际 SHA 标识，没有声称把它们的二进制字节收进归档。

候选源码可由 [s1.patch](candidate-patches/s1.patch) 及相对 S1 的
[s2-from-s1.patch](candidate-patches/s2-from-s1.patch) 独立重建；精确摘要与应用方向
检查见 [candidate-patches/identity.json](candidate-patches/identity.json)。
