# 第五轮综合原创性研究：证书义务、物理定位与原生所有权

**研究 Issue：[#37](https://github.com/nazozero/nazo-state/issues/37)。独立分支：research/round5-integrated-state。审阅草稿：[#41](https://github.com/nazozero/nazo-state/pull/41)。主分支仍为 306d40af3cbf2fa591ddc7735064078ce2000903，未合并。**

本报告固定 C1–C5 已完成的 **1,347 条单次运行时序聚合记录**：前四个检查点 927 条，C5 原生 240 条吞吐与 60 条独立延迟，C5 外部 60 条吞吐与 60 条独立延迟。C5 全部测量对应源码 a1d8df5bbb353763d6b5a298525d4c63bb06053f；此后的成果文件和审查没有改动已测核心。后续具体实验由 [#42](https://github.com/nazozero/nazo-state/issues/42) 管理。

## 1. 结论与研究边界

本轮已经完成多次“数学构造—完整原型—正确性验证—硬件反馈—重新构造”的交替，而不是停留在综述。得到两个可运行的完整状态引擎研究 crate、一组具体的局部表示定理、一个统一的辅助证书修复判据，以及明确限制若干融合设想的反例。

目前最强的物理结果是 **C4 的紧凑过期门限在完整稀疏过期周期中的优势**。65,536 键时，同一固定执行文件内，Baseline 的中位数为 27.913 微秒，侧数组精确门限为 1.976 微秒，保守门限为 2.080 微秒。一次周期包含令对象过期、扫描、重新插入三次调用；它不是单条 GET。这个结果不能推出普通访问、任意事务或持久化路径均胜出。[C4 完整原生结果](hardware/C4_RESULTS.md)

C5 继续检验由此暴露的所有权和定位代价。它保留同一目录与 gate 算法，改用受 guard 保护的可移动原生槽。65,536 键时，准备读路径从同构 Box/side 控制的 43.696 ns 降为 arena/side 的 28.066 ns；普通读仍约 61 ns，而 Baseline 为 34.956 ns。准备读同时改变了坐标、句柄宽度与访问路径，不能把差值全部归因于一次目录读取。C5 没有证明去掉逐对象分配就能形成通用领先。[C5 完整原生结果](hardware/C5_RESULTS.md)

**“在等价完整语义下显著超越 Baseline、Kevy Embedded 和 Valkey”的目标尚未达成。** 原生所有权、原生事务闭包和持久化无法直接套用字节 GET/SET 的分母。原子、缓存一致性等硬件计数器仍不可用；所有宿主计时都是探索证据。本文保留有利结果、反向结果、代码生成缺陷与尚未隔离的成本，不把正确性、局部速度和全球原创性互相替代。

## 2. 继承前四轮，而不继承失效前提

[SOURCE_SNAPSHOT.json](SOURCE_SNAPSHOT.json) 固定了 #21、#24–#29、#32–#35 的输入。后续读取最新评论和已发布提交，而不是只依赖可能滞后的 Issue 正文。

| 研究线 | 本轮吸收的关键约束 | 在完整引擎中的决定 |
|---|---|---|
| #21 综合审计 | 区分逻辑可行性、收费 finder、物理支撑及真实执行路径 | 每个候选分别证明、实现和测量；已有失败不被新数据覆盖 |
| I：#24 | 未来观察商、精确缓存修复、动态成员、仿射叶与当前关系坐标 | 不把可加群上的残差操作强加给任意非 Clone V 和不透明 FnOnce |
| #25 / P：#33 | 先验证再借用、支持切割、权限缩小、精确 death、唯一析构责任 | 当前 guard 已承担发布和生命周期职责，不再叠加第二套 collector |
| #26、#28 / Q：#34 | 精确身份 lift、表示纤维闭合、有收费移动控制器 | C1–C3 实现共享 route/minimum 纤维；继承稳定 Box 地址排序，去掉 K:Ord |
| #27 | 分别最优不意味着联合支持最优 | 必须检查共同表示和共同修复命令，不能按子系统节省量直接相加 |
| #29 | 不变依赖坐标及非前缀恢复反例 | 不把两链/完整前缀定理套到任意事务依赖或独立日志丢失 |
| #32、#35 | 硬件准入、负面结果、源码与实际 ELF 绑定 | 亲和性不冒充独占；汇编不冒充 PMU；不可用项保留错误 |

最新 I 的 R9 为 f069b7c3d36924916228ff1df2b6bf03745fe44e，前置证明源为 b3e9a725；Q 已读 b2d44bb 的有限哈希位宽修正。P 本轮进行中又发布了 C4，结果解释点为 c5311d1e2155723891f223b3983b44a75586ca7a，实际实现源为 d48efac4d9cd8680fefe8e925ee2285ef158db4e；最后刷新又读到新理论固定点 94f52885509d9a7ae08798ee3c8f7d790ca2bac7，其实现与测量未变。它已经消除独立 Owner HashMap，不能再把那个索引描述为 P 的必要成本。[最新 P/Q/I 兼容性检查](audit/pqi-c5-refresh.md)

P 的新结论是具体的所有权分割：当前支持、未消费 owning edge 的精确 deaths、pending deaths，以及操作中必要的临时 RAII 批次，共同承担唯一析构责任。C5 的 Occupied Slot 是原生存储本身，不是一个可再删掉的重复 Owner 索引。P 的跨操作 Root/Entry 借用仍要求保留原始分配；它不能直接指向可能移动、复用的 C5 槽。一个 generation 数字也不能使旧引用在物理移动后重新有效。

P 的最新未实现理论进一步区分接口与物理实现：完整 expected-View 合同下，同一旧 View 的两个提案至多一个成功，但这不是“必须一个全局 CAS 地址”的下界。局部读写集合验证属于另一种事务合同；共享 descriptor 的状态会改变其逻辑解释，所以只验证原始地址不足以得到一致快照。descriptor 生命周期还须覆盖所有分区发布位置和延迟安装能力，不能由原生死亡分区自动推出。该更新没有新原型或测量，当前 C5 也未使用共享 descriptor。[固定原始证明与反例](https://github.com/nazozero/nazo-state/blob/94f52885509d9a7ae08798ee3c8f7d790ca2bac7/research/native-lifetime/theory/DISJOINT_COMMIT_FRONTIER.md)

## 3. 从完整状态出发：四类证据不能混成一个 epoch

一个状态引擎至少要同时回答：

1. 此 Key 当前在哪里？完整 Hash/Eq 是否一致？
2. 在本次观察时间，对象是否可见？多 Key 是否属于同一次原子观察？
3. 谁仍有权借用原生值？谁最终析构或接收 owned V？
4. 哪个提交已经完成持久化决定？恢复时这个 Renew 指向哪个 payload birth？

这些问题可以共享已有保护和部分物理事实，但其权限不同。

在当前实现里，region guard 同时保证回调借用有效，以及事务发布期间不出现部分结果。事务按全局顺序取得全部 region 写锁，在一个时间点观察输入，调用闭包恰好一次，预留可能新增的 arena/目录容量，执行同步持久化 hook，再完成所有发布，最后释放锁和处置旧 owner。回调 panic 在发布前留下原状态；内部可变对象的外部副作用不属于回滚保证。

TTL 的 native deadline 决定逻辑可见性；gate 只允许安全地略过某些扫描。WAL origin 决定 payload 生命周期；它既不保护内存，也不决定并发可见性。物理槽号只是坐标；它不能替代 origin 或 guard。把这些事实统一到一个递增计数器里，并不会自动消除它们的证明义务。[完整契约](CONTRACT.md) · [并发与原生生命周期审查](visibility-review.md)

### FnOnce、TTL 与根 CAS 重试的反例

假设某次 Renew 在时间 5 观察到 deadline=10，暂存新 deadline=20 后暂停；时间 11 的无锁读返回 absent；时间 12 才发布 deadline=20 并返回成功。它不能线性化在 absent 读之前，否则那次读应看到尚未到期的对象；也不能线性化在读之后，否则过期对象的 Renew 本应失败。

所以，仅锁住声明的写入 Key 不足以证明与绕过这些锁的读兼容。必须稳定相关过期谓词，或改变读 admission/帮助协议，或明确采用另一种快照/冲突契约。当前 C4/C5 使用共享的 guard 边界，未实施这种根 CAS 重试，也没有重新执行用户 FnOnce。

## 4. 统一数学结构：合法辅助证书与共同修复命令

令 x 是必须保留的权威状态，包含精确 Key、原生 V、deadline 和逻辑身份。令 C(x) 是该状态允许的辅助证书集合。表示为：

\[
(x,c),\qquad c\in C(x).
\]

这里 c 不必决定 x 的全部未来行为。它可以只提供一个安全排除条件；排除失败时仍读取 x。

对于操作 a，设其权威转换 T_a 已满足排他、生命周期、原子性和持久化要求。修复步骤实际看到 h_a(x,c)=o。所有不可区分前驱组成观察纤维：

\[
F_a(o)=\{(x,c):c\in C(x),\ h_a(x,c)=o\}.
\]

在有限证书域中，存在仅依赖 o 的正确修复选择器，当且仅当对每个可达观察 o 都有：

\[
\bigcap_{(x,c)\in F_a(o)} C(T_a(x))\ne\varnothing .
\]

必要性来自不可区分前驱必须选择同一证书；充分性可在有限集合中选一个公共成员。**这只是存在性。** 交集计算、查表、读取、写入、解码和原生转换仍然收费，不能把指数大小的 finder 藏到定理里。

如果讨论的是物理移动，不能直接对包含不同未知 payload 的数组求交。必须改为共同命令域 M，并检查每个观察纤维内的合法命令集合 Good_a(r) 是否有交集；预算限制也应放进 Good。这样才能区分“每个状态都有某种合法终态”与“同一个可观察控制器能以给定移动数到达终态”。[推导、证明与信息边界](theory/CERTIFICATE_REPAIR.md) · [独立审查](audit/certificate-repair-review.md)

### 与 I 的精确未来缓存条件的关系

精确缓存只有一个正确输出，C(x) 是 singleton。不可区分前驱的下一缓存必须相同。I 的线性模型中，旧摘要为 Cr、观察矩阵为 H_I=[C;R_I]，替换 footprint 为 J，则下一摘要还要求：

\[
\operatorname{row}(CP_J)\subseteq \operatorname{row}(H_I).
\]

这不替代 I 的逻辑输出可见性和物理可行性条件。其后续仿射叶 r_0+K 结果进一步要求：

\[
(L+P_J)K=0,\quad CP_JK=0,\quad
(L+P_J)r_0+LUp\in\operatorname{col}[U,E_J].
\]

不能把全局固定 footprint 的列空间条件错误地施加到每一个自适应叶。也不能把可加群的抵消规则用于 min 的删除：一般的最小值没有这样的逆元。

### 与 Q 的共同表示纤维的关系

每个子系统分别存在表示，并不说明联合表示存在。只有：

\[
F_{\rm joint}(S)=\bigcap_j F_j(S)\ne\varnothing
\]

才满足静态兼容；在线低代价修复还需要共同命令条件。

最小反例：a<b 且 deadline(a)<deadline(b)。把最小对象固定在 slot 0 强制顺序 (a,b)；用下降的第一对编码另一 route bit 强制 (b,a)。两项分别可实现，联合纤维却为空。C1 放宽为“前两个 owner 至少有一个达到最小值”；C3 则把 route pair 移到 slot 1/2，并对低占用给出明确例外。

## 5. C1–C3：共享见证确实闭合，但信息容量没有兑现为整体速度

四 owner、64B 单元的 Pair 把 continuation bit 和一个 minimum witness 放入同一物理顺序。精确身份由完整 hash 和同时存活的稳定 Box 地址构成，最终匹配仍依赖完整 Key equality；没有概率正确性，也不要求 Key:Ord。

唯一最小值、占用 n≥2 时，每个 route bit 的 Pair 纤维大小为 (n−1)!；有 k 个并列最小值时为：

\[
k(2n-k-1)(n-2)!/2.
\]

具体控制器给出插入至多一个、删除至多三个、续期至多两个既存 owner 改变位置。这里计数的是位置改变的不同存活 owner，而不是机器 store 或指令数；swap 仍有临时描述符转移。移动的是描述符，不是原生 payload。有限枚举、独立状态验证和一般证明各有明确范围。

Single 把最小对象固定在 slot 0；n≥3 时用另外两个 owner 编 route。唯一最小值纤维为 (n−1)!/2，续期最坏使三个既存 owner 改变位置。强对照 Packed 使用 61-bit 指纹，把 argmin selector 和 route bit 放入剩余位；这是明确的经典 bit packing 控制，不作原创性主张。[表示推导及完整有限范围](representation-review.md)

| C3，65,536 键 | Pair | Single | Packed | Route/cached |
|---|---:|---:|---:|---:|
| 完整稀疏过期周期，ns | 32,289.835 | 20,771.941 | 27,326.802 | 11,187.506 |

Single 减少一个原生 deadline 依赖读取，完整路径确实变快，但仍显著慢于紧凑侧摘要。Packed 虽只选一个 owner，还需要先解码 selector 再形成 owner 地址。实际 ELF 保留这些依赖，不能由此编造 stall/cache-miss 次数。[C3 结果与实际代码路径](hardware/C3_RESULTS.md)

这一轮否定的是“少存摘要”“少移动描述符”或“少命名一个 owner”足以保证物理优势的推论，不是否定数学闭合本身。

## 6. C4：把辅助义务从精确 minimum 改为安全下界

用单调编码 φ 把 native deadline 映射到整数。有限值饱和于 M−1，只有 infinity 为 M=2^63−1；早于 anchor 的时间映射为 0。权威 native Instant 仍保留。

对 cell S，定义：

\[
E(S)=\min_{x\in S}\phi(d_x),\qquad
C(S)=\{L:0\le L\le E(S)\},
\]

空 cell 的 minimum 为 M。只在 φ(now)<L 时跳过。若某个真实 deadline 已到，则由单调性有 φ(d)≤φ(now)，与 L≤φ(d) 及严格跳过条件矛盾。因此，gate 不会使已访问组中、在该次 sweep 观察时刻已到期的对象被错误跳过；这不是所有组即时全局回收的保证。编码碰撞只会增加回退工作。

加入或替换 deadline 编码 e 时，保守修复为 L'=min(L,e)；删除保持 L；需要观察时扫描精确 native 状态并重置。这让删除/延期后的合法集合扩大，旧证书可以继续有效。

若已知信息只有旧 L 和 e，且观察类允许一个不可区分的 survivor 恰好达到 L，这也是最强的普遍安全更新：任何大于 min(L,e) 的下界都可能错误。仅仅说 survivor 未知，还不够建立这个 sharpness 前提。已知空支持，或唯一 owner 的 deadline 已由本次操作知晓，是明确例外；仅知道基数为一不足以读出未知 deadline。C4 没有把这些额外优化加入计时源码。

在未裁剪且编码单射的域内，每次刷新后的无删除假扫描，可以收费给一个新的使旧最小值失效的延期或删除；多次失效可以合并一次修复。裁剪或饱和后可能无新修改也重复假扫描，所以该 amortized 结论不覆盖那些域。正确性仍成立。[完整证明与边界](theory/OBSERVATION_GATES.md)

### 四个同构控制与实际结果

H1/H2 是单元内精确/保守门限，H3/H4 是侧数组精确/保守门限；都用相同的 48-bit 指纹、anchor 和原生回退。扫描中的多次删除对两种策略都批量修复，最后一遍“没有到期 owner”的扫描同时给出 survivor minimum，不额外再扫一次。

| C4，65,536 键，ns/命名动作 | Baseline | Inline eager | Inline lazy | Side eager | Side lazy |
|---|---:|---:|---:|---:|---:|
| 普通读 | 33.620 | 83.004 | 60.951 | 58.653 | 61.817 |
| 严格延长 TTL | 93.622 | 146.655 | 130.640 | 152.372 | 136.544 |
| 两 Key 原子事务 | 141.606 | 212.101 | 212.182 | 220.764 | 187.901 |
| 稀疏过期三调用周期 | 27,913.344 | 4,094.022 | 4,127.834 | 1,976.333 | 2,079.594 |
| 陈旧门限、零删除三调用周期 | 26,238.601 | 4,031.346 | 3,810.435 | 1,840.987 | 1,912.354 |

每个数字是三轮完整 phase ns/action 的中位数，不是单请求分位数。全体最小/最大值均保留。

紧凑侧 gate 的完整过期优势明显；lazy 在单调续期中减少约 10–11% 的中位数，但扫除不胜过 eager。独立尾部中，side eager/lazy 的稀疏周期 P99 中位数为 1,998/2,422 ns，而续期 P99 为 342/290 ns。二者体现不同的负担位置，不能说 lazy 赢得全部尾部。

H0 到 H1–H4 同时改变摘要编码、指纹预算和扫描控制流，不能把全部差值归因于单一 lazy 原理。只有相同 inline 或 side 布局内的 eager/lazy 才是维护策略的直接对照。

## 7. C5：guard 所允许的移动性与可复用当前 Key 坐标

Baseline 直接保存 HashTable<Record<K,V>>，借用只在回调/guard 中有效。它不保证跨操作外层 V 的地址固定。C4 gate 模式已经不使用地址顺序，因此可以单独检验删除这个额外义务的成本。[独立原生地址契约审查](audit/native-address-contract.md)

C5 的 Slot 有互斥的 Occupied(Record) 和 Vacant(next) 两态。所有 occupied 槽与目录 owner ID 形成双射；空闲链恰好覆盖其余槽。空闲链接复用 vacant 状态本身的存储，不需要另一张 owner 索引或 free-ID 数组。

设 arena 长度为 A、resident 数为 n，潜在新增 additional 个 owner 只需预留：

\[
\max(0,\mathrm{additional}-(A-n))
\]

个新槽。预留可能移动 native Record，但必须在用户借用已经结束、持久化决定尚未发生时执行。稀疏 ID 在扩容和其他 owner 删除后保持不变；物理地址不必保持不变。

PreparedRead 跨 guard 保存的 ID 每次重新检查当前 occupancy、完整 hash、完整 Key 和 TTL。若同一槽已被另一个 Key 复用，验证失败并回退；若被同一 Key 的新对象复用，当前 Key 读就应返回新对象。**因此当前 Key 提示不需要 generation；承诺旧 incarnation 的句柄则需要额外身份。** 过期坐标不能证明 absent，miss 从不缓存为无条件否定。[槽/目录不变量、证明与反例](theory/ARENA_LOCATORS.md) · [独立完整审查](audit/independent-c5.md)

实际类型 census：指针 8B，目录 cell 64B；Record<u64,u64> 和对应 Slot 都为 40B；4096B 内联 payload 时两者都为 4128B。这是此编译目标的类型布局，不是 allocator 流量或内存峰值。C5 保留高水位空槽，扩容可能搬运大内联 V；65536×4096B 的 payload 就有 256MiB，不能把原生只读借用的 Zero-Copy 扩张为“所有增长零字节移动”。

| C5，65,536 键，ns/命名动作 | Baseline | Box/inline | Box/side | Arena/inline | Arena/side |
|---|---:|---:|---:|---:|---:|
| 普通读 | 34.956 | 62.929 | 61.949 | 65.499 | 61.395 |
| PreparedRead | 28.966 | 46.647 | 43.696 | 29.688 | 28.066 |
| 严格延长 TTL | 96.071 | 142.014 | 140.258 | 139.594 | 136.766 |
| 两 Key 事务 | 150.200 | 240.030 | 199.110 | 205.863 | 212.857 |
| remove＋insert | 76.501 | 138.927 | 136.875 | 144.455 | 141.584 |
| 完整稀疏过期周期 | 28,476.073 | 4,136.464 | 2,120.943 | 4,068.014 | 2,155.468 |

这组对照全部来自同一 C5 执行文件，未拿 C4 的绝对时间当分母。普通读和 churn 的结果否定了“去分配就会整体更快”的猜想；准备读有明确改善，但需要进一步分解：

- Arena 的有效提示跳过目录查找，同时句柄为 40B，对照为 48B。坐标压缩为同宽提示的控制尚未实施。
- 65,536 个句柄中，10,000 次随机预热只解析 9,299 个；100k 正式访问仍包含 44,054 次首次解析。它不是所有 hint 已热的理想上界。
- 实际 ELF 中普通 arena 读仍有 out-of-line prepare_read 构造及提示分支，直接 ordinary-read 控制尚未隔离。不能把这种实现成本宣称为数学下界。
- 初始化、大内联值增长、mass-delete 后的高水位内存没有进入此固定 steady-state 矩阵。反例和未知项保留。

## 8. 事务与持久化：共享生命周期信息，保留独立权威

两个原型均实现 exact Key、非 Clone V、guard 内借用、owned remove、TTL-only Renew、声明 Key 的 FnOnce 原子事务，以及可选同步 WAL 恢复。研究代码采用 Rust1.100.0、Edition2024，无业务或异步运行时依赖；crate 禁止 unsafe。外部 Kevy/Valkey 仅是比较对象。

持久化拆分为 payload birth 和生命周期变化。Put 产生编码后的 payload 与 origin；Renew 记录 Key、旧 origin 与新 deadline，不重新序列化 V。origin 是 Key 范围内的 transaction epoch，同帧多个不同 Key 可以共享它；不能当成全局唯一物理槽号。

恢复先验证并应用完整 frame 的生命周期，再按最终 deadline 过滤，最后仅解码最终存活 origin。必要反例：Put 的 deadline 为10，时间5续到20，在时间15恢复。如果先按旧deadline丢掉Put，再读Renew，就丢失仍然应存活的值。

真实文件测试覆盖完整损坏拒绝、每个末帧截断点的原子前缀、sync 失败后的 fail-stop、陈旧 origin 拒绝、过期替换不复活旧值，以及 Renew 的 V 编码次数为零。恢复仍读取 frame 字节、CRC 和编码 payload 容器，不能宣称零日志 IO。[生命周期与恢复实现](prototype/src/lifecycle.rs) · [C5 实际日志验证](arena/tests/durable_audit.rs)

等价范围是由稳定 codec/schema 产生的合法日志及其逻辑恢复状态。它不包含任意外部可观察 Deserialize 副作用，也不承诺检测所有 checksum 合法、但原始 schema 下就无法解码的已淘汰 payload；后来变化的 schema 同样不在保证内。因此它不与“无论历史对象是否还存活，都必须验证每一次历史反序列化”的更强契约等价。候选 wrapper 没有开放 checkpoint 或 group commit；继承的 journal checkpoint 测试不等于完整 Baseline API 对等。实际文件与进程终止测试不等于真实设备掉电；没有测量持久化吞吐优于任何参考引擎。

## 9. 外部比较的共同语义与分层

C4 已完成 Baseline、Packed、inline-lazy、side-lazy、Kevy Embedded7.0.0、Valkey9.2.1 的共同字节路径。每组4096个16B Key、64B值，read读取长度及首尾字节，mixed50包含拥有拷贝的覆盖写。1/4工作线程分别使用逻辑CPU0/0–3，Valkey服务端和客户端共享同一总 mask。

C4 单线程 read 中位数：Baseline48.165ns、side-lazy57.036ns、Kevy35.532ns；mixed50为68.516/74.180/95.758ns。四线程为聚合成功操作除以phase时间，不能当成单请求 latency。候选部分四线程read中位数较低，但区间重叠；没有总体领先。[外部全部配置、尾部与资源](hardware/C4_EXTERNAL_RESULTS.md)

Valkey是TCP depth1部署比较。传输与服务端命令处理不能拿来证明本地表算法快几百倍。其四线程总吞吐还比单线程差，这个反向结果完整保留。Native FnOnce、native owned return、跨Key事务和持久化不在这个共同字节层比较。

C5 外部全部 120 条记录已完成，共 621,000,000 次正式操作和 6,000,000 次独立预热操作。下面所有数字均来自同一个 C5 执行文件，不跨版本拼接对照。表中是三轮 phase ns/成功操作的中位数；全部区间见[完整 C5 外部报告](hardware/C5_EXTERNAL_RESULTS.md)。

| C5 共同字节路径，ns/op | Baseline | Box/side | Arena/side | Kevy Embedded | Valkey TCP |
|---|---:|---:|---:|---:|---:|
| 单线程 read | 39.249 | 54.974 | 55.779 | 32.111 | 7,961.690 |
| 四线程 read | 30.009 | 31.496 | 33.711 | 23.777 | 12,089.406 |
| 单线程 mixed50 | 51.686 | 69.608 | 70.833 | 61.214 | 7,866.996 |
| 四线程 mixed50 | 62.389 | 68.913 | 70.382 | 86.914 | 12,750.345 |

Arena 的四项普通路径中位数均未优于同构 Box 对照；区间多有重叠，不能据此宣布精确的小幅退化率，但没有普通路径获胜的证据。Baseline 在两项 mixed 中领先，Kevy 在两项 read 中领先。这组覆盖写原本就复用已有 Box，不能用它证明减少逐次分配带来的收益。

尾部也没有统一排名。四线程 mixed 的 Arena/Box/Baseline P99 中位数为 568/501/444 ns；P99.9 为 32.886/35.626/32.622 微秒，Kevy 为 15.798 微秒。Arena 单线程 read 的 P99.9 保留一轮 14.089 微秒慢值；原生 arena-side 稀疏周期的 P99 也保留 47.427 微秒慢轮次，而 Box/side 的三轮区间为 2.355–3.001 微秒。没有以较好的中位数替代尾部稳定性。

外部独立复算覆盖全部 120 行、40 个配置、560 组指标汇总、每个报告表格、49 个 Git 源文件绑定及实际 ELF。36 个 checksum accounting groups 中只有 24 个含多个引擎；另 12 个是 Valkey 较短吞吐前缀的单例，不算跨引擎比较。[独立审查及可重跑脚本](audit/c5-external-independent.md)

## 10. 正确性、独立审查、CI 与证据粒度

C4 完整debug/release各57项通过；C5各42项通过。它们包含继承和改编的journal、lifecycle、边界测试，不能相加后叫“99个原创测试”。各自 ignored crash-child 由通过的父测试实际调用。独立审查者编写参考轨迹和语义测试，源码作者/执行者/数据复算者的角色在收据中区分。 最终数学、原生契约与结论措辞另见[最终独立契约审查](audit/final-contract-review.md)。

C5 至少包括每模式10,000步、共40,000次模式执行的独立BTreeMap对照，完整hash冲突、48-bit碰撞、non-Clone/non-Ord Key、未pin的!Unpin V、原始嵌套分配、暂停读者与owned return、FnOnce/panic、跨region事务、slot复用和真实日志。有限枚举和有限线程测试不能冒充完整弱内存机械证明。

a1d8df5 的专门研究CI已成功，明确使用Rust1.100.0，覆盖两crate的fmt/Clippy/debug/release、外部驱动和有限模型；原仓库的既有CI也通过，它使用自己的stable配置，未作为研究测量工具链证据。[CI固定收据](audit/ci-a1d8df5.json)

| 固定检查点 | 保留的单次运行时序聚合行 |
|---|---:|
| C1 | 129 |
| C2 | 96 |
| C3 | 180 |
| C4 | 522 |
| C5 | 420 |
| 合计 | **1,347** |

每一条时序记录是**单次运行的聚合记录**，不是单条请求。吞吐和逐操作计时在不同pass执行。逐操作样本用于该次运行内分位数计算，但没有归档全部原始时间戳；独立复算能检查跨运行的medians/ranges、计数、源/ELF和资源计算，不能从未保存的时间戳重算单轮原始分位数。这个边界明确保留。

内部100k普通动作允许描述性P99.9；5k完整cycle的P99.9一律null。外部每worker100k，单轮聚合100k/400k；各轮分位数不混池，timer开销不相减，closed-loop观察不是独立到达过程下的响应时间保证。毫秒级max和宽尾部区间都保留。

## 11. #35：主动复测后的可用与不可用项

| 项目 | 实际状态 | 可支持的判断 |
|---|---|---|
| Rust1.100.0/Edition2024、源/实际ELF哈希 | 可用并逐轮绑定 | 可复核执行对象 |
| 逻辑亲和性 | 请求与观察匹配 | 确认逻辑mask，不确认物理独占 |
| 硬件cycles/instructions/cache/branch等六项PMU | perf_event_open返回ENOENT | 不可用，不填估计值 |
| 软件CPU时钟、进程CPU、fault/context-switch | 部分可用 | 按实际粒度和作用域报告 |
| 物理拓扑、NUMA、独占预留、可核验cgroup配额 | 未建立 | 正式硬件准入仍blocked |
| 外部known-PID客户端＋服务端RSS/PSS | 前/后同时端点可用 | endpoint合计，不是连续峰值 |
| wrapper后代枚举 | 曾遗漏Valkey child | 保留原字段，排除其“总内存”资格 |
| tmpfs真实journal、进程终止恢复 | 已执行 | 不代表设备掉电 |
| 持久化性能、coherence/stall细分 | 未测/不可用 | 不作领先或因果声明 |

完整准入与原始错误在[admission.json](hardware/admission.json)。内核宣称的CPU型号和宿主共享时间不足以证明真实物理分配。三轮结果不足以对小幅、区间重叠的差值声称统计显著。

## 12. 下一条研究路径与合并决定

下一步优先处理两个低成本的真实强对照：消除普通读临时PreparedRead构造的直接路径，以及相同宽度的压缩正向坐标。它们先回答当前收益中有多少来自代码生成、句柄数组占用和目录绕过。

再检验直接原生表和同构gate，研究搬移与TTL摘要能否共用一次已付费的物理放置过程。对组g，已知进入成员I_g和离开成员D_g时：

\[
S'_g=(S_g\setminus D_g)\uplus I_g,\qquad
L'_g=\min(L_g,\min_{x\in I_g}\phi_g(d_x)).
\]

这里保留精确 resident 身份的多重集划分，并按目标组固定 anchor 的 φ_g 编码进入者。离开成员不要求立即上调下界；进入成员带来必要的下降证据。已知新空组从infinity开始，rehash可以在现有放置pass内重建gate。但实际deadline读取、转换及隐藏搬移仍须收费，不能因记录字节“经过了CPU”就宣称观察免费。这是现有下界不变量的半格推论，尚未实现为新表，也不是全球新颖性声明。[搬移门限推导](theory/RELOCATION_GATES.md)

本轮已经用实际失败收紧下一代模型的条件：新模型必须处理普通fresh-key定位、guard许可的移动性、非 Clone生命周期与观察门限之间的物理成本；只优化prepared或expiry的一项，不足以宣布完整引擎成功。paged稳定arena、窄ID、512B tile、P式retained roots、事务内直接ID apply都仍是单独候选，不能提前算入收益。

本 PR 保持 draft。正确性与数值审查通过也不会自动满足性能和原创性目标；主分支不合并。后续 [#42](https://github.com/nazozero/nazo-state/issues/42) 已写入最小强对照、下一物理结构和验收条件；从 [RESUME.md](RESUME.md) 的固定恢复点继续，不重跑已经保留的旧矩阵，不覆盖反例。此检查点没有无人值守的后台研究任务。
