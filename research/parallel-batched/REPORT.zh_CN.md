# #49：完整事务双日志、自然合批与独立 ACK

2026-12-01。继续 #49，完整继承 [#64](https://github.com/nazozero/nazo-state/issues/64)、[#66](https://github.com/nazozero/nazo-state/issues/66)、[PR #65](https://github.com/nazozero/nazo-state/pull/65)。固定原版为 `af3f425c13d345e168eddb91dec60ee53baee237`，新实现与全部性能构建使用 Rust 1.100.0 / Edition 2024。

## 结论与交付边界

本轮实现并验证了一种可以并行、可以合批、可以独立确认的完整事务持久化结构：**每笔事务只在一条日志里形成一个完整 CRC frame；两条日志分别合批和同步；成功批次按自己的完成证明返回。** 跨分片事务没有拆成多个持久化参与者，没有每事务两阶段提交，也没有先返回 ACK 再补同步。

这消除了 S1/S2 的一个非必要等待来源，却没有自动产生足够的综合性能收益。S3 的自然批次缩小，每操作同步次数增加；S4 的最小合批准入门槛把同步次数降了下来，但引入了低就绪度等待，并未通过预先固定的吞吐／CPU 采用门。**两个候选均作为研究成果保留，不建议本轮默认替换原串行路径。** 普通 `open` 继续走原格式，双日志只能通过明确的实验构造器启用。

这项判定不否定并行持久化方向。四文件约 3.14 倍、同文件约 2.29 倍的隔离收益继续成立。本轮缩小了尚未解决的问题：如何在有限的同步调用者下保留足够批次、减少同步与协调 CPU，同时不以准入等待扩大读者尾部。

## 1. 继承的是原始证据，不只是前轮结论

本轮实际取回并校验了 #64 的 methods/results、#66 的 methods/data，以及 PR #65 的完整证据归档。PR #65 固定源为 `83c20d4ec35ec9aa86bb55a57e8fddd558936b3b`；其 [原始 archive](https://github.com/nazozero/nazo-state/blob/83c20d4ec35ec9aa86bb55a57e8fddd558936b3b/research/persistence-sync-concurrency/evidence.tar.xz) 的 1,025 个文件大小与 SHA-256 全部核对。

| 原始归档 | 字节 | SHA-256 |
|---|---:|---|
| #64 methods | 39,781 | `f4ebd03c66fdab1aecf719325b825f587c71d8a74096358b1ad4a819bbcbe6ea` |
| #64 results | 338,564 | `bdf32d1e4d9e7078f9ac3f0e7d36af37beacc761101a16dcc8b8c5bce2e3b913` |
| #66 methods | 31,488 | `d1037102e08784a820b04a8968be5e7b2d9ba1136ffd33abf8889f351d95428a` |
| #66 data | 101,288 | `75c5a8af16d4449d1f70b0587841adeccf52bd474f476761c8c613b49e1bf425` |
| PR #65 evidence | 4,528,544 | `f3396c9cda0c4d3ffbb1150b08cd1f8cf5dbb20382590b3b6fc8c85dda121b3d` |

独立复算覆盖 PR #65 的 80 个设备过程、36 个筛选过程、8 个同步诊断、192 个固定工作量过程和 24 个共同停止尾部过程；共核对 5,771,202 次实际操作、96 个合格角色／边界总体、113,315 个内存样本及 276 个配对指标。#66 的 72 个总体和 216 个分位秩也重新核对。旧负结果、探针扰动、共同停止的实际工作量及失败尝试均保留。

前轮的关键观察继续有效：S1/S2 增加了同步重叠，但破坏自然合批并引入共享 epoch 的完成等待。旧 CNB 场景中 q 从基线约 0.485 变为 S1 约 0.666、S2 约 0.547；增加重叠本身不是吞吐提升的充分条件。本轮没有将旧的环境倍率混进当前 cloud ext4 的结果。

## 2. 官方 Kevy：可迁移机制与语义边界

