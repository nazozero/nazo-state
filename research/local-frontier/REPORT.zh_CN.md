# 第六轮：按必要成本选择局部发布与原生生命周期路径

## 1. 结论与已执行的方向修正

**保留实际 Baseline 作为通用默认；保留最小 Inline 候选用于进一步验证明确的纯读热点和独立写入场景。** 本轮已按用户的修正，将“最低必要计算成本与最佳实际性能”置于最高优先级。原创性、理论统一和延续旧构造不再构成保留一个实现的理由。

这不是只修改研究措辞。先完成真实原生、多写者、热点及长尾对照，确认额外能力的代价，再删除它们：从具有精确对象投影的 Node 方案，退到较简单的 Scoped 公告，最后直接保留 Baseline 的 inline `Record<K,V>`，删除每值 Node、额外间接访问、投影权限和 Death 状态。最后一个实现的核心变化集中于本地读写准入，研究接口仍要求固定 participant，并非完整 drop-in 替换。

结果具有明确边界：Inline 的纯读和不同分片纯写有收益；普通混合负载中，写吞吐上升而读吞吐仍显著下降；热点四写者的墙钟吞吐小幅增加，却消耗更多 CPU。它不构成通用替换。更复杂的 Projected 暂留为暂停读者与精确所有权的能力见证，没有证据要求普通操作承担其成本。

本轮仅修改 `research/local-frontier/`。生产源码、上一轮 P、F/Q 固定成果均未修改；没有合并 main。以下“必要”是给定 API 下的语义或所有权障碍，不是通用指令数、cell-probe 或硬件最优性证明。

## 2. 恢复来源及可核查证据

| 对象 | 固定来源 |
|---|---|
| 实际 Baseline / main | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| #33 上轮 P 恢复点 | `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` |
| Q 固定输入 | `b2d44bb17dd83dab6396c24504306b1cb71eec11` |
| F 固定输入 | `1913b57fa0e561acf9b83e95c1f75e26e9434886` |
| 本轮独立分支 | `research/33-local-frontier-round6` |
| 首次完整原生实验源码 / 数据 | `e6365ab504eba8e254b7bf10d09a447700c22b2b` / `987f4b4e1b7fcd80739bcd702642e61c311b71d0` |
| 最小 Inline 实验源码 / 数据 | `64a6e84822312dd063ddc85bf4a1267eb6d156f1` / `98466791c8bf957151604f7786b564a4ac48e89e` |

契约依据为固定 Baseline 的 [`docs/semantics.md`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md) 与 [`src/store.rs`](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs)，独立审查见 [CONTRACT_AND_COMPATIBILITY](review/CONTRACT_AND_COMPATIBILITY.md)。两套完整测量分别见 [首轮报告](sources/MEASUREMENT_REPORT.md)、[Inline 报告](sources/INLINE_MEASUREMENT_REPORT.md)，不能跨二进制拿旧 Baseline 数字作因果分母。

## 3. 第一性原则：哪些工作真的必须支付

### 3.1 普通契约比完整历史快照小得多

Baseline 的普通 `read` 只在一次 `FnOnce` callback 内借用原生值；结果不能携带该借用离开。`update` callback 执行一次，接口不接受为了乐观冲突而重放 callback，也没有新增 `Conflict` 返回。`insert/remove` 同步交付拥有所有权的旧值；把结果改成未来提取的 ticket 会改变契约。

事务声明完整、互不重复的 key 集合，包括最终返回 Keep 的读取依赖和不存在的 key。全部依赖获得保护后执行一次 callback，所有变更完成后才开放任一相关分片。全局完整快照、跨操作保留旧 `ValueGuard`、整份 expected-View 身份比较属于 C4 的更强研究 API；普通 Baseline 没有这些要求。`resident_len` 也明确不是跨分片原子快照。

**Baseline 本来就没有每次更新的全局 Root CAS 或 O(N) 平面元数据重建。** 这些是 C4 表示及完整 View 语义的代价。取消普通操作不需要的能力，可以合法舍弃它们，但不能将此写成首次修复 Baseline，也不能把两种不同 API 的吞吐直接排名。

