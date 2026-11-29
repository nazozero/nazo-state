# 第二轮现有技术审查：保守最小值索引与延迟维护

审查日期：2026-11-29。状态：研究检查点，尚非原创性认证或生产实现审查。

本审查只读取公开计算机科学论文及公开作者代码，以及本轮负责人直接交付的协议说明；未读取其他同期 Nazo-State 第二轮候选、Issue 或研究分支。数学物理来源的详细核验另见本轮数学来源报告。以下将外部已知结果、对本轮协议的推导以及尚待验证的事项明确区分。

## 1. 结论及研究处置

**固定叶、沿树向上传播最小值、根部常数时间查询、保守的滞后最小值、未改变数值时仍需同步，这些核心思想已有直接先例。当前证据不支持把该路线称为新的基础并发算法。**

最接近的先例是 Liu–Spear 的 2011 年 Mindicator 技术报告 [P1] 及作者公开实现 [C1–C4]。报告第 6.1 节明确要求：即使更新在一个数值不变的内部节点停止，也仍要锁住该节点；非阻塞版则更新版本。第 6.2 节明确允许查询返回保守偏小的值，但对静止状态有恢复准确性的要求。

本轮协议与这些实现仍存在实质差异：拟议协议先降低叶摘要，逐个经过祖先锁，最后发布真实记录；作者的 `lockmin` 到达祖先后再完成相应的数值发布，并有不同的持锁范围。差异值得单独证明和测量，但不能仅靠换成 TTL、Rust、lazy repair 或“约束传播”形成原创性结论。

另有更强语义的理论对照：Fatourou–Ruppert 2024 年的 lock-free augmented trees [P4] 可以构造不可变版本树，得到线性一致的多点查询。对于需要全局快照的用途，它比单侧保守摘要解决的问题更强；其空间管理和分配成本也必须计入比较。

本轮可保留此路线作为有明确来源的最小正确实验对象。若要继续提出科学贡献，需要找到未被既有技术覆盖的定理、可证明的新成本界或新的适用条件，而不是把工程结果改称数学突破。

## 2. 已核验的一手来源

| 编号 | 作者、成果与日期 | 实际读取情况 | 对本轮的关系与范围 |
|---|---|---|---|
| P1 | Yujie Liu, Michael Spear, *Mindicator: A Nonblocking Set Optimized for Querying the Minimum Value*, LU-CSE-11-001, 2011 | 读取原始 30 页技术报告的规格、核心协议、证明结论、§6 锁/QC 变体、实验说明 | 直接先例。每参与者至多一个活动值，Arrive/Depart/Query；不是任意多记录 KV store |
| P2 | Yujie Liu, Victor Luchangco, Michael F. Spear, *Mindicators: A Scalable Approach to Quiescence*, ICDCS 2013, 206–215 | 核实书目和 DOI；本次未取得可正常读取的会议正文 | 后续正式发表。不能将 P1 中所有细节未经核对直接归为 P2 的定理 |
| P3 | Prasad Jayanti, *f-arrays: implementation and applications*, PODC 2002, 270–279 | 核实作者书目、DOI；未取得原会议全文。已读 C4 和 P4 的直接相关讨论 | 泛化的函数聚合数组是更早先例；本报告不从未读原文复述其精细复杂度 |
| P4 | Panagiota Fatourou, Eric Ruppert, *Lock-Free Augmented Trees*, DISC 2024, 23:1–23:24；预印本 2024-05-17 | 读取正式开放论文的静态树算法、版本对象、double refresh、正确性说明及限制 | 提供精确聚合和快照的强对照；与本轮保守索引语义不同 |
| P5 | Faith Ellen, Yossi Lev, Victor Luchangco, Mark Moir, *SNZI: Scalable NonZero Indicators*, PODC 2007 | 读取原论文规格与引言 | 已有局部树状协调，只回答计数是否非零；不能当任意 deadline min 的等价实现 |
| P6 | Shao Jie Zhang 等, *Formal Verification of Scalable NonZero Indicators*, SEKE 2009 | 读取原文及附录模型、§6 实验范围 | PAT/CSP trace refinement；实际报告 2 进程/2–6 节点及 3 进程/2 节点有限模型，并非 Lean、无限线程全参数证明 |
| P7 | Julien Basch 等, *Kinetic Data Structures: Animating Proofs Through Time*；引用 Basch–Guibas–Hershberger SODA 1997 *Data Structures for Mobile Data* | 读取作者 2 页原始说明；28 页长文镜像字体提取损坏，未当作完整读过 | 局部证书失效驱动维护已有先例；不直接解决并发清理/发布顺序 |
| P8 | Haosen Wen, Joseph Izraelevitz, Wentao Cai, H. Alan Beadle, Michael L. Scott, *Interval-Based Memory Reclamation*, PPoPP 2018 | 读取原论文生命周期模型、保留区间、artifact appendix | 提醒 TTL 逻辑过期与引用安全回收是不同条件；可作为回收方法对照 |
| P9 | George Varghese, Tony Lauck, *Hashed and Hierarchical Timing Wheels*, SOSP 1987, 25–38 | 读取原始论文模型、粒度与开销讨论 | TTL 必须面对的直接定时器对照；多尺度时间组织并非新概念 |

