# 下一问：预算调用边界的到期义务能否被新工作无限越过？

日期：2026-11-29。性质：本轮内部独立理论与先例审查；没有读取其他同期研究员的候选成果，没有修改 Rust 实现，没有执行 Git 提交。

**当前可执行结果是一个否定命题：有限库存、精确最早 deadline 索引和持续 cleaner 服务，三者合在一起仍不保证某条稳定到期记录最终被处理。** 两槽位模型已经找到无限执行的有限循环证据。下文给出两个通过的限定正对照，以及一个可以继续核验的 private-heap 有限 phase 命题。这里没有建立新算法的原创性。

## 1. 唯一立即核验的问题

把一次无限制 sweep 拆成多次有限预算调用后，是否仍能保证：某条已发布、已到期、以后不被 writer 更改或删除的记录，在有限个成功 cleaner 动作内被处理？

定义“稳定到期目标”为槽位 A 中的同一个当前记录：从研究起点起一直存在、deadline 始终为 1，只有 cleaner 可以删除它。该问题不要求多记录快照，也不要求处理开始后新产生的所有到期记录都在本轮完成。

最小模型采用两个固定槽位 A、B，固定 `cutoff=2`。writer 仅修改 B，cleaner 每次预算调用只做一个理想原子对象动作。索引始终精确，没有陈旧 heap entry、丢失通知、锁等待或弱内存问题。这个理想化加强了索引能力，因而反例不能归咎于实现中的旧项或竞态。

## 2. 两状态循环：精确最早选择仍能饥饿

初态是 `A: deadline 1`、`B: deadline 0`。每次 cleaner 调用删除当前最早到期记录；writer 可以在两次调用之间重新发布 `B: deadline 0`。

| 状态 | 执行动作 | 后继状态 |
| --- | --- | --- |
| S0 = `{A:1, B:0}` | cleaner 删除精确最小的 B | S1 = `{A:1}` |
| S1 = `{A:1}` | writer 发布新的 B，deadline 仍为 0 | S0 = `{A:1, B:0}` |

无限重复这两步，A 永远不被修改，也永远不被 cleaner 删除。库存始终不超过 2；两位参与者都执行无限多次；每次选取的最小值都正确。writer 的 `now` 可以一直为 2，或随实际时间单调增加，同时发布一个已经过去的绝对 deadline。反例不需要时钟倒退。

完整小图还包括 S0 上 writer 替换 B 的自循环，以及 S1 上 cleaner 删除 A 后进入的目标状态。调度选择在每次 S1 先执行 writer，便得到上述循环。`models/fairness_lasso.py` 输出归约模型的完整节点和边，而不只输出这个选中的轨迹。A 被删除后，成功状态按吸收状态停止展开；因为 writer 永远不修改 A，这项归约保留所检验的目标性质。它不表示真实系统随后关于 B 的 writer 活动也停止，更不声称列出了这些后续活动的全部状态。

这是 process service 层面的反例：writer 与 cleaner 都持续获服务。删除 A 的具体转移虽然反复短暂可用，却没有持续可用，因此普通弱公平调度并不排除该循环。若额外假设“每个反复可用的对象删除转移最终必须被选择”，就已经加入了更强的逐对象公平规则；不能把它当成操作系统自动提供的性质。

### 适用范围

此反例针对**在预算调用之间允许 writer 向选取索引安装新的到期项，并在每次调用重新选择 exact earliest 的策略**。

