# #34 第五轮：原生身份、联合物理证书与完整路径反证

日期：2026-11-29（Asia/Shanghai）。本文件所在提交是本轮结果检查点 R4。

**本轮完成了新的数学连接、七种顺序原型模式、三次源码固定后的硬件反馈与反例闭环，但没有建立超越领先动态字典的整体性能优势。** 指针物理排列确实能携带未来路由信息，查询可以不解码该信息；然而已实现的表示维护成本仍高于同布局显式位对照。把“节省一次原生读取”直接当作速度收益，已被完整路径实测否定。

所有工作在独立分支 `research/34-identity-projection-round5`，仅修改本研究目录。主分支未合并，其他研究分支只读。本文中的“通过”指所列数学模型、语义检查或探索性实验契约通过，不等于通过 #35 的正式硬件验收，也不等于获得外部独立审稿认可。

## 1. 恢复与继承的范围

| 固定成果 | 固定 commit | 继承的有效内容与边界 |
|---|---|---|
| #34 第四轮 | `1778a60935b851e463d02cc05b3a7b50d20b8fd3` | 四行原生表示、区域证书、完整路径硬件反例；局部有界移动不消除全局定位与证书维护成本 |
| #26 | `9ab062fb5cf074a67ec35a49772ce7c636f48e9d` | 79 状态零来源物理族、任意有序 residue 的 exact-identity lift、容量四与至多两次直接幸存者转移；全局无序乘积仍可能扫描，强制全局稠密有序仍可能大量移动 |
| #28 | `16a49082ccec43d00c354bae1e640487ecfb5a52` | Graver／Hall／类型几何与存在性—finder 分离；不能把存在短移动见证当作免费找得到见证 |
| #32 | `c6e756f72f40f74ea821a45642817abc6c10715a` | 物理事件与依赖路径的计费方法、实际硬件否定证据 |
| #33 P | `f0c662d9da699985c03b158c7d0ae39c21e8d9f7` | 串行 Release 安装、Acquire 首读、后续 Relaxed 验证与不重复完整词的 prefix 论证；原生寿命与通用并发地图仍未自动解决 |

来源清单见 [FROZEN_INPUTS.json](FROZEN_INPUTS.json)。本轮源码顺序为：R1 `1f792de485078c8c6d20e5fbab398bb5e1830ddf`；R2 `eebc84266b024631b0f0bb3d098c53e8f38a846f`；R3 `e3044069ffa13af9d0ee42740cb25db460f3d146`。每次计时在相应提交的 detached checkout 中运行，后续修改不替换历史测量。R4保留数据、修正数学前提并整理报告，不修改 C3 的绑定运行源码。

## 2. 从物理观察而非抽象 probe 出发

完整原型在此 64 位目标上使用一个 256 字节、64 字节对齐的 tile：第一行是 24 个 u16 descriptor（48 字节）、一个 overflow owner（8 字节）、一个标量词（8 字节）；其后三行各有八个 `Option<Box<Node<K,V>>>`。普通查询比较全部 24 个 descriptor；源码使用三段 SSE2 u16 比较及 mask 合并，再按候选访问 owner 和原生节点。编译器可重组这些操作；已检查的 R2／R3 机器码采用 128+256 位 operands，不能把源码三段比较说成三次实际 load 或三次 Cache Line fill。原生 key、缓存 full hash、value 与 overflow link 另存，不计入这四行。

这迫使成本模型区分三个层次：静态占用哪些行、某次程序逻辑上读取／写入哪些字段、该运行实际退休了哪些访存及发生哪些一致性事务。只有前两层目前可复核；PMU 不可用，不能把逻辑计数写成 cache miss 数。

对命中，hash→tile→候选→owner→native→完整 equality／value 有实际地址依赖；依赖查询的下一把 key 又由本次 value 决定。对负查询，header 无候选只能排除 main，仍须排除 overflow。对增长，可以流式读取多个 tile，原生 hash 读取有机会并行；它与单条依赖查询中的随机 pointer chase 不能赋予相同固定成本。