固定竞品是 crates.io 的 `kevy-embedded=7.0.0`、`core,persist`、关闭默认 features、`AppendFsync::Always`。crate 的 VCS 提交为 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。server 另审官方 checkout `c9ab549dad6970f1ab4816b97e5ef306cb5aef16`；12 个涉及的 Embedded/Persist 源文件逐字节一致，但没有把完整两个源码树或两条运行路径混为一个版本。

| 路径 | 并行与合批机制 | 需要保留的语义区别 |
|---|---|---|
| Embedded 单键 Always | 各 shard 独立 RwLock/AOF；不同 shard 各自同步；普通单次写基本每次一个 sync | 同 shard 锁持有到同步完成，不自然合并多个外部调用 |
| Embedded 单文件 atomic | 同一文件 BEGIN/COMMIT 及一次组同步 | 单文件组可原子恢复 |
| Embedded atomic_all_shards | 先持有所有 shard 锁，再逐文件完成组同步 | 所有同步成功后 ACK；ACK 前各文件的恢复决策彼此独立 |
| server Always offload | 每文件一个在途同步；就绪记录共享 fsync window；按回复需要的 durable watermark 放行 | 不等于 Embedded 已有相同后台机制；fsync window 与事务 BEGIN/COMMIT 是两件事 |

对未修改的官方 Embedded 代码做了一个真实反例：两 shard 的两个值初始均为 0；跨 shard 事务将其改为 1/1；在 shard 0 的真实 `fdatasync` 成功之后、事务 ACK 之前立即退出。重开得到 **1/0**。它证明的是未 ACK 跨文件事务可以部分恢复，不是成功 ACK 丢失；也不否定 Kevy 单键并行同步的优势。

这个原反例使用已安装的 Rust 1.100.1，仅作为 correctness probe，未纳入任何 Rust 1.100.0 性能比较。源码、锁定依赖、原始 stdout/退出码、版本和逐文件指纹均见 [Kevy 审计入口](kevy-audit/README.md)、[语义表](kevy-audit/SEMANTICS.zh_CN.md)及[固定源码索引](kevy-audit/SOURCE_MAP.zh_CN.md)。

可迁移的结论是：**完整事务边界决定如何恢复，同步覆盖边界决定哪些事务可以共用一次 sync，持久完成证明决定哪个调用者可以返回。** 三者不必与数据 shard 或全局 ACK 前缀绑定。

## 3. S3：两条完整事务日志，无跨日志完成屏障

实验 API 是 `DurableStore::open_parallel_with_shards(path, shards)`。S3 没有改 `Store` 的哈希、表布局、TTL、原生借用和事务锁。库版本及公共方法的健康检查保持原失败合同。

热路径只增加小范围的持久化组织：

1. 在原分片锁仍持有时，将完整变更集合编码为一个 frame；在现有共享准入 mutex 内分配全局 LSN，8 字节 tag 放进原 CRC 范围。
2. 空闲日志取走当前全部 pending；一个调用者直接做 leader，不创建后台 worker。每条 lane 用自己的文件和同一文件描述完成 append 与 sync。
3. 每条 lane 独立报告自己的完成区间；状态使用已完成前缀及至多一个后区间，不用 `max(ticket)` 假装早票已完成。
4. 调用者只等待自己的批次覆盖证明。已经属于别的在途批次的等待者，不能领取后批再错误确认自己的旧票。

依赖证明依靠原有顺序：`durable → publish → unlock`。如果 B 依赖 A 的状态，B 能观察 A 时，A 已持久；B 不必等待 A 的调用线程最终送达 ACK。独立的较高 LSN 可以先持久并返回，因此恢复必须允许合法全局洞，按两条各自递增的日志做有界双路归并，而非在第一处全局洞停止。

