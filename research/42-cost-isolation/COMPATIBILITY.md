# 可见性、确认与候选兼容边界

2026-12-01。本文件只作源码、已有报告及 #64/#66 的文本审查；未编译、重跑实验或读取完整归档。性能采用结论以本轮固定结果为准，生产基线仍为 `af3f425c13d345e168eddb91dec60ee53baee237`。

## 1. 必要关系，不预设机制

- 原生借用：reader 持有 `&V` 时，其对象不能被并发移动、替换、析构；当前表用 shard guard 保证此事。
- 条件修改：FnOnce 的观察、Keep 读依赖和发布必须保持可线性化；不能放锁后静默重跑用户回调。
- 原子发布：多键操作在开始任何修改前，必须拥有整个声明集合所需的排他发布权；两个独立单键 read 不构成跨调用快照。
- 严格 Sync：完整记录持久 → 内存发布/解锁 → 依赖操作观察。调用者之间的用户态返回顺序不是额外依赖。
- 提前发布：先接纳可恢复表示 → 原子发布；后继依赖必须落在能恢复的前驱闭包中。Accepted、written、durable 是不同事实。
- 队列、锁、WAL、全局序号都不是普遍语义下界；删除具体机制仍须保留它承担的生命周期、依赖、原子性、容量或完成证明。

## 2. 各候选实际提供什么

下表的“独立 receipt”指操作成功返回后还能单独等待的确认接口；没有该接口不代表强同步返回缺少持久保证。

| 候选 / 固定身份 | Memory 普通路径 | 严格 Sync 路径 | Accepted / Write / synced receipt |
|---|---|---|---|
| baseline `af3f425` | 原生 Store，无日志、后台线程、持久健康检查 | 一个完整事务帧；单 WAL 自然合批；sync 后发布，再返回 | 无独立弱确认/receipt API |
| P2 `42063b8` | 普通入口静态 `FAIR=false`，未增加公平交接 | 完整成功发布后公平释放；WAL/Committer 不变 | 无；公平释放不是新持久保证 |
| S4 `45b5154` | Store 与 baseline 逐字节相同 | 可选双完整事务日志，各 lane 同步并独立确认；第二 lane 有合批准入门槛 | 无；准确批次完成区间用于内部 ACK，不能当成公开 Async receipt |
| A2 core `5729c17` / tested `7d7c39b` | 原生 Store 不变；AsyncStore 是另一个类型 | 原 DurableStore 仍保留强同步路径；Async 的 durable receipt 不等于持久后可见性 | AsyncStore：Accepted=完整 FIFO 接纳并发布；Write=完整前缀交给 OS；synced receipt=成功 sync 覆盖指定前缀 |
| lazy clocks `feccef1` | Store 完全不变 | 只省非 TTL 持久编码中的两次读钟；格式/锁/失败/确认不变 | 目前只移植到 baseline DurableStore；没有声称 A2 接口已移植或验证 |
| reader reservation `333cf67` | 静态 Exclusive policy，无新增 Store/Shard/Record 字段 | 无旧 TTL 时以 writer 预约覆盖计算/I/O，全部升级后发布；存在旧 TTL 则回调前全升级 | 无；没有提前发布、双日志、后台 worker 或独立 receipt |

A2 的 `EachBatch` / `OnBarrier` 是后台同步策略，不是新的确认等级。EachBatch 健康额度覆盖 A−D；OnBarrier 编码额度覆盖 A−W，A−D 可以持续增长。两者都不承诺总 RSS、内核脏页、磁盘 WAL 大小或固定时间 RPO 有界；A2 没有在线 checkpoint。后台失败后停止接纳并拒绝后续普通 Async 读；此前发布的内存不会自动回滚，已有 W/D 确认也不撤销。

