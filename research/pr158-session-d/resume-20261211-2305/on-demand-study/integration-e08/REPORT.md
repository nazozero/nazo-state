# 会话 D → A：c752 按需 Lua leaf 的集成边界

## 结论与固定范围

**当前 e08ec3a 对 c752 的六个生产目标文件没有文本漂移；但不能只复制六个文件而遗漏其测试支持，也不能据此认定服务退出所有权或性能已经验收。** 本说明只读 native Git 和两条指定协作评论，未改产品、PR、main、Git index，未执行 apply、cherry-pick、编译、测试或基准。

| 角色 | SHA / tree |
|---|---|
| D 共同测试基线 | `f7ca67585c30881278bb97f2153fb146707bac0a` / `08034138594034b3429e3634ae51eeb338bf970a` |
| D 冻结候选 | `c75287c813c0bd89055128c993192cf76de910c5` / `51d8cd635cafd775f97609b33b158a21bdb2473c` |
| 本次核查 PR head | `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20` / `882c9214b327023a414b7ddd898910a3977a2c79` |

每个文件的三方字节数及 SHA256 在 [source-proof.json](source-proof.json)。本文针对这个 head；A 后续尚未发布的退出 leaf 没有被猜测或假定存在。

## 生产边界与直接套用范围

以下六个 PR 文件 **全部逐字等于 f7 基线**。因此累积 `f7 → c752` 的这六文件差分没有来自 e08 的文本冲突；这不是已经执行过 cherry-pick 或已经通过组合编译的声明。

| `crates/nazo-state-server/src/` 下的文件 | D 的改变 | 集成边界 |
|---|---|---|
| `lib.rs` | 等待者通过 `executor.busy()` 访问懒建 busy 状态 | 不改 Lua 入口和公开签名 |
| `reactor.rs` | completions 从 eager Arc 变为首次 offload 才建的 Option | 不混入独立 completion-count 候选 |
| `script.rs` | Lua config 用 OnceLock，未初始化时 FLUSH 不创建 config | 缓存算法与 Prepared 执行语义不在本 leaf 中改写 |
| `script/library.rs` | 函数 config / random 按需初始化，reset 不强制首次创建 | 原生函数定义存储和恢复入口保留 |
| `script/work.rs` | install 只注册 source factory；首次 dispatch 才建 channel / worker | claim、失败释放、receiver 关闭和 source lease 必须一起保留 |
| `shutdown.rs` | 新增只用于 Lua 冷启动的 `with_start` | 与终态 STOPPED 发布共用 active mutex；不是完整服务退出协议 |

差分共 197 行新增、81 行删除。候选最后的 c752 commit 是冷 factory 借用修正，**集成对象应是上述完整基线到候选的累积 leaf，而不能把最后一个提交误当作完整实现**。不应顺便接入研究工具分支、已否定的缓存/EVALSHA 候选或未获采用的其他性能 leaf。

另外 11 个周边文件在 f7、c752、e08 三方相同：根 `Cargo.toml` / `Cargo.lock`、server `Cargo.toml`，以及 server 的 `runtime.rs`、`engine.rs`、`embedded.rs`、`admission.rs`、`session.rs`、`session/route.rs`、`commands.rs`、`function_catalog.rs`。没有模块特征集合、`EngineSource`、借用 `View`、runtime bind 或原生 command API 的签名冲突。D 的类型擦除只位于 worker 入口，仍在线程内调用原 `with_engine` 构造借用 View。[S1–S3]

f7 → e08 的 `server/src` 共八处变化，位于 cluster promotion/publication、memory_controls 及其测试；follower 的相邻改动仅增加 `cfg(test, cluster)` 的测试清理辅助。它们没有修改上述 Lua、work、shutdown、runtime 或 admission 路径。此观察不能替代最终组合语义验收。[S1]

## 测试支持不能遗漏

六文件差分内含 `cfg(test)` 模块声明。若采用 leaf，应同时保留 c752 的两个新增文件及旧测试适配：

- `src/script/library_resource_tests.rs`：e08 中不存在。
- `src/script/work/resource_tests.rs`：e08 中不存在。
- `src/script/work_tests.rs`：e08 仍是原版本；c752 将 `busy` 访问改为方法，并为 disconnected-worker 夹具显式设置 factory。只套生产文件会使原测试形状不符。

研究用共同公共 oracle **也尚未完整存在于 e08**。与 f7 相比，e08 只缺这些纯增量内容，并没有发现对 A 原测试的重写需求：

- `tests/lua_runtime.rs` 增加三行 `support/cache_embedded.rs` 模块声明。
- `tests/protocol/mod.rs` 增加两行 Lua 条件模块声明。
- 新增 `tests/protocol/script_cache_contract.rs`。
- 新增 `tests/support/cache_contract.rs`、`cache_embedded.rs`、`directory.rs`。
- `tests/tcp.rs` 原字节相同，不需要替换。

这六文件共 693 行新增。A 可按这些精确增量继承公共合同，不能假设研究门已自动进入 PR，也不需要覆盖整份 `protocol/mod.rs` 或搬入研究证据分支。私有 11 正控、98-byte STOPPED 负控及 SAVE 失败后的恢复准入先前已在冻结候选上取得实际证据；其结论只属于该候选，不能覆盖将来的 A 退出重构。[S1,S4]

## 现有退出行为与 A 的责任边界

e08 的 `runtime::bind` 返回 `Arc<E>` 和 `Arc<Waiters>`。当前 `admission::serve` 通过 scoped joins 等待 I/O workers；单 I/O owner 的 `reactor::serve` 直接返回 `with_engine(run(...))`。Lua worker 的 `spawn` 返回值没有作为 join owner 留存。D 让未使用 Lua 时不生成这个线程；已经生成的 Lua worker 仍是同一退出模型。不能把 admission 的连接 active 计数、Lua `busy` 或一次 completion 当作 worker 已退出、source 已释放的证明。[S2,S3]

