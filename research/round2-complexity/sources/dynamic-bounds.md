# 动态状态存储：已有复杂度边界与 2026 年文献核查

核查截止：**2026-11-29（UTC）**。本文件由第二轮研究的文献子任务形成，仅核查公开的既有结果及其适用条件，**没有提出本轮候选算法，也没有读取本项目其他同期研究员的候选成果**。本文不是对全部论文的独立形式化验证；所完成的是原论文定理、模型和关键证明段落核对，发表状态交叉核对，以及已有形式化源码检查。未运行本文提及的实验或证明助理。

## 1. 直接影响研究方向的结论

1. **固定字长、允许适量空间与随机性的无序动态字典，查找、插入、删除早已能够达到常数阶。** 不能用排序、predecessor 或 rank 的下界证明普通 `get/put/delete` 必须超常数。真正仍有研究价值的是空间冗余、单次最坏时间、成功/失败查询、探测常数、搬移、随机性、并发协调以及表示成本的联合权衡。[D0](#d0-经典动态完美散列)
2. **2025 年广泛传播的“散列表突破”不是任意动态字典的普适 O(1) 新定理。** Elastic hashing 的常数界是平均成功查询的期望探测位置；插入实际工作量、失败查询以及无限期插入删除历史必须分别处理。[D1](#d1-不搬移的开放寻址elastic--funnel-hashing)
3. **2026 年确有直接相关的新数学构造。** 已核查差分压缩动态字典、熵压缩动态数组、可扩缩 retrieval、rank/select 压缩表示、非最小 k-perfect hashing，以及二次探测的新的概率/数论分析；它们解决的空间、语义和概率问题各不相同。[D3–D11](#3-20252026-年直接相关结果)
4. **“编码很短”不推出“更新和读取都局部”。** 动态线性表示必须同时计算编码矩阵的列支撑与解码矩阵的行支撑；index coding 的免费接收端 side information 不能悄悄变成存储系统中的免费内存读取。[L1–L4](#5-线性表示index-coding-与动态局部性)
5. **并发与生命周期下界都有模型前提。** RAW/AWAR 的存在性结论不是每次查询必须 CAS；ERA 不排除针对特定结构的安全回收；2026 年 CRQW 并发延迟结果有随机调度条件，不是任意对抗调度下的墙钟上界。[C1–C3](#6-并发原语回收与时间语义)
6. **TTL 的逻辑不可见、索引摘除、内存回收、逐项通知是不同操作。** 若必须执行 k 个可观察的独立析构或通知，不能把总工作量称为 O(1)；若语义只要求一次共享标记使一组对象逻辑失效，这个输出下界不适用。[T1](#t1-ttl-与-timing-wheel)

## 2. 建模口径

令 n 为当前键数，U 为键宇宙大小，V 为值宇宙大小，w 为 cell/机器字位宽，P 为并发进程数。下文所有对数默认以 2 为底，迭代对数写为 `log^(k) n`。`w.h.p.` 指原文指定参数的逆多项式失败概率，**不自动等于无限操作历史上的确定性保证**。

| 问题或模型 | 实际计费与语义 | 禁止混用的结论 |
|---|---|---|
| 比较模型 | 算法仅通过键比较获知顺序 | 比较排序的 Ω(n log n) 不能直接限制 word-RAM 散列 |
| word-RAM | w 位字的规定算术、位运算和随机访问 | 原论文若把乘法、查表或分配计为 O(1)，移植时必须实现并计费 |
| cell-probe | 计读写 w 位 cell 次数，内部计算通常免费 | probe 上界不等于指令数、CPU cycles 或 cache miss 上界 |
| 无序 exact dictionary | 包含负查询；不存在时必须正确报告 | 不能替换成只对已存在键正确的 retrieval |
| retrieval | 只保证成员键取值正确；非成员答案任意 | 极少键空间开销不证明 exact membership 免费 |
| predecessor / rank / select | 需要顺序或全局计数信息 | 其超常数下界不自动约束点查询 |
| static perfect hashing | 已知、固定键集，允许预处理 | 构建代价及任意增删未由静态查询界覆盖 |
| dynamic array | 固定索引 i 上改值与读取 | 不一定支持插入一个位置并移动后继索引 |
| VM / 可变长 word-RAM | 论文定义的逻辑可扩缩内存与模拟层 | 不等价于操作系统页表、Rust `Vec` 或通用分配器免费工作 |
| 并发对象 | 还需指定 linearizability、进度、调度与原语 | 顺序 RAM 定理不提供 Rust 内存模型健全性证明 |
| durable store | 必须定义失败模型、持久化顺序、恢复后可见性 | 下列易失内存定理均不自动提供持久化等价性 |

### 2.1 可直接使用的初等检查，不作为原创定理

**信息量。** 任意 n 元素子集及其 n 个独立 V 元值，至少有 `binom(U,n) V^n` 个状态。因此无损表示的最坏空间至少为 `log binom(U,n)+n log V` 位。这是计数推导，不限制利用聚簇或频率的实例敏感压缩；时间戳、旧版本、读者登记和恢复日志如果属于语义，需要另计。[D4](#d4-动态熵压缩数组focs-2026) 也明确采用这一字典空间基准。

**输入字节。** 若必须精确识别任意此前未读取、没有可信摘要或驻留身份的 L 字节原始查询键，那么在与某成员完全相等的最坏输入上，跳过任一输入部分都可能漏掉该处的差异；字宽 w 下相应有 Ω(ceil(8L/w)) 输入读取量。这个断言的前提不能删除：预先计算的 hash、interned handle、指针身份或允许误报会改变问题，已经发生的输入扫描不能重复收费。返回借用视图也不应被错误收费为复制整个值。

**常数阶的含义。** 在单个操作必须读取或修改尚未存在于本地状态中的信息时，至少一次相关访问是自然基准；已缓存答案、空表、批量摊销和读写组合需要单独建模。不能把这一基本观察夸大为“任何操作无条件至少一个远端 cache miss”。

## 3. 2025–2026 年直接相关结果

### D0. 经典动态完美散列

Dietzfelbinger、Karlin、Mehlhorn、Meyer auf der Heide、Rohnert、Tarjan，*Dynamic Perfect Hashing: Upper and Lower Bounds*，FOCS 1988 / SIAM Journal on Computing 23(4), 1994, 738–761。

- 原始出版物：[DOI 10.1137/S0097539791194094](https://epubs.siam.org/doi/10.1137/S0097539791194094)；[Princeton 技术报告 TR-310-91 目录](https://www.cs.princeton.edu/research/techreps/15)。本次查阅出版物摘要与机构记录，机构全文下载返回 403，未声称重放全文证明。
- 对动态集合，随机化构造使用线性空间，查询最坏 O(1)，插入删除期望摊还 O(1)。它已经足以排除“无序字典一般必须 Ω(log n)”这一说法。
- 同文的确定性 Ω(log n) 下界针对特定散列型线性空间模型，不能推广到全部 deterministic word-RAM 数据结构。

### D1. 不搬移的开放寻址：Elastic / Funnel Hashing

Farach-Colton、Krapivin、Kuszmaul，*Optimal Bounds for Open Addressing Without Reordering*，**FOCS 2024**；arXiv v2 为 2025-02-28。

原文：[arXiv:2501.02305v2](https://arxiv.org/html/2501.02305v2)；[FOCS 官方 PDF](https://ieee-focs.org/FOCS-2024-Papers/pdfs/FOCS2024-1oojWxXs5YAKfs3z3lBRMF/167400a594/167400a594.pdf)。证据：Theorems 1–2、§1 对成功/失败查询和删除的说明。

| 条件 | 原文保证 | 限制 |
|---|---|---|
| 插入 `n−floor(δn)` 个不同键到 n 个槽，不搬移旧键；Elastic 非贪心；δ>O(1/n)，δ⁻¹ 为 2 的幂 | 平均成功查询期望 O(1) probe；最坏键期望 probe 与插入工作量 O(log δ⁻¹) | 放置位置的 probe index 与插入搜索工作量不同 |
| Funnel 贪心，δ>O(1/n^{o(1)}) | 最坏期望 O(log² δ⁻¹)，高概率最大 O(log² δ⁻¹+loglog n)，平均期望 O(log δ⁻¹) | 相应最优性针对受限开放寻址模型 |

构造中的分层容量、非贪心放置与探测序列是已有方法。论文明确没有完成无限增删历史的分析；O(1) 成功查询不能当作负查询或动态 churn 的保证。没有找到对应 Lean 证明。

### D2. Non-Oblivious / Partner Hashing

Bender、Kuszmaul、Zhou，*Optimal Non-Oblivious Open Addressing*，STOC 2025；[arXiv:2503.13628v1](https://arxiv.org/html/2503.13628v1)，2025-03-17。证据：§1、§3、Theorem 4.1、§5。

论文利用键的相对排列和 partner 交换编码元数据，支持 n 个键装入 n 个槽，附加信息仅为常数个常数独立散列函数；操作常数时间高概率保证，且讨论动态扩缩。固定大小部分查询最坏 O(1)，更新为高概率界。它通过**非 oblivious** 探测绕开相应 oblivious 下界，并非反驳下界。

这种“排列自身携带信息”的思路已有文献归属。原模型允许移动键，不能由其推出稳定引用、无搬移值、原子多槽交换或通用分配器扩容的同等代价。未在原论文中核实到 Rust 实现、对拟议算法的硬件实验或 Lean 形式化。

### D3. 差分压缩动态字典，2026

Blelloch、Hu、Kuszmaul、Liang、Zhou，*Optimal Time-Space Tradeoff for Dynamic Difference-Encoded Dictionaries*，[arXiv:2608.06077v1](https://arxiv.org/html/2608.06077v1)，2026-08-06。作者[出版列表](https://isonan-cn.github.io/papers/)标注 SODA 2027；截至核查日这里只记录作者列示，不称 2027 会议已经举行。

令 `g=gap(S)=Σ(i=2..n)(ceil(log(x_i−x_(i−1)+1))+1)`。Theorem 1.1：w=Θ(log U)，`Ω(loglog U/log U)≤ε<1/4`，成员查询、插入、删除的期望摊还时间为 `O(log ε⁻¹/loglog ε⁻¹)`，空间为

`g + O(εg) + O(n log(g/n)) + O(U^δ)` 位，δ>0 为可选小常数。

Theorem 9.1 的 static cell-probe 下界还要求 **U≥n³**、最坏空间 `(1+O(ε))g`，结论为存在输入和查询需要同阶期望时间。不能省略附加空间项适用的参数区间。

已核查工具：§5 差分编码旋转树，§6 压缩 trie/B-tree 与随机平移，§9 路径验证与 round elimination。§8.4 极低概率事件会触发 **O(U²) 全重建**；这不是尾延迟保证。附录还计入可变长 word-RAM 的模拟。无形式化重放或硬件效果证据。

### D4. 动态熵压缩数组，FOCS 2026

Blelloch、Hu、Kuszmaul、Li、Zhou，*Dynamic Entropy-Encoded Arrays in O(1) Time with Nearly Optimal Space*，[arXiv:2608.06066v1](https://arxiv.org/html/2608.06066v1)，2026-08-06；[FOCS 官方日程](https://focs.computer.org/2026/main-program/)交叉核对收录。

Theorem 1.1：固定 n、固定字母表 Σ、w=Ω(log n)、`|Σ|=2^{O(w)}`，支持位置改值和读取。其 **VM 模型**中单次时间 O(1)，时间和空间均以 n 为参数高概率成立；空间

`log binom(|Σ|,m) + (1+O(loglog n/log n)) H(A) + O(n/log^c n)`，

其中 m 为已用符号种数，`H(A)=Σ fσ log(n/fσ)`。Theorem 1.2 在特定字母表及熵区间给出 `H+ω(H/log n)` 下界，并非任意实例的精确下界。

构造重点：§3 小 B-tree 和 prefix-code blocks，§5 placeholder 分布及增量重编码。§2 Lemma 2.1 明确多 VM 模拟的额外空间 `O(B√(Lw)+Bw)`；这是理论内存布局，不是 OS/`Vec` 免费扩缩。原文查表已计入构造，移植仍须计构建及读取。未找到 Lean 或硬件复现。

### D5. Resizable Retrieval，2026

Kuszmaul、Putterman、Xu、Hangrui Zhou、Renfei Zhou，*Resizable Retrieval*，[arXiv:2606.15944v1 PDF](https://arxiv.org/pdf/2606.15944v1)，2026-06-14。证据：定义、Theorem 1.1、§1 技术说明。

`polylog U≤n≤U/2`、w=Θ(log U)、每值 v≤O(log U)、固定 k 与 ε>0 时，操作高概率 O(k)=O(1)，空间

`nv + O(n loglog(U/n) + n log^(k)n) + U^ε`。

若假设免费全随机函数，最后一项可改善，不能混成原模型的无条件保证。Insert 要求新键，Delete 要求现有键，Query 对**非成员任意返回**；因此 exact dictionary 必须另付成员识别成本。构造中的 midyard 暂存缩容时碰撞且无法恢复完整键的指纹。未确认正式会议信息、Lean 或可复现实验。

### D6. Succinct Dynamic Rank/Select，SODA 2026

Kuszmaul、Liang、Zhou，*Succinct Dynamic Rank/Select: Bypassing the Tree-Structure Bottleneck*，[arXiv:2510.19175v1](https://arxiv.org/html/2510.19175v1)，2025-10-22；[SIAM DOI 10.1137/1.9781611978971.138](https://epubs.siam.org/doi/10.1137/1.9781611978971.138)。证据：Theorem 1.1、Proposition 1.2、§2、§4–5。

w=Θ(log U)，更新期望摊还 `O(1+log n/log w)`，rank/select 同阶期望时间；空间

`log binom(U,n) + O(wn / 2^((log n/log w)^(1/3))) + polylog U`。

构造采用 tabulation-weighted treap、递归随机变量编码与 spillover/adapters。中间命题所说 O(1) 或 O(w) 冗余有免费参数、`poly(n_max)+polylog U` 静态查表等前提；不能拿中间模型替换最终 RAM 定理。§2 的有限精度 log/exp 亦通过查表模拟。未找到本论文的 Lean 或实现验证。

### D7. Static Fully Indexable Dictionaries，ICALP 2025

Liang、Zhou，*Optimal Static Fully Indexable Dictionaries*，[正式全文](https://drops.dagstuhl.de/storage/00lipics/lipics-vol334-icalp2025/html/LIPIcs.ICALP.2025.114/LIPIcs.ICALP.2025.114.html)；[arXiv:2504.19350](https://arxiv.org/abs/2504.19350)。证据：§1 主结果及明确的 static 范围。

在 `U=n^{1+Θ(1)}`、w=Θ(log n) 下，对 t≤log n/loglog n，给出 O(t+loglog n) 查询与 `n/(log n/t)^{Ω(t)}` 冗余的权衡，相应范围内最优。这里只支持固定集合的 rank/select；不能作为任意动态插入删除的新上界，也不能把其 ordered-query 下界移给 membership。

### D8. Succinct Dynamic Dictionaries 的已有空间—时间下界

Li、Liang、Yu、Zhou，*Tight Cell-Probe Lower Bounds for Dynamic Succinct Dictionaries*，FOCS 2023；[arXiv:2306.02253v3](https://arxiv.org/pdf/2306.02253v3)，2023-09-09。证据：Theorems 1.1–1.3、§3–6。

当 `U=n^{1+Θ(1)}`、w=Θ(log U)，若冗余为 `O(n log^(k)n)`，k≤log* n，则某种操作的期望时间至少 Ω(k)；冗余 R<n 时为 Ω(log(n/R))。这里是给定紧空间限制下的联合操作下界，**不是普通哈希表每次查找的 Ω(log n)**。

Theorem 1.3 将下界加强为不依赖查询时间的更新下界，还需 `U≥3n`、`V=U^{2+Θ(1)}/n²`，不可省略值大小条件。证明采用空间限制驱动的信息转移编码。其他 history independence/stateless allocation 结论应按原定义使用；未据此推出任意分配器的同一下界。没有找到 Lean 形式化。

### D9. 非最小 k-perfect hashing，ESA 2026

Groot Koerkamp、Hermann、Sanders、Walzer，*Non-Minimal k-Perfect Hashing: Tight Lower Bounds and an Application to Fast Static Hash Tables*，[正式全文](https://drops.dagstuhl.de/storage/00lipics/lipics-vol388-esa2026/html/LIPIcs.ESA.2026.20/LIPIcs.ESA.2026.20.html)，2026-08-25；[arXiv:2607.07257](https://arxiv.org/abs/2607.07257)。证据：Theorems 7–10、实验部分及附录 B。

论文给出不同负载与桶容量 k 的静态函数表示下界，并构建 k-PtrHash。k=16、负载 .8 的函数表示基准约 .027 bits/key；这不是整个键值表的空间。作者报告在部分大型数据情景有吞吐收益，但仍需独立复现，不能外推动态 churn。

存在 Rust [实现](https://github.com/RagnarGrootKoerkamp/static-hash-sets)，论文归档 [artifact DOI](https://doi.org/10.4230/artifacts.27680)，Software Heritage 标识 `swh:1:dir:d8b8fa726bc8cc741a074c79b7d9bbf0ef0b69e7`。单 payload cache line 的优势仍依赖索引表示位置、预取及元数据驻留。此 artifact 是实际代码，不是 Lean 证明。

### D10. 普通二次探测的近最优插入界，2026

Hu、Kuszmaul、Liang、Walzer、Yu、Zhou，*Quadratic Probing Insertions Are ε^{−(1+o(1))} Time*，[arXiv:2608.28512v2 PDF](https://arxiv.org/pdf/2608.28512v2)，2026-09-14。证据：Theorem 1.1、技术综述及低交叠引理。

质数容量 n，`1>ε>1/√log n`，在仅插入且理想随机首地址的模型中，第 `((1−ε)n+1)` 次插入期望 `ε^{−(1+o(1))}`。这没有完整解决精确 O(ε⁻¹) 猜想。

值得核查的已有构造工具是平方偏移前缀的非零平移低交叠，以及 Poissonization 后空槽分布的平移不变性和正关联。这些条件不是任意删除序列或普通二次分组探测自动满足的性质；不能无证明移植到 SwissTable。没有找到形式化源码或独立完整证明复核。

### D11. Smoothed Quadratic Probing 与 Robin Hood，2026

同一作者组，*Quadratic Probing Revisited: Smoothed Analysis and the Fall of Robin Hood*，[arXiv:2607.13247v1](https://arxiv.org/html/2607.13247v1)，2026-07-14。证据：引言主定理、smoothed probing 定义。

在经过随机平滑的二次/更高次固定偏移序列模型中，论文区分不同搬移策略的成功查询成本；二次情形 anti-Robin-Hood 与 Robin-Hood 分别出现 Θ(log ε⁻¹) 与 Θ(ε⁻¹/²) 的量级。这个结果不是对通常实现、任意负载与删除历史下 Robin Hood 性能的一概否定，也不与 D10 的普通平方偏移插入定理互换。未确认独立源码复现或 Lean。

## 4. 有序查询：下界确实存在，但必须有归约

| 原始结果 | 原文模型及界 | 对状态存储能说明什么 |
|---|---|---|
| Fredman–Saks，STOC 1989，Theorem 1，[DOI](https://doi.org/10.1145/73007.73040) | CPROBE(b)，b≤(log n)^t、固定 t；subset rank 和 list representation 的摊还 Ω(log n/loglog n) | 需要排名/前缀信息时相关；不约束单键值读取 |
| Pătraşcu–Thorup，STOC 2006，[作者全文](https://people.csail.mit.edu/mip/papers/pred/prelim/full.pdf)，摘要及 §1.3 | static predecessor，n 个 ℓ 位整数、w 位 cell、S words；当 w=ℓ=γlog n、γ>1，S=n polylog n，最优 Θ(log ℓ)=Θ(loglog n) | 保持 predecessor 的 API、空间与宇宙参数才可应用；给 O(U) 直接寻址空间会改变界 |
| D6 / D7 | 动态或静态 succinct rank/select 的各自权衡 | 为 ordered 扩展提供比较对象，不证明点字典慢 |

归约义务：若要把下界用于 Nazo-State，应写出如何用 q 次目标操作、多少额外空间，完成原困难操作；保存随机性、预处理、误差和时间语义。不应只因实现内部用了树，就把树解决的更强问题下界当作外部 API 的必然成本。

## 5. 线性表示、Index Coding 与动态局部性

### L1. 非自适应线性数据结构与深度 2 线性电路

Brody、Larsen，*Adapt or Die: Polynomial Lower Bounds for Non-Adaptive Dynamic Data Structures*，Theory of Computing 11(19), 2015, 471–489；[原始全文](https://theoryofcomputing.org/articles/v011a019/v011a019.pdf)，[出版页](https://theoryofcomputing.org/articles/v011a019/)。证据：§1.3、Lemma 1.6 / 3.3，印刷页 484。

在 bit-cell、XOR 存储、非自适应更新和查询的定义下，n 个输入位、m 类查询、平均更新 t_u、平均查询 t_q 对应一个 wire 数至多 `n t_u+m t_q` 的深度 2 线性电路；逆方向也成立。这里平均 locality 不能冒充最坏 locality；bit-cell 不能无换算替换为 w 位 cell。原文点更新为 flip；赋值还涉及旧值取得。

同文对 indexing、set-disjointness 的多项式下界带有非自适应/无记忆更新条件，不能用于任意自适应 point dictionary。没有找到这些下界的 Lean 证明。

### L2. Efficient Linearization 的条件边界

Young Kun Ko，*Efficient Linearization of Data Structures*，[ECCC TR22-122](https://eccc.weizmann.ac.il/report/2022/122/)，[PDF](https://eccc.weizmann.ac.il/report/2022/122/download/)，2022-08-30。证据：Theorem 3.2、Lemma 3.3、Corollary 3.11、Conjecture 1.5。

对于预存线性形式、回答矩阵行与输入向量内积的模型，作者通过 counting/outer-dimension 得到某些矩阵的强查询下界；Lemma 3.3 的关键信息是目标行必须位于实际探测到的存储行之张成空间，允许非线性解码不自动逃避此约束。其动态 linear multiphase 结论与向任意非线性数据结构的推广不同：后者依赖明确猜想，**不能当作已证的通用动态多项式下界**。本次核查到原始预印本，未完成独立证明重放。

### L3. 局部可解码 Index Coding 的已有下界

Natarajan、Krishnan、Lalitha，*On Locally Decodable Index Codes*，[arXiv:1801.03895v1](https://arxiv.org/pdf/1801.03895v1)，2018-01-11。证据：§II 定义与 Lemma 1，§III Theorem 1，§VI 的稀疏表示关系。

独立消息、每接收方拥有指定 side information、同一字母表下，每个所需信息符号平均需要至少一个编码符号：locality r≥1。在 r=1 时最优 broadcast rate 为互相知道信息所形成无向图的补图之 fractional chromatic number。原文明确将 side information 作为已知输入；其维护与读取不属于所计广播开销。它给出查询 locality/编码率权衡，没有替状态库证明免费更新 locality。

### L4. 动态 Boolean 下界，FOCS 2026

Young Kun Ko，*An Ω((log n/loglog n)²) Cell-Probe Lower Bound for Dynamic Boolean Data Structures*，[ECCC TR26-047 最新 revision 1](https://eccc.weizmann.ac.il/report/2026/047/)，[2026-10-07 修订 PDF](https://eccc.weizmann.ac.il/report/2026/047/revision/1/download/)；[arXiv:2603.25914](https://arxiv.org/abs/2603.25914)；[FOCS 官方日程](https://focs.computer.org/2026/main-program/)。证据：Theorem 1.1，印刷页 3；引言脚注及 lifting 条件。

对象为 **Multiphase Inner Product over F₂**：m=n^{1+Ω(1)}、w=Θ(log n)、单个位更新；t_tot 是一次查询的总 probes。t_u=n^{o(1)} 时 `t_tot=Ω((log n/log(t_u w))²)`，进而 max(t_u,t_tot) 有上述平方对数界。适用 lifting 需要特定高最小熵乘积分布上的低 discrepancy；disjointness 不满足该条件。原文仍明确留下 range parity 及一般 multiphase 的更强目标。

证明工具是可核验 query transcript 的通信/信息论过程；不提供点字典的超常数下界，也不自动构造更快算法。应使用 10 月修订，而非只引用 3 月初稿。未找到 Lean 源码。

### 5.1 可用于后续构造审查的代数恒等式

以下只是有限域线性代数与 L1 的模型展开，不宣称原创：设状态为 `x∈F^n`，存储 `y=Gx∈F^s`，查询目标为 `Ax`，以 Q 解码。对所有 x 正确要求

`QG=A`。

单坐标增量 `x_i←x_i+Δ` 修改 `G[:,i]` 的非零位置；第 j 个查询读取 `Q[j,:]` 的非零位置。因此需要同时核查

`u_i=nnz(G[:,i])`，`q_j=nnz(Q[j,:])`，以及 field arithmetic、地址生成、矩阵描述和辅助状态的成本。

对于任意独立点值读取，A=I_n，故 rank(G)≥n，s≥n；`G=Q=I_n` 已具有单符号读写。低秩压缩若声称对任意点值成立，必须说明额外 side information、限制值集合、允许错误或未计入存储的状态，否则违反 injectivity。若有接收端 side information，则实际等式变成 `QG+S=I`，S 的读取/维护不能被当作空白成本。

反例检查：令 G 为前缀和矩阵，y_i=Σ(k≤i)x_k。点读取 `x_i=y_i−y_(i−1)` 只需两项，而一次 x_1 更新会修改全部 n 项。这个经典例子足以否定“解码稀疏就代表动态维护稀疏”。反向设计也要分别计算列支撑与行支撑，不能把矩阵乘法总体复杂度当成单操作成本。

## 6. 并发原语、回收与时间语义

### C1. Laws of Order

Attiya 等，*Laws of Order: Expensive Synchronization in Concurrent Algorithms Cannot Be Eliminated*，POPL 2011；[作者机构 PDF](https://files.sri.inf.ethz.ch/website/papers/popl168gf-attiya.pdf)。证据：Definitions 5.1–5.2、Theorem 5.3，PDF 第 9 页。

对 deterministic sequential specification 下 strongly non-commutative 方法的 linearizable 实现，**存在**一个完整顺序执行包含 RAW 或 AWAR。RAW 为特定的跨地址写后读顺序，AWAR 为原子读写；结论不是所有方法每次都必须一个 CAS，也不是每次读取必有 fence。应用到某个 API 前，应先验证强非交换性定义、底层原语及实现模型。没有找到本论文的 Lean 形式化。

### C2. ERA Safe Memory Reclamation Theorem

Sheffi、Petrank，*The ERA Theorem for Safe Memory Reclamation*，PODC 2023；[arXiv:2211.04351v1 PDF](https://arxiv.org/pdf/2211.04351v1)，[Technion 出版记录](https://cris.technion.ac.il/en/publications/the-era-theorem-for-safe-memory-reclamation/)。证据：§5 定义、§5.6 access-aware、§6 Theorem 6.1。

论文在其正式定义下证明 easy integration、robustness、wide applicability 三者不能同时获得；证明使用特定链表执行及允许的集成变换。它不排除具体数据结构与回收方案共同设计，也不排除限制读者生存期或访问协议后的好界。报告不将 ERA 翻译成“所有并发系统不可能快速回收”。没有发现机器检查的完整证明。

### C3. Fast Concurrent Primitives Despite Contention，SPAA 2026

Bender、Blelloch、Farach-Colton、Hu、Johnson、Oshman、Zhou，[arXiv:2604.14530v1](https://arxiv.org/html/2604.14530v1)，2026-04-16；[SPAA 官方日程](https://spaa.acm.org/spaa-2026-conference-program/)，[DOI 10.1145/3816782.3819207](https://doi.org/10.1145/3816782.3819207)。证据：Theorems 1.1–1.2、7.1、§9。

Stochastic CRQW 允许并发读，状态变更访问排队，并要求 ready 进程在固定 τ 窗口内得到调度的条件概率至少 1/2。相应字宽条件下，linearizable RW 为 wait-free、CAS 为 lock-free，延迟 O(log P) w.h.p.。Theorem 7.1 的 max-register 下界带空间 M、延迟 L 与 one-shot 条件；M,L 为 polylog P 时出现 Ω(log P/loglog P)，不是每次无争用读取的普适下界。

§9 实验测量普通 load/store/RMW/CAS 的争用扩展，用于支持模型；**未直接测量论文构造原语的实现速度**。不能把这组硬件图作为所提算法的加速证明。没有找到 Lean 或 Rust 原语实现。

### T1. TTL 与 Timing Wheel

Varghese、Lauck，*Hashed and Hierarchical Timing Wheels*，SOSP 1987；[原始 PDF](https://www.cs.columbia.edu/~nahum/w6998/papers/sosp87-timing-wheels.pdf)，[DOI 10.1145/41457.37504](https://doi.org/10.1145/41457.37504)。证据：§2 对 START/STOP/PER_TICK/EXPIRY 的区分，§3 时间粒度与绝对到期值。

轮的 O(1) 管理界依赖时间范围、粒度与桶组织；不能把同一时刻触发 k 项的回调成本抹掉。以下是根据语义的初等推导，不归为该论文的新定理：

- 只要求 `get(k,t)` 在 `deadline≤t` 时返回不存在，点查询可加一次 deadline 比较；这不是一般 predecessor 问题。
- 要逐项输出/析构 k 个独立对象，在相应逐项成本模型中需要 Ω(k) 总工作；共享逻辑标记或批量物理释放是不同语义。
- 若操作完整支持比较型任意实数优先级的插入和按序逐一 extract-min，则 n 次插入加 n 次提取可以排序，故总比较成本 Ω(n log n)。该归约不适用于仅无序报告到期项、固定字整数、有限范围时间轮或延迟可见性检查。

## 7. 实际形式化源码核查

**本轮没有定位到上述 2025–2026 新定理的 Lean 完整证明。** “没有定位到”是检索结果，不是证明其不存在。以下代码确实读取过，但未运行 kernel/build，因此验证状态为“源码可见，未在本轮重放”。

| 工程与来源 | 本次可定位的事实 | 不覆盖的内容 |
|---|---|---|
| [Lean 4 `Std/Data/HashMap/Lemmas.lean`](https://github.com/leanprover/lean4/blob/master/src/Std/Data/HashMap/Lemmas.lean)，获取内容 blob SHA `72c87027fa760927ac87378f20439ac590082bb0` | 源文件 3601 行；`contains_insert`、`contains_erase`、`getElem?_insert` 等定理；假设含 `EquivBEq`、`LawfulHashable`，借用 DHashMap 证明 | 不证明 Rust 实现、cell-probe 下界或硬件性能；blob SHA 是内容标识，不冒充 commit SHA |
| [Affeldt 等 succinct/Rocq 工程](https://github.com/affeldt-aist/succinct)，[`dynamic_redblack.v`](https://github.com/affeldt-aist/succinct/blob/master/dynamic_redblack.v)，blob SHA `6bbfb6f9ce318e9eba4f5b4fd2b1482d5d253a26` | 1449 行；`daccessE`、`drankE`、`dinsertE`、`dinsert_wf`、`ddeleteE`、`ddelete_wf` 对 flatten 语义与结构不变式的证明 | 不是 2026 compressed treap；README 所列 Coq/MathComp 版本需重建；其他 Program 示例的 JMEq_eq/AxiomK 依赖应按实际依赖闭包审计，不能当作全工程无公理 |

对于后续声称“形式化完成”的工作，至少要记录 commit、编译器/库版本、实际构建命令、无遗漏定理列表以及信任公理闭包。源码中存在 theorem 名称并不等于其陈述与状态库的全部语义相同。

## 8. 独立评估与硬件证据的边界

LLVM [issue #129384](https://github.com/llvm/llvm-project/issues/129384) 有可核查的独立技术评估：2026-01-03，LLVM 成员 oToToT 逐个查看若干所谓 elastic-hashing 实现，指出它们可能未实现论文中插入与查询序列不同的关键条件，另有层大小次序错误；2026-06-29，MaskRay 讨论标准容器引用/迭代器及节点布局要求对采用这些构造的影响。这些评论可作为**检查实现是否对应算法**的独立线索，不是对论文正确性的正式判决，也不是可替代重复实验的数据。

D9 提供了实际 Rust artifact 和作者实验；C3 提供了原语争用模型的实验；其他本文新结果主要是理论构造。未核实的第三方宣称、自动生成论文摘要中的“实验表明”、以及媒体把探测复杂度称作 CPU 加速的说法，均未作为有效性能证据。

从这些定理迁移到硬件时，至少需要将成本写成可测对象：键输入读取、hash 指令、元数据和 payload 访问、依赖链长度、搬移字节、分配/扩容、原子 RMW 与失败重试、退休对象积压、cache/TLB/NUMA 位置。理论中 O(U^δ) 查表、极罕见重建和非均匀有限精度计算不能消失；SIMD 一次比较若干字节也不能直接把所有随机内存访问合并成一次。

以上只是解释推导与实验应当如何对应，没有在本文件中声称任何实现已比 Baseline、Valkey 或 Kevy 更快。并发进度、隔离性与持久化必须由具体实现另外证明。

## 9. 可恢复状态与下一步核查

本文件以及同目录 `dynamic-urls.json` 是本子任务的检查点。没有修改项目算法、没有执行 git 操作、没有运行硬件基准，也没有读同期候选研究。后续无需会话上下文即可按下列事项继续：

1. 根据候选的**实际 API、键/值位宽、空间、概率和并发语义**，选择本表中的对应定理；若要用困难问题下界，写明保持这些参数的归约。
2. 若采用 D3/D4/D5/D6 构造，先审计查表、VM 模拟、随机函数表示、低概率失败和重建的完整成本，特别是 D3 的 O(U²) 回退。未解决这些前，不能进入“实用常数时间”结论。
3. 对 D9 的固定归档 Rust artifact，可核对构建和作者脚本后再作为**静态语义**比较对象；本次只核实出处，尚未运行。
4. 若要把 index coding 或稀疏矩阵构造动态化，先提交 `QG=A`、每列/每行支撑、side information、赋值旧值读取以及编码描述成本清单；L1–L4 均不替代这项证明。
5. 对形式化声明，固定 Lean/Rocq commit 与依赖，实际重放，并核对证明的对象是不是当前 Rust 操作语义。本次源码内容散列可用于识别是否发生变化。
6. 对任何理论进展与硬件实验分别保留判断：一个证明可以成立而实现更慢；一次实验可以更快而未突破已知模型中的渐近边界。