原始 URL：

- P1: <https://engineering.lehigh.edu/sites/engineering.lehigh.edu/files/_DEPARTMENTS/cse/research/tech-reports/2011/LU-CSE-11-001.pdf>
- P2: <https://doi.org/10.1109/ICDCS.2013.39>；书目 <https://dblp.uni-trier.de/rec/conf/icdcs/LiuLS13.html>
- P3: <https://doi.org/10.1145/571825.571875>；作者书目 <https://www.cs.dartmouth.edu/~prasad/publications.html>
- P4: <https://drops.dagstuhl.de/storage/00lipics/lipics-vol319-disc2024/LIPIcs.DISC.2024.23/LIPIcs.DISC.2024.23.pdf>；全文预印本入口 <https://arxiv.org/abs/2405.10506>
- P5: <https://courses.csail.mit.edu/6.852/08/papers/p13-ellen.pdf>
- P6: <https://www.microsoft.com/en-us/research/wp-content/uploads/2016/06/seke09_snzi.pdf>
- P7: <https://graphics.stanford.edu/~comba/papers/socg.pdf>；长文镜像 <https://www.science.smith.edu/~istreinu/Workshops/Barbados01/Readings/basch98data.pdf>
- P8: <https://www.cs.rochester.edu/u/scott/papers/2018_PPoPP_IBR.pdf>；作者实验代码入口 <https://github.com/roghnin/Interval-Based-Reclamation>
- P9: <https://www.cs.columbia.edu/~nahum/w6998/papers/sosp87-timing-wheels.pdf>；DOI <https://doi.org/10.1145/41457.37504>

检索发现 2026 PODC 的 *Generalized and Reinitializable Concurrent Fast Arrays* 及一个 machine verification 报告，但这里的 fast arrays 指初始化等操作，不应和 2002 f-arrays 混淆。本次未读取其论文/形式化代码，不将其用作最小值协议的证明依据。会议入口：<https://icalppodcspaa2026.cs.rhul.ac.uk/program/>。

## 3. 已直接读取的作者源代码

仓库：`mfs409/nonblocking`。固定提交：`f25ba7c09144109595dc82a6917cda6419954baf`（提交日期 2015-01-25）。只读如下公开文件，没有把代码复制为本轮实现。

| 编号 | 文件及 blob SHA | 核验到的设计 |
|---|---|---|
| C1 | `tsx_acceleration/mindicator/lockmin.hpp`；`0fa678600b6ebf18f3ac09b21c289c44442e1ec1` | Arrive 先取得本节点锁，再按需要递归到父；祖先传播返回后写本节点值。数值无需变化也先锁节点。Depart 在节点锁内读子最小值，并按条件上传 |
| C2 | `tsx_acceleration/mindicator/lockcache.hpp`；`ec36b7c4fcbe5b01bdcb410b98ac7e8d60533635` | 父节点缓存各孩子的摘要，避免扫描散布的 sibling cache lines。已有明确局部性优化 |
| C3 | `tsx_acceleration/mindicator/qc32.hpp`；`93fcec09794e0f2ae012039e5424715f995f37a2` | 以 tentative/steady 和版本区别尚未完成上传的低值；遇到 tentative 仍向上走。已 steady 的覆盖值也需版本同步才能停止 |
| C4 | `tsx_acceleration/mindicator/farray.hpp`；`5a22b5101dfe69b7d168197cbf05058addf16090` | 叶更新后上行；重读子摘要、CAS 版本化父摘要；有限重试刷新，提供实际聚合树实现对照 |

