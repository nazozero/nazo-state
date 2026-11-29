# 第八轮：从完整执行路径删除工作

> 完成结果：正常三版本对照及两份固定诊断均已独立审计。向 F 交付两正常出口的
> 6+/1− 补丁；热点事务收益明确，disjoint 尾部退化保留，通用默认不晋级。

## 1. 继承的基线与本轮问题

本轮继承 F7 `ac8f72426d1563c524b933df5c50b9980f461033` 的完整引擎，
P7 `8250e7456092ccb880f4ef38478255d44b47d9f5` 和 Q7
`934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` 的结论不改写、不重跑。
两个 `insert_if_absent` 的拒绝候选锁外同步析构修正继续保留。
未重新发展 guard 数组、显式公平释放或通用锁替换，也没有给普通路径增加参与者、
退休队列、引用计数或运行模式。实际工具链为 Rust 1.100.0 / Edition 2024。

本轮只问两个具体问题：callback 已交回拥有所有权的 `[Change<V>; N]`，为什么还要
另建旧值容器；事务已按相同次序拿齐分区锁，正常释放时为什么要允许后继刚拿到较小
分区就再次被同一个前驱尚持有的较大分区挡住。前者是可直接计数的额外分配，后者是
可删除的交接窗口。两者都必须经过完整引擎、真实原生值和混合负载验证，不能只凭
分配次数或静态排序论证决定采用。

## 2. 两个最小候选

| 版本 | 相对前一版本的生产变化 | 保留的契约 |
|---|---|---|
| F7 Baseline | 完整固定对照 | 原生所有权、FnOnce、单一事务 TTL 观察、全部锁、持久化发布顺序 |
| C1 retirement | 17 行新增 / 10 行删除；复用 Change 槽，真正删除才分配 Record 容器 | 获取/释放次序不变；成功路径全部解锁后同步析构 |
| C2 reverse | 在 C1 上 6 行新增 / 1 行删除；两个正常出口逆序释放 guards | 获取与发布顺序不变；无新锁类型或提交机制 |

C1 对已有键使用 `mem::swap`，把旧 V 留在已有 Put 槽；新插入才从槽中取走新 V。
Delete 真正移走 Record 时才 `reserve_exact(N)`。保护索引有效性的规则仍然存在：
真实插入或删除后，该分区的后续操作重新查找，不能继续使用可能失效的 bucket index。
最终先释放全部 guard 及其容器，再析构 Change 和移除记录，调用者仍等析构完成。
[源码与生命周期审查](audit/RETIREMENT_INDEPENDENT_REVIEW.md)

C2 只在 all-Keep 的正常返回和成功发布后使用
`for (_, guard) in locked.into_iter().rev() { drop(guard); }`。
获取仍按分区排序和去重，所有修改仍在完整锁集内发布。释放次序不增加新的获取边，
也不承诺独立的两个点读获得跨调用快照。Err、callback panic 和获取中途 unwind
仍按原 RAII 路径处理；这不是把全部错误路径析构移到锁外的补丁。
[独立源码审查](audit/UNLOCK_ORDER_INDEPENDENT_REVIEW.md)

同一锁集内，较小分区最后释放，可以删除“已拿到较小分区，却仍等待同一前驱的
较大分区”的窗口。这不等于没有等待：另一个点写者可能先拿到较大分区，部分重叠
事务也可能形成新的等待。本轮 uniform 使用固定相邻分区对，不覆盖任意部分重叠
集合。正常 release ELF 已确认实际逆向步长及 guard 容器释放后的旧 Vec free，
也保留了代码体积变化和大内联值完整初始化/搬移。
[C2 实际 ELF](unlock-order/validation/ELF_REVIEW.md)

## 3. 什么证据可以回答什么问题

### 正常执行与诊断分开

原 C1 计划包含 21 条件、282 个进程，另设完整的 C2 三版本面板：8 条件、
3 次重复、吞吐与逐操作延迟分开的 144 个进程。C2 的 F7、C1、C2 在同一 ELF 中；
报告同时给出 C1/F7、C2/C1、C2/F7 的直接同轮比较，不能把前两项的中位倍率相乘
代替第三项。全部计划、顺序、工作量和不利观测保留。
[C2 计划](unlock-order/PLAN.json) · [汇总方法](audit/C2_SUMMARY_METHOD.md)

