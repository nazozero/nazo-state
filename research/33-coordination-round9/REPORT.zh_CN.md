# 第九轮：事务准入、锁交接与普通读取的必要协调

## 结论与交付

**本轮实现并验证了一个解除特定读阻塞区间的最小候选，但没有解决全分片事务及普通混合
负载的整体成本问题，因此不晋级通用默认。F 保持现有生产实现。**

生产修改仅 `src/store.rs` **30 行新增、2 行删除**：事务在第一次后续 shard 不可获取时，
释放尚未观察状态的锁前缀，空手等待该 shard，随后按 F8 原顺序完成阻塞获取。
没有增加共享字段、锁类型、参与者、退休队列或重试循环。它通过原生生命周期和受控
kernel futex 等待见证；完整正常性能却保留了明确反例。

正式计划 **330/330 进程、183,900,000 次完整公共调用**全部结束，无失败、缺失、替换或
选择性补跑。所有 330 条 CPU 观察通过事先固定的原始窗口 sanity gate。吞吐、逐调用
延迟、生命周期与诊断按各自合同保存，不能相互替代。

- [给 F 的最小交付](F_HANDOFF.md) · [30+/2− patch](adoption/prefix-admission.patch)
- [18 条件完整汇总](results/processed/SUMMARY.md) · [全部实现绝对值、范围与直接比较](results/processed/TABLES.md)
- [逐运行 CSV](results/processed/observations.csv) · [独立数值审查](audit/FINAL_NUMERIC_REVIEW.md)
- [源码协调审查](audit/COORDINATION_SOURCE_REVIEW.md) · [真实 ELF 审查](audit/FORMAL_ELF_REVIEW.md)
- [无损原始证据与恢复](evidence/README.md) · [恢复入口](RESUME.md)