写入还要计 descriptor 与 owner 的关联更新、源槽清理、新目录初始化及分配。并发下共享 header 可能成为写所有权与失效传播的热点；同一条 Cache Line 不是多词原子快照。R2 实际 ELF 中出现的整 tile 栈暂存进一步说明：源代码中“移动一个 owner”不等于机器仅执行一个指针 store。具体模型见 [PHYSICAL_COST_MODEL.md](theory/PHYSICAL_COST_MODEL.md)，汇编证据见 [R2_BINARY_REVIEW.md](review/R2_BINARY_REVIEW.md) 与 C3 审查。

### 当前候选的完整路径

| 路径 | 可由紧凑表示直接决定的工作 | 仍必须支付的工作 |
|---|---|---|
| main 负查询 | tag／class 不匹配可直接排除 main | 计算输入 hash、header 读取、overflow 排除或遍历 |
| 精确命中 | lane 位置给出 owner 槽；无独立逐 key Locator | owner→native 依赖、cached hash／完整 key 比较、value 读取 |
| 合法局部移动 | eligibility projection 给出残量图；计数给出边界 | 找到／解码见证、owner 与 tag 写入、源槽清理 |
| 投影内的分裂 | 旧位置与保留位给出 child | 新目录分配初始化、读写所有 owner／tag、spill 路由 |
| 并发发布 | 有条件地复用查询已读的证书词 | 原子观察、版本不重复、验证／重试、coherent prefix、原生寿命 |

## 3. 三个数学连接与一个强反例族

### 3.1 当前查询与移动见证的共同细化

给每个对象定义可落入的 owner region 集合 `E(u)`。令紧凑投影同时编码 `E(u)` 与 query fingerprint，并让 lane 与 owner 槽有固定算术对应。则该 header 同时确定候选 mask、空槽、残量图全部边与移动见证。完整 key equality 仍在原生节点上执行。

对 r 个 region，每个容量 c，最短增广路径至多移动 r−1 个幸存 owner；BFS 在此家族内达到最少 endpoint 移动数。若搜索失败，可达 region 集合 R 全满，且其中每个对象的合法去处均在 R 内，给出 `c|R|+1` 对象只能进入 `c|R|` 槽的不可行证书。全局到该 tile 的对象集合最少 spill 数为

`D = max_A ( #{u : E(u) ⊆ A} − c|A| )_+`。

这把 #28 的存在性论证落实为可从 header 构造的具体 alternating path／saturated cut。匹配、Hall 与这类基本变换本身是经典数学，不宣称新发明 Graver 理论。结果只约束固定局部 region 系统；任意类型语法或无限 region 不继承常数界。

两个边界决定成败。第一，插入不可行证书不等于 key 不存在证书，overflow 仍须处理。第二，若查询本来就读所有 lanes，强制 placement 限制可能只制造移动和 spill，而没有节省必要观察。故无约束 `free_eager` 用满 15 个 filter 位，是比“也保留三位无用 eligibility”的弱对照更重要的控制。

首个 `joint` 家族使用四种等概率 role，descriptor 的 12 个专用 fingerprint 位另加 role 中的两位区分信息，理想条件下是 14 位总辨识信息，不能错算成仅 12 位。详见 [PROJECTION_CLOSURE.md](theory/PROJECTION_CLOSURE.md)。

### 3.2 当前投影充足不等于对未来容量变化封闭

初始 tile 使用 hash 的低 b0 位，保留 `T=(h>>b0) & (2^t−1)`。要求 `b0+t≤w`。在已完成 d 次二分后（`0≤d<t`），下一次二分的 child 位就是 `(T>>d)&1`。因此在窗口内可以搬运 owner／tag 而不读取 main 原生节点的 hash。