多核条件使用 8 个 worker，分别绑到 guest 的 CPU 1–8，协调线程使用 CPU 0。
同一热点键、同一对分区中的不同键、均匀分布和互不重叠分区分开。事务 `shard`
表示所有 worker 共用同一对不同分区，**不表示一笔事务的两键同属一个分区**；
后者只有语义测试覆盖，没有本轮性能测量。原生值包含非 Clone Vec64、
Vec4096、真正内联的 4096 字节内容和 scalar；两键事务的读取也通过事务写 guard
完成，不冒充共享锁点读。每个操作执行真实公开 API，最后校验全部键的内容、版本
及事务占用状态。
[完整 harness 审查](audit/HARNESS_REVIEW.md)

正常 P95/P99/P99.9 来自每操作原始纳秒值的精确频次分布，使用 nearest rank。
每角色至少 100,000 个观测才给出正式 P99.9；空角色是缺席，不填零。
吞吐来自同一正常 ELF 的单独无逐操作计时 pass。固定完成工作会在较快 worker 结束后失去
部分并发度；这些是闭环服务时间，不能认证开放到达率下的排队 SLO。

构造到 Drop 的生命周期包括 Store 构造、预装载、线程建立与预热、完成工作、join、
终态校验、drain 和同步 Store Drop。它不含预计算 key/expected/字节 fixture，
也不含 Drop 后直方图归并及 JSON 输出。内存快照仍包含 fixture、延迟数组及分配器
保留；RSS/PSS 不是纯 Store 占用。线程 CPU、进程 phase CPU 和生命周期 CPU
各有自己的时间窗，不能强制相等。

34 个 callback 诊断使用独立 phases ELF；另有 16 个 scheduler 诊断，在每个 worker
循环前后各读一次 `/proc/thread-self/schedstat`，没有把 proc 文件读取放进热循环。
每 1024 次操作的阶段采样保留最慢 64 个真实联合样本；pre 包括哈希、准入、查找和
打点，post 包括发布、解锁、原生析构和返回，不能直接改名为纯锁等待。
固定采样周期可能与角色和键序列混叠。单个联合样本可以守恒分解，但各阶段边际
P99 不能相加；bytes SET 没有 callback，三个阶段保持 null。
[诊断解释框架](audit/DIAGNOSTIC_INTERPRETATION_FRAMEWORK.md)

schedstat 的运行、运行队列等待和时间片计数保留原文本、解析状态、两端时间戳和
checked delta。它们观察的是累计 worker-time，不是进程 elapsed，也不能按读写比
分摊。计数记账边界、proc 读取、线程 CPU 计时和操作循环边界不同，
`wall − CPU − runqueue` 不是精确 blocked time。top64 没有 worker/op 身份，不能
将某个线程的累计调度等待归给某条尾样本。
[独立调度审查](audit/SCHEDULER_STATIC_REVIEW.md)

### 中断与协议问题原样保留

原 282 项运行在第 164 条完整记录之后因 ENOSPC 写入中断。000–163 共 164 条完整
记录已恢复；任务 164 已经尝试，但输出不可恢复，不能称为引擎成功或引擎失败。
未补跑该任务。165–281 只接续原来尚未执行的工作。

原 runner 没有参与同 host 的公共调度锁。因此 164 条原前缀继续标为
**非独占观察、不可用于因果采用**；后来持锁恢复并不能改变原来源。受保护续段与
原段分表，不混合重复次数。每个后续完整子进程持同一 flock，等待锁的时间不算
进程执行预算；这仍不是物理主机独占、固定频率或 PMU 证明。
[事故与恢复协议](audit/IO_RECOVERY_PROTOCOL.md)