A 的两条指定评论把不可逆终态、bind 部分初始化、两个 serve 外层 owner，以及 receiver / Lua / Cluster 退出清理列为 A 的共享生命周期工作；它们没有声称这些实现已经进入 e08。A 还明确要求不得持 `Shutdown.active` 锁调用 receiver configure 或等待相关 worker，且“run 返回即可首次重开目录”若成为合同，需要锁外 drain/join，不能用重开重试掩盖第一次失败。[C1,C2]

后续组合必须复核以下五个连接点：

1. **注册不等于启动。** c752 的 `configured()` 表示 factory 已安装；channel / worker 可以仍不存在。A 的 active-worker 统计应以真实创建和退出为边界，不能在 install 时把冷 factory 当成活跃线程，否则未使用 Lua 的关闭也可能等待一个不存在的 worker。
2. **冷准入必须与不可逆终态线性化。** 现有冷路径先锁 factory，再在 `with_start` 中持 `Shutdown.active` 检查 STOPPED、spawn、安装 sender、清空 factory。不能退化为锁外读取 stopped，也不能在 shutdown 持 active 时反向等待 factory / worker。A 若增加 serve 错误返回或部分 bind 失败的终态，必须把这类终态与冷首次启用放到一致的准入边界；当前 D guard 只依据既有 shutdown STOPPED。
3. **失败的 SAVE 不得永久撤销准入。** 当前 `finish(Err)` 清除 attempt 并恢复服务，`with_start` 不因尚可失败的 FINISHING 就永久拒绝首用。A 的不可逆终态不能提前应用于这条可恢复路径；必须保留真实 SAVE 失败后同源首次 Lua 成功的反例门。[S3,C2]
4. **退出信号必须晚于 source lease 释放。** 首次 spawn 成功后 factory 置 None，worker 独占其 source lease；borrowed View 位于 worker 的 `with_engine` 内。已有 panic 路径先关闭 receiver，再释放 busy、唤醒 owner，然后 unwind。A 的 worker-exit 信号或计数不能在仍持有 View / `Arc<WorkerSource>` 时宣布收回完成；在 thread body 末尾收到一个信号本身不证明捕获变量已经 drop。
5. **等待退出不能自己保持等待条件。** 只有 sender 被释放，空闲 receiver 才能退出。若 serve owner 等待 Lua worker 时仍强持包含 sender 的 Waiters，可能阻止该退出条件。A 已明确 busy Lua 应先 kill 再进入 control，不可在它所占用的控制边界内等待它。已经运行的任务、panic、源句柄、未消费 completion、Permit、正常关闭和错误退出都需要按实际所有权顺序收尾；D leaf 没有新增 join/drain，也没有承诺解决 F receiver 或 Cluster accept/incoming 的生命周期。[S2,S3,C1,C2]

EmbeddedCommands 使用借用 store 及本地 Waiters，不走 standalone `runtime::bind` 的 Lua worker 安装。因此 A 的两个 serve 外层退出 owner 不应机械套入 Embedded 生命周期；config / function 的按需初始化和统一原生存储合同仍需保留。[S2]

## 给 A 的验收建议

若 A 决定进入集成验证，先只接合上述生产 leaf 和必要测试增量。在最终组合树上重验原私有资源/失败恢复门及 Embedded、TCP 公共合同；A 的新退出 owner 另外覆盖未使用 Lua、已启动但空闲、活跃任务及 panic，以及正常/错误/bind 部分失败返回后的首次目录重开。不得把既有候选的证据外推成这些新退出场景已经通过。

本说明不给出性能采用结论，也不触发编译、基准或 PR 修改。当前精确 ELF 复用研究的实际来源门、smoke、AA/AB 及其不利结果仍应分别验收；没有用“无文本冲突”预判采用。

## 来源

- **S1**：[source-proof.json](source-proof.json)，native Git 三方哈希、文件存在性和精确路径差分；工作树仍 clean。
- **S2**：[e08 runtime](https://github.com/nazozero/nazo-state/blob/e08ec3a4984c6d04eddd08bce13f3b87a95b2f20/crates/nazo-state-server/src/runtime.rs)、[admission](https://github.com/nazozero/nazo-state/blob/e08ec3a4984c6d04eddd08bce13f3b87a95b2f20/crates/nazo-state-server/src/admission.rs)、[reactor](https://github.com/nazozero/nazo-state/blob/e08ec3a4984c6d04eddd08bce13f3b87a95b2f20/crates/nazo-state-server/src/reactor.rs)、[embedded](https://github.com/nazozero/nazo-state/blob/e08ec3a4984c6d04eddd08bce13f3b87a95b2f20/crates/nazo-state-server/src/embedded.rs)。
- **S3**：[c752 work](https://github.com/nazozero/nazo-state/blob/c75287c813c0bd89055128c993192cf76de910c5/crates/nazo-state-server/src/script/work.rs)、[c752 shutdown](https://github.com/nazozero/nazo-state/blob/c75287c813c0bd89055128c993192cf76de910c5/crates/nazo-state-server/src/shutdown.rs)。
- **S4**：已闭合的 c752 私有独审原收据：producer SHA256 `feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba`，independent SHA256 `1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f`；本次只继承其已说明的范围，没有重新运行。
- **C1**：[A 评论 7627860240](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7627860240)，2026-12-11 16:53:41 UTC 创建。
- **C2**：[A 评论 7629074146](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7629074146)，2026-12-11 17:34:11 UTC 创建。两条指定评论的实际响应保存在 [collaboration-comments.json](collaboration-comments.json)，没有加载完整研究评论历史。