来源：[P2 审计](P2_AUDIT.md)、[S4 审计](S4_AUDIT.md)、[A2 审计](A2_AUDIT.md)、[A2 固定 API](https://github.com/nazozero/nazo-state/blob/5729c1784b0f0784243f1eed4b6b7be11565305c/src/async_store.rs)、[A2 同步策略](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/EXPLICIT_SYNC_RESULT.md)。

## 3. reader 原型的 TTL 边界与实付成本

无条件允许旧值读不正确：writer 在 d 前读到带 deadline d 的 7，I/O 跨 d；reader 在 d 后返回 None；writer 再发布依赖旧值的永久 8。writer 在 reader 前则应读到 8；writer 在 reader 后则应观察到过期，两个串行次序均无法解释历史。

受限原型对任一声明记录 `expires_at=Some` 保守地先升级整个集合，包含 Keep 和已过期 resident。统一 transaction 时间在 fallback 后取得；ordinary 路径保留旧时间点。无旧 TTL 才允许 reader 跨 I/O 借用旧值，所有 guards 升级完成后才修改表。

代价：本目标 write guard 8 B、reserved guard 16 B；durable 事务 `(id,guard)` 容量项 16→24 B；增加 TTL 检查、guard tag 和升级原子操作。有 TTL 的路径仍阻塞 reader，且支付新增准备成本。最终升级仍可能等现存 reader；同 shard writer 仍串行且默认 unfair。9 项确定性协议测试及完整正确性通过，不证明性能收益、无饥饿或任意设备掉电安全。

## 4. 组合义务——以下均不是已验证组合

| 组合 | 可以保留的关系 | 实现、证明及验证义务 |
|---|---|---|
| reader + S4 | sync→全升级→完整发布仍使后继 writer 看到的先驱已持久；旧值 reader 不观察未发布的新值 | 完整事务仍在一 lane；LSN/入队一致，完成洞不能用 max 掩盖；所有声明依赖、TTL fallback 和 checkpoint 锁序保留。新构建须重验反序完成、延迟 EIO、独立 ACK、恢复洞、checkpoint cutoffs 及读者延迟，不能平移 S4 旧回执 |
| reader + P2 | 成功持久发布之后的公平交接与预约协议在逻辑上可以分开 | 只能对实际成功修改后的最终 write guards 显式 fair unlock；不能给 ReservedGuard 通用 Drop 无条件加公平性，否则 Keep/错误/panic 路径也改变。保持全发布后释放、原生退休在锁外及 ordinary 静态非公平。公平唤醒/调度成本与 reader upgrade 成本须一并验收 |
| reader + A2 | 预约可保护编码/有界接纳阶段；Accepted 仍须在接纳和原子发布后返回 | `try_append` 成功不能替代内存发布；确认等待不得在无意中延长 shard 占用。保持队列失败不发布、原生编码所有权、TTL fallback、A/W/D 边界与精确额度。前置阶段远短于 Sync I/O，reader 收益可能很小，不能从 strict 原型推广 |
| A2 + S4（含 reader） | 完整 CRC frame 只解决单事务完整性 | A 提前发布但未持久，B 读取 A 后在另一 lane 持久 ACK，崩溃只恢复 B，形成缺前驱反例。需要新依赖闭包/确认协议；reader 保护和完整帧都不会自动修复。禁止直接移植 S4 的 durable-before-publish 证明 |
| lazy + P2/S4/reader/A2 | 非 TTL 省读钟不改变所选持久确认事实 | 按 helper/call-site 移植，不能整文件覆盖不同候选。TTL 仍复用同一 wall/monotonic pair，溢出/过期/编码失败须在接纳和发布前按合同返回；每个组合有独立源码身份和验证 |

checkpoint 使用升序全分片 exclusive，再取日志所有权；reader 原型升序拿完所有预约后才升级。Sweep/shrink 每次只持一个 exclusive shard，不在预约期间移动/回收对象。源级锁序与定向测试支持当前组合；若将日志 ownership 提前、把 snapshot 编码移出保护或改变维护锁序，必须重新排除环等和快照/日志错位。

## 5. 官方竞品：对齐成功 ACK，不抹平其他合同

本次读取了缓存的官方 `kevy-embedded=7.0.0` / `kevy-persist=7.0.0` 源码；VCS 为 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。`ops.rs::set` 在 shard guard 内先改内存再 `commit_write`；`aof.rs::append` 的普通 Always 路径 flush+sync 后返回；`shard_restore.rs::open_stage` 对 Always 明确禁用 mapped/staging append。不同 shard 的独立 AOF 可以并行；普通 Embedded 单次写没有 server 的后台 fsync window。

| 对照 | 可对齐的范围 | 不能从现有证据声称等价的范围 |
|---|---|---|
| Nazo Store / Kevy memory | 同实际请求流、完整值和可比原子操作的嵌入式成本 | Nazo RandomState 与 KevyHash 安全合同不同；native typed 与字节接口、全分片 atomic API 的工作量也不同。不得削弱 Nazo 哈希来补齐差值 |
| Nazo strict / Kevy Always 单键 | 成功返回前本次完整写入被成功同步；#64/#66 保留同设备、同轮和 CPU/尾部的正式对照 | Kevy 在 sync 前已修改但持 shard 锁；提交 I/O 错误后的可见性与 Nazo 全局 fail-closed/未发布不是同一合同。成功 ACK 对照不等于失败语义认证 |
| Nazo 跨分片 / Kevy atomic_all_shards | 正常运行的原子接口及成功 ACK 前各文件同步，可分别测量 | Kevy 各 shard 独立 BEGIN/COMMIT、依序 end_group；已有官方库 ACK 前崩溃恢复 1/0 反例。不是 Nazo 单完整事务帧的等价崩溃原子性对照；该反例不证明成功 ACK 丢失 |
| Nazo strict / Redis 8.12.0 / Valkey 9.2.1 AOF always | #64 固定交替值单键写，成功 ACK 前要求同步；同应用负载可比较 client+server 部署成本 | Nazo 没有 RESP 入口；网络成本不能称引擎执行差距。#64 的 SIGKILL/ACK 恢复不验证真实断电，也不认证所有 Redis/Valkey 命令、错误/回滚和跨键依赖合同 |
| A2 Accepted/Write / 竞品 No/EverySec 或 staging | 只有逐项固定 publish、OS 写入、同步覆盖、失败和背压边界后才可设计新对照 | 配置名称、flush、映射脏页或后台策略名称不足以对齐 A/W/D；现有大倍数不能列入等价 Sync 排名 |
| A2 synced receipt / 各家强确认 | 可以对齐被成功同步覆盖的指定操作或前缀 | A2 之前已经公开可见，不能称与 strict durable-before-visibility 完全同合同；计时需同时报告 Accepted 与请求→receipt/排空边界 |

Kevy 证据：[普通 set](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs)、[append/fsync](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs)、[Always 与 staging](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard_restore.rs)、[跨分片提交](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic_all.rs)、[已固定语义审计与反例](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/kevy-audit/SEMANTICS.zh_CN.md)。

#64 固定 Redis `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2`、Valkey `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`；内存测试禁用 AOF/RDB 自动保存和驱逐。其四引擎 12/12 ACK 后 SIGKILL 重开成功，独立回放 17,484 ACK；证据是 OS 缓存仍在的进程崩溃，不是真实掉电。#66 补充的是原版/S1/S2/Kevy 同步并行与合批因果验证，不是 S4/A2/本轮新原型的外部认证。

方法与范围：[独立验收 #64](https://github.com/nazozero/nazo-state/issues/64)、[独立持久化因果 #66](https://github.com/nazozero/nazo-state/issues/66)。不同设备倍率、诊断探针结果、抽样 P99 和合格全量 P99.9 不混算；所有局部正结果保留其负面格与样本门限。

## 6. 最小安全建议

保留 af3f425 为生产，分别检验候选而不强行融合。先消除能精确指认的工作：lazy clocks 删除非 TTL 编码读钟，修改范围最小，但仍须由固定完整路径判断是否值得采用。reader 仅是一项正确性已受限的新等待干预，有明确 guard/TTL/upgrade 成本；P2、S4、A2 的历史局部收益不能成为它的性能证明。

用户选择弱持久化时，公开区分可见性、A/W/D 确认和后台同步策略；默认内存核心不承担这些责任。无论哪种配置，不能隐式降低安全哈希、原生生命周期、FnOnce、精确 TTL、原子恢复或所承诺 ACK 的覆盖。