保全保存所有 164 个 stdout、328 个分布及 9,309,664 个精确 bin，没有重分桶或
重新序列化浮点值。6,400,020 字节 compact 前缀加原损坏后缀，实际重建了原损坏
gzip 的每个字节。不能用成功的保全过程把原实验改写为完整成功。
[逐字节恢复说明](results/original-prefix/RESTORE.md)

## 4. 正常对照结果

### C2：热点收益明确，通用默认不通过

三版本正常面板完整完成 **144/144 个进程、180,000,000 次操作**，无失败，
冻结源码、ELF、计划和构建绑定均未改变。独立审计重新计算了 90,000,000 个延迟观测、
9,056,209 个精确 bin 及全部 7,632 个 CSV 单元（其中 6,147 个数值、765 个 null）。
下表每个数都是同条件、
同 pass、同 repeat 的 **C2/C1 直接比值**；吞吐列为三次比值的中位数
`[最小, 最大]`，其余为三次比值的中位数。范围描述已发生的三次运行，不是置信区间。
吞吐大于 1 有利，CPU 与延迟小于 1 有利。scalar-hot 为纯写，读角色不适用。

| 完整原生事务条件 | 吞吐 C2/C1 | CPU/op C2/C1 | 读 P99.9 C2/C1 | 写 P99.9 C2/C1 |
|---|---:|---:|---:|---:|
| scalar 同键热点、纯写 | 29.62 [28.18, 30.31] | 0.1273 | — | 0.1197 |
| Vec64 同键热点、50% 读 | 22.58 [20.35, 23.21] | 0.1691 | 0.1164 | 0.1100 |
| Vec64 同一对分区、不同键、50% 读 | 15.91 [15.82, 15.99] | 0.2438 | 0.1320 | 0.1365 |
| Vec64 uniform、50% 读 | 1.550 [1.238, 2.045] | 0.8511 | 0.5412 | 0.5840 |
| Vec64 disjoint、50% 读 | 2.494 [1.055, 2.558] | 0.8330 | **1.123** | **1.188** |
| Vec64 transaction churn uniform、50% 读 | 2.357 [1.171, 2.820] | 0.7649 | 0.5638 | 0.5443 |
| inline4096 同键热点、50% 读 | 6.467 [6.188, 6.787] | 0.4383 | 0.2436 | 0.2428 |
| inline4096 disjoint、50% 读 | 1.041 [**0.7147**, 1.103] | 0.9429 | **2.051** | **1.263** |

四种热点条件的所有可用主指标——吞吐、CPU/op、读写 P99/P99.9——各三次重复均改善。
例如 Vec64 同键热点中，C1 的吞吐中位数为 0.07162 Mops/s，C2 为 1.584 Mops/s；
CPU/op 为 16,920 → 2,863 ns；写 P99 为 752.2 → 63.93 µs，写 P99.9 为
1,884 → 211.0 µs。这里是各版本绝对值的中位数，不能把它们相除替代表中的配对倍率。
大内联值热点仍需完整初始化、复制和同步析构；它的改进较小，但三轮方向一致。

与继承 F7 的**直接**吞吐中位倍率，按表中相同顺序是 27.80、22.75、14.37、
1.396、1.119、1.124、6.535、1.340。完整 F7/C1/C2 绝对值、P95/P99/P99.9、
逐轮区间及三组直接比较均在
[C2 完整数表](results/processed-c2/SUMMARY.md) 和
[全部原值及配对](results/processed-c2/summary.json)，
不是由 C1/F7 与 C2/C1 的中位数相乘生成。

**负向结果限制采用范围。** Vec64 disjoint 的读写 P99、P99.9 四项各 3/3 变差；
inline4096 disjoint 的写 P99.9 也是 3/3 变差，读 P99.9 为 2/3 变差，
中位配对倍率 2.051，且一轮吞吐只有 C1 的 0.7147、CPU/op 为 1.100。
uniform 和 transaction-churn 的读写 P99 各有 1/3 变差，后者 CPU/op 也有 1/3 变差。
inline4096 disjoint 相对 F7 的读 P99 与 P99.9 同样各 3/3 变差。
没有删掉不利重复，也没有再次运行它们。