代价不是零：增长后的当前 tile 已固定 T 的低 d 位，剩余区分信息只有 t−d 位。在明确的独立均匀、且 admission 不选择剩余 fingerprint 位的模型下，n 个 main 对象的平均 false candidates 为 `n/2^(t−d)`。eager 对照实际可用位数是 `min(t,w−b)`，其平均为 `n/2^min(t,w−b)`；只有 `b+t≤w` 才能写成 `n/2^t`。

固定可访问的其他状态，若未来 route 与 query class 独立取遍 `2^d × 2^f` 种组合，单个可自解码 tag 至少要区分 `2^(d+f)` 个状态。物理排列、空位、地址顺序和额外计数可以提供其他信息来源，此计数论证不禁止这些联合编码，更不是所有字典的全局下界。

R3 交叉审查发现原稿遗漏了 eager 的有限位宽条件；例如 `w=4,b0=2,t=2,d=1` 时 `(h>>3)&3` 只有一位随机信息。R4已修正，并限定“耗尽后下一位不同”的反例必须仍存在下一 hash 位。保留窗口的 split 定理与本次实际参数不受此勘误影响。详见 [FUTURE_REFINEMENT.md](theory/FUTURE_REFINEMENT.md)。

### 3.3 用真实原生地址连接 #26 的隐式表示族

指纹相同甚至 full hash 相同的 live 对象，其非零大小原生 Box 仍有不同地址。只比较这些地址的次序，不从整数重建／解引用指针，就能把 #26 的任意有序 residue 定理移到真实原生身份上。tag 作为不透明载荷随 owner 一起移动；key／value 不搬动。

四槽独立组可在零到四占用下，为每个 owner 编码任意一个未来位。插入／删除局部至多两次幸存者直接入空槽转移。唯一地址子族有 46 个规范状态；六个四槽组覆盖 24 个位置。普通查询读显式 tag 并直接定位 owner，不解码这个未来位；split 本来就要读 owner，此时才解码地址排列并消费该位。窗口用尽或适当 shrink／refresh 时重新读取原生 hash 并重编码。

“容量四最小”只对固定满载 pointer multiset、无其他可变信息、仅允许排列的合同成立：必须有 `m!≥2^m`，m≤3 不成立，m=4 才可行。它不是包括 pointer tagging、额外词或空槽在内的全局下界。

全表删除若还触发 spill promotion，先修复删除组、再执行一次插入组修复，合计最多四次幸存 owner 转移再加被提升对象的放置，不能把局部两步界偷换成整个 remove 两步。overflow finder 仍可能扫描链。完整边界见 [POINTER_ROUTE_FAMILIES.md](theory/POINTER_ROUTE_FAMILIES.md) 与 [POINTER_INTEGRATION.md](publication/POINTER_INTEGRATION.md)。

### 3.4 三位排列的容量成立，便宜维护并不随之成立

m 槽、n 个不同原生身份的可区分注入布局数为 `P(m,n)=m!/(m−n)!`。给每个 live 身份独立编码 b 位，在所有占用下都存在足够布局，当且仅当 `m!≥2^(bm)`。必要性来自满载；充分性来自递减因子序列的前缀平均对数不小于全序列平均，故 `P(m,n)≥2^(bn)`。

这只是容量定理。一个可执行构造按地址排序身份，将 b 位消息视为注入排列的序号，并做 rank／unrank；任意更新均可重新编码，幸存身份改变位置至多 m−1，但执行交换环可能还需临时转移。b=3 最小 m 为 20；m=24 有约 79.04 位满载排列信息，可容纳 72 个独立 label 位。

Rust 原型在相同 tag 与真实 Box 上验证了这一构造。本次 20,000 次原生操作中，有 19,903 次改变超过两个幸存 owner；单步最多 23 个身份变位置、29 次实际幸存者转移。这是此规范构造及该轨迹的反例，不是所有三位表示族的移动下界，也不是不可优化的 CPU 下界。