文件格式使用一个权威控制 snapshot（身份、lane 数、cutoff 与完整状态在同一 CRC frame）加两条 WAL。checkpoint 先同步控制 snapshot 和目录，再清理 lane；重启检查身份、序号、重复和已清理边界。发现控制记录缺失／回退时可能静默空恢复的完整性缺口后，已用 `base_cutoff` 修复并留下失败负控。初版 40 B 与现有 48 B lane header 不兼容，未提供隐式迁移。

完整推导、CPU 实付账本、Linux 文件错误观察边界、checkpoint 顺序与 P 的依赖条件，见 [FIRST_PRINCIPLES.zh_CN.md](FIRST_PRINCIPLES.zh_CN.md)。这份文稿明确区分语义下界与本实现的实付成本：两个 write、全局 LSN/mutex、`notify_all`、队列分配和完整 snapshot 副本都不是普遍不可避免的代价。

## 4. S4：仅改变第二次同步的准入

S4 相对 S3 只增加一个条件：一条 lane 已忙时，另一条至少取走两笔已经就绪的事务；两条都空闲则允许 singleton 立即开始。没有 timer、sleep、后台线程、额外持久记录或更多可调参数。

它恢复了一部分合批效率，也付出了明确代价：闭环两调用者、每人至多一个在途请求时，第二 lane 永远不能启用。一个独立 singleton 会持着自己的 shard 锁，等待无依赖的在途同步结束；相应读者也可能被延后。已准入批次的 ACK 仍独立，准入进展不再完全独立。

这一边界在测量之前写进 [S4 计划](S4_PLAN.zh_CN.md)及[静态审查](S4_ADMISSION_STATIC_REVIEW.zh_CN.md)，并单列两调用者与 mixed 读角色。没有把 S3 的“两调用者独立进展”测试悄悄替换成 S4 的“三调用者合批进展”；两种调度分别留有证明与限制。

## 5. 性能测量与判定

当前环境为 `/workspace` 上的 ext4；`/tmp` 为 tmpfs，不作持久性能存储。worker 使用 guest CPU 0–3；未知物理核独占性，不把 guest 编号当成物理拓扑证明。性能测量期的构建、正式运行和实质离线复算使用同一项目 flock，编译与测量不并行；全部性能过程结束后的收尾锁见复算说明。

本环境另运行24过程短设备 gate，继承原 `sync_control`，每操作一次真实同步。4KiB四文件并行/串行的三轮比例为1.866、3.512、2.405，中位2.405；同inode为1.950、4.225、2.723，中位2.723，两格均三轮有利。这是当前环境的短隔离对照，不替换前轮 CNB 的3.14/2.29倍独立复现，也不将不同环境的倍率直接套入完整引擎。

对照包括同 ELF 的 serial/S3/Kevy、原版独立 ELF、S3/S4 多 ELF 相邻轮换、单体真实同步负载。三轮四 variant 不是完整 Latin 位置平衡。Default RandomState 每过程重新生成，固定工作种子不等于固定 shard 拓扑。短筛选有 preload 与完整初值校验，没有额外稳态 warmup；普通内存守卫沿用 F 的独立计时客户端及其 warmup。

主吞吐／CPU pass 没有逐请求时钟；延迟 pass 则完整采样 request/API，并按 read/write/transaction 分开。每个 P99.9 来自同过程、同角色、同边界至少 100000 个真实样本。所有调用者继续真实工作直到共同停止，实际数量、额外工作、排空、CPU 窗口和内存原样本均保存。

S3 最初的96过程 screen 已显示问题：4调用者／4KiB持续写的吞吐配对中位约 0.999、CPU/op 约 1.083；mixed20 吞吐约 0.935、CPU/op 约 1.464，三轮均不利。[独立审计](AUDIT_SCREEN_V2.md)没有用 sampler 或末尾工作不均衡排除这项负结果。