短批次完成时间的不均衡不能被中位吞吐掩盖。例如正常吞吐 pass 的 Vec64 disjoint，
C1 worker 完成跨度/phase 中位数为 71.95%，C2 为 34.87%；进程 CPU/wall 为
3.56 → 7.06。此处 2.494 倍的 C2/C1 吞吐中位数不能推广为稳定的无争用路径收益。
完整 144 条中，最大完成跨度为 93.78%，出现在 C2 inline4096 disjoint 的延迟
repeat 2；其 phase 约 2.039 s。C2 Vec64 disjoint 的同轮延迟也有 84.72%
完成跨度。它们是已观察到的运行边界，不能仅称为可忽略的噪声。
[独立审计](results/processed-c2/INDEPENDENT_AUDIT.json)

因此向 F 交付的结论是：**两正常出口逆序释放是有完整热点路径证据的最小候选；
本轮不把它升级为通用默认。** 固定相邻分区对、有限闭环批次、guest 调度和三次
重复就是证据的范围；没有任意重叠事务集、开放到达 SLO 或 F8 ELF 的性能认证。

### C1：确实删掉分配，不单独承诺整体加速

在同一 C2 正常面板中，C1/F7 的 scalar-hot CPU/op 各 3/3 更高，Vec64 uniform
吞吐各 3/3 更低，其余也有混合或尾延迟退化。分配计数下降没有自动变成总 CPU、
吞吐和尾部的一致收益。C1 是对既有拥有所有权容器的复用，F8 已将它作为自己的
候选保留；本轮不据分配数要求 F 升级默认。

原 C1 完整路径计划另有 **281 条可验证结果、1,334,800,000 次操作**，一个尝试
结果未知。164 条非独占原段与 117 条受保护续段分别审计、分表。续段每条件/后端
吞吐只有一次；其中 point-uniform90、point-hot50、bytes-mixed64 等有负向，原生
disjoint 或单线程有正向。普通点与字节路径的局部指令等价并不能证明全部运行条件
相同，也不能把它们的差异因果归给事务退休复用。
[C1 全部正负结果及缺口](MEASUREMENTS_C1.md)

原前缀的损坏 gzip 已逐字节重建，续段 706 个原文件全部通过逐字节 roundtrip；
C2 的 149 个原运行文件和 34 个源码/审计证据文件也全部复原相同。
无损压缩保存精确直方图和原始证据，不把原段转成可用于采用的实验。
[续段恢复](results/io-suffix-archive/ROUNDTRIP_CHECK.json) ·
[C2 恢复](results/c2-archive/ROUNDTRIP_CHECK.json)

## 5. 根因：已测事实、源码机制和仍未观察到的部分

### 分配删除是事实，性能收益仍需独立判断

F7 与 C1 的独立 census 只计单次公开操作，新插入在预留容量内、不触发表增长；
最终 Store Drop 在分配计数窗口外另做精确生命周期检查。其 144 行在每条件三次重复中计数一致，342 个唯一原生 owner 最终
各析构一次，LIVE 为零。scalar 两键覆盖/新插入的分配为 3 次/128 B → 1 次/32 B；
Vec64 覆盖为 5 次/352 B → 3 次/160 B；inline4096 覆盖为
3 次/16,512 B → 1 次/32 B。真实删除仍需 Record 退休存储，scalar 从
3 次/128 B 变为 2 次/112 B。只读事务的 guard 容器仍为 1 次/32 B，点读和
update-Keep 仍为零。这里的字节是 allocator requested bytes，不是 RSS 或复制量。
[完整计数及作用域](census/README.md)

大内联值完整 memset、复制与交换不能靠源码行数省略。真实正常 ELF 已检查这些
操作仍在；census 额外的析构记账及其 cleanup move 不归给正常测量 ELF。
旧值锁外析构减少的是临界区内工作和相互阻塞，析构本身仍消耗 CPU，并未消失。
[正常 ELF 审查](audit/TIMING_ELF.md)

### 调度与释放次序的实测解释