可复核链接：

- C1: <https://github.com/mfs409/nonblocking/blob/f25ba7c09144109595dc82a6917cda6419954baf/tsx_acceleration/mindicator/lockmin.hpp>
- C2: <https://github.com/mfs409/nonblocking/blob/f25ba7c09144109595dc82a6917cda6419954baf/tsx_acceleration/mindicator/lockcache.hpp>
- C3: <https://github.com/mfs409/nonblocking/blob/f25ba7c09144109595dc82a6917cda6419954baf/tsx_acceleration/mindicator/qc32.hpp>
- C4: <https://github.com/mfs409/nonblocking/blob/f25ba7c09144109595dc82a6917cda6419954baf/tsx_acceleration/mindicator/farray.hpp>

这是历史 C++/平台原子实现，含 `volatile` 和平台相关约定。其可读性不构成 Rust 内存模型的健全性证明。若移植，应重新定义原子访问、溢出、对象生命周期与同步关系，不能照搬 `volatile` 作为跨线程同步。

## 4. 与拟议 conservative-min tree 的精确关系

本节是对负责人给定协议的独立分析，不是外部论文定理。

### 4.1 拟议协议的最小离散规格

固定有限有根树，叶集合 L，最大分支数 B，树高 h。每个叶持有若干真实记录，记录 deadline 取自全序离散域 D，外加 INF。真实记录只在叶锁内访问/变更。每节点有一个原子 bound；每个内部节点有独立互斥锁。首先只分析顺序一致原子模型及不失败的线程步骤。

1. 初始化：所有空叶与内部 bound 都为 INF，或从一致的初始记录集合构树。
2. 更新叶：持叶锁。若新 deadline d 小于当前叶 bound，先把叶 bound 降到 d，再从父到根依次取得每个内部锁，确保该节点 bound 不大于 d；**无论数值是否已满足，都必须经过所需锁，并遍历整条路径**。最后才发布真实记录并释放叶锁。
3. 新 deadline 不小于叶 bound 时，允许保留旧 bound，直接在叶锁内发布。此 fast path 依赖下述更强的覆盖证明。
4. repair(v)：只持 v 的内部锁，读子原子 bound，写回它们的 min。repair 不持子锁，也不以“观察到了数值变化”代替排除旧修复。
5. sweep：在 bound > cutoff 时剪枝；进入叶后持叶锁检查真实 deadline、删除实际到期记录、重算叶 bound；随后修复祖先。不得持内部锁再等待叶锁，避免与更新的叶→祖先顺序形成环。

如果具体实现不是以上顺序，以下论证不自动适用。例如树可变、回调在锁内任意重入、使用版本溢出、在中间节点提前退出，都是额外问题。

### 4.2 必须区分三种规格

| 规格 | 可以由本轮保守索引支撑吗 | 理由 |
|---|---|---|
| `bound(v) <=` 其子树当前已发布记录的最早 deadline | 需要完整证明；这是目标安全条件 | 足以保证 bound > cutoff 的剪枝不遗漏在那个观察点已经存在的到期记录 |
| `bound(v) =` 当前子原子 bound 的 min | 不应宣称始终成立 | 降低可正在上行，repair 也读取多个时刻的孩子值 |
| root 查询线性一致地返回全部真实记录的精确最早 deadline | 不成立，除非增加语义/维护机制 | 已完成续期可保留旧低值，静止后也未必立即消除 |

第三行也解释了与 P1 QC 语义的区别：本轮允许旧低值保留到下一次 sweep，可能跨越所有操作都已完成的静止区间；不能借用 QC Mindicator 名称宣称其已满足相同规范。

### 4.3 一个可用的证明结构及尚需形式化的部分

为每次降低引入 ghost 状态：叶锁保护一个待传播值 d，另有沿路径向上增长的“已经过 gate 的前缀”。这是证明用状态，不要求新增生产字段。

- **叶锚点。** 持叶锁期间，待发布的新 deadline d 始终有叶 bound <= d；其他叶操作不能提高它。
- **逐层 gate。** 假设孩子的某个锚点 bound <= d 会保持。取得父锁后，任何更早读取孩子旧值的父 repair 已结束；此时把父 bound 保持/降低到 <= d。之后任何父 repair 都会从这个保持有效的孩子读到 <= d，所以不能把父抬高到 d 之上。
- **发布。** 全路径 gate 完成后才发布真实记录。在真实记录仍存在且 deadline 未延长时，从叶到根均有相应锚点。
- **延长/删除。** 它们去掉一个较小的约束，保留旧低摘要不破坏安全，只增加维护工作。

