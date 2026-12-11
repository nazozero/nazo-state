# 会话 D → A：Lua 架构交付草稿

**结论：保留纯 Rust、统一原生存储与原有语义；将“编译期可选、运行时首用初始化、执行期必要成本”分别处理。c752 已取得限定范围的资源正确性证据，完整端到端性能采用结论仍待新研究实际结果。** 本稿仅汇总已有审查与结案，不新增实验。[1–7]

固定对象：共同父 `f7ca67585c30881278bb97f2153fb146707bac0a`；候选 `c75287c813c0bd89055128c993192cf76de910c5`；集成审查所见 PR head `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`。下文不外推到 A 后续未核查的组合树。

## 一、最低必要成本与实现边界

| 层面 | 必须保留的工作；当前判断 |
| --- | --- |
| **编译开关** | 既有 `lua` feature 将 `omnilua`、`nazo-lua-libraries` 设为可选依赖，脚本构造与入口已有 `#[cfg(feature = "lua")]`；这是继承边界，非 c752 新增。关闭 Lua 时应保持对应能力缺席及普通命令合同。[4,8] |
| **首次启用** | 需要能力注册和首用准入；不必在安装时启动线程。c752 保留 factory／Weak，首次真实 dispatch 才建 channel／worker，busy、completion、Lua Config 和函数 Config／Random 按需初始化。保留的 OnceLock／注册表示仍有成本，不能称“完整构建绝对零开销”。[4,5] |
| **上下文与 GC** | EVAL 隔离、FCALL 库内 VM／upvalue 持续性、预算、中断、回调及 GC 状态必须正确。当前 EVAL 新 VM 的构造／装载成本未由本 leaf 消除；它是现实现的代价，不是已证明的理论下界。FLUSH 不应首次创建未使用配置，也不得重置已存在的随机序列。[1,2,5] |
| **数据表示** | Lua 可见值、对象身份、调试信息、内存计费和 heap 所有权不能省略。现有 `LuaProto` 含 `GcRef` 及可变闭包 cache，不能直接放入跨 VM 的 Arc 共享；短字符串已有每 heap intern，长字符串新对象行为具有可见性。[1,2] |
| **脚本缓存** | 保留 500 项 EVAL 精确 LRU、LOAD pin、FLUSH、错误缓存边界与多连接共享／实例隔离；EVALSHA 大小写接受和 EXISTS 的区分大小写、不提升热度不能混改。身份查找必要，线性扫描并非语义下界；但常数复杂度或较小布局不等于端到端收益。[1,6,7] |
| **原生命令与原子性** | KEYS／ARGV 可见值、ACL／arity／只读／路由、回复转换及作用域有效期不可省。数据仍经原生 ScopeRows／Staged／WAL／发布边界；Lua 错误前合法写入的原合同不能误改成整脚本回滚。纯准备移出作用域也必须保留与 FLUSH、配置和函数状态的排序。[1,4] |
| **线程与关闭** | 每次真实创建／退出、socket、Permit、busy、source lease 都有明确 owner。c752 冷路径用既有 `Shutdown.active` 将首启与 STOPPED 发布线性化；成功后释放 factory 额外 source owner。已初始化热路径不新增该冷锁；这仍不是完整 serve 退出／join 协议。[3–5] |

全过程成本包括准入、缓存、VM、编译／装载、解释执行、宿主桥接、原生提交及完成通知。首次准备、关闭、恢复和保留内存必须入账，不能以移动阶段或减去 FCALL 时间推算“消失的 EVAL 成本”。[1,2]

## 二、三类交付状态

**已实现并验证的有限范围。** c752 的原生 O3／ThinLTO／debug 1／CGU 1 私有门实际通过 11 项正控，并用仅撤 STOPPED 检查的反事实确认停止后首次 dispatch 应拒绝；包含冷启动失败重试、panic／拒绝派发回收及真实 SAVE 失败后恢复准入。确定次序的 STOPPED 正控不代表所有并发交错均已动态测试；SAVE 失败恢复准入也不是 Store 重开或断电证明。[5]

