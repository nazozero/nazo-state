# P / Q 最新固定成果刷新与本轮采用边界

本次为 2026-11-29 的独立只读刷新。审查者读取 GitHub 实际 branch refs、#33 / #34 的最新评论、最新固定源码的恢复入口与审查文件，并核对本轮已保留的完整路径结果。没有编译、运行 workload、修改测量源码或远程写入。本文件只更新证据与决定，不改变正在执行的 108 进程部署诊断。

## 1. 固定来源与完成状态

| 来源 | 最新固定提交 / 分支 | 此提交实际支持的状态 |
|---|---|---|
| P 第六轮最终 | [`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`](https://github.com/nazozero/nazo-state/commit/2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9)，`research/33-local-frontier-round6` | 444 个正式进程已完成，最终报告与反例固定；不重跑。 |
| **P 第七轮 R1** | [`5caadf003f938fecbd262fdb0e618f2c823fde15`](https://github.com/nazozero/nazo-state/commit/5caadf003f938fecbd262fdb0e618f2c823fde15)，`research/33-minimum-coordination-round7` | 源码、实际 ELF、合同验证及独立分配 census 已固定；390 进程正式 timing 仍是计划/待完成审计事项。固定树没有新一轮完整性能报告或最终采用决定。 |
| Q 第六轮最终 | [`dcd79a70eea2dbd3939fddb242e87d7d79342efc`](https://github.com/nazozero/nazo-state/commit/dcd79a70eea2dbd3939fddb242e87d7d79342efc)，`research/34-observation-round6` | 318 个正式进程、5,886 条聚合记录、660 个汇总单元及 32 个独立计数快照已完成；最终报告保留全部反向结果。 |
| **Q 第七轮 R1** | [`1d5ba7a773ef1c4c690d31e2d2380175165bccb1`](https://github.com/nazozero/nazo-state/commit/1d5ba7a773ef1c4c690d31e2d2380175165bccb1)，`research/34-minimum-storage-round7` | 源码、计划、二进制、语义/差分/ELF 准入固定；最新评论报告 403 个 timing 进程正在进行，随后 31 个 census 进程。固定树未提供完成的正式计时/census 结果；RESUME 明确尚无 timing conclusion。 |

远端 main 仍为 `306d40af3cbf2fa591ddc7735064078ce2000903`，两个第六轮分支也未改变。本轮 F 的刷新时冻结提交为 `2a89e185e5b1f630621e81775e3ee1d3c162e8b6`。不得继续把 P / Q 的“最新检查点”写成仅有第六轮，也不得将第七轮准入/smoke/计划数量写成已完成性能数据。

P R1 的 Git tree 为 `3bcefe63f40728f16f441614216c738e4e256148`，其固定审查记录的实际 timing ELF SHA-256 为 `8b0152f01a27795ffac54ecb020f949044ddfef04835faf5809b6f5e1c120676`。Q R1 的 Git tree 为 `6aeb2e3571dfea22f5c47644bb9f7c50caebcc9b`。Q 的最新评论说明本地测量提交 `d8d6a885664d5447c167e8bba61d02aa0d710bfa` 与发布提交具有该同一 tree；本次直接核实了发布提交的 tree，不改写它保留的原始测量身份。

Q 的 [BUILD.json](https://github.com/nazozero/nazo-state/blob/1d5ba7a773ef1c4c690d31e2d2380175165bccb1/research/minimum-storage-round7/measurement/BUILD.json) 记录 Rust 1.100.0、`-C target-cpu=native`，以及 mapbench `254199c83f39cef20d132d408c0cf058a4e691421b0ba89560c1bfe6c9001257`、enginebench `cec938adf4c78620f03fe6b671bfc2762f4a99b3f31474089971f6ea4f43106f`、storage-census `f3c64f63f00e4f75b185d6186effae9c81882d677ccd880439ea25496d872970`。这里引用的是远端固定 receipt，本次没有取得或执行这些 P/Q 本地 ELF，也不将它们与 F 的 ELF 混同。

## 2. P：可直接继承的事实，及尚不能继承的性能结论

### 第六轮决定保持有效

P 的纯读与独立写优势是真实的条件结果，但固定 participant 的 Inline 没有成为通用 Baseline 替代。它保留 O(P) 写者扫描、O(SP) participant slots、被暂停 callback 阻塞整个 shard 等成本；混合 reader 回退、热点 writer CPU 增加及旧 Scoped 的 hot-pair 反例仍有约束力。Projected 的精确原生生命周期能力不等于每个普通 Store 必须承担它的分配/定位/回收表示。

第六轮的普通必要合同继续保留：作用域内借用、非 Clone 原生所有权、FnOnce 只调用一次、旧值同步 owned return、完整 declared footprint 的事务保护、全部发布先于任一 guard 释放，以及正确的 TTL 与同步持久化顺序。不要从研究原型导入 Baseline 实际并不存在的 per-object Arc、全局 Root CAS 或稳定地址义务。

来源：[P6 完整报告](https://github.com/nazozero/nazo-state/blob/2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9/research/local-frontier/REPORT.zh_CN.md)、[P6 恢复入口](https://github.com/nazozero/nazo-state/blob/2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9/research/local-frontier/RESUME.md)。

### 第七轮新增两个小而具体的候选

1. **Const-N transaction guard 数组。** 用安全的 `[Option<RwLockWriteGuard>; N]` 代替仅存 guard/id 的 Vec；升序去重 shard 顺序、完整 footprint、一次 post-admission TTL 时刻与提交顺序不变。只把 guard handles 放到栈上，retired V / Record 的 Vec 保留。
2. **拒绝的条件插入候选在锁外析构。** `insert_if_absent` 将未接受的 V 放在外层 `Option`，只在接受时 `take`；占用键拒绝后，在 `update` 已返回时销毁候选。同样的小改动适用于 `DurableStore::insert_if_absent`。

固定的独立 census 已完成，实际事实是：N>0 transaction 每次少一次 guard-container allocation 和对应 deallocation，N=2 少 32 requested bytes；普通 read / update-Keep 原本就没有该分配。两种 backend 合计 528 个 native 对象逐对象 exact Drop=1。改变值的事务仍有 retirement-container 及真实 native payload 成本。**这些是分配次数/请求字节与析构事实，不是新的吞吐、CPU、RSS/PSS 或尾延迟收益。**

R1 还保留：新 Stack/Fair 14 tests、修改后的 Parked 对继承 10 tests 的 debug/release 准入、四个真实 control compile-fail doctests；小 patch 在独立 Baseline checkout 上通过 45 项既有测试，另有 durable rejected-candidate 的慢析构/同步写/reopen 检查。这里引用固定报告的已执行结果，本审查没有重跑。

条件插入的结论必须精确：它解决的是**占用键上未接受候选**的锁内 Drop。已接受后又编码/commit 失败的 staged owner，或任意用户 callback 内部局部变量的析构，仍可能发生在保护范围内。因此现有 F 报告中的“retired old owners 在锁外 Drop”不能扩张为“所有 native Drop 都在锁外”。

P 的 Mutex、显式 fair unlock、原 Inline、Parked 都是独立实验控制。R1 没有证据让 F 增加运行时模式、替换普通读协议，或许诺公平/有界等待。新 390 进程计划采用每线程固定操作数和固定 mix、全部线程完成才结束，有助于避免饥饿改变已完成工作比例；截至固定 R1，它仍不是完成的性能结论。

来源：[最新评论 R1](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7257507445)、[RESUME](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/RESUME.md)、[README](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/README.md)、[EXPERIMENTS](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/EXPERIMENTS.md)、[最小 patch](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/minimal-baseline.patch)、[独立合同审查](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/review/CONTRACT_REVIEW.md)、[census 完成报告](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/census/README.md)、[实际 ELF 审查](https://github.com/nazozero/nazo-state/blob/5caadf003f938fecbd262fdb0e618f2c823fde15/research/minimum-coordination/review/ELF_REVIEW.md)。这些文件已完整读取；R1 目录没有新的最终 REPORT / DECISION 文件。

## 3. Q：直接表示与惰性路径保持，hash 过滤仍待结果

### 第六轮完成的决定不变

普通 non-Clone Value 不要求永久地址稳定。继续以直接 inline 成熟结构为起点，停止颜色地址/指针排列扩展，不强制融合 P/F/Q。地址路由确实删除了某些预留后 split 的 native-hash 读取，但显式同布局控制也删除同样的读取；自然增长只有 180 / 393,204 次 route 位于投影窗口，完整 hash 碰撞有 16 倍 raw slab 保留反例。它们不能成为完整引擎采用理由。

也不能从 u64 结果全局删除 resident cached hash：第六轮 bytes64 的完整增长/重建存在反向结果。该比较同时改变 API、layout、完整 hash 过滤与重算行为，尚不能把全部差异归因于单一 hash 指令；resident cache 也不能替新查询提供第一次路由所需的 hash。PreparedRead 的准备成本与复用合同应单独计费。

来源：[Q6 完整报告](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/REPORT.zh_CN.md)、[Q6 决策](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/DECISION.md)、[Q6 最终恢复入口](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/RESUME.md)；三份已完整读取。DECISION 中的后续 C2 待办已被最终 REPORT / RESUME 的完成状态覆盖。

### 第七轮已经固定的成本问题

- 同 HashTable、同 cached layout 分离 resident hash 的 load/recompute 与完整 hash prefilter；另用 lean record 给真实 stride 定价。成熟 foldhash 与固定 DefaultHasher 分开比较，不能泛化旧合成 hasher。
- 把 50% 与约 85% occupancy、新键 churn、容量演化、真实拥有堆资源及大 inline Value 纳入；固定 live count 不能代替固定 physical capacity。
- **保留 absent-only 惰性插入。** Q 对实际 hashbrown 0.17.2 的 source 审查指出，`HashTable::entry` 会先 `reserve(1)` 再查已有键，满容量 hit / Keep / Delete / 后续失败可提前产生不必要的结构工作。不能因看见两次 API 调用就把 Baseline 改成 Entry。
- Baseline 候选仅把六个查找谓词变成 `e.hash == query_hash && exact_key_eq`，没有新增记录字段、锁或时间元数据。已有 full-hash 相同的冲突仍必须执行完整 Eq；正确性依赖正常的 Hash/Eq、borrowed identity 与同一稳定 store hash builder 合同。

这个 prefilter 每遇到 fingerprint candidate 都多一次 resident-hash load/compare，包括真命中；只有 full-hash 不同的假候选才少一次 Key Eq。**没有已完成结果证明它对普通 hit、短键、长键、完整碰撞及总体 CPU/tails 净获益。** F 应吸收 Q 随后的固定结果，不在此复制它已声明的 403 进程矩阵，也不在当前冻结源上先行加入过滤。

R1 已固定的准入包括 140,000 差分操作、17 个 Baseline-filter 语义 tests、32 个 full-state harness smoke 以及独立计数程序的正确性 smoke。smoke 不作为 timing，计划的 31 个 census 进程 / 311 count rows 不作为已经完成的计数事实。

来源：[最新评论 R1](https://github.com/nazozero/nazo-state/issues/34#issuecomment-7257585138)、[RESUME](https://github.com/nazozero/nazo-state/blob/1d5ba7a773ef1c4c690d31e2d2380175165bccb1/research/minimum-storage-round7/RESUME.md)、[README](https://github.com/nazozero/nazo-state/blob/1d5ba7a773ef1c4c690d31e2d2380175165bccb1/research/minimum-storage-round7/README.md)、[完整 prior/cost 审查](https://github.com/nazozero/nazo-state/blob/1d5ba7a773ef1c4c690d31e2d2380175165bccb1/research/minimum-storage-round7/review/PRIOR_AND_COST_AUDIT.md)、[精确六谓词 patch](https://github.com/nazozero/nazo-state/blob/1d5ba7a773ef1c4c690d31e2d2380175165bccb1/research/minimum-storage-round7/baseline-filter/baseline-filter.patch)。这些文件已完整读取；R1 目录没有新的最终 REPORT / DECISION 文件。

## 4. 对当前 F 第七轮报告与 draft 决定的影响

P / Q 新固定成果加强了“继续删明确工作、维持直接表示”的方向，**没有推翻当前 no-promotion 决定**。F 的 450 个已完成观察保留如下同时成立的结果：

| 条件 / 指标 | Baseline | 当前 candidate | 解释边界 |
|---|---:|---:|---|
| native，65,536 keys / 256 shards，无到期 sweep ns | 5,244.054 | 230.599 | 当前实际 ELF 已确认删去未到期 shard 的读锁获取/释放。 |
| 同条件完整稀疏过期 cycle ns | 6,162.175 | 1,626.675 | due shard 仍做完整 native 扫描；16 shards 下收益不显著。 |
| 同条件普通 native read ns/op | 34.987 | 38.982 | 平均成本回退必须保留，源码不变不等于机器码或成本等价。 |
| 同条件 churn P99.9 ns | 480 | 586 | 均值改善不能替代尾延迟。 |
| 同条件 tx2 P99.9 ns | 517 | 564 | 事务位置复用不是全部事务尾延迟保证。 |
| 4-worker byte read M ops/s | 16.427 | 14.059 | Kevy 为 18.682；当前尚未完成通用强对照目标。 |
| 4-worker byte mixed50 M ops/s | 7.702 | 6.285 | Kevy 为 7.266；不能用维护收益抵消该回退。 |

数字来自 [NUMERIC_REVIEW.md](NUMERIC_REVIEW.md) 的独立聚合复核，完整范围及异常保留。4-worker read 的 process CPU ns/op 同样为 Baseline 206.761、candidate 218.084、Kevy 181.211；因此不能把下降径直解释为只是在等待。各指标是独立 run/metric 的中位数，不应拼成同一条代表性记录。共享 guest 与宽 run range 限制因果判断，不能自动解释或免除不利观察。

[CODEGEN.md](CODEGEN.md) / [CODEGEN.json](CODEGEN.json) 只证明绑定 ELF 中的 sweep 机制：每个未到期 shard 以 gate load/compare/branch 跳过读锁；整次 sweep 仍有 cursor RMW、时钟和 origin 编码，到期分支仍写锁/扫描。普通 read 已内联，本次未独立证明其完整机器码等价。不可把 sweep 的静态证据扩展为普通路径零成本或 PMU 因果结论。

正在执行的额外部署/配置同步 ack 诊断具有更弱的 payload oracle、传输、batch latency、process accounting 和存储介质边界；其结果也不能覆盖以上 no-promotion 决定。

## 5. 最小后续动作

当前 108 进程诊断期间不改任何测量源。结束后，P 的 guard-array 与 rejected-candidate Drop 可作为两个独立、可审查的小 patch 排入下一固定源码：前者与 F 的 transaction bucket-position 复用需要组合审查，后者同时覆盖内存与 durable 条件插入。它们不是新并发协议，也不要求 retired native V 上栈。任何新源码都需独立标识，不能继续沿用本轮 450 行作为它的性能结果。

**最小普通路径调查应收敛于当前已观察到的 ordinary-read 回退。** 先在现有实际 ELF 中定位 Baseline / tx-only / candidate 被内联的完整 read 路径，核对 query hashing、shard admission、bucket lookup、TTL 分支、callback 与 unlock，以及实际布局访问是否一致。保持相同输入/hasher 合同，不先添加新快路径、记录字段或锁协议。若仍不能可靠分离，明确保留“机器码差异与回退原因未定位”；不能由源码相同或共享 guest 推出无回退。

之后只有已定位、可删除的成本才支持一个窄消融与对应测量；完整来源、真实 CPU/尾延迟及 #35 的硬件边界继续保留。Q 已冻结的 existing-hash prefilter 正在覆盖一项相关候选，应先接收其完成报告及反例，避免建立第二套同问题实验。P 的全工作完成合同也可吸收进今后的混合并发比较，但不能提前采用其尚未完成的协调策略排名。

可用于正文的结论是：**本轮已把稀疏维护的一项实际协调成本从完整 Baseline 中删掉，并保留强反例；尚未证明普通读取、混合负载、CPU、内存和尾延迟共同满足通用默认验收。继续保持 draft，吸收 P 已证实的最小分配/析构事实与 Q 的惰性路径约束，先解释当前普通路径回退，再决定下一处删除。**

## 6. 2026-11-29 23:17 Asia/Shanghai 追加刷新：P R2 已完成，采用范围进一步缩小

本节追加在前述 R1 快照之后，不改写历史。**本节覆盖第 1、2、5 节中“P 的 390 进程尚待完成”及“guard-array 排入下一最小采用候选”的当前状态表述。** 同时，本轮 F 的 108 进程诊断已经全部完成；此前“正在执行”的表述只描述上一快照。此次只读读取远端固定文档并追加证据，没有编译、运行实验或修改测量源。

### 新固定来源与完成状态

P 的 `research/33-minimum-coordination-round7` 已推进至 [`8250e7456092ccb880f4ef38478255d44b47d9f5`](https://github.com/nazozero/nazo-state/commit/8250e7456092ccb880f4ef38478255d44b47d9f5)，父提交正是 `5caadf003f938fecbd262fdb0e618f2c823fde15`，Git tree 为 `b301388dbd0dd0a59a4da921a1d49387feaa44f9`。完成提交时间为 2026-11-29 15:09:12 UTC。实际测量源码仍为 `5caadf003f938fecbd262fdb0e618f2c823fde15`，实际 ELF SHA-256 仍为 `8b0152f01a27795ffac54ecb020f949044ddfef04835faf5809b6f5e1c120676`；不能将最终采用表达式追认为该 ELF 的一部分。

R2 固定了 **390/390 个新进程、258,000,000 个已完成 timed operations、零失败**，没有替换不利运行。14 个条件、65 个 backend/condition 组合、三轮，吞吐与延迟分开运行。每线程操作数及每 100 步的 mix 固定，全部线程完成后结束阶段，因此 reader 饥饿不能悄悄改变已完成读写比例。原生 payload 为非 Clone 的 `Vec<u8> + String + version`；64B/4KiB 指 Vec buffer 大小，不能将后者当作 F 的 4KiB inline Record 对照。每进程检查完整预期版本、Vec/String 内容和实际销毁，包含分配、填充及 Drop。

其固定内部交叉审查另报告 780 个延迟分布、1,789,650 个 exact bins、56,760,000 个延迟观测、3,900 个分位数/空值单元的复核。这里继承远端已完成报告及归档身份，不声称在 F 重新运行或重新独立计算了这 258M 引擎操作。

本次直接重新读取 Q 远端 branch ref，仍为 `1d5ba7a773ef1c4c690d31e2d2380175165bccb1`，没有新的完成提交；第 3 节对 Q 的已完成准入与待发布计时/census 边界继续有效。

来源：[R2 RESUME](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/RESUME.md)、[完整报告](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/REPORT.zh_CN.md)、[最终 F_HANDOFF](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/F_HANDOFF.md)。三份已完整读取。

### 最终只推荐拒绝候选的锁外同步 Drop，不采用 guard 数组默认替换

P 现在仅推荐 [`adoption/rejected-candidate-drop.patch`](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/adoption/rejected-candidate-drop.patch)。它基于 Baseline `306d40af3cbf2fa591ddc7735064078ce2000903`，只修改 `Store::insert_if_absent` 与 `DurableStore::insert_if_absent`，共 **8 行增加、4 行删除**。patch SHA-256 为 `ba6d2eaa5b5feb7759dd0030bb2d522154a5686ab7d78480d017f6c7b94aa810`，Git blob 为 `69cb5d272be579cf3adfa0138445a4f9d5dd2c07`。

最终表达式直接使用已有 `update` 的 R：占用键返回 `(Change::Keep, Some(value))`，接受候选返回 `(Change::Put { ... }, None)`；外层调用 `.is_none()`，durable 使用 `Result::map`。未接受的 V 因此在 update/mutate 与 shard guard 都已结束后销毁，原调用仍等待实际析构完成才正常返回 `false` / `Ok(false)`。不新增注册、引用计数、回收队列、allocator 调用或锁模式，保留拒绝路径不增长 WAL 的行为。移动 V 的表示仍可能有机器码成本，不能称任意 Value 都没有搬运。

该最终 R 表达式比冻结计时源码的外层 mutable Option 更短，但**它没有独立吞吐、CPU、RSS/PSS 或 P95/P99/P99.9 测量结论**。P 在独立 Baseline checkout 单独应用最终 patch，四个针对实际 Store/DurableStore 的目标测试通过 debug/release，fmt 与严格 Clippy 通过；验证包括暂停 rejected Drop 时同 shard 的另一个操作可进展，原调用等待 Drop 真正结束、native buffer 身份、过期后接受以及 durable WAL/reopen。它是缩短排他区间的可审查修复，不是整个引擎提速证明。

范围仍限于**未接受的占用键候选**。已接受后编码/commit 失败的 staged owner、用户 callback 内部局部值及既有 no-panic/no-reentrancy 合同不因此改变。durable 的最终 `healthy()` 检查现在早于 rejected Drop；在锁外析构期间别的写者可能失败，因此已有最后一次健康检查至响应之间的窗口变宽。没有删除健康检查或确认未同步写入；若 F 要求更强的响应时健康合同，必须单独审查该边界。

**初始 `minimal-baseline.patch` 不是最终推荐补丁。** Guard-array 每个 N>0 事务少一次 allocation/deallocation 的 census 事实仍成立，但完整 hot-pair 反例否决默认采用：

| P R2 条件 | Baseline | Stack guard-array | 当前决定 |
|---|---:|---:|---|
| 4-thread hot pair，吞吐 Mops/s，中位数 [min, max] | 0.798 [0.673, 3.643] | 0.473 [0.407, 0.790] | 中位数降低约 40.7%；保留重叠范围及 Baseline 的快运行。 |
| 同条件 phase CPU ns/op | 1,617.8 | 2,704.5 | 增加约 67.2%；少分配不等于较低完整成本。 |
| 4-thread ordinary pairs，Mops/s | 2.044 | 1.979 | 没有通用事务吞吐收益。 |

显式 Fair 的 hot-pair 仅 0.059 Mops/s、10,282.3 CPU ns/op；不能作为全局默认解法。没有 PMU 或隔离干预支撑把 guard-array 的反向结果归因于某个具体调度或缓存机制。来源：[最终采用审查](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/adoption/REVIEW.md)与上述完整报告；本次完整读取了该审查和真实 patch。

### 新条件正例也必须继承，不将 P 简化为“所有混合都退化”

| 8-thread 固定工作条件 | Baseline Mops/s / CPU ns/op | Inline Mops/s / CPU ns/op |
|---|---:|---:|
| 单热点纯读 | 9.401 / 678.4 | 190.194 / 21.4 |
| 单热点 99:1 | 6.733 / 759.5 | 23.958 / 142.7 |
| 单热点 90:10 | 5.050 / 907.2 | 5.813 / 1,051.6 |
| 单热点 50:50 | 4.451 / 822.5 | 2.765 / 2,322.4 |
| 单热点纯写 | 4.444 / 688.6 | 3.889 / 1,157.6 |
| 普通 65,536 keys，90:10，64B Vec | 6.455 / 488.0 | 11.479 / 431.3 |

最后一行是 R2 新的有效混合正例，不能被第六轮不同 dedicated-role 合同的混合反例抹去。该条件 Parked 也达到 11.760 Mops/s、463.3 CPU ns/op；完整构造至 Drop 的吞吐为 Baseline 5.123、Inline 8.740、Parked 9.706 Mops/s。普通 90:10 的 Inline read P95/P99/P99.9 为 0.712/1.051/20.878 µs，Baseline 为 0.927/1.478/90.722 µs；write 为 0.994/1.557/65.298 对 1.429/2.376/190.710 µs。这些只按各自原合同继承，不能与 F 不同 hasher、工作量和计时阶段直接横拼。

正例并未使该协议成为默认：热点 50:50 的吞吐与 CPU 显著反向；普通 4KiB Vec 的 Inline 吞吐 5.362 对 4.822 Mops/s，同时 CPU 765.3 对 705.0 ns/op、write P99.9 239.073 对 192.176 µs 更差；普通 90:10 workers-ready 的增量 RSS/PSS 没有改善（Baseline 18,788/18,719 KiB，Inline 18,796/18,727 KiB，Parked 18,828/18,759 KiB）。固定 participant API、O(P) 写者扫描、O(SP) slots、prepared/dynamic registration/persistence 的缺项仍在。该研究没有与 Kevy、Redis、Valkey 建立最终等价完整引擎验收。

全部结果仍是共享 guest 的有限闭环 batch：最短 phase 5.187 ms、32 个 phase 不足 10 ms、最差启动偏斜占 phase 30.68%；热点 99:1 的 writer 只有 8,000 样本，P99.9 排名之后约八个观测，不能通过 F 的至少 100,000 样本门槛作为稳态尾延迟验收。固定全部线程完成减少了工作比例偏差，但先完成的线程退出仍会降低剩余尾部的争用。

### 对 F 当前报告与下一步的明确修正

正文继承表应将 P R1 的未完成状态更新为 R2 的完成提交，同时保留实际测量源 `5caadf` 与最终 patch 的不同身份。下一步候选应只保留针对 rejected native V 的小修复审查，**删除 guard-array 默认集成计划**，不导入 Inline/Parked/Fair/Mutex 的新产品模式。P 的正例、完整反例与边界都应继承，不扩张为全负面或全面优胜。

F 的 450 进程不晋级结论不变，108 部署/配置确认诊断也不替代逐键原生合同或跨引擎故障保证。本次没有把最终 P patch 混入 F 的固定测量源，也没有把 P 的数字追加成 F 的性能样本。另行完成的 [普通 read 代码生成调查](ORDINARY_READ_CODEGEN.md) 对该实际 u64 action 找到了正常路径同形，仍未解释动态回退；这个原因缺口、Q 尚未发布的完成结果和实际硬件验收分别存在。