强对照推翻了“72 位显式字段必然让四行变五行”的推理：按八个 class 保持物理连续块，八个五位 count 共 40 位即可与 48 字节 tags、8 字节 overflow owner 一起放进原有 64 字节 header。插入最多移动七个边界 owner，删除最多八个；每个旧位置落在所属 class 新合法区间外的幸存身份恰移动一次，所以在这个固定分组家族内达到最小幸存身份移动数。不存在跨家族逐操作支配：已有例子中排列零移动而分组需一次。

令 `C=Σ c_i·32^i`、`R=Σ 32^i`。因总人数最多 24，`C·R` 各系数小于 32，无进位；低 40 位恰是全部 prefix counts。一个词因而给出：候选区间、main class 为空的负证书、合法移动边界、未来三次 split 的 class。分裂按 `g&1` 选 child，余下 class 为 `g>>1`，对应 even／odd count 子序列。查询和新插入必须同步使用消费后的剩余 class 位宽，不能在新目录边界重新取三位；审查记录了那种误用导致 false miss 的具体 hash 反例。原生 hash 可在前三次 main split 中省读，但该全局集成尚未实现。

这个统一很适合作为物理对照，却不能冒称原创架构。VQF mini-filter 与 Prefix Filter pocket dictionary 已有分组 quotient、占用编码、区间恢复、SIMD 过滤；后者还讨论 SIMD 先行的 lazy negative cutoff。八类、最多 24 条记录的一元占用头至多 32 位，比当前 40 位更紧凑，也无需第五行；它未在本轮计时。这里保留的是精确原生对象的 recourse 证明、特定 carry 条件、split 组合与反例，全球原创性尚未建立。详见 [GROUPED_ROUTE_CONTROL.md](theory/GROUPED_ROUTE_CONTROL.md) 及 [GROUPED_QUOTIENT_PRIOR_ART.md](review/GROUPED_QUOTIENT_PRIOR_ART.md)。

## 4. 顺序语义与强对照

统一使用 Rust **1.100.0**（rustc `0ef1bc386059596dada8fb65b50425aab2ea637a`）、Edition **2024**。完整 map 以任意 `Hash + Eq` key、非 Clone value、稳定 native allocation 为合同；查询返回借用，替换保持节点地址，删除返回真实 value，扩容／移动不复制存活 key 或 value。cached hash 不替代完整 equality；任意全 hash 碰撞由显式收费的 overflow 路径保存。

实现包含 insert／get／remove、reserve、shrink、refresh。Hash／Eq 回调在结构修改前完成；原生寿命、地址稳定与析构被测试。这里的 Zero-Copy 指存活原生对象不随索引重排复制，不意味着初次插入、返回被删除 value 或输入 hash 完全无数据读取。没有原生并发读写、TTL、事务、持久化或故障恢复实现。

七个 map 模式是 `joint`、`node_role`、`free_eager`、`free_window`、`pointer_window`、`explicit_window`、`pointer_compiled`。独立 Swiss 控制使用 hashbrown 0.17.2 原生 `HashTable<Box<...>>`、相同 hasher 与逻辑轨迹、cached hash、原位替换。既保留相同 Node 的控制，也加入不携带无用 overflow link 的 `swiss_lean`。因此不会强迫成熟对照支付候选专属的节点开销。

在 262,144 条记录的 C3 初始条件中，tile 候选请求目录 4 MiB、节点 14 MiB；lean Swiss 约 4.5 MiB 目录、12 MiB 节点。两者容量增长策略不同，均完整记录；这不是相同物理字节预算实验。上述只计请求的字段／分配大小，不含 allocator metadata、RSS/PSS 或保留内存。编译控制器另外有 2,538 字节不可变表 payload，以及需要计费的代码和临时状态。

## 5. 数学—原型—实际机器的三次交替

### C1：省下大量迁移原生读取，完整路径却变慢