- 当前 cleaner 私有 heap 的 writer 仅改变记录及 dirty 通知，不能直接修改已安装 heap；它不满足反例的索引更新前提，不能据此断言其饥饿。
- 一整次 eager sweep 若持有 maintenance 锁而阻止 writer 在其中安装 heap 项，也不允许该循环交错。
- 基线 API 接受过去的绝对 deadline，使这类 admission 条件具有实际意义，参见固定提交的 [`src/store.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs) 中 `insert_until` / `mutate` 的写入路径；这不证明基线自身采用了会饥饿的调度。本子任务只证明模型中的命题，没有报告基线饥饿缺陷。
- 如果 API 禁止新发布已经到期的义务、或者把它们直接在 writer 路径处理，反例前提改变。后者把工作转移给 writer，需要另算成本和析构语义。

## 3. 已执行的有限模型与正对照

运行：

```sh
python3 /workspace/scratch/d692b3b2d8c8/nazo-state/research/math-physics-round2/models/fairness_lasso.py
```

输出：`results/fairness-model.json`。脚本使用 Python 标准库，完全枚举可达状态；在“目标 A 仍存在”的子图中搜索包含 cleaner 边的返回路径。负对照还要求循环同时包含 writer 边。这是寻找可重复的 lasso，不是把一段长但有限的等待误认为永久饥饿。

| 模型 | 状态数 | 转移数 | 结果 |
| --- | ---: | ---: | --- |
| 每次预算调用重新取 exact min，允许新增 due B | 3 | 4 | 找到 2 动作循环；两参与者都得到无限服务，A 不完成 |
| exact min，但新 B 的 deadline 必须为 3，大于固定 cutoff 2 | 5 | 6 | 无包含 cleaner 进展的坏循环；A 最迟在第 2 个 cleaner 动作完成 |
| 保留跨调用的两槽位轮转 cursor，仍允许新增 due B | 5 | 6 | 无包含 cleaner 进展的坏循环；A 最迟在第 2 个 cleaner 动作完成 |

最终运行返回 0。全部图合计 13 个状态、16 条转移，原始数据保存全部小图、被选中的最短循环和二步界检查结果。模型没有 CPU 时间测量，也没有 Rust 内存模型验证。

### 正对照的通用证明

**固定 cutoff，禁止新增 due 义务。** 令 `Φ` 为当前 deadline 不大于 cutoff 的记录数。writer 不得使 `Φ` 增加；在 `Φ>0` 时，每个成功 exact-min cleaner 动作令其减少 1。因此最迟在初始 `Φ` 个成功动作后处理完全部初始稳定到期目标。必须把 cutoff 固定：提高 cutoff 可能让原来的未来记录进入 due 集合，从而重新增加库存。

**固定槽位轮转。** cursor 在每个成功 cleaner 访问后前进一格，并跨预算调用保留。writer 不能改变 cursor，也不能改变稳定目标 A。距离下一次访问 A 的槽位数是严格下降的有限排名；最多 N 次成功访问后处理 A。这里 N=2。这是普通轮转扫描，不是新颖算法，也不提供稀疏情况下优于整库扫描的工作界。

有限图验证只覆盖列出的两个槽位与 deadline 类别；上面的排名函数另行说明一般固定 N 情况。它们的证明前提没有包含动态扩缩容。

## 4. 对 private-heap 有限 phase 提议的判断

**值得作为有限预算的已知方法对照继续核验；不值得仅为了增加一个“原创原型”而实现。** 增量 cursor、固定批次库存、后续工作留到下一轮和逐步消费排名函数，都有明确 GC / 调度先例。它的价值是建立可审查的进展基线，并检查此前的吞吐诊断是否遗漏无界维护调用。

给出一个最小、可被反例推翻的命题 P，供主研究决定是否继续建模。此处没有声称已经机器验证 P。

### 命题 P 的离散对象

固定 N 个槽位、W 个 dirty bitmap word、一个由单 cleaner 独占修改的索引 heap。每槽位最多一个 installed heap entry。每轮保存以下状态，跨预算调用不重置：

1. 固定 cutoff `c`。
2. 向前移动、每轮只访问一次每个 word 的 bitmap cursor。
3. 当前 word 的一个残余 snapshot；每个已取出的 bit 最多消费一次。随后 writer 再置位留在真实 bitmap 中，不能重新并入当前残余 snapshot。
4. bitmap 阶段结束后的 due-root 阶段。

writer 只改变 authoritative record 和 dirty bit，不改 installed heap，不回退 cursor。模型首先把一次叶处理视为持叶锁完成的理想原子动作；后续实现审查必须还原锁、dirty 捕获和发布之间的交错，证明通知不会消失。

**一次 dirty 叶动作必须完成规范化：** 在固定 c 下核实记录；若已经到期就删除记录及其 installed entry；若仍存活，则只安装 `deadline>c` 的 entry；无记录或永不过期时不保留 due entry。不能先装入一个已到期 deadline 再把真正删除留给 due-root 阶段。

**一次 due-root 叶动作也必须完成规范化：** 取一个 installed deadline 不大于 c 的槽位，核实后删除真实到期记录，或把续期后的 `deadline>c` 安装回 heap。不能因该槽位又被标 dirty 而在同一动作内部无限重试。

### 待核验的计数界及推导

设 D 是本轮 dirty 叶动作数，R 是 due-root 叶动作数。在这些条件下：

\[
D+R\le N.
\]

理由是 dirty cursor 不回退，每槽位最多参与一次 D。一个参与 D 的槽位，处理后 installed entry 要么不存在、要么 deadline 大于固定 c；后续 writer 又不能改变 installed heap，所以它不能再次参与 R。没有参与 D 的槽位最多参与一次 R，因为 R 同样消耗其 installed due 项，且不生成新 due 项。

因此每轮至多 W 次 word 捕获、N 次叶动作、一次确认 due-root 为空或大于 c 的终止检查，即抽象动作数至多 `K=W+N+1`。每次调用最多 B 个这种动作，若非终止调用确实完成 B 个动作，轮完成调用数至多 `ceil(K/B)`。叶动作中的索引调整另计 `O(log(N+1))`，故每调用的纯结构工作为 `O(B log(N+1))`。锁等待、原子重试、内存分配和用户析构不自动包含在这个界内。

这只是阶段库存界。要进一步得到稳定到期目标的完成界，还需证明“目标已在 installed due 项中，或有不会丢失的 dirty 义务”。在目标稳定后，若下一个完整 phase 的 cutoff 已覆盖它，该 phase 应完成它；当前残余 phase 加下一完整 phase 的抽象工作至多 2K。这个“两轮”结论具有 GC 的典型结构，不是原创性证据。

### P 的最小失败变体

| 删除的条件 | 最小失败方式 |
| --- | --- |
| dirty 叶动作不直接处理已到期记录 | N=1：dirty 动作把 deadline 0 装入 heap，随后 due-root 再处理一次；D=1、R=1，推翻 D+R≤N |
| cutoff 在同轮的调用之间增大 | N=1：D 在 c=2 时安装 deadline 3，后续把同轮 c 改成 4，则 R 又访问它；同样得到 2>N |
| writer 可直接向 installed heap 安装新 due entry | 可形成第 2 节的循环，R 无有限库存界 |
| 每次预算调用重置 word cursor 或重读当前残余 word | 持续 writer 可以不断重新置位已处理的低序 bit，使后方冷槽位被无限越过 |
| heap 允许每槽位任意多个旧 entry | 即使 N=1，待消费的 installed entry 数也不受 N 控制 |

这组条件足够窄，下一次若决定继续，应该先枚举 P 的 dirty 捕获、叶核实、writer 置位和跨调用恢复，验证 D+R 界；不应先增加新的 Rust 容器。

## 5. 数学方法的确切来源及迁移边界

本轮已审计的 Hou–Wang–Yang 原文第 3.2 节把线性化算子分成强制性部分与可作有限秩逼近的扰动，分别计入逼近尾项、逆构造残差和非线性项。Theorem 3 要求式 (3.16) 的剩余强制性严格为正，还要求式 (3.17) 的判别量非负，才能使映射保持在已验证的球内。[原文 v3，2026-11-20](https://arxiv.org/html/2509.25116v3#S3.SS2.SSS3)

可迁移的是**逐项保留预算、拒绝未计入的交叉增量、给出保持区域的严格条件**。本文的离散对应是：先分清 installed 库存、dirty 库存与未来新增义务；明确哪些动作可以增加哪一个集合；再证明每一轮的排名不能被 writer 恢复。这里不存在把强制性常数直接转换成 cleaner 速度、把小残差当作少量漏过期的合法步骤。到期安全需要精确条件，不能容忍小概率或小范数的错误删除。

本轮流体来源的形式化重建与学术验证边界仍见来源审计；本文不依赖任何流体端点定理成立。上述有限集合证明已经有更直接的计算机科学先例，不能因为从 PDE 证明重新想到它，就取得算法原创性。

## 6. 必须承认的直接先例

以下均是原始文献或原作者机构保存的原文。本次核验关注与当前命题有关的假设和结论，不是完整再证明。

| 先例 | 已覆盖的核心方法 | 对本问题的限制 |
| --- | --- | --- |
| Dijkstra、Lamport、Martin、Scholten、Steffens，1978，[On-the-fly garbage collection](https://www.cs.utexas.edu/~EWD/transcriptions/EWD06xx/EWD630.html)；[正式 DOI](https://doi.org/10.1145/359642.359655) | 原文用 `k + M × 非黑节点数`：mutator 不增加，collector 每轮至少减少 1；并给出特定已有垃圾最迟下一 major cycle 被收集的保证。 | 固定节点及受约束的图变更、颜色单调性是前提。TTL 可续期／重建，不能只因槽位有限就移植终止结论；需要稳定对象或有限 phase。 |
| Baker，1978，[List Processing in Real Time on a Serial Computer](https://www.plover.com/misc/hbaker-archive/RealTimeGC.html) | 每次分配跟进固定 tracing 工作，利用两空间和转发关系确保原库存单调消耗；固定前台维护额度与空间余量有明确关系。 | 串行基本操作成本假设不能替代多核锁等待；无分配时也要另给 cleaner 服务条件。allocation tax 和增量 cursor 均非新思路。 |
| Shreedhar–Varghese，1994 技术报告／1995–1996 论文，[Efficient Fair Queueing using Deficit Round Robin](https://repository.library.washu.edu/cse_research/339/) | 保留每个活跃对象的服务状态和 deficit，防止仅按总体吞吐掩盖逐对象不公平。 | 公平带宽不等于任意对象有常数延迟；处理单元成本也必须可控。本文轮转正对照更简单，不能声称超越 DRR。 |
| Auerbach 等，2008，[Tax-and-Spend](https://www.cecs.uci.edu/~papers/esweek08/emsoft/p245.pdf) | 区分 work-based、time-based、slack-based GC 调度，以 MMU 约束每个时间窗口中的 mutator 可用份额。 | 更新数的摊销工作界不是稳定过期对象的时间界；维护服务、最大处理单元和空间余量应分别计账。 |
| Le Boudec–Thiran，[Network Calculus，原著与可复核源码](https://leboudec.github.io/netcal/)，[PDF](https://leboudec.github.io/netcal/latex/netCalBook.pdf) | Theorems 1.4.1–1.4.2 从到达包络与服务曲线给出积压和虚拟延迟界。 | 虚拟累计工作延迟变成某个 record 的延迟，需要 FIFO 或其他逐对象服务性质；本反例显示库存上界本身不够。 |
| Varghese–Lauck，1987，[Hashed and Hierarchical Timing Wheels](https://www.cs.columbia.edu/~nahum/w6998/papers/sosp87-timing-wheels.pdf) | 时间分层、周期维护和在特定范围内的常数启动／停止成本，已直接研究 timer 的前台与后台代价交换。 | 桶访问的成本不能隐去同桶大量到期项和 expiry action；本文没有提出新时间索引。 |
| Brodal，2022，[Priority Queues with Decreasing Keys](https://drops.dagstuhl.de/storage/00lipics/lipics-vol226-fun2022/LIPIcs.FUN.2022.8/LIPIcs.FUN.2022.8.pdf)，2024 [期刊版](https://doi.org/10.1016/j.tcs.2024.114563) | 已研究不通知队列的单调 key 变化，并精确区分原始 key 与当前 key 的比较保证。 | 其 ExtractMin 保证相对 original keys，不能误记成所有任意变化当前 key 的精确最小值，也不自动给本文的逐记录公平性。 |
| Ellen、Lev、Luchangco、Moir，2007，[SNZI](https://courses.csail.mit.edu/6.852/08/papers/p13-ellen.pdf) | 层次过滤、局部状态到全局非零查询、reset epoch，以及减少反复修改查询热点，均已有直接先例。 | 带层次和 epoch 的有限义务登记不能仅因换成 TTL 就宣称新颖；最坏共享访问人数也不能直接当成实测缓存争用。 |

因此，有限库存、有限秩异常表、单调排名、两轮回收、按工作征税、轮转公平、层次 dirty 标记等，都不是当前研究可以独占命名的原创成果。

## 7. 调度、负载与真实时间的必要假设

本文先计成功 cleaner 对象动作。调度器不运行 cleaner 时，任何算法都不能保证实际时间内完成；一个 writer 永远持有目标叶锁时，同样不存在不依赖锁进展的完成界。泛型 `Drop` 若可无限执行，也不能被无成本地塞进一个“常数叶动作”。

把动作界换成时间界，需要独立提供 cleaner 的最低服务、临界区／重试的上界、有效调用频率，以及析构是否计入当前预算。仅保证进程总体公平，不保证某把锁的等待界；仅说“每 call 最多 B”也不保证 caller 会重复调用或每次实际提供 B 个有效动作。

若不采用有限 phase，而允许持续新义务进入当前工作集合，则应明确到达工作包络和服务曲线；平均 writer 吞吐低于 cleaner 吞吐仍不足以描述无界突发或某个旧对象被持续越过。coalescing 后的“到达”应计新的处理义务，而非原始写请求数；清除旧通知也不能误算成完成稳定过期目标。

## 8. 原创建立前的缺口与当前决定

本步完成了明确反例及两个标准正对照，淘汰了“索引精确且总库存有限便自然公平”的推断。它没有证明一个新的生命周期算法。

private-heap 固定 phase 若只得到 `W+N+1` 的已知增量扫描界，应作为控制协议保留，不提升为原创候选。要再进入原创实现阶段，需要提出一个已知 timer、GC、调度或并发索引不能直接给出的严格改进，例如在相同 admission、对象公平性和内存序前提下，得到更强的稀疏工作界或更低的必需协调成本，并排除把成本转移到前台、下一轮或额外内存的情况。此处尚未填补这一缺口，也未把文献未覆盖等同于文献证明不存在。

下一项具体动作限定为：若主研究需要有限预算对照，先对第 4 节命题 P 的通知捕获与跨调用恢复做小规模机器检查，并针对表中的失败条件建立负对照；没有必要先创造另一套 Rust 存储架构。

## 9. 同日后续执行更新

上文保留了命题 P 进入建模前的冻结状态。随后已完成
`models/phase_inventory.py` 与 `results/phase-inventory.json`：三个正场景
完整穷尽 18,765 状态、85,916 转移；四个负对照均得到预期界违例，另核验
两个可重复的操作循环。模型包含 N=1/2、同 word 与抽象跨 word 情形，并
分开叶修复/清位与 heap 安装以检查 pending 见证。根代理独立复跑字节一致。

`models/PHASE_REVIEW.md` 是模型作者的说明，不冒称独立评审；另有
`models/PHASE_INDEPENDENT_REVIEW.md` 保存根代理的独立检查。抽象动作界
`W+N+1` 与拆分后的微步骤界 `W+2N+1` 分别计数。参数化论证与有限枚举
仍是不同证据，也没有新增 Rust 容器或原创性声明。接下来的动态目录/
迁移身份问题及准入条件已写入 `REPORT.md` 和 `RESUME.md`。
