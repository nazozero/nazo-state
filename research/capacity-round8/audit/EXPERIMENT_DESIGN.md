# Q8 实验口径独立审查草稿

审查者：`/root/experiment_review`。仅阅读已有源码与证据，没有启动引擎、编译或性能实验。此稿是实验设计审查，不是新的性能结果，也不构成对待实现补丁的采纳。

## 1. 已完成边界：本轮不能重新包装的旧实验

| 固定成果 | 已经完成 | 本轮可以补的真实缺口 |
|---|---|---|
| Q7 `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` | 403 timing + 31 census；16 个裸表 job、13 个完整 Store job；同布局 resident rehash/full-hash filter、Entry/lazy、长 Key、full collision、native256/Box256、增长与显式裸表 shrink；完整 Store read/miss/mixed/tx/churn/TTL | 真实完整引擎中的持续峰谷生命周期、删除后长时间保留、维护后再次增长；完整引擎同 payload Inline/Box 净成本；与 Kevy 的同字节接口生命周期 |
| F7 `ac8f724`，测量源码 `0c3f24e` | 450 complete-path + 108 external diagnostic；native read/miss/mixed/transactions/expiry、bytes 1/4 workers、18 native lifecycle observations | 18 lifecycle 已有 scalar/owned64/inline4096 从空容量填 N→2N→全部 remove+Drop→empty Store Drop。没有 delete-to-small→maintenance/no-maintenance→regrow 的净成本；没有 Inline4096/Box4096 配对 |
| P7 `8250e745` | 390 个正式并发进程；guard array 的负结果；两个 insert-if-absent 拒绝候选锁外析构补丁的独立正确性验证 | 只有新补丁确实影响的完整生命周期与正常路径回归才应追加验证；不能把 P 的初期 Stack timing 赋给最终 8+/4− 补丁 |

Q7 census 明确记录：Baseline 没有 reserve/shrink/capacity 公共 API，其字段为 unsupported。裸表的 shrink 数字不能视为现有 Store 的能力或成本。

F7 最终是测量后源码：P 的 rejected Drop 只做了新的正确性验证。若以 F7 最终代码为基线，新计时必须绑定新源码，不能重用旧450/108的性能身份。F7 原始结果还包含42次 VmHWM 端点下降；原因未确定，不能作精确单调峰值。

来源：Q7 `RESUME.md`、`HANDOFF_TO_F.md`、`measurement/CONTRACT.md`、`measurement/plan.json`、`census/PLAN.json`；F7 `RESUME.md`、`PLAN.md`、`bench/README.md`、`bench/src/main.rs:612–721`、`audit/NUMERIC_REVIEW.md`。

## 2. 先锁定一项可删除的成本，再冻结最小新计划

本轮应回答：在相同完整轨迹中，某个最小修改是否减少总 CPU/申请内存/保留，而没有把代价转移到之后的增长、普通读写或析构？

建议只有两类比较，不恢复七种旧容器、全部键长和全部 hash 控制：

1. **原生诊断面板**：同一完整 Store 的原代码与窄候选；同一 payload 的 Inline 与 Box 作为类型选择对照。短 scalar/Owned64 是普通路径回归控制；大 Inline/Box 是需要解释的移动与空桶成本。所有原生值保持非 Clone、精确身份和 exactly-once Drop。
2. **竞品字节面板**：同一输入字节和操作序列的 Nazo shortest public path 与 Kevy 7.0.0 shortest public path；使用借用读取和真正写入复制。先用一组小 payload 和一组实际大 payload，覆盖小对象常规路径与大对象生命周期，避免笛卡尔矩阵。

原生 Inline/Box 优势不能越过接口边界与 Kevy bytes 直接作算法倍率。Box 目录与整个 payload 都计入；普通 Vec/String 的 owner 移动不是 payload 内容复制。保留这三个比较各自的意义。

## 3. 完整生命周期轨迹

建议对每个控制使用同一键集/哈希种子（接口支持时）/固定操作顺序，每个控制与重复在新进程执行。候选与对照的顺序在重复之间平衡，所有实现本轮计时串行并共享已有计时锁。

