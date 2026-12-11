# 会话 D：研究覆盖与验收边界（交付草案）

**本表复用已有报告，不新增研究或测试。新按需 study `48854468538` 的性能验收仍待完成；本草案未读取其新结果。**

不可变引用：**H**=`b2c44a79e1aee7b8143e525c67daad0fbec15564`，目录 `research/pr158-session-d/`；**R**=`cdd5babee666c77f8c235eb63378703221f63dae`，目录 `research/pr158-session-d/resume-20261211-2305/`。下表 H/R 路径均相对此目录，完整源码身份及原始收据在对应报告内。

| 用户要求 | 已实际完成、精确证据 | 真实未证明边界 |
| --- | --- | --- |
| 引擎与解释机制最低成本 | H `results-20261211.md`：固定 bootstrap `1f3b0a9b364a73c8e0af93e94f136ab02427d8b7`、count-only hook `f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d` 已有独立实测与反例；R `architecture/ENGINE_COST_REVIEW.md` 分解 admission/cache/VM/compile/run/bridge/commit/completion。 | 不是形式化全局下界；未证明新执行器或替换引擎更优。旧候选局部收益不能相乘为最终组合收益。 |
| 数据表示、字节码与 GC 所有权 | R `architecture/ENGINE_COST_REVIEW.md`：LuaProto 含 heap 引用与可变缓存；区分不可变表示、每 VM 绑定对象、loader 实体化和计费成本。 | FrozenProto、跨 heap 共享、NaN boxing、ReplySink 均未成为已验收产品；不能 strip debug/env/identity 或漏算 loader scratch。 |
| 内存管理与执行上下文 | R `architecture/NEW_VM_ALLOCATION_BOUNDARY.md`，冻结 `7b434a55b2d6718453ed5857234efed7c9eda8cb` / c752：已核 Bare/LightC 回调、库表预分配、每 heap 短字符串 intern；EVAL 新 VM、FCALL 保留 VM 的生命周期边界明确。 | 二重 Rust Rc 合并仅诊断候选，未实测；VM pool/reset、静态字符串改表示未验收。GC、预算、panic、coroutine/reentry 可见语义不能省略。 |
| 脚本缓存与身份 | R `cache-performance-audit/metrics/REPORT.md`：精确 500 项 O(1) LRU 的 `4d6bb451020e2b528fca8f189ef9521b7769dbc0`→`8124bbfc6b86cfdf2805830d7426dea6e433e506` 正确性/证据通过，32 格完整实测后拒绝普遍性能采用；R `evalsha-audit/REPORT.md`：`c390072ffdecf14382b3b8bde7f8c5929cbe1e28`→`2afc8ddad56f3693881347242249506f7ea93fef` 同样不采用。 | 算法复杂度下降不等于端到端收益；不能将采样缓冲减少导致的 PSS 下降归为缓存节省。旧配置反例不预测新 ThinLTO 组合。 |
| 原生命令、原子性与持久化 | H `bridge-results-20261211.md`：compact metadata `3275445c947e484031b6cca34f038b63c3541c50`、borrowed arguments `da4ba03a734aa79ebba27f974d9ea5832514dad0` 的独立实测/反面及修订 oracle 已闭合；共享 Native/WAL/command_scope、错误前写入和只读边界保留。R evalsha/cache 报告含实际正常重开。 | 未证明所有 ACL key-pattern、任意交错或掉电/崩溃；锁外准备和直接回复 visitor 仍为设计提案。正常重开不得写成断电保证。 |
| 纯 Rust 与编译期可选 | 继承的 Rust VM/runtime/stdlib/types 未换成 C Lua。H `results-20261211.md` 的 `dcfbaac8f9f18499645a60396aab76def0778aed` 精确 Lua-off/减少能力门已执行；A 的 `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20` server Cargo/lib 保留 optional Lua 依赖与 cfg，omnilua 关闭默认项、保留 coroutine/debug。 | 这些是继承能力边界，非 c752 新引入；不宣称所有平台/全部 feature 组合均验收。旧 no-Lua 警告、零匹配和失败记录保留。 |
| 运行时按需与资源初始化 | R `on-demand-audit/c752-native-gate/REPORT.md`：共同父 `f7ca67585c30881278bb97f2153fb146707bac0a`→`c75287c813c0bd89055128c993192cf76de910c5`；busy/config/random、factory/channel/worker/completion 按需；11 正控、98B STOPPED 反事实、857 项独审闭合。 | 这是正确性证据，不是未用 Lua 零成本或首次启用性能证明。SAVE 失败恢复准入不是重开；更广关闭/serve-return owner 组合由 A 验收。 |
| Embedded/TCP、完整功能与全部指标 | R `CHECKPOINT.md` / `on-demand-study/prospective-reuse-audit/`：新工具 `2738c1de0b52c206a9b7ccc928464f9f62fbaa47` 固定原四 ELF、默认 O3/ThinLTO/debug1/CGU1；C18/S24/I12 覆盖两入口×Memory/Write/Sync、首 ACK/激活时普通流量/hot/whole lifecycle/CPU/内存/恢复，独立读者在新数据前冻结。 | **run 48854468538 待实际完成及独立 source+metrics+joint 验收。** 108 SMOKE 不计性能；partial 不伪作完整 AA 拒绝；冷事件不报 P99，低样本/零分母不可比较。 |
| 帕累托、反证与共享架构 | R `completion-performance-audit/metrics/REPORT.md`：`e87a0011000a51d958f6ed5e1c817c24e2a9faba`→`d5d228eece661e71526b4154a62ac390d3458260` 完整旧实验结论 HOLD，顺序反例保留；新 AA 预先加入双顺序层。R `on-demand-study/integration-e08/REPORT.md` 核了共享源边界。 | 不能用旧 cache/completion 的绿门证明新按需收益，也未证明全局帕累托最优。c752 保持 A 的 EngineSource/View 与统一能力 owner；完整叶子集成及最终组合由 A 负责，D 不另开 PR/合并。 |

**剩余验收链：**保留新 run 的实际完整/不确定/失败结果 → 独立源与数值审计 → 按 `INTERPRETATION.md` 解释全 54 格及全部反面 → 向 A 交付精确 SHA 建议。不得以已准备、已启动、正确性通过或普通 CI 通过结束新按需性能验收；不重测挑选收益。