34 + 16 个诊断进程全部完成，共 115,200,000 次操作。独立审计后，第二实现又核对
50 条记录、100 个角色条目、5,888 个真实联合样本及 128 个 scheduler worker。
所有角色只有系统采样，最大角色样本量 7,816，没有一组足以成为正式 P99.9；
bytes SET 的 12 个写角色缺少 callback 分段，保持 null。
[完整诊断和所有反例](audit/DIAGNOSTIC_FINDINGS.md) ·
[派生数字独立复核](audit/DIAGNOSTIC_FINDINGS_INDEPENDENT_RECHECK.json)

**慢样本先集中在进入 callback 之前。** 原 34 条诊断中，F7/C1 的 scalar 热点
写 top64，pre 分别占这些真实联合样本 wall 总和的 96.89% / 98.08%；callback
约 0.01%。Vec64 同键热点的读 pre 为 96.14% / 95.98%，写为 93.00% / 95.24%。
改为不同键但共用同一对分区，仍观察到相同形态。两种原生值的退休分配已被 C1
删除，但该慢尾结构仍在。这将调查重点移到 callback 前的准入与协调路径；
pre 还含哈希和查找，不能将这些比例精确命名为锁等待。

正常无阶段打点的吞吐 pass 也记录到一致方向的协调变化。以下是三次绝对观测的
中位数；voluntary 是所有 worker 的自愿上下文切换/完成调用，CPU/wall 为进程
phase 的累计 CPU/elapsed，不是时间百分比。

| 条件 | voluntary/op：C1 → C2 | 进程 CPU/wall：C1 → C2 |
|---|---:|---:|
| scalar 热点纯写 | 1.21249 → 0.07420 | 1.213 → 4.662 |
| Vec64 同键热点 | 1.17344 → 0.09705 | 1.201 → 4.605 |
| Vec64 同一对分区不同键 | 1.20245 → 0.18194 | 1.153 → 4.482 |
| inline4096 热点 | 1.24602 → 0.42148 | 1.179 → 3.369 |

在 C2 吞吐上升的同时，CPU/完成调用下降，自愿切换也下降；CPU/wall 升高表示
平均并行 CPU 占用提高，固定工作所需的累计 CPU 与 elapsed 均下降。
上述值出自[正常完整摘要](results/processed-c2/summary.json)，不是诊断吞吐。

新增 scheduler 诊断给出另一条独立观测。以 Vec64 同键热点的相同 800,000 次
调用为例，F7/C1/C2 的 voluntary switches 为 935,727 / 971,808 / 79,238；
schedstat runtime 为 13.532 / 13.686 / 2.358 worker-s；runqueue 为
472.631 / 254.025 / 15.574 worker-ms。四种热点都有同向变化，支持释放次序
删除了实际同步协调工作这一解释；没有逐事件 park/unpark 轨迹，不能换算为
“每操作少一次 park”，也不能声称已计数了假设中的第二次等待。

**可见的 runqueue 并未解释整个长 wall 窗口。** 所有 128 个 worker 都有可用单调
差值，其中 110 个为正、18 个原始零；18 个零都来自 disjoint。F7/C1 四热点
循环的累计 wall 为 82.471–95.793 worker-s，runtime 为 13.279–14.942 worker-s，
runqueue 仅 0.197–0.518 worker-s。窗口与记账边界不同，不能相减得到精确 blocked
time；这些量级已经反对将整个 wall/CPU 缺口都解释为已测 runnable 排队。

有三个不能省略的限制。第一，disjoint 三控制的 voluntary 都是零，并不具有热点中
可大量删除的切换负担。第二，C2 同一对分区的最慢写样本仍有 1.111262 ms 的 post，
整操作 CPU 为 1.114297 ms；它不能被叙述为所有慢尾都在前段睡眠，也不能进一步
归给某个 Drop 或 unlock 指令。第三，原 d24 byte-read 的单个 93.396447 ms 极值
占该角色 top64 wall 的 97.12%；它不在事务改动路径上，又没有可联结的 scheduler
样本，不能因前段占比很高就因果归给退休修改。这些异常完整保留。