| 阶段 | 必须计费的工作 | 独立校验/观察 |
|---|---|---|
| 创建 | Store 创建、配置和必要分片分配 | 记录空进程与空 Store 快照；明确是否计入 lifecycle total |
| 自然增长 | 从零实际插入到预定峰值；Key/Value 构造与所有扩容 | 峰值 live 数、每 key 的完整 payload/版本、表容量或申请字节 |
| 峰值操作 | read hit/miss 与明确比例的 mixed update；固定 live 新 key churn | 读写计数、正确最终状态、真实容量演化；替换所有旧 key 时只保留预先声明的 trace |
| 降到谷值 | 删除预先确定的大部分 key，真实 Key/Value Drop | 所有删除完成后快照、survivor 精确校验、requested-live 是否只剩存活 payload 和表 |
| 谷值操作 | 固定数量普通 read/miss/mixed/churn | 观察低 live、高历史容量是否改变查询/维护成本；不通过 sleep 制造性能收益 |
| 可选维护 | 对照不维护，候选显式维护；或两边相同 API、不同实现 | 维护总 wall/CPU、峰值申请、维护后 resident/TTL/状态；不得把昂贵事件隐藏在 setup |
| 再增长 | 插入新身份直到同一峰值 | 必须把重分配、移动、再次扩容计费；只报告收缩后内存下降不够 |
| 再次普通操作 | 同样的read/mixed和必要事务正常路径 | 确认维护没有永久改变普通路径成本或语义 |
| 最终删除与 Drop | 完整逐key删除及 payload回收，再销毁空Store | 所有Value只销毁一次、内存计数平衡、empty Store allocator留页单列 |

先固定一条峰→谷→峰的完整轨迹。若应用确有重复峰谷需求，可预声明第二个周期，不能看到某阶段结果后选择性追加更有利的周期。按一整个运行先相加各阶段总 CPU/wall，再计算跨运行中位数；各阶段中位数相加通常不是总成本中位数。

如显式维护会改变每shard容量，snapshot必须在计时之外读取，并不得常驻新的容量统计/共享计数。普通路径不为研究观测增加字段或原子操作。没有能力观察的字段应标为 unavailable，不能用 `capacity()` 代替 physical bucket count：墓碑会改变逻辑容量，未必重新分配物理数组。

## 4. Kevy公平边界

固定 Cargo.lock 的 `kevy-embedded = 7.0.0`，记录真正构建 feature/default-feature 和全依赖摘要。Nazo/候选/竞品在同一 profile、同一编译器、同一全局 allocator 下构建；不强行使不同产品内部结构、Hasher或metadata相同，那些是完整实现成本。不要从源码目录名称推断实际版本。

同样 shard count、非TTL场景与手动维护配置可使对照更易解释。读取使用 `get_with` 的借用 callback；若只需要删除，优先 `del` 而不是为 Kevy 引入 `getdel` 返回值复制。若测试拥有权提取，就两边匹配相同 byte输出合同并计入必要复制；不把任意非Clone对象拥有权与字节 Vec 接口称为完全等价。

`set` 所需复制计入操作，query fixtures预建且计时外，数据创建边界逐项说明。不能为某一方复制整payload而另一方只返回引用；只取长度/端点的共同读取与完整payload消费可分别命名。全状态校验在计时外读全部字节。

**Kevy Store Drop 会将条目交给 detached `kevy-embedded-free` 线程。** `with_ttl_reaper_manual()` 只关闭 reaper，不能关闭此销毁行为。最后 Store Drop 返回时的 RSS/PSS 不是同步析构完成。竞品可比主生命周期应先逐key删除并完成payload回收，随后empty Store drop与任何背景清理单独标为诊断。若仍有后台资源，不能用随意sleep宣称已完成；使用源码证明支持的完成机制，或明确不作回收等价排名。

TTL精确纳秒/毫秒、跨shard事务、事务失败回滚和持久化各有现有差异。这个容量试验可选择无TTL的memory byte共同合同；相同代码的 Nazo TTL/事务/持久化正确性另验。不得把memory对照宣称为最终等价持久化达标，也不需要为了本轮容量解释扩成新的Redis/Valkey全矩阵。

## 5. 内存计数和物理解释

三类证据必须分开：

- **Timing进程**：正常 allocator、不装 GlobalAlloc 原子计数；只在阶段外取 RSS/PSS；buffer和trace由双方同样持有。RSS/PSS是总进程快照，不是净表footprint。
- **Census进程**：独立计数分配/释放/realloc、requested live/peak、native创建/析构、Hash/Eq；这些计数器会改变执行，不能用其时间比较性能。记录快照前fixture与JSON/output分配边界，不能把harness增长记成引擎增长。
- **源码/ELF证据**：结构stride、bucket几何、rehash callback、owner/payload依赖、真实 memcpy/分配调用。此证据可确认移除了哪些逻辑工作，不能单凭结构大小推断 cache miss/RFO/总线传输字节。

