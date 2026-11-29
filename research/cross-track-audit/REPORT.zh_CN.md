# Nazo-State 两轮独立研究的科学审查与跨方向新推导

日期：2026-11-29，Asia/Shanghai。父任务：[#21](https://github.com/nazozero/nazo-state/issues/21)。
独立分支：`research/cross-track-audit-20261129`。最终检查点、后续 Issues 与审查 PR：
[`HANDOFF.md`](HANDOFF.md)。

## 1. 核心判断

**两轮研究已经形成一组可以互相补充的数学成果，但没有证明通用新状态存储算法
或完整引擎性能突破。本次审查进一步得到若干可独立证明、可执行检验的新组合结果，
其中最值得继续的是：稀疏代数表示的修复，可以用常数大小的逻辑残差描述；关键未决
问题转为如何局部发现并正确发布这份证据。**

本次新增的实质内容包括：

1. 将全排列仿射跨度与二稀疏图结构结合，证明最小仿射秩的二探针表示必有环结构，
   最坏交换需线性数量符号修改；再给出同秩三探针树构造，将最坏修复降至对数阶。
2. 对树修复的中间态作反方审查：原两端顺序会有四个残差顶点，否定了将“两点”
   结论直接套入该原型的做法；随后证明原顺序始终至多四点且只需常数寻路状态。
   单端新原型则保持两点，显式付出当前实现的对数路径空间。
3. 用 #18 的分量核求解 #19 的一个固定编码子问题：固定二稀疏 hint 矩阵下，
   最优精确解码等价于至多两个最小割，并在独立输入模型下达到确定性自适应
   最坏情况最优值。它不解决 #19 仍未验证的全局 H=5 存在性／UNSAT 问题。
4. 从经典 Graver/N-fold 理论提取单标记请求推论：固定模板和不变 box 下，
   每个可接纳请求存在有界块支持的直接后态，无需先完成任意长的无语义重排。
5. 将生命周期、持久化和事务依赖连接到偏序理想，并用在线四事件对手说明
   离线宽度不能保证在线不可撤销流数；另给出带迁移屏障的有限扫描正控。

这些是本研究计划内的新推导或新接口。基础图论、最小割、安全博弈、Graver
稳定化和在线链划分都有既有技术来源；没有把它们重新命名为世界首创。
一个早期构造慢、只覆盖小模型或者只省一个符号，都不能自动否定其数学价值。

## 2. 范围、独立性与证据等级

原始任务和所有关联信息以固定 Git 对象与已保存 GitHub 正文／评论为准。关联任务
包括 #6 原生拥有权返回、#7 依赖范围持久化、#8 origin 信息与移动、#11 TTL-only
更新、#12 共享过期证据并发修复、#13 固定元数据 horizon、#14 历史空间放大；
审查涉及 PR #1、#9、#10、#15、#20。具体闭包和阅读范围见 [`COVERAGE.md`](COVERAGE.md)。

| 路线 | 固定提交 | 原研究目录中的文件数 |
|---|---|---:|
| #2 并发与原子事务 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | 34 |
| #3 数据结构与布局 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | 55 |
| #4 独立状态模型 | `077272bbb76d34bf13019087d81b9240439d0a9b` | 44 |
| #5 时空与生命周期 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | 48 |
| #16 数学基础与有限构造 | `01e9e2854fe21bc0289307db580907ab8b51921b` | 244 |
| #17 物理、证据与依赖 | `1a39d0574fcad0a918adee4995b790296e4b6292` | 73 |
| #18 数论与代数索引 | `ab9326a93272ba72ffbbf5184d9ee17a2ba768be` | 56 |
| #19 复杂性与检索（未完成） | `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120` | 39 |

目录规模不是逐字重新阅读全部历史副本的声明。本审查完整审查承载结论的数学
文本、证明相关源码、关键反例与失败记录，批量读取并重算保留原始实验数据；
各子审查记录了实际阅读／验证层级。三组独立子审查和根审查互相挑战新推导，
但它们仍属于同一轮 AI 协作审查，不是外部学术同行认证。

#19 只使用上述固定档案，没有改动其 Issue、分支、活动工作现场或实验，也没有
向该研究员发送候选结论。它的进行中结果保持未完成状态。

验证等级严格分开：数学证明审读、独立重写有限检查器、原始数字重算、相同源码
证书重播、外部证明来源阅读。新 Rust 使用精确 **1.100.0、Edition 2024**；
编译器提交 `0ef1bc386059596dada8fb65b50425aab2ea637a`，LLVM 23.1.5。
没有重新跑原硬件计时矩阵，没有本地重建全部外部 Lean 依赖闭包。

## 3. 八条路线的完整科学定位

### #2：并发可见性的正结果受限，负例却能跨方向复用

SC、非复用 generation、完整访问集合的有序 reservation 与 double collect，
在固定 scalar 模型里支持已经审查的线性化证明。release/acquire 的朴素扩展
被 IRIW 反例否定；prepared-old-value OCC 也不能只靠指针相等或两次 collect。

更一般的成果是三项独立义务：观察者必须能区别必要历史；原生借用未结束时，
同一非 Clone 值不能被安全转移或析构；sync-before-publication 要求整个已观察
效果在恢复中存在，不能只用一个递增数字代替真实 durable 内容。这些义务与
代数 locator、TTL 证据和事务依赖共同出现，但不强迫每次读都执行某一种 RMW。

保留的 scalar 吞吐差异不能推广为原生引擎结论。该路线的价值是提供可移植到
新表示的反例与语义边界，而非证明某一个成熟并发机制永远最优。

### #3：物理排列确实编码信息，关键是动态闭合与移动

无额外 origin 状态、canonical 删除、零 survivor 移动条件下，删除到 singleton
会暴露每个残留记录的合法槽集合。二元补全与鸽巢给出所声明 universe 阈值下的
半容量上界。另一个最后孔反例在更小 universe 上否定零移动的满容量保证；二者
阈值和结论不能混写。

K4 构造是真实的有限正结果：三 residue、两 home、四槽，151 个选择状态、
57 个逻辑集合，846 个状态／请求都有合法后继；其中 156 个确需一次 survivor
移动。三边 star 必须保留空中心，是它能持续更新的动态不变量。

满页 record-local 解码的不可能性不会否定 contextual decoding；overflow 的
历史放大也只是特定实现未回填的性质。测量中 dependent read 与 independent
read 的方向相反，所以不能把一个局部快路径当通用字典优势。

### #4：读消除引理成立，历史证据不一定足够“新”

完整 active-slot assignment coverage 使历史 minimum 成为安全下界；但
`A=1 → A=100 → B=100` 可完成 coverage 却仍留下历史最小值 1。
因此完整覆盖不等于有用的晚下界。count-only old-horizon 模型有严格的扫描
反例；exact minimum 本身就是不能扩大成“一切固定摘要都无效”的反控制。

审计发现早期矩阵计入 recorded setup 后，coverage 胜出的格子从 1/33 变为
2/33；增加的一格是稀疏 65,536 情形，每轮 setup+active+drain 相加后取中位数，
836,773 ns 对最佳其它方案 1,024,796 ns。
这不推翻原 active 窗口报告，说明成本窗口会影响判断。三个更强对照确认格在
active、active+drain、setup 加总视图中仍全负；该轮只测 n=1,048,576，
没有重新测试新增的 65,536 setup-inclusive 胜格。不能据一个新胜格声称突破。

### #5：共享生命周期需要未来更新相容

当前相同 deadline 不保证未来仍可共享同一 lease；共同更新族和成员关系才支持
因子化。独立 commit/expiry cuts 不能被一条总序的单 prefix 精确表示。
TTL 只约束新可见性，不自动结束既有借用或允许物理回收。

该路线应保留 product frontier、合法 cohort factorization 和“不同生命阶段
必须分别证明”的数学部分。线性扫描式零输出坏例否定了仅按实际过期数量收费
的过度结论，不否定另一种精确摘要或内部表示。

### #16：一个限定性负定理已完成，一般有限问题仍开放

固定分支最终 `RANK_THEOREM.md` 已给出四槽、一 survivor 移动、至少四个不同
residues、**uniform rank equivariance** 下的完整解析不可能性证明。它通过
partial layout 的共同中心、homogeneous core 的分类和 24 个 full permutations
的容量矛盾完成，并不依赖失败 SAT 的 verdict。独立几何检查支持所有关键小类。

捕获的 Issue 正文仍停在较早 CP13；本审查以实际固定源码为准。该证明不能扩大
到任意 numeric-residue-dependent 解码，不能反驳三 residue K4，也不能删除
已有 S4/V4 子系统的研究价值。unrestricted `(4,4,1)` 仍未决。

145 个 RUP cuts、35,161 个 unit reasons 被独立重查，只说明 cuts 冗余；proof
输出上限和超时都没有证明全公式 UNSAT。两个完整正 SAT 锚点也被独立检查。
低阶 moment 的碰撞只否定完备判定；sound sufficient certificate 仍可保留。
allocator 的 495 个有限分解实例成立，但“较少总和类型就最小 reserve”被反例否定。

### #17：局部证据、有限进度与事务条件必须分层

gate 的历史见证、installed/dirty/captured-pending 完整覆盖以及有限 phase
inventory 都通过了所声明模型的审查。原 inbox 的 `D+R≤N` 与 adaptive refresh
的 `N+T` 是不同界；它们不能互相借用。`W+2N+1` 是自己的有限 microsteps，
不是锁等待、调度公平或墙钟界。

物理扫描与移动身份的 lasso、current minimum 不保证公平、静态图视图合并成环
以及 one-hop 依赖摘要的反例均有效。静态 SSN/ESSN 的充分无环证书值得保留，
但尚没有因此得到完整并发事务协议。本轮迁移屏障提供一个有严格前提的正控制，
继续挑战动态目录问题，不把一个失败扫描策略扩大成所有迁移处理的不可能性。

### #18：最可复用的是精确代数与图结构，不是当前计时结果

插值增根、删根、representative 改标和 `Q+cP` 调节的公式正确；独立 Vandermonde
求解核对了 4,948 状态、13,923 增根、13,923 删根、1,734 改标和 84,116 调节系数。
field 与 composite ring 的区别、形式多项式与有限域函数的区别，以及 full-key
比较无法修复发布空隙的反例均须保留。

C7 说明 GF(2)／逐位 XOR 上固定二元系数、每行至多两个非零的可逆 square 解码
之树结构与 materialized 更新支持；C8 说明
增添方程、保持旧值时的分量 repair 成本。insert-only small-to-large 摊还界不能
直接用于删除后分裂。全排列仿射跨度则提供本次二探针／三探针新关系的起点。

C1/C2 测量未产生所声明对照下的优势。两者都有当前 field 表示／求值费用；
重复 locator 状态和 `O(251m)` 调参具体属于 C2，C1 没有该调参步骤。
没有证据表明这些费用对所有代数表示都必需。
保留数学自由度，优先研究能否共享或避免重复构造，而不是反复计时同一候选。

### #19：原始记录一致，仍只有冻结的未完成阶段结论

固定 RIR 与 pending 恒等式经过独立系数展开；Johnson 结构和 cover 小证书被
重建。228 行、36 traces、933,888 原始延迟样本和 456 quantile 对象通过独立
算术审计，14 个源身份相符。没有重跑候选二进制或原 benchmark。

原 `final_digest` 来自预期向量，单独不能证明实际容器每槽校验曾运行；源码中
校验路径和读取 digest 是不同证据。setup、必要 Shape 支持和 final drain 都已
分开，单独 Drop 未计时，不能反推出纯候选完整生命周期费用。

eager 在 12 格全部慢于直接控制；pair 有一格约 0.84% 的微小记录优势，不能
视为已确认收益；其余诊断候选也无稳定普遍胜出。这个结论不终止该研究。
H=5、column-weight-two 全局 UNSAT 的可信证书仍未完成，本轮新最小割结果只
推进固定 G 的 decoder 优化。

四份逐项总账：[`encoding/RESULT_LEDGER.csv`](encoding/RESULT_LEDGER.csv)、
[`lifecycle/CLAIM_LEDGER.md`](lifecycle/CLAIM_LEDGER.md)、
[`complexity/CLAIM_LEDGER.md`](complexity/CLAIM_LEDGER.md)、
[`sources/MATHEMATICAL_SOURCE_AUDIT.md`](sources/MATHEMATICAL_SOURCE_AUDIT.md)。

## 4. 新的数学联系如何产生实际进展

### 4.1 二探针的线性修复障碍不是三探针的障碍

令 n≥3，标签在 GF(2^w)，二元系数 A∈{0,1}，`x=b+Az` 表示全部不同标签排列，
rank(A)=n−1。排列交换差张成整个零和
超平面，使 A 只有一个行依赖。每行最多两个二元系数时，图化后唯一依赖迫使
活动图为环。grounded 情形最坏交换改变 n−1 个符号；ungrounded 情形有一个
gauge，最坏仍需 floor(n/2)。

改用全顶点—边树关联，逻辑标签在顶点、存储在边。每次交换把 δ 加到连接路径。
三度平衡树用 n−1 符号、最多三读取、O(log n) 修改。这个构造在同一个最小仿射
秩下突破了二探针的结构障碍，给出真正的正向数学选择。固定 membership、固定
标签总和、key→vertex 与实际 packing 仍待研究；没有完整字典性能结论。

### 4.2 反例产生一个更好的研究分叉

部分路径 F 的逻辑残差为 `δ∂F`。单端连续 prefix 只有起点与当前前沿两个端点。
原 two-ended Rust 则在 n=5 的交换 (2,4) 中出现 `{0,1,2,4}` 四点残差。
保留这个失败后可推导

\[
\partial F=e_s+e_a+e_t+e_b,
\]

所以其残差始终 ≤4。它只需常数临时寻路状态；独立 ordered 原型得到 ≤2，
但暂时保存对数路径。已有检查覆盖 ordered 的 2,875,920 个前缀态和 two-ended
的 2,502,739 个中间态。

真正的科学问题现在很明确：能否让读者以小成本取得与边快照对应的 residual？
只给公式或把证书更新排在边之前／之后都不够，已有 SC 反例。这里可能产生
新的并发表示，也可能证明某类局部发现预算不够；二者都比直接淘汰代数路线有价值。

### 4.3 一个方向的分量核解决另一个方向的最优解码

#19 固定二元 G 的每个非零 raw 列权至多二，是 hint 图的一条边。输入独立，
没有额外未计费历史 transcript 或值依赖元数据，目标列非零。禁读 raw 要求端点势相等，目标
要求异势。收缩禁读分量后，读 hint 的费用是顶点 unary cost，读允许 raw 的
费用是跨割边 cost。目标两个方向各求一次最小割便得到精确最小代价。

零输入上的任何确定性自适应精确解码 transcript 必须张成目标线性泛函；否则
存在同 transcript、不同目标的 kernel 向量。这将最优性扩展至自适应最坏情况。
独立输入前提不可去掉。

Rust 与独立 q 枚举的 40,735 cases 全一致；两组另外独立的 decision-tree 检查
分别通过 6,212 和 5,856 cases。稠密验证器的复杂度在反方审查中修正为
`O(V²(a+1))`，结合增广次数界得 `O(V³E+V²)`；不能套用稀疏实现的 `O(VE²)`。
修正记录没有抹去，数学最优性不受影响。

### 4.4 从静态纤维连通到单请求直接小支持

合法布局不是任意核向量：环状邻接匹配族只有 identity 与整圈 rotation 两个
合法端点，任意非平凡切换都移动全部记录。另一方面，固定模板 N-fold 模型
允许一个正结果：把请求作为总量为 1 的整数 marker，符号相容 Graver 分解中
只有一个分量含 marker，单独执行它就完成请求。

在只由 RHS 表示逻辑状态的纯整数模型中，该结论对每个当前可行 x 成立，因而
全部可行表示在预算 g 下对可接纳请求闭合；每次 marker 是证明辅助坐标，不需
累积为物理历史。这消除了“必须先做无界 silent rearrangement”的一类担忧，但尚不能消除
finding 代价或把 key identity 压成类型计数。现阶段最值得问的是精确身份能否
进入固定模板，以及那个常数如何依赖容量和字宽。完整推导与控制见
[`sources/MARKED_GRAVER_RECOURSE.md`](sources/MARKED_GRAVER_RECOURSE.md)。

### 4.5 从静态偏序信息转向在线前沿算法

宽度 w 的偏序有至少 2^w 个理想，在全部可达且需精确区分时要求至少 w bits。
固定不相交链前缀表示的最少流数为 w，但通常的 order dimension 是另一概念。
在线不可改派甚至在 width=2 也可能需要第三条流。

因此后续问题不是再发明一个大整数 timestamp，而是研究有限 frontier 改派、
稳定 handle、旧证书有效性与 durable mapping 的联合代价。离线数学在这里给出
下界与目标，不直接给出免费在线实现。

完整关系图、12 条精确关系和额外商结构条件见 [`CONNECTIONS.md`](CONNECTIONS.md)。

## 5. 已证实、已证伪、未决和潜在原创结果

| 分类 | 核心内容 | 后续处理 |
|---|---|---|
| 模型内成立 | origin 零移动界、K4 动态闭合、rank-equivariant 四槽负定理、插值恒等式、C7/C8、SC scalar kernel、coverage 与 gate/dirty 义务、静态完整依赖证书 | 保留模型和原始证明，作为新构造的输入 |
| 已证伪的具体主张 | RA 朴素全局 collect、TTL 即回收、单 prefix 表达独立 cuts、value-only upward repair、静态覆盖即动态更新、任意移动身份可由物理 cursor 公平扫描、one-hop 事务闭包、原两端顺序的两点残差 | 保留最小反例；研究其暴露的不变量和可改变前提 |
| 实验局部负结果 | 所测 coverage/cohort/代数/RIR 等候选没有完整等价引擎突破 | 不扩大成理论不可能；区分表示费用和实现费用 |
| 未决 | unrestricted `(4,4,1)`、#19 H=5、完整 native lifetime/concurrent publication/durability、fixed-template exact identity、有限 residual 的局部发现 | 明确新任务与验收，不填入未经证明的肯定或否定 |
| 本轮潜在原创组合 | 同最小秩二→三探针结构变化、2／4 residual 与 scratch 分叉、固定 G 精确 cut 接口、marked-request 直接 bounded recourse、在线前沿与恢复状态联合问题 | 扩大 prior-art 检索与参数化证明；尚无全球首创认证 |
| 继承而非新发现 | Ramsey signature 延伸、CMZ26 原文缺口、经典 Dilworth／Felsner、mincut、Graver、安全博弈 | 明确来源，不用新名称制造原创性 |

## 6. 数字审计与失败记录

| 路线 | 本轮重新检查的主要规模 | 证据边界 |
|---|---|---|
| #2 | 336 timed aggregates | 组件数值与声明窗口；没有新原生引擎测量 |
| #3 | 1,368 timing rows；K4 846 requests | #3 timing checksum 算术核对，没有独立重造全部原操作流 |
| #4 | 3,036 timed rows | setup 窗口差异公开；强对照确认仍失败 |
| #5 | 1,150 rows | 若原 setup/drop 未单列，无法事后还原 |
| #16 | 145 RUP cuts、35,161 reasons；完整正锚点 | 不是全 SAT/UNSAT native proof replay |
| #17 | 651 rows（含 72 smoke）、663,564 raw samples | 完整 quantile 重算；18 measurement-source hashes 核对 |
| #18 | 4,480 phase rows、40 traces 独立 digest、560 lifecycle cases | 组件八个已计时阶段相加，不是完整 state engine |
| #19 | 228 rows、36 traces、933,888 samples、456 quantiles | 不等于重新执行候选；未单列 drop 仍未知 |

四条 lifecycle 子审查合计核对 30 个 measurement-source hashes：#2 为 7、
#4 为 5、#17 为 18；#5 没有额外的该类 hash 条目。不能把 30 全归到 #17。

九份原始 standalone Rust 证书用指定编译器得到 byte-identical stdout，这是
相同源码重播；独立数学检查另列。新 tree、ordered tree 和 mincut 有源码、argv、
编译器身份、输出与 hash receipt。无需为了增加次数再跑原计时矩阵。

本轮失败和修正全部保留：两端修复四残差反例；两种朴素发布次序失败；dense
复杂度误归属；固定输入承诺反控制；changed-box 与逐 key 邻接反例；root 综合
模型补入初始化／恢复可达性、精确动作返回值和压缩查询可观察性。来源获取失败
也在账本记录，不用摘要假装完整论文已审。

## 7. 2026 数学突破：真正遗漏的是接口，不是标题数量

本轮来源审查保存了 40 个论文／代码端点及八项获取／检索失败。原研究已经做了
大量来源筛查，不能简单指责其“没有看新数学”。更有价值的问题是：证明给的是
存在性、可执行构造、合法路径、算法复杂度还是便宜的局部维护？这些层级常被
缺少的归约隔开。

- **RH／Dirichlet GRH：**Lean FRO/Mathlib 的 11 月 21 日声明，以及 Sutherland
  11 月 27 日的短证明核验记录，提供了实质外部检查证据；小机器内存不足停止
  不是数学驳回。范围不能扩大为任意 automorphic GRH。本轮未本地重建这些库。
  来源：[联合声明](https://leanprover-community.github.io/blog/posts/riemann-hypothesis/)、
  [固定 72fead10 的检查记录](https://math.mit.edu/~drew/shortgrh/)。
- **ETH／GIR：**固定机器先于输入量词、精确计数及全前缀空间界是值得逐项审查
  的计算内容。ECCC TR26-347 给出另一条 GIR 路线，但本次只读取其摘要／首面与
  已有形式端点，未重新证明全文。固定请求的 hint 不能自动成为廉价动态任意
  更新索引。[原始论文入口](https://eccc.weizmann.ac.il/report/2026/347/)。
- **VP/VNP、tensor、sunflower：**形式多项式族不是 Boolean P/NP；Weak ETH
  假设不能换成任意 ETH。sunflower 常数存在不等于能便宜构造见证。矩阵指数的
  不同端点与论文版本依赖差异仍开放，blob 相同并不证明依赖闭包一致。
- **LP／Hirsch：**rational RAM／位长不同于免费实数运算；小 Farkas 支持不等于
  小系数或容易寻找。共享 clock/slack、递归 crossing 的证明方法可启发局部
  gadget，但要先做保持移动成本的离散归约，才有存储下界意义。
- **CM-Hodge、BSD：**本轮读到的是有明确范围的独立变体／专家分析。CM 结构
  不等于一般 Hodge；full p-power Selmer corank 0/1 不等于任意 rank。不能把
  深层几何词汇当现成索引构造，也不应因此禁止研究有限交换结构。
- **Navier–Stokes、Yang–Mills：**forced/unforced、边界条件、数值 witness、
  存在性与质量隙必须分开。unforced 项目的 profile witness 仍是实质条件；
  Yang–Mills 11 月 25 日委员会说明同时保留“原测试过弱”和“更强测试已通过”，
  材料公开不等于所有后续结论均获认可。
  [NS 项目](https://github.com/tristanbuckmaster/navier-stokes)、
  [委员会原始声明](https://www.kitp.ucsb.edu/sites/default/files/4th-Statement-About-Quantum-YangMills-Theory_Nov-25.pdf)。

真正值得加大计算投入的迁移方法，是本轮已具体化的 **安全闭合、合法纤维、
单标记 Graver、在线前沿改派和共享 selector 的有限构造**。它们既能连接原问题，
又能独立检查，不以尚未在本地重建的巨大证明作为唯一正确性前提。
CMZ26 完整 PDF 未获取，且原 #16 已明确这个缺口；后续先补原文与有限常数，
不从摘要推断可执行存储算法。

## 8. 最值得投入算力的路线与验收方式

完整排序及五维判断在 [`NEXT_RESEARCH.md`](NEXT_RESEARCH.md)。首要任务是
**R1：局部可发现且正确绑定的 2／4 residual 协议**。因为数学支持界已经成立，
还有可执行正控和精确反例，下一步可以直接检验新增同步费用是否来自必需信息，
还是来自当前表示尚不成熟。首个正确协议即使慢，也构成可保留的科学进展。

第二是 **R2：精确表示的可赢闭合族**，探索真实可达轨道与 unrestricted numeric
residue，而不是暗中要求 rank equivariance。第三是 **R3：最小割评价器支持的新
稀疏码构造**，用便宜可查的局部最优证书降低试错成本，同时隔离 #19 活动研究。
第四是 **R4：精确身份的固定模板 Graver 归约**，风险高但可能给出真正新的
bounded recourse 理论。第五是 **R5：在线前沿有限改派与可恢复证书**。

过期迁移屏障、selector 复用和等和 bundle 仍保留；纯粹把深数学结论换成
存储术语、尚无有限参数或合法更新路径的问题，暂时不排在前列。这是研究资源
顺序，不是数学价值判死刑。

最终原生语义和性能标准不降低。阶段 M/C/P 分别接受证明、构造、正确原型；
只有到 A/E 才要求完整并发、动态成员、生命周期、持久化和等价性能。将这些
阶段分开，才能同时避免过早淘汰和过早宣布成功。

## 9. 交付与恢复

本目录保留所有新证明、原始反例、独立验证脚本、紧凑 receipts、原有证据的
固定 SHA、逐项决策、失败及检查点。大数据按原始 Git 对象恢复，不复制成第二套
无法追溯数据。生产代码和 main 没有更改。

下一位综合研究员从 [`HANDOFF.md`](HANDOFF.md) 选择独立任务，再按
[`VERIFY.md`](VERIFY.md) 恢复相应正负控；从对应阶段开始，不能把本报告当作
尚未完成问题的证明。长期未决项和原创性优先权仍需要新的证据。