| 操作 | 必须满足的义务 | 不由该义务推出的成本 |
|---|---|---|
| 点读取 | 正确查找/不存在判断；目录无数据竞争；callback 内借用有效 | 全局快照、历史 Root、复制整个 V、每值 Arc |
| 无期限读取 | 正确借用当前观察值 | 读取时钟 |
| 一次性更新 | 保护使该 callback 观察有效的冲突依赖；不重复执行 | 全局 CAS、全目录复制、调用 callback 后再盲目重试 |
| 同步拥有权返回 | 旧借用结束后才转移独占拥有权 | 等待所有无关读者、维护全局 epoch 或历史链 |
| 跨分片事务 | 隔离完整声明依赖；所有修改共同生效 | 没有帮助执行需求时仍引入共享 descriptor |
| 原生回收 | 关闭仍可能访问旧身份的权限；析构责任恰好一次 | 独立 Owner 索引、后台 collector、无条件退休队列 |

这里有一个不可绕过的所有权障碍：若暂停 callback 仍可使用旧的 `&V`，同一非 Clone 值不能同时交给别人任意移动、修改或析构。相关 owning return 必须等到借用结束，除非复制或改变 API。它没有要求无关 key 或整个 store 等待。

分片内 inline 值会随表增长移动，因此所选 Scoped 表示排空整个分片的借用；这是较宽的物理保护范围，并非所有正确算法的下界。类似地，O(P) 槽扫描、O(SP) 槽空间及每值 heap Node 都是实现选择，不是状态存储的数学必要成本。完整成本图见 [COST_BOUNDARIES](theory/COST_BOUNDARIES.md)。

### 3.2 少做工作的具体实现

最终 Inline 保留实际 Baseline 的 hash/key/value/deadline 记录、HashTable、期限语义和事务规则。一次无期限读取不读时钟，不复制/编码值；callback 按需访问 `&V`。普通命中覆盖直接替换 inline V，返回或销毁旧 V，没有额外稳定 Node 分配。payload 的真实分配、构造和析构仍按调用工作量计费。

读者独占一个 participant slot：先 SC 公告，再 SC 确认本分片 gate 开放，整个 callback 保持公告，最后 Release 清除。写者用局部 TTAS gate：Relaxed 轮询关闭状态，只在可能开放时尝试成功所需的 SC CAS，之后扫描并排空该分片的读者，直接修改表，最后 Release 重开。SC 公告/确认用于堵住 reader 和 writer 同时漏见彼此的两地址竞争；不能无证明地全换成独立 Release/Acquire。它不证明所有实现都需要 SC，也不意味着物理上存在一个全局共享 gate。