独立诊断显示，在各自同 ELF 对照中，S3 的 q 从约0.41增至约0.62；另一个诊断 cohort 的 S4 为约0.51、其 serial 为约0.41。S3/自身serial 的 q 配对比例约1.50–1.51，S4/自身serial 为约1.22–1.24；这些归一化结果支持预期的合批机制，不能冒充 S4/S3 的直接配对效果。S3 的 singleton 同步比例约从18%增到50%，S4 则以两记录批次为主。所有 q/L/O 都逐实际窗口复算；探针会改变性能排名，带探针的 CPU/吞吐不能代替无探针结果。详见 [S3诊断审计](AUDIT_DIAG_V2.md)与[S4诊断审计](AUDIT_DIAG_S4.md)。

105过程原版/S3/S4/Kevy 相邻筛选中，S4/base 主目标吞吐三轮约为 **1.176、1.054、0.916**，CPU/op 约为 **1.010、1.183、1.450**。它未达到“每轮吞吐增加、中位至少1.05、CPU/op中位不高于1.05”的原定门。没有把诊断 cohort 的 quiet 对照中的有利结果用来推翻这个判定；quiet 不加载 LD_PRELOAD，count 才启用 syscall 探针。

同一矩阵也有明确的局部收益：4调用者／4KiB `mixed_tx` 的 S4/base 吞吐配对中位为 **1.268 [1.078,1.321]**，三轮均提高；CPU/op为 **1.029 [0.714,1.068]**。此负载是50%读、25%单键写、25%两键事务，两个键不同但不强制每次落到不同 shard；其结果不能冒称每一笔都是跨分片事务。这项局部收益保留，不覆盖主目标和普通 Store 守卫的负结果。

主写入格的绝对吞吐／资源中位数如下；所有配对判定仍先同rep相除，不能直接相除这些中位数：

| 变体 | op/s | process CPU（µs/op） | RSS采样峰值（MiB） | PSS采样峰值（MiB） |
|---|---:|---:|---:|---:|
| 原版 base | 4816.2 | 55.018 | 18.430 | 17.756 |
| S3 | 4709.0 | 64.782 | 18.469 | 17.795 |
| S4 | 5418.8 | 61.309 | 18.449 | 17.775 |
| 官方 Kevy | 5006.8 | 72.546 | 21.641 | 20.964 |

完整的每轮绝对值、范围、合格尾部和内存结果见[完整数值表](RESULTS_TABLES.md)与[相邻筛选独立审计](AUDIT_ADJACENT_SCREEN.md)。105/105 过程、533,561 次实际操作、4,722 个 RSS/PSS 样本均已核对。尾部刻画遵循[单独冻结的57过程计划](LATENCY_PLAN.zh_CN.md)，用于量化持锁准入等待与角色尾部，不能用 clocked throughput 挽救已经失败的无探针采用门。

57/57 尾部过程实际完成 **18,474,664** 次请求；198 个 role × request/API 总体均达到样本门，最少100,002、最多434,548个样本，另保留86,672个 RSS/PSS 样本。每个 P95/P99/P99.9 的整数秩、命中桶与桶前后累计数均独立复算；未跨轮拼接总体。198个总体不是198次独立试验，每个配对格仍只有3轮，request/API还来自同一批调用。详见[尾部独立审计](AUDIT_QUALIFIED_TAIL.md)和[逐总体CSV](TAIL_POPULATIONS.csv)。

4调用者／4KiB持续写的 API 延迟如下；绝对值是每过程分位的三轮中位数，不是合并样本分位：

| 变体 | P95（ms） | P99（ms） | P99.9（ms） |
|---|---:|---:|---:|
| 原版 base | 1.439 | 2.843 | 7.803 |
| S3 | 1.545 | 2.574 | 5.751 |
| S4 | 1.290 | 2.781 | 6.205 |
| 官方 Kevy | 1.214 | 2.136 | 5.214 |

先同轮配对再求中位数，S4/base 的 P95、P99、P99.9 比例分别为 **0.862、0.978、0.826**；P99.9 三轮范围 **[0.462,0.844]**，三轮均改善。S3/base 的 P99.9 为0.766 [0.458,1.056]，并非三轮均改善。S4/Kevy 的 P99.9 为 **1.046 [1.040,1.263]**，三轮仍更慢。比值的中位数不能由上表两个中位数相除替代。

