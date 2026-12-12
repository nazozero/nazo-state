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

A owner/clock 原跟进停在本地发布前。本轮发布 `e78b4c70d58c34c569d12c05744161e6ae5d072b`，研究 run [48786895760](https://github.com/nazozero/nazo-state/actions/runs/48786895760) 实际执行 owner、clock 两个隔离 runner。旧 96 行 A/A、没有 A/B 的结论完整保留；原 ZIP 仅分段运输，拼接 SHA256 仍为 `3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088`。新 run 已完成独立复核：496 条观测、856 份直方图、296 次重开、五次真实完整特性 O3/LTO-off/CGU128 构建及各自 48 项恢复组合均对应原工件，0 不一致。owner 的 parent→neutral 两格因 A/A P99 不稳没有 A/B，不能补推其结果。

neutral→view 的 Commands Memory 吞吐/CPU/P99 配对中位分别为 0.973506/1.027445/1.016906，request Memory 为 0.968163/1.032927/1.018794，TCP4 Memory 为 0.989398/1.010766/1.007398。共享视图的收益尚未成立；原 5% 描述阈值不是采用许可。clock 的 Commands Memory 四对均轻微不利，request/TCP4 Sync 局部改善也不能外推全链路；Native GET 控制不能归因服务时钟。旧 TCP 仅计服务 CPU，不冒称含客户端。不得把顺序实验的比率相乘当作直接对照。

B 继续只取 pop9282；skip/inline/skip_many 整链有 A/A 合格的普通 Native SET/mixed 吞吐约 0.935×、CPU约1.07×，不采用。C repeat 原三 ZIP 已独立核对504性能行、36smoke、96重开；其失败由 A/A/每客户端时长门产生，SMT none 与 array n9 的反面仍阻止整体采用。E JSON/KNN 独立候选待组合，Box 整链因普通KV和重建反面保留。源码优化、正确性通过和性能采用分别记录。

最终 main→组合完整功能验收仍未完成。main 无 EmbeddedCommands API，Native/TCP 可直接比较；Commands/request 必须用真实存在该 API 的原 PR 基线另列。Native driver 必须链接完整 service 同次构建的 rlib，不能用 fixed-clock-only 产物冒充完整功能。O3/LTO-off 研究 profile 与默认 ThinLTO 发布 profile 不混算。吞吐、CPU、批 P99、RSS/PSS、A/A 漂移、每个不利 pair、WAL 预算/样本不足及 ACK 后重开均保留。

## 增量恢复点：2026-12-11 14:22 UTC

- main 与 PR head 仍为本文开头两 SHA；PR 保持 open/draft，未合并。A 组合远端已发布 `63ff75ec94f43473c6c7fe9829adb04473638aea`，完整 tree `4014857aec93682e7940b0fd65048d4349f73ab8` 与原本地 `891b25ee25bdd2f8f5ced67c045fec67df4782ed` 一致。完整父子映射见同目录 `publication-63ff.json`，不再重新集成此前九个提交。
- 首轮组合 [CI 48799076819](https://github.com/nazozero/nazo-state/actions/runs/48799076819) 的 13 格服务矩阵及 workspace 在实际编译阶段暴露 cfg/dead-code 闭包问题；replication union 因 fixture 旧 lockfile 无法满足 `--locked` 尚未编译。失败保留。release-correctness 成功，但实际为 ThinLTO 加 service CGU128 覆盖，**不是全默认 CGU1**；optimized/native-service 被 push 条件跳过，不能算通过。
- 已修根共享边界：Search-off opaque pipeline key、Lua/Search 共同 scope、Lua 交集观察者、TimeSeries/Cluster 专属 ACL/config/topology、Replication-only 内部服务入口、Follower/Primary 各自测试边界，并移除无消费者的重复 role predicate（有效 pause barrier 保留）。fixture lock 经离线 Cargo metadata 正常解析更新；没有运行本地编译。
- Search 远程数据修订来自 `fea61d7873b721130944836791b9aeece3ed73ef`，仅 Cluster gate 远程 Plan/Hit/Batch 列、distributed reducer 与专属 helpers。共享 Shape、Batch 的 total/prefix_limited/timed_out/deadline、本地查询与聚合保持。没有 blanket dead-code suppression。
- B 最终证据 `49b76dd23321eb41585f926c20ba6b8a3636ea42` 共 6,174 格（6,100 性能、74 分配），继续只取已入树 pop9282。没有重新运行六项研究；Sync 没有一致加速。C framing `63b30d9` 因失败 A/A 与 n511/n512 普通路径、客户端 CPU/P99 反例继续 HOLD，证据分支 `6d7f5ae020a0b040c88f0b4b07f39333fc856e26`。
- 下一步：实际复验当前组合；适配 F d32 health 与 cb6109a5 transition/UPDATE，E JSON7f65/KNN1395；D TTL724 只在 exact parent/candidate 门核实后接入。独立诊断 outer-owner `de48a75a`、共享精确摘要缓存都仍为未编译候选，不能记成性能成果。默认发布直接 main 对照工具正在静态审查。
- 性能资源：本地 heavy.lock 仍被其它研究占用，A 没有绕过锁运行编译、服务或性能。CI 使用独立 runner。此前被自动审查阻止的 Search retry 复现继续停止，不重启或换路径重试。

## 增量恢复点：2026-12-11 14:39 UTC

第二轮组合 `073d79de2caec248c02a754dd0278ccfff4850d7` / tree `3e0fb59ae77222db26ff1052e142f057f71c7551` 已实际完成 [48801719725](https://github.com/nazozero/nazo-state/actions/runs/48801719725)。workspace 与默认服务各原日志已检查，无 compiler/test 错误；默认服务库 178 项及 TCP 76 项执行通过，其余 integration 保留原记录，不将子进程重复项计作独立场景。replication strict union 正负门通过，ThinLTO/服务 CGU128 正确性通过。13 格中 default、without-vector、without-timeseries、without-probabilistic、without-sentinel 共五格成功；八格失败全部保留，另 optimized/native-service 被条件跳过。

下一组合针对真实失败逐项修订：冷 RESP quoted/command 仅在 Replication 或显式 TimeSeries 远程查询需要时存在；JSON-off/Search-off 的测试导入按实际消费者；transaction 测试支架仅 Replication，RejectScope 仅 Cluster；RoleView 的只读 upstream 保留给 Cluster-off 的现有测试。Lua 目录计数 oracle 补齐 JSON/Search/Replication/Cluster 的编译状态过滤，仍根据独立捕获 catalog/docs 核对精确 COMMAND COUNT，不修改产品命令暴露。

已接入本地组合、等待新组合实际 CI 的专项源码：

| 来源 | 接合 | 证据及仍保留的边界 |
| --- | --- | --- |
| E JSON `7f65b24ea6a9fffc1456b3972470570995577a36` | 只读 pointer-length selection 及共同测试，两个 blob 与原候选相同 | 继承长窗 Embedded/TCP 读吞吐 1.178658/1.123978；没有重新运行旧研究。 |
| E KNN `1395340ae7d4c9235f27a489a42c68c9feec4766` | FLAT 候选借读及结果前缀选择，两个 blob 与原候选相同 | 继承 Native/TCP/near-N 3.510022/2.565921/1.410764；普通 Native KV P99 四对不利，中位 1.033444、约 4.5ns，仍进入全局检查。 |
| F health `d32fd2cd5c33302d987ed036dec9d2d4bf345c77` | primary/liveness 不变量计算及四个等价 oracle | 旧 healthy cluster 收益不代替 standalone MIX 与 PSS 反例；完整组合性能仍未定。 |
| D TTL `724e2e5f674772ff5318de7021b8a2e3c169fc8f` | Memory 两个 AccessNoTouch guard 加共同回归，不覆盖 A owner | exact run48799475026 原包/源码/断言已独立核验；父五个指定失败加一个正控，候选六过；只主张 O0 正确性，无性能主张。 |
| F transition/UPDATE `cb6109a5ee68834ab87754a2102de13acf1c9089` | 弱服务绑定进入 neutral runtime::bind；resume/INITIAL 后 start，失败 configure(None) 清理；保留 A identity 和 EngineSource | 保留 F 22 个断言体，仅 binder/hash-slot 接合；已有自动选举 promotion 排空边界仍由 F 单独研究。本次适配尚未执行，不能借 F 原 CI 盖章。 |

原本地接合提交及来源映射保存在 Git 历史。API 发布改变 commit identity 时逐树校验，原 `073d` 发布映射见 `publication-073d.json`。新的根共同 oracle 精确对账既有 Table MemoryUsage 的 allocated/payload/keys，覆盖三种 guard 入口、普通 callback unwind、六类恢复及早退，并在 footprint 断言之前输出真实布局。它不声称计量 observer/control 等未纳入既有 MemoryUsage 合同的分配或整个进程 RSS。

共享精确摘要缓存首稿为本地 `13f3e46c` 共同父 / `400a6a10` 候选，未运行；随后只重建到更新的完整组合，保留原草稿身份。退出仍完整计算 Table 后像，缓存只复用同一独占锁下上次已发布前像，原全局 publication 不变，无新增 RMW/锁/堆分配。新增三 load/三 store 及实际 padding 成本须测；正常回调 unwind 与内部计数不变量失效的边界不能混淆。diagnostics outer-owner 同样保持独立共同父/候选，尚未计作收益。默认 ThinLTO 全链路 harness 已有静态准备，实际构建/ACK 后 SIGKILL/计费边界正在独立前置审查，不引用计划为执行证据。

## 增量恢复点：2026-12-11 14:57 UTC

第三轮完整组合 `e2bdf516a56862c7798bd9b96a7ad15668a1517a` / tree `18094a62d4f5104cdb11dd8d819a94f30450646c` 的 CI48805100556 已结束：13 格能力矩阵中 10 过、3 失败，workspace、replication strict union 和 ThinLTO/服务 CGU128 门过，两种 PR-only 门 skipped。原 run/job/失败边界见 `ci-e2bdf516.json`；不是默认 CGU1 性能验收。

本次修复仅测试夹具/预期：全空服务的三个 opaque overlay 测试原借 replication API 留住物理过期行，现提前使用既有中性 expiry pause，真实时钟、due 判断、写入与所有断言不变；不启用 replication，不 gate 掉测试。关闭 Cluster 或 Replication 两格的 Search 实际目录恰好少两个已明确裁剪的分布式命令，现同时检查整个 LIST 精确集合，以及两个命令 INFO/DOCS 的实际缺席，完整文档 125 条仍逐条核对。生产代码未改。

A 精确记账独立产品已发布 `4d754d26e6f6eca4413bed81aa8cdef7223c5d93`（父 e2），专用工具头 `f3c26f7ff07d57cd5fe36c8676773bd5c32e40ae` / tree `4a2bb102a43ee8eb7521cdbd40aaed6fc635e8ee`，本地与实际 fetch tree 一致。paired run48807645961 正在执行两臂 × full/minimal core；136 个指定执行计划、源码/ELF/实际特征/布局/精确测试数全部冻结。还没有实际结果或性能采用结论；该产品没有进入整合分支。

最新专项反面继续保留：C RESP3 3226 的 44 峰值对照中 28 更高、16 相同，暂停集成；D FCALL 清理虽空闲内存约降低12%，Embedded/TCP 热路径存在6/6反向吞吐/CPU，不作为帕累托改进；E 新 cosine 普通 Embedded KV 与跨节点 AA 失败保留。F 自动晋升共同父90e89039/候选c1d5c02e已发布但尚待实际门，优先审查，不把已有 transition/UPDATE 当该路径的验收。

下一步：关闭上述组合测试闭包；独立 owner/借读 fallback/精确记账候选先通过各自共同正确性门，再用同 ELF A/A 和直接父/候选的实际默认 ThinLTO 全链路比较，保留全部成本和不利结果。最终 main→完整组合验收仍未完成，不合并 #158。

## 增量恢复点：2026-12-11 15:31 UTC

会话 A 已重新接管，原生 Git 恢复目录及已有独立工作树可用；main 和 PR 仍为本文开头两 SHA。`142825b2` 的完整结果为 13 能力格 12 成功、minimal 失败，失败仅为 Lua-off 的测试仍期待 Lua 内部错误。修订 `5e8c3203` 已在 CI48811191748 完整执行，仍为 12 成功、minimal 失败，另 workspace、strict replication union 与 ThinLTO/service-CGU128 成功，两 PR-only job skipped；精确状态见 `ci-5e8c3203.json`。新失败来自后续 Search-off 列表准入测试无条件期待 EVAL 成功，不能删去整项覆盖。

本次只修该测试的 Lua 边界：保留真实 EVAL 请求，Lua-on 完整原回复不变；Lua-off 断言命令缺席和完整原生行未改变，重开时第三列表仍只有 seed。两条普通列表的 direct/MULTI、双协议、TTL/no-evict、文档保护、opaque catalog、Write/Sync 重开仍执行。没有产品差分，尚待新组合实际 CI。

共享精确记账的四格 136 次调用和 1000 项离线核验已继承，布局相同但尚无性能采用结论，恢复记录见 `recovery-1511.json`；原工件留在 CI48807645961，不重复纳入 Git。diagnostics owner 恢复工具头 `3c87ceb2` 的独立六格全部在共同 oracle 编译处停止、实际 0 tests；原因是 `resp::bulk` 的 bool 返回未丢弃，正对两臂作相同最小修复，原失败保留。borrowed fallback `9015d14d` 仍未执行；三个候选均未进入组合。

F 自动晋升适配已在独立 5e8 父树保存为共同 oracle `d336e765` / 产品 `9e9ab78a`，保留原 F 两文件产品 delta 和 18 个断言体，仅绑定入口改为中性 runtime。尚未编译本适配；原 F 新 paired CI48812436412 的 debug 已实际完成 parent/candidate 各 18 项，optimized 仍在运行。A 继续核实后独立接入，不把旧 candidate 0 或原拓扑成功外推为新组合通过。

G 持有当前统一 heavy.lock，A 无本机编译、服务或性能负载。默认 ThinLTO/CGU1 全链路工具正在从已有实现续接，未执行的工具不计结果。B～G 已闭合负面和有效叶子均继承，不重复原研究。

## 2026-12-11 17:11 UTC — selective Memory and HLL integration

F promotion/deadline combination d3493173 passed run 48824801077: all 13 capability cells, strict replication union/API absence, correctness and release correctness. The standard release gate still uses service CGU128. PR7b macOS native-service was cancelled, not passed. See ci-d3493173.json.

Selected next leaves: Memory common85069a9/product7a356d6 (same-Manager stale native-policy race; independent run48826219534), and HLL7ba76cf copied exactly from G7ad07880 (two product files and two oracle files). No other G candidates enter this tree. HLL independent run48820270151 remains O3/LTO-off/CGU128/debug0, TCP server-CPU only; small negative controls and PSS increase remain in G595cea68. Default combined results are still pending.

The audits directory contains concise independent summaries and reusable auditors for Memory, diagnostics owner, borrowed reply fallback and thread CPU. Original raw artifacts remain in their cited runs. Owner/borrowed and CPU do not contain ELF bodies; Memory does. These correctness results do not adopt the performance candidates.

Global default-profile run48827667082 has started all five frozen pairs (70 cells, at most1120 windows). No completed build/profile/performance conclusion is yet available. Borrowed argv run48831472188 failed its original common oracle: actual Map nth visits skipped spans. Both the baseline assumption and candidate shortcut must be corrected in new immutable commits; original refs and failures stay traceable. See current.json for the next actionable state.