R1固定源码完成 small／large／64、256 字节 key 三组实验，共 **1,200 timing rows + 150 census rows**。n=262,144 的完整增长中，eager 读取 294,894 次 migration native hash，window 只有 2,987 次，少了 **291,907** 次逻辑读取。但：

| 工作 | eager 中位数 [最小, 最大] | retained window 中位数 [最小, 最大] | 单位 |
|---|---:|---:|---|
| 从空增长的完整插入 | 61.492 [56.689, 66.973] | 107.442 [104.736, 138.319] | ns/插入 |
| 增长后的负查询 | 20.362 [18.298, 26.288] | 175.889 [151.825, 1119.063] | ns/lookup |

此时 window 只剩一位有效 filter。插入本身还要查重，因此不能只衡量 resize 内循环。逻辑原生读取减少不推出整体速度提高。2,097,152 条记录的轮间波动尤其大，不据此给总体排名。所有来源、范围与复算结果见 [EXPERIMENTS.md](EXPERIMENTS.md) 和 [C1 审查](review/C1_MEASUREMENT_REVIEW.md)。

### C2：原生地址隐式位与同布局显式位直接比较

R2固定源码完成六种控制、六轮平衡顺序、16,384／262,144／1,048,576 三个规模，共 **864 timing rows + 162 census/query-census rows**。大规模预留后的单次 `reserve(n)` 强制使用此前编码的第一位；从空增长时第一位很早被消费，不能把很晚的 filter 差异归功于隐式编码。

n=262,144 时，pointer 与 explicit 都通过 projection 路由 261,198 个 main 对象，只为 946 个 spill 读 native hash。原始 pointer 控制器的删除重插约 800.894 ns/对，同布局 explicit 为 70.247 ns/对。分裂摊销成本分别为 36.399 与 13.087 ns/常驻条目。这里初始预留构建尚未计时，所以后续 C3 把它纳入。

实际 R2 ELF 审查还发现：`old.into_iter()` 导致大块 tile 栈暂存和一次 312 字节 staging memcpy。这是可消除的实现成本，不是表示族固有定理。R3统一给所有模式改成 `iter_mut()` 与原位 owner take；不得跨源码直接借用 C2 的控制时延。旧数据完整保留。

### C3：编译同一个有限控制器，重新计入全部路径

R3将唯一地址族的 46 个规范状态和与原始控制器完全一致的 tie order 编译为 2,538 字节 immutable tables，保留旧控制器。所有合法规范请求、两个地址字母表及 4,000 次真实 Box 地址／复用都验证两者选择同一计划。此等价性是“相同具体地址状态与请求→相同计划”；不同 benchmark 运行的 allocator 地址可能不同，不能宣称它们有逐步完全相同的实际移动轨迹。

R3固定源码重新测量五种控制、五轮平衡顺序、两个规模，共 **450 timing rows + 90 census/query-census rows**。下面是 n=262,144 的全部轮次中位数与 `[min,max]`，无挑选最佳轮次。

| 实现 | 初始化 ns/条 | 删除重插 ns/对 | 单次 reserve 总耗时 ms | 分裂摊销 ns/常驻条目 |
|---|---:|---:|---:|---:|
| `free_eager` | 44.612 [42.510, 103.618] | 92.356 [88.046, 97.183] | 6.571 [5.669, 9.309] | 25.068 [21.627, 35.511] |
| `pointer_window` | 311.896 [305.256, 339.626] | 868.955 [858.631, 988.343] | 10.654 [9.754, 11.727] | 40.641 [37.209, 44.734] |
| `pointer_compiled` | 94.183 [86.447, 168.967] | 278.932 [272.230, 306.875] | 4.718 [4.228, 6.058] | 17.997 [16.130, 23.110] |
| `explicit_window` | 46.124 [45.276, 58.542] | 92.650 [82.802, 98.888] | 4.053 [3.928, 4.814] | 15.459 [14.984, 18.365] |
| `swiss_lean` | 40.354 [32.123, 49.904] | 83.410 [74.021, 119.827] | 3.419 [3.022, 4.019] | 13.043 [11.528, 15.329] |