被测源固定在 `ac4e5e838676e87426e218af969b6d25886b5979`，
[Draft PR #59](https://github.com/nazozero/nazo-state/pull/59) 以 F8 为 base。
本轮没有修改或合并 main、F、U 的分支。

## 1. 完整继承的具体内容

| 来源 | 固定身份 | 本轮如何使用 |
|---|---|---|
| F8 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5` | 精确接收基线；已有首次定位复用、TTL 原子摘要、拒绝候选锁外同步 Drop、Change 数组退休复用 |
| P8 | `59527a8b240287a2d679ae6d805c5463b75e9806` | 保留逆序释放的正反结果；新增 F8+逆序同 ELF 强控制，补齐原交接没有的接收端性能证据 |
| U 已完成交付 | `d97179f6e91dece403cab8a4dd0498abdec0f0fb` | 保留 checkpoint 准入见证及不采用结论；86/93 和七条缺失收据不改写、不接续 |
| U9 最新公开候选 | `03d81b36cfb2a50a06f1203fb84f7b0faf3116e4` / PR #58 | 只读核对 owning snapshot bytes、journal 所有权与释放 shard 的顺序；不借用尚未发布的性能 |

具体恢复、源文件身份、既有反例见 [RECOVERY_F_U.md](RECOVERY_F_U.md)；任务末的公开切面
刷新另列 [LATEST_F_U_REFRESH.md](audit/LATEST_F_U_REFRESH.md)。F 最新公开完成成果仍为
F8。S 最新交付 `3c265471…` 保留默认、不吸收 WAL 候选；本轮没有混合 S 的实现。
新 guest 为 AMD EPYC 9V74，不能与旧 Xeon 数字拼接或把旧成果赋给新 ELF。

## 2. 从第一性原则界定锁的作用范围与持有时间

首先区分逻辑数据依赖、物理表对象和等待过程。两个 key 不同，不代表当前 inline hash
table 能在移动/删除期间让已有 `&V` 自由存活；两个操作发生在不同 shard，也不代表一个
等待更高 shard 的事务必须提前排斥较低 shard 的普通读。

| 阶段或操作 | 当前合同真正需要保护的内容 | 可以删除与不能直接删除的协调 |
|---|---|---|
| 普通 `Store::read` | 借用期间同一 table 的结构和非 Clone `V` 生命周期 | 不同 shard 无需互锁；同 shard 的结构移动仍需排除。共享读计数位置不是抽象语义必然，但替换它需要新的生命周期协议和成本证据 |
| 事务尚未获得完整锁集 | 还没有 entry 借用、统一 TTL 观察、callback 或 staged 写 | 等待较高 shard 时保留较低前缀是可删除的等待依赖；本轮只删第一次这样的区间 |
| callback 到发布 | callback 所有声明依赖与一次性原子状态变更 | Keep 键也可能决定另一个键的写，不能依据最后的 Change 就提前释放读依赖；不能重复执行任意 FnOnce 来乐观重试 |
| 成功发布后的退休 | 旧值的唯一 owning 所有权及调用返回前同步销毁 | guard 已可释放，旧值可以锁外销毁；F8 已做到，本轮没有再改 |
| checkpoint 编码及 I/O | 一致快照、写入与 journal 顺序 | 全 shard 排除在借用快照阶段与在拥有独立 bytes 后承担不同职责；U9 正在处理后者，本轮不以事务准入补丁冒充 checkpoint 解法 |

**Nazo 普通事务只锁声明键涉及的 shard，排序后去重，并非每笔事务都锁全部 256 个。
checkpoint 才是实际全 shard 路径。** 本轮的 `all256-point` 特意每笔写声明 256 个
不同 shard 的键，并与普通 point read 混合，不能代表默认双键事务。
P8 原 `pair` 的“读”是拿写锁的 Keep 事务；新增 `pair-point` / `overlap-point` 的读才是
普通 `Store::read`。后两类 pair point-read 读所选 pair 的第一个键；普通 bytes 与 all256
控制另覆盖完整 keyspace，避免把这个限定隐藏掉。

依赖锁实现固定为 parking_lot **0.13.0** / lock_api **0.5.0**。正常解锁先释放锁状态，
再唤醒等待者；被唤醒者还要竞争，新到者可能先取得锁。0.13 已删除自动 eventual fairness，
不能套用 0.12 的周期性公平解释。`try_write` 仅尝试 0→WRITER_BIT，PARKED-only 状态
也足以失败；普通阻塞写的慢路径能在 PARKED 位存在时继续获取。详见源码审查，不据此
推定逐操作 park/wake 次数或缓存一致性流量。

### 为什么只保留一次退让

起初审查的旋转 pivot 重试可让两个事务公平地轮流交换 A/B，却永远没有完整锁集，存在
真实算法层活锁反例，未进入测量。将前缀降为 upgradable 后再逐个升级也不是通用解法：
若 B 上有长读者，先升级 A、再等待 B，A 普通读仍被整个后续等待挡住，还新增模式转换。

选定候选在失败点清空 guard Vec，不持其他 guard 地阻塞一次并立即释放，然后回到
原来的递增阻塞获取。Vec 原容量足够容纳去重后的锁集；没有额外 guard 容器分配。
所有路径在完整锁集形成之后才开始观察表状态和运行 callback，因此没有新验证窗口、
callback 重放或待回收 entry 引用。fallback 与原 checkpoint 都遵循全局获取顺序。
**fallback 可能再次持前缀等待；底层不公平锁也不保证无饥饿。**

这比一个无限“永不持锁等待”的循环更可控，却为每次失败增加释放、额外获取/释放和
重新获取前缀。成本是否值得由完整路径决定；源码行数小不等于总工作更少。

## 3. 正确性与真实原生生命周期

完整 all-features debug gate 通过 **58 ordinary tests + 2 doctests**，fmt 与 strict
Clippy 通过。已有恢复与 process-kill 父测试保留；三个子进程入口不当作独立通过数。
可选 Linux 见证在普通 gate 中 ignored，另以 release 显式运行。

新增 native 测试使用 4 个循环部分重叠 writer 和全四分片 Keep 观察者，完成 **2,048 次
写 callback、4,100 个真实非 Clone owner**。每次 transaction 返回后立即断言旧值已
恰好析构一次；最后 owning remove 保留 Box payload 地址，全部 owner 最终析构一次。
返回前同步退休的结论来自实际源码 Drop 顺序与断言共同支持，单独的返回后断言不能排除
一个足够快的异步实现。正常 benchmark 的 non-Clone Vec64、inline4096 和 scalar 构造
在真实写 callback 内，旧值析构包含在完成调用中；完整 Store Drop 另保留时间。

Linux 进展见证先暂停较高 shard 的普通读 callback，再观察事务线程处于睡眠及 kernel
futex wait，最后探测较低 shard 的普通读。这里观察 before-callback 阶段的 State=S 与
wchan=futex，没有解析 futex 用户地址或调用栈；受控拓扑和两种负控制支持准入等待下的
读进展结论。候选通过，F8 和逆序控制各自在预期读进展
断言失败；二者的 native correctness 控制通过。release 两个新测试全部通过。
这证明第一次受阻区间可被缩短，没有证明任意全分片事务都不挡普通读。

准入日志还保存 49 个早期 normal smoke、12 个最终 metadata/durable smoke 和 3 个最终
CPU bracket durable smoke。早期 smoke 的源元数据版本不同，未给它们套用最终 ELF
性能身份。正式准入、负控制及所有原始日志均在无损包中。
被测源的五个 [CI workflow](validation/SOURCE_CI.json) 已成功；其中远端 CPU diagnostic
workflow 不替代本机固定 ELF 的有效采样。

## 4. 正常测量：不允许热点收益覆盖普通回退

294 个 normal 进程，**179,520,000 次调用**，15 条件、三重复、独立吞吐和延迟 pass。
F8、F8+P8逆序、新候选链接进同一冻结 ELF，四个普通 bytes 条件另有 Kevy Embedded
7.0.0 强控制。每个非空正常角色每次至少 100,000 个延迟样本；P99.9 按精确 ns histogram
的 nearest rank 重算，不拟合分布，不相减分位数。

下面仅列便于判断的完整路径，**所有 15 条件和所有实现/配对均在 TABLES.md**。
倍率为直接逐重复 candidate/F8 比值的中位数，括号是最小–最大，非置信区间。
吞吐越高越好，其余越低越好；一个 256-key 事务仍计一笔公共调用。

| 条件 | 吞吐倍率 [min,max] | CPU/op 倍率 | 读 P99 / P99.9 | 写 P99 / P99.9 |
|---|---:|---:|---:|---:|
| ordinary mixed50，1 worker | 0.9618 [0.7764,1.300] | 1.040 | 1.036 / 1.194 | 1.050 / 1.414 |
| ordinary mixed20，8 workers（80%读） | 0.9155 [0.7534,2.015] | 0.5950 | 0.8453 / 0.6154 | 0.7891 / 0.7827 |
| ordinary mixed50，8 workers | 1.285 [1.129,2.080] | 0.8194 | 0.9861 / 1.056 | 0.9625 / 1.124 |
| Vec64 热点双键写＋普通读 | 17.77 [15.72,18.13] | 0.1103 | 0.02951 / 0.02382 | 0.2359 / 0.06078 |
| Vec64 不同键共享同一对分片 | 7.607 [5.919,11.75] | 0.2220 | 0.02112 / 0.01649 | 0.1542 / 0.04752 |
| Vec64 disjoint | 0.9823 [0.8720,1.079] | 1.024 | 0.9890 / 1.005 | 0.8621 / 1.023 |
| Vec64 partial overlap | 1.554 [1.464,2.968] | 1.087 | 0.8404 / 0.1530 | 0.1692 / 0.2753 |
| Scalar 全256分片＋普通读 | 1.070 [1.070,1.072] | 1.139 | 0.6253 / 0.5236 | 1.131 / 0.7533 |

采用门的具体反证不是一句“有噪声”：

- 单线程 ordinary mixed50 的读 P99.9 比值分别 **1.0476、1.1942、2.2652**，写 P99.9
  **1.3742、1.4453、1.4138**，两者均三次更差。
- 全 256 的 CPU/op 比值 **1.1413、1.1387、1.1263**，写 P99 **1.2939、1.0257、1.1313**，
  均三次更差。普通 read P99.9 虽降低，但候选绝对值仍为 **1.652、1.422、1.459 ms**。
- ordinary mixed20 吞吐跨度 **0.7534–2.015×**、纯读跨度 **0.4741–2.171×**；不能据
  某个中位数宣称稳定普通路径收益。ordinary mixed50-8 单个写 P99.9 比值为 **5.122×**，
  同样保留。partial overlap 吞吐改善但 CPU 中位反向，说明多完成调用不必然降低成本。

### 既有最小强控制比新候选更好，也不能豁免负载验收

本轮补测的是实际 F8+P8 逆序接收端，非转用 P8 旧 ELF 成绩。

| 条件 | 新候选/逆序 吞吐 | 新候选/逆序 CPU/op | 新候选/逆序 读 P99.9 |
|---|---:|---:|---:|
| Keep 双键 Vec64 热点 | 0.1050 | 4.184 | 4.883 |
| 双键写＋普通读热点 | 0.2635 | 2.136 | 3.233 |
| 不同键共享同一对分片 | 0.2097 | 2.231 | 2.336 |
| 全256分片＋普通读 | 0.5074 | 2.106 | 15.04 |

逆序对 F8 的全256吞吐中位 **2.109×**、CPU/op **0.5354×**，保持为强控制。
它也在普通 pure-read 的吞吐/CPU，以及 Vec64 disjoint 的吞吐/CPU 出现三次不利观察；
partial overlap 写 P99.9 三次更差。新候选不是在它之上的普遍改进，逆序也不成为通用
默认。没有组合两个改动去回避已出现的负结果。

Kevy 的四个 bytes 对照完整保留于结果表。其 borrowed-byte read、调用内输入复制、
旧 payload 同步 drain 与 Nazo native owning 合同分别标注；Kevy 的空 table 和后台
关闭可晚于 Store Drop，哈希实现也不同。本轮没有重做 Redis/Valkey/TCP 对照，不能
声称全面胜过三种完整产品。

## 5. 持久化完整路径与不能忽略的极端尾部

36 个 durable 进程、**4,380,000 次调用**全部完成，1/4/8 worker、F8/candidate、
三重复、吞吐/延迟分开。使用 `/workspace` 的 ext4 新目录，真实 sync 确认；活跃状态
核对后执行 Drop→重新打开→逐键校验按已确认写次数推导的终态版本和 Vec64 payload→Drop。
没有使用 tmpfs 冒充介质，也没有删除 WAL/Committer 工作。

| 条件 | 吞吐倍率 [min,max] | CPU/op 倍率 [min,max] | 写 P99 倍率 [min,max] | 写 P99.9 倍率 [min,max] |
|---|---:|---:|---:|---:|
| 1 worker pure write | 0.8798 [0.7378,1.007] | 1.063 [1.027,1.624] | 0.6443 [0.5142,1.532] | 不足样本 |
| 4 workers pure write | 0.9743 [0.8888,1.025] | 1.011 [0.9158,1.220] | 0.9345 [0.9215,2.000] | 0.9388 [0.7979,2.043] |
| 8 workers mixed50 | 0.6637 [0.6490,1.093] | 1.067 [0.9058,1.136] | 1.053 [0.8437,1.528] | 0.7473 [0.1905,15.44] |

单线程每次只有 5,000 写样本，P99.9 保持 null，不用 empirical rank 代替合格分位。
其 CPU/op 三次更高。其他 durable 非空角色各 120,000 样本。

8-worker mixed50 的第三重复尤其不能由中位数掩盖：候选读 P99.9 为
**10.437301 ms**，同重复 F8 为 **0.002664 ms**，约 **3,918×**；写 P99.9 为
**116.923903 ms**，F8 **7.571805 ms**，约 **15.44×**。这是一对观察，不是三次稳定
倍率，原始分布和回执 319/325 均保留。四线程第三重复写 P99.9 也反向为约 2.043×。

Durable 使用每进程 RandomState，worker 的逻辑 pair 分离不保证两引擎物理 shard
碰撞一致；sync/介质/调度也未独立控制。因此本面板完成的是实用完整路径负控与恢复
正确性检查，不把整个倍率归因于 held-prefix 算法。clean reopen 不是本轮新的断电或
硬件掉电证明；继承 process-kill 测试也不等于物理介质认证。

## 6. 机制证据、真实代码成本与无法支持的推论

独立阶段诊断 **16/16、5,760,000 次调用**，保留 **5,664 个系统性采样和2,048条最慢
真实联合样本**，没有缺 callback。每条联合样本验证 pre+callback+post=wall；不相加
边际分位数。pre 包含 hash、准入、查找与探针；post 包括发布、解锁、同步析构和返回。

| 场景 | F8 两次 voluntary/call | 候选两次 voluntary/call |
|---|---:|---:|
| Keep 双键热点 | 1.3042 / 1.3249 | 0.5835 / 0.6265 |
| 同一对分片、普通读 | 2.6139 / 2.5990 | 0.4846 / 0.4737 |
| 全256分片 | 2.0107 / 2.5673 | 2.1463 / 2.7688 |

热点记录到更少的 voluntary switches，这与源码显示的前缀等待缩短相容；全256却两次
增加 voluntary 和累计 worker CPU，最慢普通 read 的
pre 仍占约 **99.87%–99.93%**。overlap 第二重复 CPU 也在更少切换时反向。
因此不能把“更少线程切换”当作“总 CPU 必降”，更不能称普通读阻塞已普遍消失。
1/1024 系统采样可能与确定性读写/键模式混叠；没有角色达到诊断 P99.9 门槛。
详见 [PHASE_DIAGNOSTIC_REVIEW.md](audit/PHASE_DIAGNOSTIC_REVIEW.md)。

四次软件 CPU 记录覆盖 9,600,000 次正确调用，record/report/script 均退出 0，但
**全部没有栈样本**。原始 perf.data、空 script、stderr 与命令都保留。
不能拿成功退出冒充有效 profile，也不把别的机器/ELF 的样本移植过来。
见 [CPU_PROFILE_REVIEW.md](audit/CPU_PROFILE_REVIEW.md)。

正式 ELF 独立分析增加了三个有用约束：

1. 全256的 F8/candidate 局部栈帧同为 **31,000 B**，各有12个静态 memcpy调用点，
   都已有2 KiB sorted-order→IntoIter复制；未发现猜测的额外整份数组复制。
2. Vec64双键局部栈确实 **504→536 B**，多32 B，冷 helper 对 `&order` 的需求使热路径
   物化两个 shard id 并改变排序代码。`#[cold]` 不保证调用者成本为零。
3. 普通bytes完整worker三版均5,100 B/964条指令，严格地址归一化后相同；perform/put
   剩余差异经实际 ELF 解码为等价跳表或panic位置。普通路径不执行新事务helper。

这些都是实际代码事实，不能推导某条 reload 占多少 CPU 或解释某个 P99.9。代码地址、
64 B 对齐和运行时状态仍不同；没有 PMU 或同地址对照。普通实测回退既不能自动叫作
准入算法的因果效应，也不能因为静态同形就删除。完整普通控制仍阻止采用。

## 7. 计量完整性与适用边界

计划在正式运行前固定：SHA-256
`13e9c352159bf2ee73867c33105de16d945865b5154bfe5f3e17ac52e56fa844`。
精确 Rust **1.100.0 / Edition 2024**。31 个输入与两个正常 ELF 固定于
[FROZEN.json](validation/FROZEN.json)，每次获锁后重新检查。每次尝试先落盘回执，
子进程继承 `/tmp/nazo-state-round5-timing.lock`，覆盖 setup→measure→verification→Drop
与输出压缩。后续 controller 再次获锁也检查已有回执，不能重放已有 ID。

normal ELF：`dd6584fc801e25758501fe09fc68af32aeab5a24343fb7f0acc94755e3fa0df0`；
durable ELF：`cd4536ec1116c045b1fa182417665f89398135d1aee20cf47fb41cec8ecb1fb9`。
诊断独立 ELF，不给普通结果混入探针开销。

CPU 原始资格检查在开跑前声明：时钟非缺失/单调、delta算术一致、每worker CPU不大于
包围其探针的wall、worker CPU合计不超过process CPU、process CPU不超过phase wall×9。
**330/330通过这些规则，没有重新缩放或拟合容忍度。** process CPU 采样实际包在
throughput wall外侧，因此含外侧探针与协调开销；process≤wall×9是事先设定的sanity
gate，不是两个严格同窗的物理等式。schedstat和context-switch窗口另存，不用相减残差
冒充精确blocked时间。

独立审计从原始 gzip/receipt 重算全部角色计数、精确 histogram/分位数、直接配对、
summary、可读表和CSV，不导入作者summarizer。原始证据完整无损分块压缩并实际恢复，
每个成员与原件逐字节比较；压缩不删除极端值、失败证据或缺席标记。

本机报告 AMD EPYC 9V74、9个guest CPU，coordinator固定0、worker固定1–8。
共同flock只约束自愿协作的任务，未证明物理独占、NUMA或宿主机静止，PMU/有效软件
采样缺口仍在。固定完成量、闭环短批次不是U的固定到达延迟，更不是持续服务SLO。
U普通mixed20没有事务或checkpoint，不能用本轮wide事务机制解释其历史异常。

## 8. F 的具体采用决策

本轮可以接收的成果是：精确的作用范围说明、避免活锁的反例、可复现kernel等待见证、
完整F8/P8/new接收端对照，以及有明确停止线的最小研究patch。
它没有产生可无条件合入的生产性能改动。保留F8现有实现，不叠加未验收的自动选择策略，
不再为了给本候选找优势而重跑矩阵。

若未来继续，只有一个已定位的具体成本或必要性反例才值得新的固定实验：例如在不改变
生命周期合同的前提下消除双键order物化，或以逐事件证据区分真实读借用冲突与PARKED队列
交接。全分片事务、checkpoint拥有bytes后的I/O和普通单键开放到达尾部属于不同关系，
按各自责任边界交给P/U/S/F；不把一个局部进展见证包装成整体完成。