这个思路说明为什么 repair 无需同时锁住所有孩子，也说明为什么只证明当前已发布记录的弱不变量还不足以证明 fast path：必须证明“叶锁重新可获得时，叶 bound 中任何低值都已完成祖先覆盖”。需要把旧 repair 已读值但尚未写回、待传播但尚未发布、叶 bound 提高后的上行 repair 等状态一起纳入归纳。

这里给的是证明骨架，不是已经完成的参数化机器证明。有限模型检查只能证明选定参数与事件模型；生产 Rust 的 acquire/release、panic/poison、分配失败等行为需要与该模型逐项对应。先用 SeqCst 得到可审计实现，再有依据地削弱内存序，比假定历史 C++ 代码天然适用更可靠。

### 4.4 关键反例与禁止的推论

**反例 A：数值不变就不取锁，会丢失降低。** 初始 root bound=5，真实孩子均为 100（5 是合法旧低值）。repair 取得 root 锁、读得孩子 100 后暂停。writer 降低某叶到 10，看到 root 仍是 5，错误地跳过 root 锁并发布 deadline=10。repair 接着写 root=100。查询 cutoff=10 会错误剪枝。取得该锁的意义是排除旧 repair 的后写，而不只是互斥一个本次的数值修改。

**反例 B：即使锁过一个数值足够低的节点，也不能无证书地提前结束上行。** root=100；节点 P 下有两个叶。writer A 降到 5，把 P 降到 5，然后在到达 root 前暂停，仍持自己的叶锁。writer B 降到 10，取得 P 锁见 P=5，若提前停止并发布 10，root 仍为 100。A 尚未完成不能保护 B 的已发布值。C3 的 tentative/steady 状态正是在区分这类情况。本轮省略该状态时，应遍历完整路径。

**反例 C：仅“对现有记录保守”不能证明不传播 fast path。** 空叶 bound=0、root=INF 对空记录集合满足弱安全不等式。若直接插入 deadline=10，因为 10>=0 而不传播，root 就会误剪枝。正确初始化以及所有降值都完成路径的历史条件必不可少。

**反例 D：返回的过期数量 K 不能单独界定 sweep 成本。** N 个叶都曾有 deadline=1，之后都续期至很远的未来，保留 bound=1。在 cutoff=2 时 K=0，但合法 sweep 仍可访问所有叶。应把 stale 候选数、访问节点数和锁等待单独记录。

**反例 E：一次 DFS 不是全局事务快照。** 某子树已检查后，另一线程可以在其中发布新的较早 deadline。此操作与 sweep 并发，不能要求已走过的子树凭空被重扫。应精确定义 preexisting/unchanged 到期项的进度保证、下一轮维护和读路径逻辑过期语义。

## 5. 成本、扩展性与优化边界

以下是从本轮协议直接得出的工作量分析，不是硬件实测结果。

- 固定 B 时，一次真正降低需要 h 个祖先临界区，内部每次扫描 B 个孩子则是 O(Bh) 本线程计算/读取量；不是有竞争时的 O(h) 墙钟上界。
- 不带完成证书的全路径 lowering 每次都会到达根锁。若 lowering 到达率超过根锁的有效服务率，排队不可避免。续期本地 fast path 的性能不能代表缩短风暴性能。
- 持叶锁等待祖先锁会把全局竞争传回热点叶；必须测同一叶的读取/续期尾延迟，而不仅测 writer 吞吐。
- 每个可访问节点使用锁和原子元数据是 O(|L|) 空间。真实字节数取决于 Rust mutex 布局、缓存行填充和树扇出，应直接测量。
- 一次 sweep 最坏访问整树及所有叶记录。合理的输出敏感式必须包含实际访问数 V、陈旧候选 S、已检查记录数 R，以及同步等待；不能写成未经证明的 O(K log N)。
- 如果叶内有多条记录，重算叶 min 的代价取决于叶局部结构；树高 h 与总记录数 N 不是同一个参数。
- 增加扇出减少锁层数，同时增加每层扫描和缓存线访问。C2 已明确研究子摘要在父中的紧凑缓存，不能把这种局部性优化称原创。
- 只有逻辑删除与外部借用/Arc 持有期都结束，物理内存才可回收。deadline 索引没有自动证明零拷贝句柄、引用生命周期或持久化恢复的安全。