初始化包含目录 reservation 和每个 native node 的分配／插入；incoming key/value 构造已在所有控制的时钟外等同准备。churn 包含删除、释放、查重、分配与插入，一次单位是一对 delete+insert。reserve 的原始观测单位是一次完整调用；右列只是该调用除以 n，不能作为点操作 latency。

| 实现 | 命中 ns/次 | 负查询 ns/次 | 依赖查询 ns/次 | 分裂后负查询 ns/次 |
|---|---:|---:|---:|---:|
| `free_eager` | 34.974 [29.373, 35.741] | 21.736 [20.377, 24.633] | 118.986 [113.609, 126.118] | 22.562 [18.030, 23.124] |
| `pointer_window` | 31.852 [29.939, 50.700] | 20.051 [18.819, 24.374] | 122.712 [101.305, 135.229] | 24.458 [23.068, 37.857] |
| `pointer_compiled` | 36.998 [29.520, 58.983] | 23.423 [17.718, 32.345] | 121.766 [107.868, 131.442] | 23.906 [21.979, 31.130] |
| `explicit_window` | 31.359 [30.326, 37.126] | 22.077 [18.442, 26.127] | 117.887 [114.056, 125.349] | 19.453 [19.132, 31.233] |
| `swiss_lean` | 26.022 [23.256, 29.400] | 17.346 [14.795, 21.479] | 115.392 [101.155, 133.566] | 19.774 [17.273, 20.950] |

编译控制器明显改善了初版动态搜索成本，仍未赶上 explicit 或 lean Swiss 的完整维护路径。其分裂中位数低于 eager，但初始化和持续 churn 更贵；当前合同没有因此得到整体优势。不能仅由一个更快的 split 宣称突破。

C3独立 census 还显示：分裂后 eager、pointer、compiled、explicit 都在 262,144 次 negative queries 中遇到 **68 个 main false candidates、零 spill candidates**。它们的 elapsed query 差异不能归因为候选数更少。静态汇编确认所查 u64 COUNT=false 的 reserve 路径已无旧 312 字节 staging memcpy，projected main 分支绕过 native hash，而 fallback 仍读 native hash；此证据不提供退休周期或真实 cache transaction 归因。

全部数值来自 [C3 summary](results/c3-native-compiled/summary.json)，完整 raw rounds、source/binary/data hashes 在同目录；复核见 [C3_MEASUREMENT_REVIEW.md](review/C3_MEASUREMENT_REVIEW.md)。

### 三位表示的独立本地实验

另一固定源码实验使用 256 字节 tile、24 个 64 字节原生对象，两种表示、两个 footprint、六轮交替顺序，共 **72 CSV rows**。4096 个 tile（98,304 个 native records）的结果为：

| 本地表示 | 初始化 ns/条 | 路由解码 ns/条 | 删除重插并改变 class ns/对 |
|---|---:|---:|---:|
| `permutation3` | 804.474 [776.400, 908.922] | 10.905 [9.803, 12.117] | 3782.644 [3645.954, 4029.843] |
| `grouped40` | 51.842 [41.344, 81.314] | 1.446 [1.286, 1.747] | 47.554 [44.270, 53.177] |

这是初始 mixed-radix 全局重编码构造与 grouped40 的本地状态维护实验。decode 是重复批量路由解码，不是完整 resize；churn 是同一 serial key 重插时改变独立给定的 class，不是 deterministic-hash map churn。计时 lookup 使用相同 scalar tag 搜索，未启用另外验证的 class 区间 helper，因此它也不是 SIMD negative-query benchmark。初始化包括分配，churn 包括析构／再分配，最后全部对象销毁在这几个 timer 之外。