如果普通计时与census确需使用不同二进制，应分别绑定source/config/ELF身份。若同二进制开关计数，必须证明关闭计数后没有每次alloc的额外共享写成本；简单使用独立build更清楚。

requested-live = 0不表示RSS回到起点；RSS不下降不表示泄漏。allocator保留页与外部碎片不能仅由 RSS−requested-live精确分解。没有allocator usable-size/arena或页级证据时，称“保留和内存放大”，避免给“碎片率”伪精确数字。VmHWM本环境已有异常，保留原值但不把它作为已验证精确峰值。阶段快照只能给出阶段端点，不能声称捕获瞬间扩容峰值。

Kevy mmap另有重要口径：已核实 `kevy-madvise-7.0.0/src/mapped.rs:20–51`，`mapped_bytes()`报告该helper尚未munmap的2MiB向上取整映射长度，绕过GlobalAlloc。`release_2mb`采用MADV_DONTNEED释放物理页后映射仍计入。因此可单列，并把requested allocation与mapping reservation之和命名为已跟踪的申请/映射保留，不能把这个和称为resident physical memory、实际live payload或碎片量。若该依赖在多个版本中出现，还需确保调用的是实际引擎使用的同一crate instance，不能读到旁边副本的零计数。

## 6. 时间与尾延迟

吞吐/CPU：外层batch计时，不在每次操作读时钟。CPU使用全进程CPU，完整wall包含最后完成者。阶段间校验、采样和日志成本不能混入操作吞吐，完整生命周期总额则需清楚声明是否包含它们。

尾延迟：独立进程逐操作测量；保留clock-control分布，既不减去固定ns，也不把instrumented CPU与普通吞吐CPU合并。保持精确整数ns直方图、nearest-rank、样本数及max。不必保存巨型逐操作trace；聚合分布可以无损压缩并独立复算分位数。

至少100,000同单位样本才适合继续使用本项目的P99.9报告口径，这仍不代表稳定服务SLO。自然增长、显式维护和完整lifecycle常只有少量事件，应报告每次总耗时/max/范围，不从3次维护构造P99.9。若每次insert计时，只能称包含不同容量阶段的非稳态insert分布，应另外暴露实际扩容事件，不能用大多数平常insert掩盖停顿。

比较使用同轮配对比率及所有轮次，不只相除两边独立中位数；wall、CPU、P99.9可有不同方向。所有失败、timeout、异常慢轮保留，事后不可按“环境噪声”删除。若环境不能物理隔离/PMU不可用，实际计时仍可做，但Cache Line/内存依赖的因果推断必须标界。

## 7. 窄修改的正确性门

不新增机械镜像测试。验证其真正风险：维护前后精确collision/borrowed-key/native nonClone状态不变；借用存活时结构不会移动；panic时没有重复Drop/泄漏/错误发布；事务仍原子；TTL仍同一deadline合同；持续delete/reinsert/regrow下旧位置不被复用；持久化重开不因只改变物理布局而改变逻辑值或同步确认顺序。

对于仅显式缩容的候选，通常不应修改WAL协议、记录格式、默认查询或每次delete维护；若实现确实未改这些路径，复核源码与现有语义gate即可。不要为了“测试充分”引入庞大随机矩阵，只有具体剩余风险才追加。

## 8. 提交前证据要求

冻结完整测量输入：F/P/Q精确来源、研究candidate源码、Cargo.lock、Rust1.100.0、feature/profile/target flags、实际ELF、host/affinity和共享计时锁。测量前后核对源与二进制；最后报告提交不重写测量身份。

保存一个有限计划、每个新进程完整stdout/stderr（无损压缩）、紧凑阶段/分布记录、每轮配对摘要及非作者复算。源码正确性、实验公平性、数值算术和物理原因是四种不同结论，不能以一种替代另一种。最终交给F的补丁必须连同负结果和适用边界；没有净收益时，保留基线本身也是有效交付。

## 9. 两项具体候选的合同审查（收到root方案后的补充）

### A. 显式 `Store/DurableStore::shrink_to_fit`

最小合同可以是仅逐shard取得write guard并调用成熟 `HashTable::shrink_to_fit(|record| record.hash)`。不扫描或清理过期条目、不读clock、不更改expiry summary、不重算用户Hash/Eq、不发布逻辑修改，不创建WAL记录。此时它是可调用的物理维护操作，对普通查询/写入不增加字段、计数、分支或策略。