如果将来引入 tentative/steady、版本 CAS、helping 或 double refresh，需要与 C3/C4/P4 做逐项差异审查。可以做有来源的工程改进，但不能用方法命名掩盖已有来源。

## 6. 推荐的对照矩阵

| 对照 | 它排除的替代解释 | 必须对齐的语义 |
|---|---|---|
| 原 Baseline，同 Rust 1.100.0/Edition 2024 | 仓库现状的真实增益 | 相同操作、锁隔离、TTL 读可见性、持久化模式 |
| 固定叶全扫描/分片扫描 | 树收益是否仅来自少访问候选，维护本身是否更贵 | 相同截止时刻与可容许回收滞后 |
| 最小锁保护的精确 indexed heap | 简单 O(log N) 基线是否已足够 | 更新/取消/续期不得靠无限重复旧事件作弊 |
| 已知 lock-based Mindicator 或同规格的安全 Rust 实现 | 本轮协议是否优于直接已有树协议 | 参与者与叶映射、精确/保守查询区别需标注 |
| QC/linearizable Mindicator 与 f-array | 全路径互斥是否被既有同步协议支配 | 若放宽规格，所有对象都采用相同可观察规范 |
| P4 不可变 augmented tree | 如果要求快照，是否已有更强方法 | 分配、版本保留、回收成本全部计入 |
| 有界粒度 timing wheel | 时间索引是否优于直接定时器结构 | 粒度、截止比较、续期去重、桶突发与回收滞后一致 |
| Valkey、Kevy Embedded | 与相关实际系统的整体代价 | 外部网络/进程差异和 durability 必须单列，不能混淆为数据结构改进 |

正式实验至少分开：延长占优、缩短占优、均匀/热点、空扫/稀疏到期/同步到期、长短 TTL 混合、长持有 reader、线程暂停。测总 CPU 时间/操作、锁等待、原子 RMW 数、缓存失效/远端访存（硬件支持时）、峰值常驻内存、陈旧摘要数、p50/p99/p99.9 和实际回收延迟。所有被搬到 cleaner 的工作仍算总成本；硬件隔离、固定工具链及原始数据由主研究流程负责。

## 7. 延迟 indexed heap + lossless dirty bitmap

负责人另提供单 cleaner 私有 indexed heap、每 cell 一位 dirty、writer 只在 deadline 低于叶 lower bound 时置脏、cleaner 持对应叶锁读取与清位的方案。已完成以下一手来源核验。

### 7.1 直接的实际先例与论文

| 编号 | 来源与固定版本 | 已核实内容及差异 |
|---|---|---|
| C5 | Go runtime `src/runtime/time.go`，提交 `bb7a29991c7e6c78e35348973dad0b8f9f8d818f`，2024-03-28；文件 blob `0d4eaa39ff59499cf02a244a1226698503963833` | per-timer mutex；真实 `t.when` 与 heap 中 key 分离；`timerModified` 标记延迟更新；`minWhenModified` 保存保守较早时间。`adjust` 具体讨论清除摘要前后与并发修改的丢更新窗口。它采用每 P 的 heap 和扫描，非本轮每 cell bitmap |
| C6 | `async-rs/futures-timer`，提交 `b0e586791d7c88ec797a8a97a899804dbe57cf8d`，2022-04-17 | 私有 indexed heap；真实 `at` 由 Mutex 保护；`ArcList` inbox 以每节点 `enqueued` 去重；drain 读最新状态后替换该 timer 的 heap slot。采用 intrusive list/Arc 和 generation 防旧触发，不是固定 bitmap，也没有本轮全部 lower-bound 过滤条件 |
| C7 | Tokio `tokio/src/runtime/time/entry.rs`，提交 `47210a8e6eeb82b51aa778074fdc4d757b953b8c`，2024-07-23；blob `834077caa3d1f770a2bad391c3319eae6ba88e21` | 明确区分 cached deadline 和 true deadline；延长 deadline 可以只改状态，driver 后续访问时重排；`mark_pending` 用 CAS 排除续期与触发竞争。这已经覆盖“续期不立即改时间索引”的关键思想 |
| P10 | Danny Hendler, Itai Incze, Nir Shavit, Moran Tzafrir, *Flat Combining and the Synchronization-Parallelism Tradeoff*, SPAA 2010 | 已读作者原始论文 §§1–5。一个 combiner 批量执行发布请求，有 skiplist/pairing-heap priority queue。通常请求等到应用后才返回；本轮真实记录先完成、索引延后，不能直接继承其线性一致证明 |
| P11 | David Detlefs, Christine Flood, Steve Heller, Tony Printezis, *Garbage-First Garbage Collection*, ISMM 2004 | 已读原论文 §2.2。card 已脏时省略重复 enqueue；单 concurrent remembered-set thread 消化日志，清位后新写可重新入队；还讨论热点重复处理及维护者跟不上写入时的负担。用途/同步机制不等于本轮协议 |
| P12 | Ilya Sergey, Aleksandar Nanevski, Anindya Banerjee, *Specifying and Verifying Concurrent Algorithms with Histories and Subjectivity*, ESOP 2015 | 已读原文及作者项目页。论文包含 flat combiner 的 Coq 验证，借助历史与 ownership/helping 的组合规格。本次未下载并重编 Coq artifact，不能声称验证了本轮 Rust 协议 |