**已否定的采用或推理。** `c390…→2afc…` 身份复用和 `4d6b…→8124…` 精确 LRU 冻结实现，虽有正确性证据，均有 Embedded／普通路径等端到端反例，不作通用性能优化采用；不据此否定所有未来实现，也不把旧 LTO-off 结果推广到新原生构建。[6,7] “每个标准函数都新分配 Rc”“标准库表全部从零扩容”“busy 已释放就等于 worker/source 已退出”也被现有机制或所有权审查否定。[2,4]

**未来未证明方向。** 可研究宿主 callback 的冗余转发 Rc、heap 无关的 `FrozenProto` 加各 VM 的绑定层，以及共享回复 visitor／ReplySink。它们分别需要 active-state 展开恢复、GC／预算／调试合同、统一 RESP 与原生命令接口证明。VM 池、NaN boxing、换引擎及锁外纯编译仍无本轮可采用证据；不以共享 GC graph、删调试信息、特殊 GET 快路或未计费临时内存换成绩。[1,2]

新完整按需研究为 head `2738c1de0b52c206a9b7ccc928464f9f62fbaa47`、run `48854468538`。**真实来源门、SMOKE、完整 AA／可能的 AB、独立审计及采用判断均等待实际结果；本稿不预填数值或结论。** 原失败实验保留为原件，原 ELF 复用不等于复用其测量样本。

## 三、交由 A 的共享架构责任

e08 审查时，六个生产目标文件仍逐字等于 f7，故无已见文本漂移；这不证明组合编译或新退出协议通过。若 A 采用，应接合 **完整 f7→c752 累积 leaf**、两个新增资源测试文件、旧 work_tests 适配及共同公共 oracle 增量，不能只挑最后的借用修正提交，也不混入已否定缓存或独立 completion-count leaf。[4]

EngineSource／借用 View、runtime 签名、原生存储和共享生命周期仍由 A 主导。A 的 active-worker／serve-return owner 必须按真实线程创建计数；停止等待应位于 active 锁外，不能持有使 receiver 无法退出的 sender／Waiters；退出完成信号应晚于 View 和 source lease 释放。还须保留 SAVE 可恢复失败与不可逆终态的区别。最终组合树另验未用 Lua、空闲／活跃／panic worker、正常／错误／部分 bind 失败返回与首次目录重开；D 既有证据不代替这些门。[4]

## 证据索引

以下相对路径均以 `/workspace/scratch/62d50354bee5/d-results/research/pr158-session-d/resume-20261211-2305/` 为根：

1. `architecture/ENGINE_COST_REVIEW.md`：原执行链、表示／缓存／桥接成本及研究边界。
2. `architecture/NEW_VM_ALLOCATION_BOUNDARY.md`：7b／c752 相同 VM 输入的静态分配审查。
3. `architecture/ON_DEMAND_SHUTDOWN_REVIEW.md`：d892 的真实停止窗口与冷锁修复依据；该旧缺口后来由 c752 门限定核实。
4. `on-demand-study/integration-e08/REPORT.md`：三方 source-proof、测试增量及 A 评论 7627860240／7629074146。
5. `on-demand-audit/c752-native-gate/REPORT.md`：实际正确性 run 48827854234、独立审计 48836224319。
6. `evalsha-audit/REPORT.md`：身份复用完整结案、原配对与反例。
7. `cache-performance-audit/metrics/REPORT.md`：精确 LRU 完整结案及来源／数值证据边界。
8. [e08 server Cargo.toml](https://github.com/nazozero/nazo-state/blob/e08ec3a4984c6d04eddd08bce13f3b87a95b2f20/crates/nazo-state-server/Cargo.toml)：继承的 Lua 可选依赖；对应 `src/lib.rs` 的既有条件入口。