逐shard维护只保证各shard受锁保护，不保证返回时所有shard具有某个全局最小容量；并发writer可能在先处理的shard再次增长。文档应直说这是观察时刻live/resident集合的尽力紧缩。调用会阻塞所处理shard的读写，且搬移原生对象；已有借用callback/transaction保证不允许在持有该shard读锁时迁移，不需要新增永久地址稳定性。

Durable wrapper按当前其他维护方法执行现有healthy检查即可。内存布局不入WAL，无逻辑更改可恢复，不应为此append/checkpoint；必须检查checkpoint与多shard事务的锁序不会形成新增环。维护只同时持有一把shard锁通常保持这个边界，但应以最终实现核验。

采用与否不能只看谷值释放率。retain和shrink两种策略最好运行**同一个编译实现**，区别仅为谷值是否调用显式API，以避免编译器布局差异冒充容量收益；源码层另证普通路径没有修改。自然增长、维护、再次增长与最终Drop全部计费。即使维护减少内存而提高总CPU，仍可成为有明确权衡的显式API；不能称默认自动提速，更不应自动在delete/sweep后调用。

### B. sweep只为需要Drop的原生对象建立锁外退休Vec

已读当前F7 `sweep`：它原先 `extract_if(...).collect::<Vec<Record<K,V>>>()`，解锁后Drop。候选 `.filter_map(|e| needs_drop::<(K,V)>().then_some((e.key,e.value)))` 包含两项实际删除：

1. `needs_drop::<(K,V)>() == false`：删除退休Vec、其分配与元素搬运；元数据只用于维护统计/summary，不需退休。
2. true：仍把Key/Value搬出锁并同步Drop，但Vec元素只含(K,V)，不再携带record的cached hash/deadline。行为保留，退休字节更小；实际速度由测量决定。

使用 `(K,V)` 而不是只看V很关键：V无Drop但String等K有Drop时仍要锁外退休。`needs_drop`保守返回true只会失去优化，不导致错误析构提前。Record当前没有自定义Drop，余下hash/deadline都是无Drop字段；若以后Record增加需要Drop的字段，此理由需重新检查。当前不必为假想未来增加防御层。

`extract_if`本身size_hint下界已经是0；filter_map没有把一个已知精确长度的退休集合变成未知长度。但需要以最终binary/census核对false没有allocation、true的分配次数和退休payload下降，不从源码当然推断LLVM消除了eager `then_some`的所有临时搬运。

**最容易测错的一点：不能给目标plain scalar或plain `[u8;4096]`类型添加Drop计数实现。** 一旦加exactDrop计数器，`needs_drop`变为true，false分支就不再被测。plain类型用完整状态/removed计数证明逻辑；另建真正带Drop的Value和仅Key带Drop的语义控制，确认慢/重入析构发生在解锁后、调用不会提前完成。

分配census在plain类型上仍可使用GlobalAlloc计数，它不会改变Value的needs_drop；只是不能用census的时间作为性能结论。Box始终属于true分支，含payload分配和解引用，不能拿Box时间直接当作false优化对照。

### 最小新矩阵建议

不要求矩阵无限扩大。可按三块冻结，选值由实际预算决定：

- **容量主块**：同实现retain/shrink；u64 Key；Owned64、plain Inline4096与Box4096；16/256 shards；3个平衡重复。每次完整峰→1/16谷→维护/不维护→普通操作→再增长→最终销毁。普通操作批次可提供足量独立latency样本，维护事件只报告实际总耗时。
- **sweep消融块**：F7原实现与退休优化；plain scalar、plain Inline4096、真正有Drop的大Value三类型。dense全过期和sparse少量过期各一条完整`插入/设到期→sweep→验证→重填`周期。large true分支的负结果也保留；Key带Drop的情况至少做必要正确性/计数控制。zero-due只作为未触发提取路径的guard，不必重复F7完整无到期矩阵。
- **Kevy字节块**：Nazo与Kevy；64B/4096B payload；16/256 shards，3个平衡重复；匹配相同复制、读、delete-to-small与regrow合同。Nazo显式shrink作为独立maintenance策略列，不能使一个竞品被迫执行其不支持的API；共同retain生命周期仍是公平主要参照。Kevy若有公开同语义compaction，再另行命名其策略，否则标unsupported而不是伪造。

root可因预算选择一组shards作主块、另一组只验证明确边界。重要的是预先固定，而不是测到某设置不利后切换。新的candidate保持F7的事务复用、atomic TTL与P锁外Drop一致；sweep消融中只有退休过程不同，不能用main旧Baseline同时改变F7其他优化来归因。