原始链接：

- C5: <https://github.com/golang/go/blob/bb7a29991c7e6c78e35348973dad0b8f9f8d818f/src/runtime/time.go>；提交与代码审查记录 <https://github.com/golang/go/commit/bb7a29991c7e6c78e35348973dad0b8f9f8d818f>
- C5 的批处理修复先例：2024-02-14，`0728e2b139b63cf203487bd5f76b64507392b780`，说明以整体 heapify 代替 O(N) 扫描后的多次 O(log N) 重插，避免 O(N log N)：<https://github.com/golang/go/commit/0728e2b139b63cf203487bd5f76b64507392b780>
- C6 `timer.rs`，blob `5b47ea542000e9ad89304bb193a58feebe7d3b05`：<https://github.com/async-rs/futures-timer/blob/b0e586791d7c88ec797a8a97a899804dbe57cf8d/src/native/timer.rs>
- C6 `arc_list.rs`，blob `c78735db71e0af2943f55e4a0f829b028b38d77c`：<https://github.com/async-rs/futures-timer/blob/b0e586791d7c88ec797a8a97a899804dbe57cf8d/src/native/arc_list.rs>
- C6 `delay.rs`，blob `69e8fcd7d278d0984239ab62d634ef56768598fc`：<https://github.com/async-rs/futures-timer/blob/b0e586791d7c88ec797a8a97a899804dbe57cf8d/src/native/delay.rs>
- C6 `heap.rs`，blob `dca0b19b8c4585a0b7e750e0293efab3ffc5fddc`：<https://github.com/async-rs/futures-timer/blob/b0e586791d7c88ec797a8a97a899804dbe57cf8d/src/native/heap.rs>
- C7: <https://github.com/tokio-rs/tokio/blob/47210a8e6eeb82b51aa778074fdc4d757b953b8c/tokio/src/runtime/time/entry.rs>
- P10: <https://www.cs.bgu.ac.il/~hendlerd/papers/flat-combining.pdf>；DOI <https://doi.org/10.1145/1810479.1810540>
- P11: <https://www.cs.williams.edu/~dbarowy/cs334s18/assets/p37-detlefs.pdf>；DOI <https://doi.org/10.1145/1029873.1029879>
- P12: <https://software.imdea.org/fcsl/papers/histories-extended.pdf>；形式化 artifact 入口 <https://software.imdea.org/fcsl/index.html>

C6 还核验了截至本次检索的提交 `e8d2e877147bcdbe5b64c0fbf5df1f2dce1c4253`（2026-05-20），其中 timer/inbox 两个核心文件的 blob 与 2022 固定版本完全相同。此处采用较早固定版本给出先例，避免把近期仓库更新时间误读为算法首次出现的时间。C7 的 `mark_pending`、`extend_expiration` 和 `reset` 正文已读取；导入 Loom 并不等于本次运行了 Loom，也不等于全参数形式化证明。

**原创性处置：** 单维护者 heap、按对象合并通知、去重 dirty 状态、真实时间与索引时间分离、延后续期，均已有可复核先例。目前未找到与本轮逐字段、逐锁顺序完全一致的文献，但这不足以支持原创声明。bitmap 对 intrusive list 的替换及取消异步运行时依赖，可以构成实现选择和成本比较，不能单独构成新的科学算法。本报告不建议引入上述运行时依赖，只用这些代码审查现有技术。

