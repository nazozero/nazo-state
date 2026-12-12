# Eager Lua worker correctness integration


远端专项 research/pr158-session-d-lua-worker-correctness-20261211：
- receiver 先断开：**b4b65e57282a71c97e73d8bc73c8617c0a5932d3**。
- dispatch 错误隔离/归还所有权：**f03198d52ed4b49ab67f8fb0f82844a7a743b079**。
- 测试/工作流交付头：**1267f6822fb2c9bfd1eaec2fa6718b7966be413a**，tree **6aec8fca23167050ed9e47081036cecf6eaaad24**；生产父为3207。本地对应be735/c829/9a98不是远端提交ID，不能混用。
- [新 controls run48774308934](https://github.com/nazozero/nazo-state/actions/runs/48774308934)，job149946102507，实际success；artifact16518040851，ZIP SHA256 **be5a91291cc0426c5670273565769c0366b4d5f47bd669eb74dbe2b792755ad6**，127,718 bytes。
- 另行完整CI48774308754：correctness149946102038、release149946102612仍queued；两个platform/optimized job为skipped，不计通过。

三个关键文件的本地SHA256与远端Git blob匹配，且与artifact source snapshots及protocol一致。核对89项归档文件的SHA/bytes、三个真实Cargo O0/libtest产物记录、五个exact命令和所有原始stdout/stderr：
1. 三正控分别实际执行1项，通过：receiver断开顺序；普通reactor连接继续SET/GET及槽复用；缺失/断开sender归还permit/claim并唤醒waiter且不造假completion。
2. receiver反事实只删生产drop(receiver)，保留测试与注入hooks。测试线程在work_tests.rs第99行“第二次dispatch必须失败”断言实际失败，exit101；不能把nazo-lua线程的预期panic本身算反证。
3. reactor反事实只恢复dispatch(...) ?传播，保留拒绝资源归还。旧普通连接SET的read_exact在第206行实际ConnectionReset，第250行调用栈对应SET，exit101；不是编译失败、零匹配、超时或任意panic。
4. 两次negative的三关键源文件只各改一个生产路径，测试/3hooks哈希完全相同；每次恢复及最终source diff为空。三个不同ELF哈希有运行记录，ELF本体未归档，不声称本地再哈希448MB测试二进制。

源码确实维持父版eager worker、eager Arc<Completions>和原无in-flight计数结构。正常完成仍release→wake；panic完成先入completion，再drop(receiver)→release→wake→resume_unwind。拒绝task先drop socket/permit，再release并wake_waiting；reactor只归还失败peer的slot，保留其他peer。

A当前work.rs已使用EngineSource及外层db.with_engine；移植只改这两个错误路径，保留该外层借用和step_with_session(db, ...)即可。reactor::run仍接受&E: Engine，新测试调用不存在我审查到的接口阻断。勿整体覆盖work.rs回到旧Engine实现。原notifier concern仍由初始化支配链排除，不应重新列作故障或加不可达注入。

**冷启共存仍未闭合**：本次是eager正确性树，没有lazy线程创建、lazy completion或计数，也无性能声明；不能据此接收完整023a的成本搬移。现有单连接driver每进程1次cold_command_ns与冷并发关停测试，均不等于首次Lua建线程时普通TCP流量P99。最新评论未交付该共存性能面板的实际run/raw；原TCP Write GET反面仍保留。


## Composition

The original production and test history through 1267f6822fb2c9bfd1eaec2fa6718b7966be413a is retained. The sole product adaptation changes the worker owner bound/import to EngineSource and keeps the entire receive loop inside one with_engine callback, as already required by A. step_with_session receives that borrowed view. No lazy thread creation, lazy completions, new task counters or new success-path allocation is introduced. The reactor is the exact automatic three-way composition: its existing neutral runtime binding and EngineSource view are preserved, and its dispatch hunk is D's unchanged hunk. The three tests retain D source bytes.

The archived exact source controls predate this composition; the final composed workspace run is pending. This fixes worker ownership/error handling and makes no performance claim.
