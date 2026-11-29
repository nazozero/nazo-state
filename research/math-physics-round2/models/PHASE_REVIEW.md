# 固定 phase 的有限库存：模型作者核验记录

日期：2026-11-29。对象：[NEXT_QUESTIONS.md 第 4 节的命题 P](../NEXT_QUESTIONS.md#4-对-private-heap-有限-phase-提议的判断)，以及 [THEORY.md 第 4 节的 C3 覆盖关系](../THEORY.md#4-exact-dirty-inventory-with-one-maintenance-owner-c3)。

**本记录由模型作者撰写，不是独立审查。** 没有修改 Rust 容器、运行性能实验或建立原创性。有限机中，三个正对照均完整穷尽而没有反例；四个删除前提的负对照均出现预期违例。下面另给一般参数下的手工证明，不能把小规模枚举本身当成一般定理的证明。

可复核文件为 [phase_inventory.py](phase_inventory.py) 和 [phase-inventory.json](../results/phase-inventory.json)。JSON 保存固定输入、各 case 的状态数与转移数、完整最短反例轨迹、两个可重复循环、源文件 SHA-256、Python 版本，以及按确定顺序枚举的转移摘要。它不保存正对照全部状态图；脚本可重新生成相同枚举。转移摘要只是复现校验值，不是证明证书。

## 1. 离散状态及适用范围

固定槽位数 `N∈{1,2}`，一个逻辑 cleaner，一轮固定 `cutoff=2`。只使用三个有序 deadline 值：`due=1`、`future=3`、`NEVER=9`。`NEVER` 是数学上的无穷哨兵；这里把无记录和永不过期记录合并，因为这两种状态对本次到期义务与索引库存的性质相同。这个合并不能用于证明载荷所有权、实际删除返回值或析构语义。

每个槽位 i 保存：

| 符号 | 脚本字段 | 意义 |
| --- | --- | --- |
| `D_i` | `actual[i]` | authoritative deadline，或无穷 |
| `L_i` | `lower[i]` | writer 可降低的本地证书 |
| `H_i` | `heap[i]` | cleaner 私有索引已经安装的键；每槽位一个 |
| `Q_i` | `dirty` 的第 i 位 | 真实 bitmap 中的通知位 |

`heap` 在模型中只是每槽位键数组；选择 root 用该数组的精确最小值，等值时按槽位序号。没有枚举二叉堆形状、inverse-position map 或具体 heapify 指令，也没有用 Python 选择成本推导 Rust 的成本。一般证明不依赖这个等值策略。

阶段状态是单调前进的 word cursor、当前 word 尚未消费的 snapshot，以及至多一个待安装的叶快照 `(i,C_i)`。`W` 在本文件始终指 **word 数量**，不是 word 位宽。三个 case 的有效 word mask 分别是 `(1)`、`(3)`、`(1,2)`。最后一个把两个槽位放在两个抽象单比特 word 中，用来覆盖跨 word cursor；它不是关于 Rust `AtomicU64` 使用单比特物理 word 的主张。`(3)` 覆盖两个槽位共享一个 word 的位级交错。

### 记录身份与稳定性

初始 `owed` ghost bitmap 为当时所有 due 记录设置义务。cleaner 删除该记录时清除其义务；**任何 writer assignment 也取消该初始记录的稳定资格，即使赋入的 deadline 数值完全相同**。assignment 表示一个新 incarnation，不能把删除后重插入的记录冒充原来的稳定目标。模型没有循环复用 incarnation 编号。

因此检查的性质是：初始 due 记录从 phase 开始后未受到 writer 替换，则它必须在结束前被 cleaner 删除。writer 对其他槽位没有次数限制。负对照中需要证明稳定目标饥饿时，还显式禁止 writer 修改该目标槽位。

### 初始状态与穷举范围

逐槽枚举所有满足 `L_i≤D_i` 且 `Q_i=1 或 H_i≤L_i` 的三值组合，共 28 种；N 个槽位取笛卡尔积。因此 N=1 有 28 个初态，N=2 有 784 个初态。初态处于 phase 开始，cursor、snapshot、pending 和计数均为空；这包括陈旧的早证书、dirty 且 installed key 过晚等情况，并不限于空容器。

这个初态集合按不变量定义，可能包含从某个特定 Rust 初始化路径无法达到的状态。扩大初态集合可以加强本有限域的安全检查，但不意味着已经建立 Rust 到该状态机的模拟关系。

## 2. 被枚举的微步骤

writer assignment 是一个理想的叶临界区：令 `D_i=d`；若 `d<L_i`，令 `L_i=d` 并置 `Q_i=1`；否则保留旧 `L_i` 和通知。正对照 writer 从不改 `H`、cursor、残余 snapshot 或 pending。

单 cleaner 在每一步按以下优先级行动：

1. 若有 pending，将 `H_i=C_i` 安装，再清空 pending。安装前不得根据另一个 root 作决定。
2. 否则，若当前残余 snapshot 非空，消费其一个 bit，并执行该槽位的 dirty 叶修复。
3. 否则，若仍有未捕获的 word，读取一次其当前 dirty bits，保存为残余 snapshot，cursor 前进。捕获本身不清除真实 bitmap。
4. 否则，若最小 installed key 不大于固定 cutoff 且非无穷，执行 root 叶修复；没有 due root 则结束。

dirty 和 root 叶修复在同一固定 cutoff 下规范化：当前真实记录 due 时删除，否则保留；将 `L_i` 设为修复后的准确 deadline，保存 `C_i=L_i`，清除自身 dirty bit，然后释放叶锁。**此步骤不安装 `H_i`。** 模型允许 writer 在修复结束和下一次安装之间执行任意个更新。

每个叶临界区和 word 位操作被视为串行一致的理想原子转换。不同槽位共 word 的 set/clear 都只改变自身 bit；模型没有允许整 word 覆写。它假设真实实现已正确遵守这些锁与原子约束，并未检查它们的指令实现。

预算调用边界和无效果的 pause 不产生状态转换；上述所有 phase 状态均跨边界保留。writer 可插入任何两个 cleaner 微步骤之间，包括 clear→install 窗口。省略无限无效果 stuttering 不表示假设 cleaner 总会得到调度；进展结论只对实际完成的 cleaner 动作计数。

## 3. 检查性质与精确结果

每个可达状态检查：

\[
L_i\le D_i,\qquad
Q_i=1\ \lor\ H_i\le L_i\ \lor\ (\operatorname{pending}=i\ \land\ C_i\le L_i).
\]

此外检查 dirty 修复数 `d` 与 root 修复数 `r` 满足 `d+r≤N`，word 捕获数不超过 W，以及结束时 `owed=0`。`pending` 是叶修复所捕获的快照 C，不是当前 word 的残余 bit snapshot；两者分别保存。

拆分微步骤的计数为

\[
k_\mu=w+2(d+r)-\mathbf{1}_{\text{pending}}+\mathbf{1}_{\text{done}}.
\]

其中 w 是已捕获 word 数。每个 leaf 先计一次修复，再计一次安装；尚未安装时减去该未发生的一步。最后完成判断计一步。检查界为 `Kμ=W+2N+1`。原提议把修复与安装合计为一个抽象动作，才有 `K=W+N+1`；不能在该拆分模型中直接沿用 K。

最终执行使用 Python 3.12.14，退出码 0。结果来自 [原始 JSON](../results/phase-inventory.json)：

| 正对照 | 初态 | 可达状态 | 转移 | 结束状态 | 最大 `d+r` | 最大捕获 word | 最大微步骤 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| N=1，一个 word | 28 | 181 | 443 | 36 | 1 | 1 | 4 |
| N=2，共享 word | 784 | 9,105 | 41,734 | 933 | 2 | 1 | 6 |
| N=2，分属两个抽象 word | 784 | 9,479 | 43,739 | 933 | 2 | 2 | 7 |

三个 case 合计 18,765 个可达状态、85,916 条转移；这是分 case 计数之和，不是把不同 case 合成一个系统后的去重计数。三组都完整穷尽，没有碰到每 case 250,000 状态的保护上限；没有设 writer 次数或路径深度截断。

分别有 **2、168、138** 个可达状态必须使用 pending C 这一覆盖分支，单凭 dirty 或 installed heap 无法解释它们。因此该窗口并未被模型的原子化假设隐去。相反，写成 `Q_i=0⇒H_i≤L_i` 的二分不变量会误报这些合法状态。

分别有 **6、276、276** 个结束状态仍有当前 due 记录，也分别有 26、860、860 个结束状态留下 dirty 位。这些 due 记录均不再是未受 writer 修改的初始义务。结果正好限定了所证明的语义：本 phase 可以留待处理重叠的新更新，不能宣称全局 snapshot，也不能宣称结束时所有当前到期记录都已被删除。

## 4. 一般参数下的手工证明

以下论证适用于任意固定有限 `N≥1`、覆盖所有槽位且不重叠的 W 个 word mask、有序 deadline 域及无穷哨兵；它不依赖只有三种 deadline。它是模型作者的普通数学推导，尚无 Lean 或其他证明内核核验。

### 4.1 覆盖保持

初始化按不变量取值。writer 若赋入 `d≥L_i`，保留 L、H 和 C，所以原来的 heap 或 pending 证书继续成立，且 `L_i≤d`。若赋入 `d<L_i`，则把 L 降至 d，并在同一叶临界区内置 Q，直接由 dirty 分支覆盖。

叶修复把真实 D、L、C 置为同一个修复后值并清 Q，故 pending 分支成立。其他槽位的 dirty bit 不被这一 clear 改动。在安装前，writer 要么保持 `C_i≤L_i≤D_i`，要么因进一步降低 L 而重新置 Q。安装 `H_i=C_i` 后，原 pending 证书成为 installed 证书，或 dirty 分支已经成立。捕获 word、消费 residual bit、前移 cursor 均不破坏这些关系。

这正是同一叶锁内清位的重要性：若允许 writer 置 Q 后被一个未持该叶锁的过时 clear 覆盖，以上 writer 降低 L 的覆盖步骤便不成立。本脚本未另外构造此已知错误 clear 实现；它验证的就是同叶锁 clear 前提下的协议。

### 4.2 单槽位至多一次叶动作

每个 word 只捕获一次，其残余 bit 只消费一次，且每槽位属于唯一 word。因此每槽位最多参与一次 dirty 修复。所有 dirty 捕获与修复均在 root 阶段之前完成。

每次修复都在固定 c 下规范化，所以捕获到的 C 必为 `C>c` 或无穷。该 C 安装之前 cleaner 不作下一次 heap 决策。安装后 writer 又不能改变 H，因此已经 dirty 修复的槽位无法成为本 phase 的 due root。未经过 dirty 修复的槽位至多经历一次 root 修复，因为这次修复也永久消耗它在本 phase 中的 installed due key。

所以 d 个 dirty 槽位与 r 个 root 槽位互不重叠且各自不重复，得到

\[
d+r\le N.
\]

writer 可不断产生新的 due 记录，但只能使它们在真实 bitmap 中形成下一轮义务，不能恢复本轮已经消费的 installed due 库存。

### 4.3 有限 own-step 与预算调用

word 捕获最多 W 次，叶修复及其安装最多各 N 次，结束判断一次。故 `Kμ=W+2N+1`。令排名为 `Kμ-kμ`；writer 不改这个值，每个成功 cleaner 微步骤使它减少 1，在正确协议中它始终非负。每个非终止状态都有下一 cleaner 转移，所以只要 cleaner 持续完成自身步骤，本 phase 必在该有限步数内结束。

若每次预算调用最多 B 个微步骤，且每次未结束的调用确实完成 B 个步骤，则调用次数最多 `ceil(Kμ/B)`。若 API 把叶修复与安装合计成一个不可拆分的预算动作，才改用 `ceil((W+N+1)/B)`。这里没有建立实际运行时间上界；等待锁、分配、泛型析构、调度服务和具体堆更新成本均需另计。

若使用普通 indexed binary heap，叶安装的结构工作为 `O(log(N+1))`，完整 phase 的结构工作可写为 `O(W+(d+r)log(N+1))`。这是所假定数据结构的计费，不是本 Python 数组模型的实测复杂度，也不把锁等待视为常数。

N=0 没有进入枚举；若定义空 phase 为直接完成，则 W=0、微步骤仅一次完成判断。动态改变槽位数、迁移 word 或重建 heap 不属于本命题。

### 4.4 稳定初始 due 的完成

设同一初始记录的 `D_i≤c`，并且 writer 在整个 phase 中都不修改它。若初始 Q 为 1，该位不能被 writer 或其他槽位的 clear 删除；对应 word 捕获一定包含它，除非 cleaner 已经修复了该槽位。残余 snapshot 不被重置且必被消费，因此会访问并删除该记录。

若初始 Q 为 0，则初始覆盖给出 `H_i≤L_i≤D_i≤c`。该槽位的 installed due key 不能被 writer 改动；它只能由本槽位的修复消耗。root 阶段有限地消耗全部 installed due keys，所以也必删除该稳定记录。

若目标在一个 phase 的中途才产生，只保证下一个 cutoff 已覆盖目标的完整 phase 能处理这个稳定目标；当前残余 phase 加下一完整 phase 至多 `2Kμ` 个相应微步骤。这个推论另外要求跨 phase 保留真实 dirty / heap 覆盖，且后续 cutoff 覆盖目标。脚本只枚举一个完整 phase，没有枚举自动开始下一 phase 的 API；“两轮”是此处条件化的数学推论，不是新增机器验证结论。

## 5. 四个负对照与最短轨迹

负对照只用于证明前提不可随意删除，不是把错误归给当前 Rust 实现或 baseline。BFS 给出的最短性相对于各 case 的指定初态和已定义动作集；没有声称跨所有可能初态的全局最小反例。

| 删除的前提 | 最短轨迹（不计初态） | 观测到的首次违例 |
| --- | --- | --- |
| dirty 叶修复不处理 due，N=1，目标禁止 writer | capture；dirty 修复捕获 C=1；安装 H=1；root 修复 | 4 步后 `d=1,r=1>N` |
| 同 phase 可提高 cutoff，N=1，初始 D=3，目标禁止 writer | capture；在 c=2 修复并保留 C=3；安装；将 c 改为 4；root 修复 | 5 步后 `d=1,r=1>N` |
| writer 可直接安装 due H，N=1，从 root 阶段开始 | root 修复；安装无穷；writer 发布 due 并安装 H=1；root 修复 | 4 步后 `r=2>N` |
| 每次安装后重置 cursor 并丢弃 residual snapshot，N=2，W=1 | capture；修复槽位 0；安装并重置；再次 capture | 4 步后捕获数 `2>W` |

第三个负对照特意把 writer 的 deadline 选择限制为 due。这已经足以打破库存界，又避免额外引入“writer 将 H 提高但保留陈旧 L”对更强 `H≤L` 证书的影响；因此其首次失败确实是叶动作计数，而不是另一个未说明的协议变更。

前两个反例没有证明永久饥饿：它们证明的是 `d+r≤N` 的前提必要性。第四个最短计数反例甚至不需要 writer；要证明无限进展失败，还需下面可重复的执行。

### 两个经过逐步核实的可重复循环

**重置 cursor 的稳定目标饥饿。** 初态两个槽位都 due、两个 installed H 都为无穷、Q 为 `11`，稳定目标是禁止 writer 修改的槽位 1。循环为 capture 当前 word，dirty 修复槽位 0，安装并把 cursor/residual 重置，再由 writer 将槽位 0 重新发布为 due。四步后全部操作状态回到初态；每圈增加三次 cleaner 微步骤和一次 writer 更新，槽位 1 始终未被访问。两方都得到无限服务，目标仍然饥饿。

**writer 恢复 installed due 库存。** 单槽位从 root 阶段开始，执行 root 修复、安装无穷、writer 重新发布 due 且安装 H。三步后全部操作状态回到起点；每圈增加一次 r 和两次 cleaner 微步骤。该循环证明 R 没有仅依赖 N 的上界，单槽位本身没有一个跨循环稳定的记录，不应把它描述为稳定记录饥饿证明。

脚本逐条验证循环动作确实由转换函数允许，并比较循环首尾操作状态完全相等。比较只删去 `dirty_repairs`、`root_repairs`、`captures` 三个 ghost 计数；这些计数不参与转换选择。因此可以任意重复循环，而不是把长但有限的轨迹当作无限行为。完整首尾状态和每步动作保存在 JSON 中。

## 6. 复现与仍未证明的事项

运行固定输入：

```sh
python3 -B research/math-physics-round2/models/phase_inventory.py
```

脚本先已落盘，再运行枚举。每个 case 完成后立即输出状态；若达到保护上限，输出 `state_limit_reached_incomplete`，整体失败退出，不能被误报为通过。负对照记录统计包含首次违反边界的后继状态。主结果文件的 `source_sha256` 对应最终脚本内容；读者应同时核对该字段与源码。

仍然没有证明：

- Rust 内存模型、弱内存执行、`RwLock` 公平性、同 word 原子 RMW 的实际实现、panic 或 Drop 行为。
- `u64` 边界、相等 cutoff 的独立有限类别、任意多个有序 deadline 的完整状态空间。三值枚举不是对所有 `u64` 执行建立了双模拟；一般有序域结论依赖第 4 节另给的证明。
- 自适应全叶重建路径、动态扩缩容、多个 cleaner、真实预算 API、完整 key/value 引擎、事务可见性、持久化或后台线程服务协议。
- CPU 成本、吞吐、尾延迟、物理内存占用或硬件隔离。状态计数不是性能数据。
- 原创性。固定批次库存、单调 cursor、两轮处理、分步排名与保存调用状态已有直接计算机科学先例，见 NEXT_QUESTIONS 的文献审查。

**本步可提交的结论是限定协议的正面计数与覆盖证据，以及删除四个前提时的具体反例。** 它支持把 private-heap phase 保留为有限预算的已知方法对照，尚不足以批准新的 Rust 架构、声称普遍算法突破或合并主分支。需要由未编写该模型的审查者核对状态转换、证明前提和输出后，再决定下一步。

同日后续：根代理已另行完成源码审读与字节一致的独立复跑，结果见
[PHASE_INDEPENDENT_REVIEW.md](PHASE_INDEPENDENT_REVIEW.md)。该记录与本作者
分析分开保存，未把有限模型升级为 Rust 内存模型或原创性证明。