### 7.2 适用于本轮协议的离散覆盖不变量

以下为本次推导。固定 M 个 cell。对 cell i 定义真实最早 deadline `a_i`（空为 INF）、叶摘要 `b_i`、inbox bit `q_i`、私有 heap key `H_i`（无节点视作 INF）。只有一个 cleaner 能访问 heap；writer 不取得 heap 锁。所有 cell i 的实际记录、`b_i` 及对自身 `q_i` 的检查/清除，遵守同一个叶锁。不同 cell 的 bits 可能同处一个原子字。

首先应有 `b_i <= a_i`。在 cleaner 不持该 cell 的待安装快照时，核心覆盖关系是：

`q_i = 1  或  H_i <= b_i`。

不能要求这个二分关系在所有机器步骤成立：cleaner 已清位、解开叶锁、尚未安装 heap key 时，合法地存在一个中间窗口。必须把 cleaner 私有的待安装快照 `P_i` 计入 ghost 状态：

`q_i = 1  或  H_i <= b_i  或  P_i <= b_i`。

这里 `P_i` 只在唯一 cleaner 的局部控制流中存在；它必须在 cleaner 做下一次依赖该 heap 有序性的全局决定、处理下一轮 sweep、或释放 sweep 互斥锁前被安装。不要把这个 transient 证明对象错写成所有线程都可忽略的缺口。

### 7.3 为什么持叶锁的 old-bit skip 可以正确

在同一 cell 锁内，writer 降低 `b_i` 后检查 `q_i`：若为 0，用 `fetch_or(mask)` 置 1；若为 1，可以不重复 RMW，之后发布实际记录再释放叶锁。cleaner 只有在同一叶锁内才能对该 bit `fetch_and(!mask)` 清位。

因此只有两种有关的次序：

1. writer 的叶临界区先完成。若它省略置位，1 在它持锁期间不可能被 cleaner 清除；cleaner 随后取得锁，会读到 writer 完成后的真实状态，再清位并负责安装该状态。
2. cleaner 的叶临界区先完成。若后来 writer 产生更早 deadline，它会看见已清除的 bit 并重新置位。若只是 `d >= b_i`，旧 heap key 或 cleaner 私有快照继续提供保守覆盖。

这证明的是“仍需要刷新最新状态”的通知不丢，而不是保存每次历史修改事件。需要逐次 TTL 回调、不可覆盖日志或事务审计事件时，去重 inbox 并不能替代事件日志。

共享原子字必须使用按位 RMW：清理 i 时用普通 load/修改/store 整个字，可能抹掉另一个 writer 刚置的 j 位。同一 cell 的叶锁不会保护 j。反之，如果 writer 的“位已经是 1”检查搬到叶锁之外，cleaner 可在检查与记录发布之间清位并读取旧记录，导致丢通知。

上述论证依赖原子可见性与叶锁同步。简单顺序一致模型可以直接表达它；若优化成较弱内存序，必须证明叶锁与 bitmap 操作的 happens-before 关系，尤其是“看到旧 1 后省略 RMW”的路径。

### 7.4 sweep 的保证与反例

定义一次 sweep 进入时采样 cutoff=T；它先扫描 bitmap 的每个字一次，逐个处理捕获的脏 cell，再处理 heap 中 key<=T 的候选。每次真正删除前都在叶锁内检查实际 deadline。假设 sweep 完整运行，锁最终能取得，无预算提前退出。

可检验的目标是：在 sweep 开始前已经完成发布、deadline<=T、并在本轮处理前未被合法删除/替换/续期的记录，必经本轮检查。因为它要么由进入扫描前的 dirty bit 覆盖，要么已有 <=T 的 heap key；若被此前某个 cleaner 快照覆盖，该 cleaner 与本轮受同一 sweep mutex 排序。

相反，扫描已越过 cell 后才发生的提前到期，可以只为下一轮置脏。这不违反上述目标，也不是全局快照。如果尝试“直到 bitmap 全空才返回”，在持续 writer 下可能永远不能结束；有限 pass 与更强进度语义不能混为一谈。

