# 会话 A：2026-12-11 续接与组合验收

本轮从 main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`、PR #158 head `ff77e624151ad976ce7ef4440fe2a95b3e96c507` 和 A 已验证集成 `1fb152014c9032081ffb7ebdd68384300855a6c7` 续接。只交付 #158，不合并 main。本文记录组合边界；单项门不替代组合正确性或最终性能。

## 已接入组合的来源

- F Sentinel `83d3524db8f5baa29acd6bff16f3df7a8d0da430`：保留中性 identity。REMOVE 阻止旧结果进入替代 monitor，不承诺返回后零旧 RPC。
- G TopK cache `6f3e7a0807aafeb78c6c3f14b57a4218d0695649`：保留原始 512 行及两格 Sync KVSET A/A 未决，不取 HLL、exact-zero、TWA 或原生 TS 网络成本反例链。
- D pure eager Lua `0600b8fa7a453209440ccb3cb81d29367f6ed098`：保留 A EngineSource/PersistedView、中性 runtime/RDB/replay 以及 eager worker；不取旧 lazy completion 链。
- F replication/cluster `b266f875110e982443b9a03512973e52739253b2` 与工具/原失败证据 `101e99c5d4f9e0f5ebc99b81ce5915ac17d54dd5`。工具只修 JSON 输出，不改负控判定。
- E Search/JSON `ef94acbc0f3a0d877c6518db33ef724d8eb6852d`：包括正确的 scope ownership、opaque catalog 保护和仅初始观察时刻固定的 TTL fixture。截止 13:16 UTC，其 reduced suites 已执行、默认 ThinLTO 已成功；原日志还包含关闭态 dead-code 警告，不能说所有配置 warning-free。

## 共享架构接合

默认九项为 Lua、JSON、Search、Replication、Cluster、Sentinel、Vector、TimeSeries、Probabilistic。Cluster 依赖 Replication；关闭 Replication 时 Cluster 也关闭。Search 可以在服务 JSON 命令关闭时运行，核心 JSON 解码依赖与服务命令暴露分别记录。

中性运行时、存储视图、快照、恢复、WAIT/ROLE 基础语义仍由共享层持有。Search 本地 Plan/Batch 与查询在 Cluster-off 保留；只有分布式 coordinator、pending、RPC 和 topology 命令要求 Search 与 Cluster 同开。Lua/Replication、Lua/Cluster 的交叉调用使用实际交集。

Search-off 的写入和事务继续保护既存 opaque 索引元数据；RDB 遇到无法解释的 Search 元数据明确报不支持，不静默丢弃。Search raw/expiry 测试采用既有中性 `native_set_expiry_pause` 保留物理行，仍以真实时钟验证 liveness，并恢复回收。Lua-only 路由按子段关闭，普通 MULTI/EXEC 保留。

E 已有 Search-off 写入选择 guarded exact admission，不能交给 raw independent-put group。A 去掉这一配置下原先创建但不会使用的 SyncGroup owner 及专用 helper；完整 Search 构建的分组持久化路径保留。这个边界不是关闭态同步性能已最优的声明，后续不能把其资源减少冒充完整功能收益。

组合 CI 独立执行默认、九种单关、JSON/Search 双关、全空和 core Search union 共 13 格完整 service suite；另有两个空 service / core replication union 格。每格检查实际 compiler-artifact features，Lua-off 不得编译 Lua 依赖；保留原 workspace、故障和 ThinLTO 门。D 三个 mixed embedded 模块的精准测试修订另接，不把原整体 Lua gate 当充分覆盖。

## 真实实验断点与负面

A owner/clock 原跟进停在本地发布前。本轮发布 `e78b4c70d58c34c569d12c05744161e6ae5d072b`，研究 run [48786895760](https://github.com/nazozero/nazo-state/actions/runs/48786895760) 实际执行 owner、clock 两个隔离 runner。旧 96 行 A/A、没有 A/B 的结论完整保留；原 ZIP 仅分段运输，拼接 SHA256 仍为 `3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088`。新 run 结果尚待读取，不预判成功。

B 继续只取 pop9282；skip/inline/skip_many 整链有 A/A 合格的普通 Native SET/mixed 吞吐约 0.935×、CPU约1.07×，不采用。C repeat 原三 ZIP 已独立核对504性能行、36smoke、96重开；其失败由 A/A/每客户端时长门产生，SMT none 与 array n9 的反面仍阻止整体采用。E JSON/KNN 独立候选待组合，Box 整链因普通KV和重建反面保留。源码优化、正确性通过和性能采用分别记录。

最终 main→组合完整功能验收仍未完成。main 无 EmbeddedCommands API，Native/TCP 可直接比较；Commands/request 必须用真实存在该 API 的原 PR 基线另列。Native driver 必须链接完整 service 同次构建的 rlib，不能用 fixed-clock-only 产物冒充完整功能。O3/LTO-off 研究 profile 与默认 ThinLTO 发布 profile 不混算。吞吐、CPU、批 P99、RSS/PSS、A/A 漂移、每个不利 pair、WAL 预算/样本不足及 ACK 后重开均保留。