负面边界同样明确：两调用者 mixed20 的读 API P99.9，S4/S3 为 **1.447 [1.373,1.741]**，三轮均变差；S4/base 为1.066 [0.996,1.200]，这两个参照不能混说。4调用者 mixed20 的写 P99.9，S4/base 为 **1.060 [0.626,4.436]**，有一轮明显恶化，不能被中位数掩盖。对官方 Kevy，4调用者 mixed20 的读 P99.9，S4/Kevy 为1.193 [1.122,1.321]，三轮均更慢。mixed_tx 的 read/write/transaction 全部角色和 request/API 两边界均在审计与数值表中列出，不填入语义不等价的 Kevy 跨分片事务结果。

本矩阵未出现“S4/base 尾部大于1.10且三轮均成立”的守卫越界；这不等于所有格改善，也不撤销无探针采用门的失败。低就绪量准入的机制和 S4/S3 的读尾部方向一致，但各过程 RandomState 不同，尚不能把精确百分比全部归因给这一条条件。

## 6. 普通路径、冷路径与尚未消除的成本

普通 `Store` 的源码未改，F 的完整 memory client 也逐字节一致；仍然实际运行了60过程守卫，未用源码相同替代测量。4调用者／4KiB changing_write 的吞吐三轮均更低，配对中位约0.910；CPU/op三轮均更高，中位约1.090。不能因此未经干预就给出具体 CPU 根因，也不能宣称普通路径无回归。mixed20 波动较大，所有有利和不利重复均保留。`tx2/64` 是 F 的双标量事务，64为配置字段，不代表两个64B值。

144个独立 cold 过程分别计量 open/time、open/memory、checkpoint/time，16个 preparation 以相同 ACK 历史生成各自格式。固定1024 live keys、4KiB值，WAL历史4096→32768笔时，S3 open RSS 中位约5664→5660 KiB，没有随历史8倍增长；长历史打开时间中位则为 base约165ms、S3约204ms。这里预读了文件缓存，“冷路径”指生命周期，不能冒称冷盘。

另从源码确认 checkpoint 会在原编码 snapshot 还活着时，为控制记录再复制一整份 snapshot；其成本并非语义必要。open/memory 无法回答该阶段的峰值，因此针对这个具体风险完成了12次 checkpoint/memory，复用已生成的两种 snapshot，未扩大原144过程。

12次专项观察中的1024 live keys／4KiB组，S3减base的配对 PSS 采样峰值差为 **+32、+80、+64 KiB**，中位数+64KiB；各自 peak-minus-before 中位数为base 8220KiB、S3 8240KiB。也就是说，额外整份 buffer 静态存在，但没有观察到相对阶段峰值增加约4MiB，不能凭分配字节数推断相同的峰值差。这里没有做足以确认分配器复用等具体根因的干预。64B值的对应增量为base 84KiB、S3 164KiB。PSS始终是采样峰值下界；VmHWM保留before/after，可能包含此前打开阶段。完整口径分别见[普通路径审计](AUDIT_ORDINARY_MEMORY.md)、[冷路径审计](AUDIT_COLD.md)和[checkpoint内存审计](AUDIT_CHECKPOINT_MEMORY.md)。

## 7. 与 P 的共同结论