这些结果说明此已实现构造成本很高，并推翻 naive 72-bit 显式字段的比较动机；它们不能证明所有三位隐式族都必然慢。无全局目录、overflow 与并发的 fixture 也不能用来声称一个完整新字典胜出。见 [local manifest](results/c3-local-three-bit/manifest.json)。

## 6. 与 P 并发算法的兼容性：得到的是条件定理

新的推导把 P 的固定观察扩展到**自适应但完整验证的查询 cover**。在单 writer 的 Release 总安装序列中，读者对每个实际访问地址第一次 Acquire 采样并缓存；所有分支只依赖这些首次样本；全部首次采样结束后，对每个已访问的完整 atomic word 做 Relaxed 重读验证。若完整词在所允许寿命内不重复，且地址／原生数据寿命安全，则接受的整条自适应轨迹等于某个 writer prefix 上的轨迹。

证明选择已读来源中最新的安装 Wm。Acquire 加 writer 顺序使 Wm 以前的安装 happens-before 所有验证读；coherence 禁止验证读回到 prefix 内最新安装之前；数值相等加 nonrepetition 锁定第一次样本的精确来源。再按确定性查询分支归纳，即得到与该 prefix 相同的路径。该结果不额外需要一个全局 version 词，但每个访问词仍要 provenance、首次读、记录和验证；并没有免费并发观察。

另一个必要条件是：若两个合法 coherent 状态只差一个 commit word，且某些查询答案改变，那么该词必须在这些查询提交前、提交后实际 cover 的交集中。相同 Cache Line 不够，必须是查询真正观察到的那个原子词。表示移动时逻辑值没改，此条件可能平凡成立，但旧路径→新路径的 false miss 仍需单独解决。

在读取 class 区间的查询中，grouped count word 同时参与边界计算，因此可能兼任局部发布观察位置；若采用 SIMD-first 的 lazy negative cutoff，某些路径可能根本不读 count，不能继续假定它在所有相关提交 cover 中。40 位 count 外剩余 24 位可以讨论 generation。不过原始 count 会 ABA，24 位 generation 会回绕，owner/tag 移动的中间 prefix 未必可解码。P当前 bounded scalar payload 也不能凭声明装进任意 native pointer、full hash 或完整 key。Box 在顺序 `&mut self` 下可唯一转移，不能在并发中复制成两个拥有同一对象的 Box。

本轮保留了 missing validation、release-only seal、ABA、rolling validation、先删旧路径、原生寿命缺口等反例。**没有把此条件定理当作已实现的原生并发 map，没有弱化 Rust 数据竞争约束，也没有把 SIMD 普通读当作多词原子快照。** 详见 [COMPATIBILITY.md](publication/COMPATIBILITY.md) 与小模型 receipt。

## 7. 验证、勘误与硬件证据等级

| 检查 | 已验证范围 |
|---|---|
| 完整 map | 16 个库测试；七模式共 168,000 次差分操作；严格 all-target Clippy 与 fmt |
| 精确性与寿命 | full-hash 碰撞、任意变长 key、non-Clone value、地址稳定、析构计数、Hash/Eq panic staging、window exhaustion／shrink／refill、spill promotion |
| 局部投影 oracle | 109,375 个插入请求，与独立 assignment solver 比较；12,870 Hall cases；19,260 route refinement cases |
| 编译 quartet | 46 规范状态的合法请求、独立地址重标号、4,000 个真实 Box 操作精确计划等价 |
| 三位容量／分组 | 125,672 个独立枚举注入；72 容量模型；100,008 prefix-count vectors；每族 20,000 原生操作 |
| 完整地图 timing | C1 1,200 + C2 864 + C3 450 = **2,514 rows** |
| 独立 census | 150 + 162 + 90 = **402 rows** |
| 本地表示 timing | **72 rows**，与完整 map 结果分列 |