当前证据足以把这组热点事务的主要限制收窄到**共享分区的准入与交接协调**，
并支持最小释放次序修改；仍不足以逐项分开 spin、睡眠、cache-line 迁移和宿主
调度影响。原生大值构造、哈希、allocator 与 post 慢样本则是仍然存在的实际工作，
没有因这个局部改进而消失。

### 普通公开路径的实际 CPU 栈

另外复核了既有 CI 的六组 user-CPU profiles，全部 7,006 个原始样本、88 个
exclusive report 行及 22 个源码 blob 通过独立检查。实际 checkout 为 merge
`26551afca0d4469de5e26daff9cd1bd662ca62d1`，不能写成 PR head；原 ZIP 已持久保存。
这些 profile 没有事务，也没有本轮 A/B 对，不能用来量化 C1 或 C2 的加速。
[来源与独立复算](audit/CI_PROFILE_INDEPENDENT_REVIEW.md)

Nazo 普通读取的独立哈希 helper exclusive 行合计 20.00%，查表、键比较与 payload
消费也是真实工作。热点读 guard 的实际机器码含修改共享 lock word 的
`lock cmpxchg` / `lock xadd`，但源/指令存在不等于测得了一致性流量。
本 guest 的硬件 PMU 不可用，实际本地软件 profile 采样亦未成功；没有编造 cycles、
cache miss、cache-to-cache transfer 或 NUMA 指标。
[CPU 栈解释](audit/CI_PROFILE_REVIEW.md) · [本地环境记录](audit/HOST.json)

普通字节覆盖写的 Nazo `malloc` + `cfree` exclusive 行合计 22.98%。该 byte adapter
在进入 insert 前构造 payload，返回后同步释放旧值；Kevy SET 则把构造与旧值释放
放在其 guard 内。两者都在完整公开操作内收费。原生 update/transaction 在自己的
callback 内构造新 V，不能把 byte adapter 的锁外构造位置泛化给这些路径。

Nazo TTL churn 的 295/1,188 个原始 clock-leaf 样本分别是新 deadline 创建 149、
移除时 live 检查 135、runner 计时 10、顶层 execute/setup 路径 1。最后一个栈没有
把 setup 内的具体时钟调用进一步隔离。前两项语义不同，不能仅凭
“两次时钟”合并不同公开操作的观察时刻。事务的无 TTL 时钟也是单独候选，本轮
没有把它混进两个已经冻结的改动。
[时钟归因和源码边界](audit/CI_PROFILE_REVIEW.md)

## 6. Kevy Embedded 对照留下的具体工作

对照固定 Kevy Embedded 7.0.0，源码 commit
`e756b61f68c90f889757914eed4ebe608e1ea0dd`。普通读取使用借用的 `get_with`，
没有偷偷用复制 GET 作弱对照；字节 SET 两边都实际复制 payload。哈希和分区映射
不同，即使 shard 数相同，也不能假定同一请求造成完全相同的冲突图。
泛型原生 V、原子多键与持久化语义也没有被字节 API 的表面相似掩盖。
[源码级对照](audit/KEVY_SOURCE.md)

原 C1 受保护续段的普通字节对照也保留双向结果：借用 read64 的单次吞吐，
C1 为 22.345 Mops/s、Kevy 为 25.228；hot4096 混合为 2.265 对 1.601 Mops/s，
但 CPU/op 却是 2,355.6 对 1,626.2 ns，Nazo 使用了更多 CPU。
这些是 r2 单次完整公开调用观察，不是可重复性已成立的总体胜负；不同哈希映射、
guard 与值生命周期继续按各自真实合同计费。
[全部字节结果](MEASUREMENTS_C1.md)

Kevy 内存模式 TTL 写入仍先执行 `deadline_frame`，其中有重复查找、时钟、格式化、
Argv 增长，随后 `log_argv` 才发现没有 AOF。已有真实栈中，该 ancestry 出现于
279/1,083 个样本，且包含全部 97 个 `deadline_unix_ms` 样本；它们不能相加，也
不是“删除后一定快 25.76%”。可以继续核对 frame 的真正消费者，然后只在确实无需
frame 时跳过构造；必须保留 index、通知、blocker、eviction/demotion 等副作用。
本轮没有提交未经验证的 Kevy patch。

