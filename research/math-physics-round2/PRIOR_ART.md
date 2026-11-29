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

## 7. 延迟 indexed heap + lossless dirty bitmap：待补充的审查检查点

负责人另提供单 cleaner 私有 indexed heap、每 cell 一位 dirty、writer 只在 deadline 低于叶 lower bound 时置脏、cleaner 持对应叶锁读取与清位的方案。该方案尚在独立现有技术检索中。

当前分类：它可能是 card-table/remembered-set 风格去重通知、单维护者优先队列及批量合并的应用。数学物理的“完整 inventory”可以激发检查性质，但在找到并排除相关先例前不能据此宣称原创。后续须核验 dirty 清除到 heap 更新的窗口、同字不同 bit 的并发 RMW、单 cleaner 的进度与负载条件，并把其成本与立即更新 heap 的对照相加比较。

## 8. 本检查点未完成事项

1. 读取第二候选最接近的原始论文/实现，并补充本文件，而不是仅列技术名。
2. 若正式采用 Mindicator/f-array，取得 P2/P3 原文复核全部所用结论；当前只把已读 P1/C1–C4 当直接技术依据。
3. 对本轮具体 Rust 状态机完成归纳证明或可复核的模型对应；本报告的反例和骨架不替代该工作。
4. 对所有优化保留失败 schedule，尤其是跳过锁、提前停止上行和不正确初始化。
5. 无原创性结论、无新性能结论、无主分支合并建议；继续以可证伪研究对象推进。