每次 campaign 的 manifest 记录精确 source SHA、所用源文件 SHA-256、compiler、binary SHA-256、命令、CPU affinity、输出 hashes、全矩阵及完整轮次；timing 使用 COUNT=false，census 在之后的独立进程使用 COUNT=true。执行时不同时运行其他实验或编译。

环境报告 Xeon Platinum 8573C、64 字节 cache line，允许 pin CPU0；这是共享 guest，不能证明底层物理 CPU 独占。cycles/instructions/cache misses/branch misses PMU 打开失败。批量平均的 P95/P99/P99.9 不等于单请求服务尾延迟；未保存的 batch 内原始样本不能事后复算其分位数。正式硬件 gate #35 没有被绕过。

审查包含多代理交叉检查与 root 复核，作者身份在审查文档中披露；它不替代外部独立审稿，也不授权合并 main。本轮显式纠正 eager finite-width 前提、role 实际辨识位数、指针完整 remove 的四次 transfer 上界、allocator 地址导致的不同移动轨迹，以及 grouped 先行成果边界。历史 source-bound 数据未被重标记或删除。

## 8. 下一轮应检验的窄问题

本轮应冻结的判断是：**信息可编码、局部移动短、查找不解码、分裂省原生读，这四件事同时成立，仍不足以带来完整动态字典优势。** 还缺一个能够真正删去实际计算、依赖或一致性事务的关系。

后续可执行的问题按证据约束收紧为：

1. 搜索以 query 已经必须观察的物理顺序／词为身份来源的表示族，使 future-route 或移动见证的解码复用已有比较，而不是追加 pointer ranking。先在固定四槽或更小硬件块上给出 closed-family 证书，再生成最小控制器；保留同布局显式位、free placement 和成熟 native Swiss 对照。
2. 将跨容量转换纳入表示族而不是单独做 rehash：明确每个阶段携带哪些未来信息、何时需要新原生读取、filter 何时退化，计算完整 build/churn/resize/query 的代价。不能把 tiny-first-split 的 epoch 调整包装成隐式排列收益。
3. 对任何联合证书与 P 的组合，先证明每个发布 prefix 的 exact 查询语义、query cover 的重合与 native 寿命，再测原子加载、验证重试和 cache-line ownership。40／32 位 count 头只是已有分组控制，不能通过给它加版本就宣称新并发算法。

三位规范排列没有便宜动态 controller 的证明；grouped 的全局集成、exact overflow 的低依赖排除、并发多 writer 发布、native reclamation、重叠 resize、TTL 与持久化仍是未解工作。不能把这些缺口藏在“之后工程化”中。恢复执行入口是 [RESUME.md](RESUME.md)；本轮无后台实验遗留。

## 主要先行成果与证据入口

- [Prefix Filter 作者 PDF](https://www.cs.tau.ac.il/~mad/publications/vldb2022-pf.pdf)，§5.1 grouped quotient／occupancy，§5.2.2 SIMD-first lazy cutoff；它的完整 filter 是 incremental，不能拿来假装支持本轮全部删除语义。
- [VQF DOI](https://doi.org/10.1145/3448016.3452841)，mini-filter 与动态 SIMD filter；具体重叠见本目录 prior-art review。
- [Quotient Filter 原论文](https://arxiv.org/pdf/1208.0290)，quotienting、动态组合与 resize 的先行背景。
- [MemC3](https://www.cs.cmu.edu/~dga/papers/memc3-nsdi2013.pdf)，partial-key 迁移与并发 relocation false miss；[Cuckoo Filter](https://www.cs.cmu.edu/~dga/papers/cuckoo-conext2014.pdf)，fingerprint 同时参与过滤与迁移。
- [PRIOR_ART_AND_CONTROLS.md](review/PRIOR_ART_AND_CONTROLS.md) 分别记录已知技术、项目内推导、尚未确立的原创性和必要强对照。本文不把关键词检索未找到等同于不存在先行成果。