两边 TTL churn 也不是相同的 live/expired 轨迹：由固定 payload checksum 重算，
Nazo live GETDEL 返回比例为 93.35%，Kevy 为 46.43%。这不是精确过期原因计数，
分开的 GETDEL 与 SET 之间也可能交错。不能把 cross-engine 的整个 churn 差距都
归给某个删除指令或 frame 构造。其 allocator 慢路径还有维护线程调用栈，不能把
所有 libc lock 样本说成 shard lock。
[计数与限制](audit/CI_PROFILE_REVIEW.md)

Kevy 的逐 key `del` 会同步释放 payload，本轮借此给字节操作增加显式 drain；
最终空表和后台关闭可能在 Store Drop 后继续，CI process exit 也不能证明 detached
reclamation 全部完成。故不宣称两边完成了等价的全部原生生命周期清理。

## 7. 验证与 F 接收端

C1/C2 已分别通过完整 all-features 测试、原生生命周期定向 release、fmt 与 strict
Clippy；完整测试含碰撞、增长、过期、事务原子性、恢复和 crash 父测试。
C2 的正常编译没有 census/phases。首轮格式准入失败、scheduler 宏递归上限编译失败
和零负载等待取消都保留，修正没有由性能结果驱动。
[C2 构建和验证](unlock-order/validation/BUILD_NORMAL_BINDING.json)

F 在本轮执行期间发布了 F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`。
它已包含退休复用候选，仍未升级通用默认；生产上使用 `capacity() == 0`，
本轮 C1/C2 使用 `is_empty()`。该 Vec 从空开始只 push，路径条件语义相同，但
完整源码字节与 ELF 身份不同，不能平移性能数字。

因此相对 F7 的 23+/11− 组合被测 patch 与相对 F8 的 6+/1− 两出口移植分开。
原组合对 F8 的直接应用失败原文保留；F8 专用 patch 已做正反向精确核验。
独立 F8 快照加该 patch，保留 F8 全部测试并加入 P8 四项原生测试，实际通过
61 项普通 + 2 项 doc、strict Clippy、fmt，以及 4 项定向 release。
这是接收端正确性 gate，没有运行 F8 性能矩阵。
[F 接收端兼容性](audit/F_RECEIVER_COMPATIBILITY.md) ·
[F8 集成 gate](audit/F_RECEIVER_INTEGRATION_GATE.md)

## 8. 最终交付与停止线

向 F 交付 [F8 专用补丁](candidates/f8-normal-reverse-release.patch)，只改
`src/store.rs` 两个正常出口，共 **6+/1−**；同页交付的
[F_HANDOFF.md](F_HANDOFF.md) 规定精确接收 SHA、已完成的正确性 gate、全部负向和
性能不能跨 ELF 转移的边界。保留相对 F7 的组合 patch 作为被测生产路径的复核入口，
不能在已经含退休复用的 F8 上重复应用。

本轮已经找到有明确收益的局部工作删除，因此停止继续发展独立并发构造。
**Baseline 继续作通用默认，逆序释放保留为热点事务候选。** 不添加自动切换模式，
不将配置挑选用于隐藏 disjoint 回退。若 F 的接收目标要求所有主要路径均无回退，
当前证据即是不晋级的充分理由；无需再跑同一矩阵寻找更好一轮。

两种仍具体但本轮未实现的工作是：无 TTL 事务是否可安全删除时钟调用，以及 Kevy
内存模式是否可在确认全部消费者后跳过未使用的 deadline frame。它们须各自保持
观察时刻或副作用合同，不能捆入已经冻结的 C2 补丁。没有把它们包装成新算法。

所有正式测量与诊断已经结束，完整记录、缺口、准入失败和不利结果均保留。
本研究保持 Draft PR #53；main 未由本任务修改或合并。此 guest 的有限结果不构成
全面胜过 Kevy/Redis/Valkey、测得硬件一致性流量、物理掉电保证或开放到达 SLO 的结论。
