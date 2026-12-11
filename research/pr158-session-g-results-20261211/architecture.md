# PR #158 · 会话 G：TimeSeries / Probabilistic

2026-12-11 11:41 UTC 架构研究快照。首轮 main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`，因果父版 `3207c15d75d926846fde6d3e368d4de81a4dca3d`。11:33 UTC 已再次核对最新 PR head `ff77e624151ad976ce7ef4440fe2a95b3e96c507`，不替换首轮基线。算法专项分支：`research/pr158-session-g-timeseries-probabilistic-20261211`。

**本页记录源码分析、已发布实现与约束；已经发生的首轮实测、原始证据与不利结果见同目录 README.md。** Gorilla 位字段重写已被实测否定，不建议采用。其他候选仍分别按实际证据判断，没有全局帕累托最优结论。A 负责共享架构和集成，G 不直接更新 PR head 或 main。

## 继承证据

继承 `fca666f8` / `33d0c85f` 的 TimeSeries、Probabilistic 能力边界，以及 `docs/convergence/pr158-resume-20261211/README.md` 和同目录的 capability、roundtrip 报告。它们已经验证默认/关闭能力、原生字节、绝对 TTL、no-evict、RDB 拒绝及恢复边界；不重复已完成的大矩阵，也不把 O0、metadata、符号移除当作全功能运行收益。

既有恢复材料提及的旧 aeb210b Native TS 候选源码未恢复，原“六项失败”逐请求定位仍未取得。当前协议为独立重建；没有把新 oracle 冒充旧六项的一一修复。A 已确认按本轮精确反例、传输轨迹与恢复观察接收，原未定位项单列。新协议性能两臂均继承同一 A distributed predicate，不把该共同因子归功于 G。TimeSeries 旧 RDB 重载缓存字段差异不能扩大为 Native 字节比较豁免。继承 list payload、no-op accounting 和 A/A 波动等负面证据；先前 13 项核心候选没有因此整体接受。

## 表示与必要成本

TimeSeries 在统一 Native 值内保存 labels、规则、聚合状态和 chunks。压缩块采用时间差的差分与浮点位模式 XOR，普通块保存完整样本；`src/native/timeseries/chunk.rs` 保留块的编码状态。顺序追加、乱序 upsert、保留期删除和规则更新具有不同成本，不能只用顺序追加代表整体。压缩域、浮点原始位、整数时间戳、重复值策略、规则开放桶均属于数据合同。

`Native::sketch_update`（`src/native/probabilistic.rs`）借用旧值解码，修改时 COW 复制相关数组，再编码完整 afterimage。隔离失败修改、保留 TTL 并通过原生提交是必要的；每次只改少量单元仍复制整数组则是进一步研究对象。

| 结构及源码 | 当前表示与查询 | 可研究的冗余；必须保留的约束 |
|---|---|---|
| `probabilistic/bloom.rs` | 分层 bit array；两次 Murmur 哈希生成位置 | 解码分配 descriptors、非 extended 格式重算 ln、活动层 COW。保留各层 hash domain、容量、hash 数、error 和已存在假阳性，不能从缺失的原始元素重建旧过滤器。 |
| `probabilistic/cuckoo.rs` | 每槽指纹字节；双桶、多层、迁移回滚 | EXISTS 仍完整 count，ADDNX 重复 hash；可研究早停与复用。删除顺序、重复指纹和失败回滚保持。导入/增长路径不能一概假设桶数为二次幂，不能无条件把余数改成位掩码。 |
| `probabilistic/countmin.rs` | 行优先 packed cells，1/2/4/8 字节 | query 见零可早停；increment 两次重哈希；merge 先建 `Vec<u64>` 再写 packed cells。权重按原顺序作 i128 运算，保留 overflow/underflow、逐项失败后继续及目标 cell 上限。 |
| `probabilistic/topk.rs` | HeavyKeeper counters、最小堆、持久化 RNG | 碰撞时重复计算未变化计数的概率；本轮候选如下。保留每次随机观察、heap 次序、零增量、计数回绕、驱逐项和完整状态。 |
| `probabilistic/digest.rs` | packed `(f64 mean, u64 weight)`；merged/unmerged 状态 | 压缩暂存、重复扫描多查询；可研究复用缓冲和批量顺扫。等值 centroid 次序、逐项浮点累加、分数 compression、压缩次数及查询触发的表示提交均不可省略。 |

上表源码均位于 `src/native/`。CMS merge 的更小暂存可按目标 cell_size 编码，但须先完成所有 weighted 计算，再统一判定最终上限；提前返回某格溢出会改变后续下溢的错误优先级。

## 算法候选与已经执行的验证

| 候选 | 具体变化 | 等价性与可能代价 |
|---|---|---|
| TopK 概率复用 | `topk.rs`：首次碰撞计算概率，仅成功递减且还有观察时重算 | powf 表达式和 RNG 次序不变，不增加常驻查表。冻结父版标量 oracle 比较每步编码与驱逐；增量 1、无碰撞也需作为退化控制。 |
| TopK 精确零概率 | 仅原概率表达式得到 `0.0` 时，以模 2^64 加法一次推进剩余 SplitMix64 状态 | 混合输出不反馈随机状态，因而失败观察可代数合并；不设 epsilon、不替换非零小概率。最小正次正规概率配随机零值仍必须命中。 |
| 压缩位字段读写 | `timeseries/chunk.rs`：单字节字段保留直接路径，跨字节字段用至多两个小端 word | 格式不变，保留字段外 bit、短尾部与非法读取游标行为。字节式 oracle 覆盖偏移、0–64 位宽、跨 word、极值时间戳及 IEEE 位；规则范围读取实际吞吐 0.769530×，因此不建议采用。 |
| TWA 流式邻接积分 | `timeseries/aggregate.rs`：串联前邻居、桶内有效点和后邻居，移除每桶临时 Vec | 沿原相邻段和浮点运算顺序积分，保留 NaN 过滤、边界插值、空桶与零宽区间。以物化父版比较结果位，不用容差掩盖变化。 |
| TimeSeries 编码容量 | `timeseries.rs`、`timeseries/context.rs`：计算完整编码长度后一次预留 | 计入 labels、规则/context、source/latest、块头及实际初始化 payload，不能按声明 chunk capacity 分配。编码字节保持；多一次元数据遍历也有成本，须同时测小序列和多块。 |
| HLL 已缓存计数 | 在既有 Native edit 边界内校验 HYLL header；dense 缓存有效时不展开 16,384 个寄存器，sparse 缓存有效时只校验完整 run 覆盖 | p=14、6-bit dense、稀疏布局、Murmur、Ertl 估计、缓存字节、TTL 和持久化不变；未缓存与 PFADD 原解码为负对照。PF* 仍为基础 Redis 能力，不归入可关闭的 Probabilistic 模块。 |

上述均为算法/准备过程候选；没有通过改变 WAL、ACK、持久化强度、功能或精度换取速度。

| 独立生产改动 | 精确提交 |
|---|---|
| TopK 概率复用 | `6f3e7a0807aafeb78c6c3f14b57a4218d0695649` |
| TWA 邻接流 | `5f4e63e692ee553e4019dde6493ab9e94262e5cc` |
| Gorilla 位字段 I/O | `c7f2beee91768bf0b73d5db8ad3ca2fc528ab753` |
| TimeSeries 编码容量 | `8c10ea01c39e34a34d4f0cc6b14e63a73745cc7b` |
| TopK 精确零推进 | `f3e3b70319a869f8763db7b6e26d01359a9a8bbc`；格式收尾 `6c0aa34c0ed7489238df22d11506977bd21dfceb` |
| HLL 缓存读取（独立父 3207） | `e87f0f643264cc73960f729c7283587175644a1e`，分支 `research/pr158-session-g-hll-cache-20261211` |

五项组合 `6c0aa34` 的 Actions run `48756580911` 实际 success。correctness 与默认 ThinLTO release-correctness 均通过；18 个新增测试在 core+persistence 和 workspace/all-features 各实际执行，包括 8 个 TopK、3 个 TWA、4 个 chunk、3 个容量测试。原始日志压缩文件、原文 SHA256 和逐名观察在 `correctness/6c0aa-receipt.json`。push 条件跳过的 optimized-correctness/native-service 不计作通过，也不据此声明跨平台或性能。

HLL `e87f0f64` 的 run `48758999021` 实际 success。14 条 HLL 测试 ok 分属 no-default 4、persistence 5、workspace/all-features 5 次执行，不是 14 个不同测试。缓存错误优先级、所有稀疏 opcode、非规范但有效布局、父版估计/编码与 TTL/Write→Sync→Write 重开均纳入。完整服务实测已有 PFADD、缺失键与 Sync 反面，已进入独立风险复验，不能宣称所有 HLL 命令受益。

保留两类已发现失败：TopK 零概率提交首次 rustfmt 停止，后续只做格式修正；本地父版三 surface 驱动第一次短门中 Native Write/Sync 2/2 通过，而 Embedded Write 因驱动错误地只接受 bulk 数值停止。现有 TS RESP2 数值合法使用 simple string，修正只扩大合法表示解析，timestamp 与 f64 bits 比较未放宽。原不完整六格不能记为通过。

## 独立实验执行状态

`tools/redis_compat/pr158_session_g` 使用同一冻结 driver 的 Native、EmbeddedCommands、TCP 三种编译模式，完整默认功能，O3/LTO-off/debug0/CGU128。所有计时回复与终态校验，CPU、RSS/PSS、固定直方图、数据集、源码/feature/ELF 哈希和重开结果都留痕。此实验 profile 与默认 ThinLTO 正确性门明确分开。

首次 hosted smoke 为 `research/pr158-session-g-actions-20261211` 的 `a8760060540b20866a5b0f15be63ba58c1cafac7` / run `48762154898`。它只进行有限功能/构建与 ACK 重开，所有 duration1/sample1 结果不允许作为性能。首轮 HLL full 与 Native screen 已按 cell 完成 A/A 与均衡 AB/BA，完整数据见同目录四个原始 ZIP；A/A 不稳定不扣噪，不能把样本剔除后称收益。不同 runner 的绝对值不混合。TopK 精确零的大增量碰撞是明确极端边界，不能替代一般 TopK 负载。

尚未接受的 CMS packed merge 草稿保留在独立工作区，没有推送为有效改动。其目标是把 8N 字节中间 u64 矩阵改为目标宽度 packed staging；审查同时发现 Vec::new 的重复扩容成本，以及公开 cell_size/width/depth 可被编辑时的异常优先级边界。没有实际编译、基准与错误序验证前，不根据静态少分配直接采用。

## 查询与模块化的后续方向

Native TS 协议在独立分支 `research/pr158-session-g-native-ts-20261211`。初始候选 `1767b79b876717f60ba85e6cd9d45ccab3d1a2e8` 继承 F `fd4f648f` 及 focused checked-topology patch；c7b15a78 的 run 48764415406 已实际通过完整 correctness/release。后续继承 F df68302 save-current 修复，并补真实 TCP transport 与 Write/Sync 开放桶恢复。最新 `6d3a294a5842630c5371b8abed2e6cbaa12bdd24` 只修新 Lua 测试对拒绝层级的错误假设；48772908340 正在执行，新增 TCP 持久化测试尚不能提前算过。每轮原始失败保留，不能从后来的绿灯抹去早期未执行范围。

新协议复用原本地 query/Selection/snapshot，以 u64/f64 位块传输，保留开放聚合 Context、原操作 ACL、逻辑 DB、排队绝对截止时刻、拓扑 fence 和 COUNT 对齐/内存预算。关键反例为两条源历史经过 retention 后具有相同 DUMP，但开放 SUM 桶分别为 28/37；DUMP 缺少的信息不可能由保留样本恢复。旧 peer 的大时间戳 LATEST 明确返回无法精确表达，不能以错误值充当兼容结果。协议说明和测试名单在该分支 `research/pr158-session-g/native-ts-20261211/README.md`。

此协议不引入新存储引擎、常驻缓存或本地 Lua 依赖。其 private envelope 不进入普通命令 catalog，metadata 的额外处理只在未注册冷路径；普通 Keys 枚举大小保持。旧 peer compatibility 仍可能使用远端 Lua，不能声称强制取消历史引擎 CPU。F 的无路由变更 SAVECONFIG 修复及原八个测试已由 e93abc76 继承；A 已接收 F 原提交时跳过这一重复依赖，G 不独立重写其状态机。原始范围传输字节和新增 deadline 检查纳入真实协议面板。第一轮 48772482798 被 Native 测试启动器将 CPU 数当连接限额的错误阻挡，零个性能样本；修正启动器后只继续未完成面板。

服务查询位于 `crates/nazo-state-server/src/commands/timeseries.rs` 及其 `query.rs`、`read.rs`。当前仍存在全样本扫描、筛选结果物化、多聚合重复处理和跨列对齐分配。按 chunk 时间边界跳过解码、流式聚合值得研究，但必须先界定损坏块的现有报错时点；不能跳过此前会报告的错误。TWA 需要查询外邻居，FILTER_BY_TS/VALUE、LATEST、EMPTY、ALIGN、反向 COUNT 和规则边界不能被统一截断。旧 peer 查询传输的精度问题继续与 A 的既有候选协调。

完整功能构建中未发现 Probabilistic 自有常驻线程、连接字段或锁。`commands::dispatch` 的已匹配普通命令不会依次调用五族 handler；通用 `snapshot_read` 仅在序列化路径检查 digest 类型并处理可观察压缩。类型标签需支持关闭能力后的不透明值。共享 roster、命令身份和 observer 准入由 A/C/E 协调，不另造全局分发机制；静态分析不能证明指令缓存或代码布局成本为零。

未来有限修改优先复用 `src/byte_edit.rs` 的 `BytePatch` 与 `NativeBackend::native_indexed_byte_edit`。CMS/Bloom 固定长度更新可准备 count/cell/bit 补丁，避免完整 COW；批内重复单元需要有序 overlay，缺失或过期 document 仍须经过索引准入。先向 A/B/E 核对该合同和既有 list 反例；不引入私有存储，不直接修改已发布值，不将公开 `sketch_update` 回调未经约束地标成 PreserveType。

## 接受标准与不采用方案

各候选独立对照同一父版，覆盖完整功能构建的 Native/EmbeddedCommands 与 TCP；分别记录 Memory、Write、Sync 的正确性、吞吐、P99、CPU 和实际内存，保留失败与不利样本。性能期间与构建互斥，先检查 A/A 波动；没有资源独占证据时只作诊断。有限矩阵通过不外推其他平台、故障或全命令语义。

不以关闭功能、忽略罕见错误、减少采样精度、改变 RNG 序列、浮点归约次序、补丁转移到未计时维护任务换取数字。不能用重哈希替换已存 Bloom/Cuckoo，不能以计数饱和代替 CMS 溢出，不直接用 KLL/DDSketch 替代 t-digest 合同。没有端到端净收益的候选应撤回，证据保留。

## 算法主源

- Gorilla 原论文：<https://www.vldb.org/pvldb/vol8/p1816-teller.pdf>
- TS.RANGE / TWA 官方语义：<https://redis.io/docs/latest/commands/ts.range/>
- Bloom 双哈希原论文：<https://www.eecs.harvard.edu/~michaelm/postscripts/esa2006a.pdf>
- Cuckoo Filter 原论文：<https://www.cs.cmu.edu/~binfan/papers/conext14_cuckoofilter.pdf>
- Count-Min 原论文作者机构页：<https://www.cs.ox.ac.uk/publications/publication17146-abstract.html>
- HeavyKeeper 原论文：<https://www.usenix.org/conference/atc18/presentation/gong>
- RedisBloom 官方 TopK 实现：<https://github.com/RedisBloom/RedisBloom/blob/master/src/topk.c>
- t-digest 原论文及作者实现：<https://arxiv.org/abs/1902.04023>、<https://github.com/tdunning/t-digest>

这些来源用于理解算法及合同，其性能和精度数字不是 Nazo-State 的实测结果。线上文档会变化，最终兼容判定仍须锚定仓库既有参考版本和真实观察。