已在 [#33 的协议交接](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7296718104)固定 `durable → publish/unlock → dependent observe` 的边界。若 P 提前释放 I/O 期间的锁或发布未持久版本，必须重新证明依赖闭包，不能借用本轮结论。

另[同步了 #66 shared-shard 路由复核](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7296851129)：四调用者是 `[0,1]、[0,2]、[0,3]、[0,4]`，公共 shard 0 首先取得，因此该格没有先持有私有前缀再等公共尾锁的链条。原始秒级P99.9提示锁交接／连续重入问题，尚未由受控干预证明根因。那些请求在进入 persistence pending 之前已被阻挡，不能宣称双日志修好了这格。

本轮没有把 P 的事务锁、F 的表布局或普通读取研究合并进候选。最终建议保留可复用的独立完成／恢复证明、全部原始正反数据和 S4 准入边界，生产默认仍接收0行本轮并行策略。

## 8. 最终正确性与固定身份

最终六阶段全部首次执行成功：S3 `--all-features` **101 passed / 7 ignored**，`--no-default-features` **42 passed**；`clippy --all-targets --all-features -- -D warnings` 通过；S3 七故障模式 **7/7**；S4 `--all-features` **101 passed / 7 ignored**，S4 九故障模式 **9/9**。测试、日志、精确命令、版本、源码及冻结 actor 哈希见[最终正确性报告](FINAL_CORRECTNESS.zh_CN.md)。

S3 的反序完成证明是：真实第一条同步已成功但返回被控制器暂扣时，另一独立事务完成自己的真实同步、发布并 ACK。第一条随后合成 EIO，已 ACK 的另一笔重开仍保留，全局失败合同生效。S4 单列 singleton 等待/排空/错误唤醒与 B+C 合批反序 ACK；四个调度均有线程处于 futex 等待的见证，不能用“睡了一会儿没看到 ACK”替代已到达准入等待的证明。短写、EINTR、零写、write EIO、真实同步之后的 sync EIO 也全部执行。

这验证已测故障切口和格式完整性，不是对所有操作系统/硬件崩溃的穷尽证明。日志洞、重复/倒序/CRC、checkpoint切口、缺失或回退权威控制记录都有单独测试。完整事务原子性、ACK先持久与后继依赖顺序还依赖前述协议不变量，不能只凭通过用例宣称任意提前解锁都安全。

S3生产实现固定于`828c736c8e73a80f69ba1bb2c41c1189484290e5`，两调用者共同harness固定于`71945c8986be4186feaaa574800bea22a69847cf`；S4分支提交为`45b515461e7272e7afa7be01894d1e2a0b1ee658`。原版、S3、S4当前生产与harness逐文件哈希均仍匹配实际性能构建回执。初始candidate-v2的旧main.rs另从固定git对象恢复并按原hash验证，归档不把后来的threads=2允许项冒充初始测量输入。

## 9. 阅读与复算

- [实验客户端与计时边界](README.md)
- [第一性原则与依赖证明](FIRST_PRINCIPLES.zh_CN.md)
- [官方 Kevy 审计和可重现反例](kevy-audit/README.md)
- [事务与恢复审查](TRANSACTION_AND_RECOVERY_AUDIT.zh_CN.md)
- [最终正确性报告](FINAL_CORRECTNESS.zh_CN.md)与[S4独立patch](patches/s4-admission.patch)
- [S4事前门槛](S4_PLAN.zh_CN.md)与[独立尾部计划](LATENCY_PLAN.zh_CN.md)
- [完整数值表](RESULTS_TABLES.md)与[逐总体延迟CSV](TAIL_POPULATIONS.csv)
- [证据归档清单](artifacts/manifest.json)、[原始数据和方法](artifacts/evidence-data.tar.xz)、[实际可执行文件](artifacts/evidence-binaries.tar.xz)
- [复算与重跑说明](REPRODUCE.md)
- `verify_artifacts.py` 在任意目录核对两个归档的全部成员、8个实测ELF与各自冻结源码，并重放258个hot过程的数值，不执行引擎。
- `adjacent.py --audit RESULT_DIR` 只读重建新多ELF矩阵的身份、计数、分位和比例。
- `verify.py RESULT_DIR` 复算最初同ELF screen。
- 独立审计器不调用对应 runner 的统计实现，原始回执、源码与实际ELF身份在证据归档中绑定。

所有采用判断只适用于已测实现与环境，不是并行持久化不可行的定理，也不是生产设备或真实断电能力的认证。