独立的**错误 wakeup 反例**：heap key=100，实际记录改为 5 且 dirty=1；如果对外 `next_wake()` 只返回 heap 根 100，消费者可能睡过 5。显式周期 sweep 的语义不需要根值即时精确，但未来增加休眠/唤醒接口时必须把 dirty 状态纳入协议。C5 正是为此维护额外保守最早时间并认真处理清空顺序；本轮不能直接把私有 heap 根当作完整状态的精确最早时间。

另一个错误是只清位但还没有安装 `P_i` 就允许另一个 cleaner 检查 heap。此时 `q_i=0`、heap 过大且真实 deadline 已更早，可以漏掉到期记录。单 cleaner 约束及本地快照安装顺序是正确性条件，不是可随意放松的性能细节。

### 7.5 复杂度与更强对照

令 W 为一个 bitmap 原子字的位数，D 为本轮捕获的 dirty cell 数，Q 为 heap 阶段实际检查的候选数，R 为叶内检查真实记录的工作量。对逐项更新的 indexed heap，忽略锁等待的自然上界为：

`O(ceil(M/W) + (D+Q) log M + R)`。

bitmap 本身是 O(M/W) 字，heap、位置表和 cell 元数据是 O(M)。每个 cell 同时最多一个待处理标志，避免与续期次数成正比的重复事件分配；**这不消除 cleaner 的 CPU 工作，也不保证有限回收滞后。** O(1) 的 writer 通知只是将索引维护从 writer 转移到 cleaner。

在 D 接近 M 时，C5 已有整体 O(M) heapify 的先例；不能只用每脏项 O(log M) 的较弱对照来证明优势。在 D 很小时，C6 的去重 intrusive inbox 避免每轮扫描整个 bitmap，但多了队列指针/RMW/Arc 等代价。两者都是相关对照，bitmap 是否更好只能由容量、实际 dirty 数、缓存布局和扫描频率决定。

同字不同叶更新仍会争用一条缓存线。持续缩短风暴下，单 cleaner 服务率、热点叶锁争用以及 sweep 批次耗时决定回收延迟。需报告 writer CPU + cleaner CPU 的总和、D/M、位设置和去重次数、heap 修复次数、维护积压和真实回收延迟。无硬件隔离的结果只能是探索数据，不能是正式结论。

必要的等价对照是：立即 indexed heap、去重 list inbox + indexed heap、bitmap inbox + 每项 repair、bitmap/full scan + 批量 heapify、已知 lazy-extension timer 语义，以及前述保守树。所有方案对“修改已完成但维护未完成”的允许语义必须一致。

## 8. 本检查点未完成事项

1. 对第二候选的具体实现检验上述三分覆盖不变量和清位/安装顺序，并保存有限模型的边界与反例。
2. 若正式采用 Mindicator/f-array，取得 P2/P3 原文复核全部所用结论；当前只把已读 P1/C1–C4 当直接技术依据。
3. 对本轮具体 Rust 状态机完成归纳证明或可复核的模型对应；本报告的反例和骨架不替代该工作。
4. 对所有优化保留失败 schedule，尤其是跳过锁、提前停止上行和不正确初始化。
5. 无原创性结论、无新性能结论、无主分支合并建议；继续以可证伪研究对象推进。

## 9. 后续检查点的状态与新增先例

上节是本文初次冻结时的工作清单；具体原型、覆盖归纳、反例与审查后来已
完成，见 `THEORY.md`、`models/REPAIR_REVIEW.md`、`ADAPTIVE_REVIEW.md`
及 `REPORT.md`。本文简式不变量的量词限定于相关叶操作完成发布的边界；
不能把持叶锁 writer 的中间赋值当成已经发布的记录状态。pending 捕获键
仍是清位到 heap 安装窗口的必要证明见证。

新增的直接先例审查保存于：

- `sources/DYNAMIC_DIRECTORY_PRIOR_ART.md`：分段容量、split ordering、
  forwarding、Ctrie 一致快照、GC 有限阶段、hazard/epoch/RCU 与身份复用。
  逻辑清单的有限性没有免除捕获、保护、解析与回收成本。
- `sources/TRANSACTION_CERTIFICATES.md`：原始 SSN、ESSN 及事务读者下界。
  精确传递证书是已有方法；静态图枚举与独立重算保留在相应 `models/`
  和 `results/` 文件，不构成并发事务实现或原创性认证。

这些新来源加强了对照，而非替本轮补造原创性。新增失败简化与限定正对照
见 `CANDIDATES.md` 的后续问题部分。