P 是已配置 participant 数量，S 是分片数。每个 slot 按 64 字节填充，读端改写自己的槽，写端支付 O(P) 扫描，初始化支付 O(SP) 元数据；空闲注册槽也在扫描范围内。这是将集中读计数器上的争用换成槽空间与写者工作，协调并未消失。分散读者指示和 close/drain 已有 [BRAVO](https://www.usenix.org/conference/atc19/presentation/dice)、[C-SNZI](https://people.csail.mit.edu/mareko/spaa09-scalablerwlocks.pdf) 等先例；本实现不以原创命名作为优势。

## 4. 局部发布、事务与精确死亡证据

### 4.1 普通路径直接缩小发布范围

保护单位是完整分片 footprint。事务按分片编号排序获取全部 gate，排空相关借用，在一个共同的受保护时间观察 TTL，执行一次 callback，完成全部变更后释放 gate，再处理退休值析构。反向 key 顺序不会改变 gate 获取顺序。只看写集合不够；读取依赖、缺失 key 和路由解释同样必须保护。

不相交分片的普通操作不争用同一个引擎 gate/slot。不同 key 落到同一分片仍互相影响；跨分片事务也会连接这些争用范围。allocator、调度器、内存带宽和物理缓存资源仍可共享，因此不能说任意不冲突 key 已硬件完全独立。协议是阻塞的，没有 lock-free、wait-free、公平性或最大等待时间证明。

### 4.2 Projected 保留的有效局部成果

旧的较强原型把读者的权限在同一个原子槽中单调收窄：

\[
\text{目录查找权限}\;\longrightarrow\;\{\text{一个不可变 Node}\}\;\longrightarrow\;\varnothing.
\]

TTL 判断必须在目录权限仍有效时完成。收窄之后 callback 只访问 Node，不再访问 key、bucket 或旧路由。写者排空目录权限后可修改原地目录，把被替换对象的唯一拥有权转入本操作的 Death；重开 gate 后仅等待该对象的精确借用，然后同步销毁或返回旧 V。已支付的全空准入扫描可以在同一次连续关闭期间证明无需第二次死亡扫描。

死亡责任按“当前拥有者 + 各在途操作的私有新生对象 + 各在途操作的精确已删除对象 + 已返回调用方的值”互斥划分。借用关闭前不能提前把 raw owner 变成可能声称独占访问的 Box。待死亡值由当前在途操作负责，无需额外 Owner HashMap 或历史目录库存。点操作的待死亡记录数受在途 mutator 数量约束；事务/sweep 必须按其实际删除集合计费，不是任意 payload 的固定字节上界。

原生暂停测试给出了具体进展见证：暂停一个旧对象的借用及其 owning return 时，同一分片的另一个 key 连续更新 **4,096 次**；每步均为两个当前值加一个待死亡旧值，释放借用后只剩两个当前值，Store 析构后为零，每个对象恰好析构一次。这说明旧读者无需强迫无关更新积累历史。最终 Inline 没有该同分片细粒度进展：暂停 callback 会阻塞其整个分片，不能继承 Projected 的能力声明。

完整条件证明见 [PROJECTED_PERMISSIONS](theory/PROJECTED_PERMISSIONS.md)，源码审查见 [CODE_REVIEW](review/CODE_REVIEW.md) 与 [PROTOTYPE_REVIEW](theory/PROTOTYPE_REVIEW.md)。这些局部成果被保留，但短 callback 的测量没有证明其额外 Node/投影成本对普通路径必要。

### 4.3 描述符解释与延迟安装者：保留反例，不添加普通路径成本

两个不同问题不能混为一谈。第一，描述符地址保持不变，状态却从 undecided 变成 committed；若先按旧状态解释 A，再按新状态解释 B，仅复查两个地址相同会接受不存在的混合快照。原生内存活着不代表解释一致。

第二，一个 helper 在读到 undecided 后暂停；另一线程 abort 并清除当前所有 descriptor 位置；只要某个未安装目标仍等于旧 expected 身份 X，暂停 helper 恢复后的 `CAS(X,D)` 仍可能把 descriptor 装回。当前暴露数量为零，加一次 hazard 扫描，不足以证明死亡。

本轮小模型验证了一个**条件性**关闭规则：所有可能目标的 expected 物理身份都必须被消耗，abort 时包括未安装目标的逻辑中性替换；永不恢复 X，并在 stale CAS 仍可能执行时防止 X 地址复用；最后再等待解释/安装权限结束。其关闭事实是单调的，不需要同时观察所有位置。代价可能是 abort 时 O(k) 额外写入，因此没有理由强行放进普通 callback API。

这只补全一个生命周期充分条件，不是 MCAS 决策正确性、完整快照、ABA 回收协议或帮助执行的进展证明。没有实现原生 MCAS，也没有测量它优于已知 MCAS。普通路径通过局部排他避免了共享 descriptor，不能据此宣称解决了所有 helper 场景。详见 [INSTALLATION_CLOSURE](theory/INSTALLATION_CLOSURE.md)。

## 5. 实验一：先保留所有反例，再决定删减

首次完整实验为 14 条件 × 4 实现 × 3 重复 × 吞吐/延迟两个独立 pass，共 **336 进程 / 1,008 role rows**，耗时 **150.858 秒**。同一 release 二进制包含 Projected、Node 布局 Scoped、同 Node 布局 parking_lot RwLock、实际 inline Baseline。

选择实际 Baseline 很关键：前三个 backend 每次替换都额外分配一个 72 字节 Node，同布局锁只是隔离协议的对照，不是最低成本的普通锁实现。所有测量、失败方向和范围均保存在 [完整十四条件报告](sources/MEASUREMENT_REPORT.md) 及 [原始数据](results/campaign/raw.jsonl)。以下只摘出促成删减的关键见证；单位为百万完成操作/秒，中位数：

| 条件 | Node Scoped 读 / 写 | 实际 Baseline 读 / 写 | 决策意义 |
|---|---:|---:|---|
| 7 读者同一热点 | 321.667 / — | 9.082 / — | 好结果已经不需要投影 |
| 4 写者不同分片 | — / 59.784 | — / 84.774 | Node 方案普通写入落后 |
| 3 读 / 4 写普通混合 | 2.608 / 28.697 | 9.365 / 35.143 | 两角色均落后，不能宣称替换 |
| 4 KiB 原生值混合 | 1.711 / 18.256 | 6.938 / 14.368 | 写提高伴随读下降，不是整体胜出 |

因此只追加一次最短路径验证：去 Node、保留 Baseline inline 布局，其他 callback/工作负载/计时尾部保持一致。没有在看过新结果后继续挑选矩阵、调参或丢弃运行。

## 6. 实验二：最小 Inline 的收益和仍然存在的回退

该定向实验是 6 条件 × 3 实现 × 3 重复 × 2 pass，共 **108 进程 / 324 role rows**，耗时 **48.449 秒**。所有 backend 在同一个新二进制重新测量，顺序轮转覆盖三种位置。没有失败替换、选择性重跑或丢弃。源码和 ELF 审核见 [Inline review](review/INLINE_REVIEW.md)、[ELF receipt](inline-harness/ELF_REVIEW.json)。

下表全部使用这次新 campaign 的数据。单位为百万完成操作/秒，中位数；双键事务按一次完整事务计数，不按两次 point 操作计数。

| 条件 | 实际 Baseline 读 / 写 | 旧 Node Scoped 读 / 写 | 最小 Inline 读 / 写 |
|---|---:|---:|---:|
| 7 读者热点纯读 | 8.587 / — | 324.769 / — | 358.433 / — |
| 3 读者遍历 1,024 keys | 45.357 / — | 120.300 / — | 145.605 / — |
| 4 写者不同分片 | — / 82.234 | — / 60.514 | — / 90.691 |
| 3 读 / 4 写普通混合 | 9.540 / 35.095 | 2.535 / 29.750 | 2.675 / 42.323 |
| 4 写者同一热点 | — / 6.736 | — / 4.540 | — / 7.199 |
| 3 读 / 4 写同一双键事务 | 0.034 / 0.036 | 2.417 / 0.215 | 1.801 / 0.186 |

### 6.1 成功范围应当保留，失败范围也应当保留

热点纯读的 Inline 三次范围是 **356.473–363.335 M/s**，Baseline 为 **8.210–9.195 M/s**。两者整进程 CPU 中位数分别约 **2.816 / 2.810 秒**，吞吐差异没有靠增加可运行 CPU 数量取得。分散 reader 槽避免共享计数器 RMW 争用是源码支持的机制解释；没有 PMU 证据量化具体 cache-line 迁移次数。

独立四写者的 Inline 三次范围 **89.768–93.110 M/s**，Baseline **81.539–83.055 M/s**；完整写生命周期中位速率为 **90.592 / 82.143 M/s**，结果没有把旧值销毁或最终 Store Drop 藏到完成点外。逐运行计算整进程 CPU/完成写后取中位，为 **44.369 / 48.917 ns**。这是本轮在相同普通写语义上的具体正收益；它不证明任意写负载都更快。

普通混合负载的读端仍显著受损：Inline **2.666–2.693 M/s**，Baseline **8.514–9.743 M/s**；写端则是 Inline **41.805–42.991 M/s**，Baseline **34.885–36.536 M/s**。两角色的范围各自不重叠，方向相反。固定 3R/4W 线程不等于固定完成读写比例，不能把不同工作混合总数直接当作通用排名。

热点四写者更能说明用户修正的必要性：Inline 墙钟中位吞吐较高，但范围与 Baseline 重叠，且整进程 CPU/完成写为 **558.285 / 444.953 ns**，Inline 计算成本约高 **25.5%**。这不满足“最低必要计算成本”的胜出标准。

热点双键事务中，Inline 对 Baseline 的两角色吞吐均提高，但其整进程 CPU 中位数约 **2.791 / 0.513 秒**，必须同时报告。旧 Node Scoped 的读吞吐 **2.393–2.921 Mtransactions/s** 又高于 Inline **1.459–1.893**；写者范围重叠。这直接否定“去掉 Node 后每条路径都更快”。这里的 pair-read 实际也获取排他的事务 gate，不能把结果归因于对象投影或共享读者协议。

### 6.2 尾延迟也按实际语义与样本量报告

下表为独立 latency pass 的 P95 / P99 / P99.9，单位 ns，各自取三次运行中位数。它们不属于 unsampled throughput pass 的同一次运行；不能把吞吐表的负载与这些分位数拼成一个 SLO。

| 条件 / 角色 | Baseline P95 / P99 / P99.9 | Inline P95 / P99 / P99.9 | 最少样本：Baseline / Inline |
|---|---:|---:|---:|
| 7R 热点 / reader | 2063 / 3572 / 25129 | 56 / 59 / 64 | 210,447 / 6,079,936 |
| 4W 不同分片 / writer | 88 / 95 / 128 | 82 / 89 / 128 | 13,054,560 / 13,823,120 |
| 普通混合 / reader | 769 / 2132 / 18164 | 1909 / 7836 / 30252 | 312,364 / 149,607 |
| 普通混合 / writer | 514 / 1053 / 2167 | 398 / 1078 / 1379 | 7,195,488 / 7,698,640 |
| 热点双键 / reader | 292659 / 499839 / 1024836 | 19676 / 43956 / 138399 | 846 / 29,532 |

Baseline 热点双键 reader 的三次样本只有 **846 / 895 / 932**，P99.9 不稳定；数据保留，但不将其升级为尾部保证。混合 reader 的 Inline P99.9 更差，writer P99.9 较好也不能消除该反例。全部 108 进程内最大的已观测服务样本约 **14.174 ms**，不是最坏等待上界。原始 stdout 只保存每进程已归约分位数，没有保存每个原始延迟样本；数值审核不能重新计算样本分位点本身。

## 7. 正确性、测量可信度与适用范围

### 7.1 原生与协议验证

使用实际 **Rust 1.100.0**（`0ef1bc386`，LLVM 23.1.5）、**Edition 2024**。新 Inline 作者完成 debug/release 各 **10 个契约测试 + 1 个禁止借用逃逸的 compile-fail doctest**，以及 check、fmt、strict Clippy。独立 reviewer 全量阅读最终实现、测试与 harness adapter；测试执行者与静态 reviewer 的角色分别记录，没有冒称外部认证。

Inline 测试包含 **513 个非 Clone 原生值的逐对象析构**、**8,000 次完整 hash 碰撞差分操作**、**8,000 次冲突 FnOnce 更新**、**4,000 次反向 key 顺序写事务及 4,000 次原子读事务**；还覆盖 TTL/续期/sweep、准入等待后的期限判断、panic/重复 key、暂停 callback、participant 独占和 gate 外析构。它们是实测正确性检查，不能替代完整弱内存或 Rust provenance 证明。见 [VERIFICATION](inline-prototype/VERIFICATION.json)。

旧 Projected/Scoped 原型有 9 个集成测试；最终 TTAS 轮询小改后重跑了 9 个 debug 测试，release 的 9 个测试覆盖此前其余相同实现，不能把它说成最终二进制的完整 release 重验。具体边界见 [VALIDATION](sources/VALIDATION.md)。

| 有限模型 | 正向枚举 | 故意破坏的反例 |
|---|---:|---|
| 权限收窄与精确死亡 | 26,291 states / 71,536 transitions | 删除目录排空、删除死亡等待、先清空后投影，均失败 |
| TTL 观察时点 | 28 / 33 | 先投影后在较晚时刻解释旧 deadline，产生从未存在的 absent |
| 延迟 installer 关闭 | 1,653 / 6,330 | 只清当前 descriptor、abort 恢复旧 expected 身份，均失败 |

模型是有限 SC 身份/交错检查。混合内存序的论证、实际 native 测试和模型各自解决不同问题；没有完整弱内存、任意事务图、allocator ABA 或 lock-free 进展认证。

### 7.2 测量的是完整原生工作，不是标量替身

性能键是实际 HashTable 中的 `u64`，使用相同便宜的确定性 hasher；任意 String key、强制完整碰撞和增长属于正确性测试，未伪称性能矩阵也覆盖了所有 key 类型。值为非 Clone `Vec<u8> + String + version`。每次更新真实分配和非零填充 payload，读取旧版本，发布新值，同步析构旧值；读 callback 访问实际 Vec 字节和 String 字节。首轮包含 64 字节及 4 KiB payload；Inline 定向矩阵使用 64 字节，不能外推其 4 KiB 性能。

ELF 检查确认实际路径保留 load、非零 memset、payload allocation/free；Inline 普通命中覆盖只有 payload 的 Vec/String 分配，没有额外 72 字节 Node。这里的 Zero-Copy 指直接借用、不要求 Clone/序列化，也不复制 Vec/String 拥有的 payload 缓冲区。`mem::replace`、表增长及 Rust move 仍可能搬移 V 的内联字节，不能宣称任意原生值零字节移动；用户 callback 构造新 payload 的工作也没有消失。

两轮均使用共同起始时点、400 ms 请求窗口，按实测完成时间计算速率。初始化与每 worker 32 次 warmup 不计入热操作窗口；整进程 CPU/墙钟包含它们。写生命周期从共同 epoch 到 join、最终全 key 版本校验及 Store 析构，排除初始化和分位排序。最终版本校验不是逐字节扫描整个 payload；payload 字节关系在实际读 callback 中断言。

首轮独立审核复核 **336 stdout hash、15 source hash、2,016 速率方程、336 版本方程及 26,544 个 summary 单元格（含空值与重复次数）**，另核对报告 **298 个打印数值及 28 个缺席角色标记**。Inline 独立审核复核 **108 stdout hash、29 source hash、648 速率方程、108 版本方程及 8,532 个 summary 单元格（含空值与重复次数）**。前者由 22,428 数值、3,780 空值及 336 重复次数构成，后者为 7,164、1,260 及 108。它们是证据绑定、方程和聚合审核，不是由数字审核证明 unsafe 代码安全。作者与独立 reviewer 的审计边界见 [首轮测量审核](review/MEASUREMENT_REVIEW.md)、[Inline 测量审核](review/INLINE_MEASUREMENT_REVIEW.md)。

共享 guest 暴露 9 个 CPU，报告 Xeon Platinum 8573C；绑核成功，但未验证物理独占、NUMA 与其他租户干扰，PMU cycles 探测失败。三次重复范围不是置信区间；闭环 worker 不代表开放队列，按进程汇总的分位数可能掩盖单线程饥饿。首轮也保留了 **109.529 ms** 服务样本和 **137.167 ms** 最终 Drop 等离群值，没有归因证据就不把它们解释成某个唯一根因。

## 8. 实际选择与下一条最短研究路径

| 需求 | 当前选择 | 理由与边界 |
|---|---|---|
| 通用普通 Store | 保留实际 Baseline | 混合读吞吐、成熟无固定 participant 的接口及现有功能边界仍有优势；不宣称已达通用最优 |
| 已确认的并发纯读热点 | 保留 Inline 候选 | 实测墙钟与 CPU 成本均显著改善；需真实业务读写比例与受控硬件确认 |
| 已确认的独立短写负载 | 保留 Inline 候选 | 同二进制的完整完成点与 CPU/写均有收益；不是任意热点或混合负载结论 |
| 暂停 reader 时同分片其他 key 必须进展 | 保留 Projected 能力见证 | 需要稳定原生身份和精确死亡责任；普通路径不必为该能力付费 |
| 完整快照、长期借用、帮助式 MCAS | 保留独立契约与既有反例 | 本轮未实现；不悄悄削弱 C4 语义，也不把实现成本塞入普通点操作 |

下一次恢复先读取本报告和 [RESUME](RESUME.md)，不要重跑已经完成的 444 个正式进程。若有明确应用负载支持继续，最小问题是：能否保留分散读者的热点收益，同时减少混合负载中的 reader 受阻及多余 CPU 工作。先确认业务完成读写比例、CPU 预算、尾部目标和参与者生命周期，再与实际 Baseline 及现有成熟读写准入方法做同语义比较。没有新的可检验收益假设，就保留已有较简单实现；不为了“统一”加入自适应层、descriptor、历史或新数学结构。

当前固定参与者研究 API 不是完整 drop-in Store：prepared reads、动态注册、同步持久化、完整快照和长期 guard 未实现；本轮正确性与性能结论只覆盖声明的内存模式。F 的保守 expiry certificate 和 Q 的路由/负查询证据可在确有需求时放到相同保护范围内，但 F 的数值过滤不授予拥有权，Q 的地址稳定也不保证并发解释正确。没有完整收益证据，不强行融合。

本阶段所有实验已结束，无后台 benchmark。分支、源码、全部结果、反例及独立审核均按 Checkpoint 保存；Issue #33 继续开放。未经后续独立审查与明确采用决定，不合并 main。
