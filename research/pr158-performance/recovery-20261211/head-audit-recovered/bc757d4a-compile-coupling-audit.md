# PR #158 当前 head：release 编译耦合只读审计与最小候选设计

审计对象：main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`，PR head `bc757d4a46e3b15c71dc32c9a543515e5e43b6fa`。本报告没有修改源码，没有运行构建、基准、重试 CI 或变更 PR。

## 1. 当前 release gate 没有通过

[Engine and inline service correctness，run 48605246961](https://github.com/nazozero/nazo-state/actions/runs/48605246961) 的 release-correctness job 149362483638 是 cancelled。job started_at 2026-12-10T17:32:03Z，completed_at 18:32:20Z；执行 3617 秒。工作流当前 timeout-minutes 为 60。

完整日志中没有 `Finished ... release`，没有任何 `test result:`。最后的 compiler 观察仍有 rustc 正在运行。错误原文为 `The operation was canceled.`，没有明确命名取消发起者。运行时长与 timeout 设置支持“达到 60 分钟 job 上限”的强推断；它不是日志直接写出的错误类型。

后面的 release build、admission syscall faults、grouped WAL publication、Write contract、directory sync retry、bounded durable WAL batches 均 skipped。receipt 上传 step 虽显示 success，但日志警告没有匹配文件。这不是通过的 release correctness 或持久化 gate。

同一次 run 的普通 correctness、Windows native-service、macOS native-service 都成功。Redis 8.12.0 behavior run 48605247034 的 compare job 成功；两次下载完整 Redis job 日志均因 Transport closed 失败，所以本报告不宣称新增的 case 总数/匹配数。

CI 检出的 synthetic merge 为 `cbf7c830b50c6af128ab2464b49ec3f9d273d5a8`，父节点是上述 main 与 head；Git API 验证它与 head 的 tree 同为 `745536c6d9003b8c6e80d6926587c17d93b26651`。因此本次 CI 确实检验 head 等价源码。

## 2. 观测能证明什么，不能证明什么

原命令保持：

```text
python3 tools/release_observe.py cargo +1.100.0 test --workspace --all-features --release --locked --config "$SERVICE_CGU"
CARGO_BUILD_JOBS=1
SERVICE_CGU=profile.release.package.nazo-state-server.codegen-units=128
CARGO_INCREMENTAL=0
```

240 次每 15 秒资源快照覆盖 17:32:26 至 18:32:14。可识别 17 个不同 rustc PID，多个连续 rustc 进程各消耗约 6 分钟，最长观察到的进程 7 分 50 秒；最后一个 rustc PID 仅启动 14 秒。这个证据说明编译持续向下一进程推进，不能称为某一个 rustc 卡死。

所有已记录 cgroup memory events 的 oom 和 oom_kill 都为 0。最后 cgroup memory.current 是 7,492,739,072 字节，memory.peak 是 9,345,273,856 字节；后者包含缓存，不能称为 rustc RSS。最后磁盘可用空间 87,287,484,416 字节。没有已观测到的 OOM 或磁盘耗尽证据。

但 observer 只有 ps 的 comm，不包含 rustc argv、crate-name、输入源、crate-type、--test 或 CPU ticks。Cargo 的 package-level Compiling 行也不足以区分同包的多个 integration/test/bin target。**不能把这 17 个 PID 点名为某个集成测试 target，更不能把其中某个 6 分钟直接归因于一项泛型函数。**

原始证据在同目录 `bc757d4a-release-job.log`、`bc757d4a-release-summary.json`。原始 release 日志保存为 674601 字节，SHA256 `aa394efa172277cd5fefdab9c99111aa540ff59ae3e29b640126a27d7f7d591a`。

## 3. 当前源代码的可核事实

以下是精确 head 源码的静态分析，不是 IR/monomorphization profile。

### 编译输入规模和 release 合同

按 Git tree 的顶层 `tests/*.rs` 源文件清点：

| 包 | main | head |
| --- | ---: | ---: |
| 根 nazo-state | 22 | 27 |
| nazo-state-server | 1 | 13 |
| nazo-shard-persistence | 2 | 2 |
| nazo-lua-libraries | 0 | 3 |
| 合计 | 25 | 45 |

这是源文件清点，并非 Cargo metadata 或实际 rustc target 清单；平台 cfg 或 manifests 仍可能影响可运行测试内容。工作区全部 Rust 文件从 226 增至 591。不能仅凭文件数推导编译时长。

main 与 head 根 release profile 都是 `debug=1, lto="thin", codegen-units=1`。当前 CI 另对 server 包设置 codegen-units=128。测试 ELF 数量与可达代码增加，意味着 ThinLTO/链接阶段存在多次处理同一库的可能性；目前缺 target 级命令身份、CPU 时间和 compiler phase 信息，不能给出准确占比。

### 与 E 和 F 相乘的执行分发

[engine.rs](https://github.com/nazozero/nazo-state/blob/bc757d4a46e3b15c71dc32c9a543515e5e43b6fa/crates/nazo-state-server/src/engine.rs)：

- `execute_with_reply<E>` 从 1289 行开始，额外携带 `emit: impl FnOnce`；前后包围 diagnostics、replication effects、tracking 与 RESP3 nil 转换。
- `execute_inner<E>` 从 1319 至 1736 行，也携带独立的 emit 类型。大约 410 行的规范化和命令分发因此位于 E、F 双泛型边界内。
- 真正消费 emit 的基本操作只有 GET、GETDEL、MGET。另有 EXISTS/TOUCH 宽键路径把 emit 传给 `wide::read(..., false, emit)`，但 false 分支实际并不使用它。
- TCP 的 emit 在 lib.rs:852，包含 direct large reply、借用/分离标记、RESP 版本和连接缓冲处理；execute_version 在 engine.rs:1273 提供另一个闭包类型。不能把所有读统一改为 dyn callback 再宣称没有热路径成本。
- Native 命令 fallback 位于 engine.rs:1728，经 `commands::execute<E>`、`Adapter<E>`、`Native<Adapter<E>>` 扩展到命令族。这个图显示泛型传播的源代码边界；它不证明每个实例最终都保留一份机器码。

[wide.rs](https://github.com/nazozero/nazo-state/blob/bc757d4a46e3b15c71dc32c9a543515e5e43b6fa/crates/nazo-state-server/src/engine/wide.rs):21-39 把 MGET 与 EXISTS/TOUCH 宽键计数置于同一个 E/F 泛型函数，布尔参数选择分支。

### 后端所有权也进入 E

engine.rs:595 的 Engine impl 是 `Persisted<SYNC,S> where S: Borrow<PersistentStore<SYNC>>`。

- TCP 使用 owned `Persisted<true,PersistentStore<true>>` / `Persisted<false,PersistentStore<false>>`。
- embedded.rs 的 Storage 使用 `Persisted<true,&DurableStore>` / `Persisted<false,&WriteStore>`。
- TCP 另有 Published 等后端形态；Database 与 staged 包装层继续携带 E。
- memory.rs:3 明确 `pub use nazo_state::ByteStore as Memory`；Memory 不是额外包装存储。

这为“所有权差异被带进整套执行泛型”提供直接源代码证据，仍不能给出实际机器码/编译时间增量。

### 现有优化不能当成新工作重复做

`src/native/search/order.rs` 的 Plan::apply_observed<R> 已经把重的 edit/projection 工作交给非泛型 `Plan::changes`（约 607-720 行）。不能把“抽取非泛型 changes”当成尚未实现的优化。

commands.rs 已有若干 callback 的边界收窄/类型擦除。例如 native_byte_edit<R> 使用 ByteEditor dyn trampoline，再把 R 留在外层 Option。不能不评估运行时成本就扩大这类做法，也不能声称 current head 已包含此前未推送的 concrete callback 候选。

## 4. 推荐先验证的最小局部候选

### 用执行结果枚举隔开 emit，不建立第二张命令表

保留现有一次 32 字节栈缓冲 ASCII 归一化和完整 byte-name match。将这部分变成只依赖 E 的 dispatch，返回：

```rust
enum Dispatch {
    Done(bool),
    Get,
    GetDel,
    Mget,
}
```

其余命令在该 E-only dispatch 中原地执行，Done(false/true) 保留原返回的连接关闭语义。GET/GETDEL/MGET **只有原有合法 arity 条件满足时** 返回对应动作；不合法 arity 继续经过当前错误路径。这里是一个完整分发结果，不是专门挑选基准命令的快表。

小型 `execute_inner<E,F>` 仍拥有 emit：先调用 E-only dispatch，再对三个读取动作执行当前的存储调用和原 emit callback。这样 F 不再作为非读取命令分发的泛型参数；不会再次识别命令、归一化、查 catalog 或复制被借用的 value。

`wide::read` 拆为 E-only 宽键计数和 E/F 宽 MGET，共享原有 unique-key 函数。EXISTS 的 AccessNoTouch guard 留在原命令分支内覆盖计数操作，不延后到外部。

### 必须保留的行为

- `execute_with_reply` 的观察/副作用/tracking/RESP3 包围顺序不变。
- 小型 helper 持有 F，非读、arity 错误和 I/O 错误时，F 仍在 helper 返回、外层 finish 执行前 drop。
- GET 的 decode_string、WRONGTYPE 路径、返回 bool 不变；错误读不调用 emit。
- GETDEL 的 detached=true 不变。读取回调依然在现有存储 guard 内调用，没有把字节副本或序列化工作移到 guard 外。
- MGET 保留固定栈 keys、MAX_READ_KEYS 界限、宽键 duplicate expansion、RESP 数组行为。
- 每个命令最多一次消费 FnOnce；不使用 Option<Box<dyn FnOnce>>、Arc clone 或额外堆分配。
- QUIT 仍为 Done(true)，超长未知命令和大小写/arity 规则不变。
- 合法读取动作返回前没有新增存储访问或额外观察作用域。

这个候选增加一个小 enum 结果和一个小 match；编译器是否内联、是否真正减少实例化/ThinLTO 工作、TCP/embedded 的 P99 是否受益，必须通过实际等价合同构建和运行来决定。不能从源码“更小”直接宣布胜利。暂不添加 inline(never) 等优化指令；若实际 IR 表明边界被全部展开，再对具体候选验证，而不把额外函数调用成本隐藏起来。

## 5. 所有权统一暂只列边界

[follower.rs](https://github.com/nazozero/nazo-state/blob/bc757d4a46e3b15c71dc32c9a543515e5e43b6fa/crates/nazo-state-server/src/replication/follower.rs):345 起，`bind<E: Engine + Send + Sync + 'static>` 把 owned E 放入 Arc，供 script::work、persistence、复制和维护绑定使用。admission.rs:191 起的工作线程虽然通过 scoped thread 使用 &E，但后台生命周期并非只靠该 scoped borrow。

因此不能仅把 owned Persisted 改为 borrowed Engine view 就声称消除了所有权泛型。真正的 Owner/ExecutionView 分层须同时保持 store/group 生命周期、线程退出与发布关系、嵌入式宿主所有权；不得在每个命令上增加 Arc clone、enum 分发或动态存储边界。这个重构规模明显高于 emit 分界，当前只列边界，不建议仓促落地。

## 6. 最小补充观测提案，不改变测试合同

如果 root 决定补强编译观测，首先只在 observer 首次看到每个 rustc PID 时读取 `/proc/PID/cmdline`，白名单输出 crate-name、输入 .rs、crate-type、--test、关键 codegen/profile/features 参数。每个采样读取 `/proc/PID/stat` 用户/系统 CPU ticks。如此可把现有 wall-time/RSS/cgroup 序列关联到真实 target，并区分持续 CPU 编译与等待。

不需要改 toolchain、features、ThinLTO、debug、codegen-units 或持久化 gate；不需要先增加 timeout。Cargo -vv 也能补全具体编译命令，但不能单独把每个 PID 的 wall-time、CPU、RSS 归属到 target。

本报告不是最终性能或正确性复核。未完成的 release gate、原始性能回退、TCP/嵌入式全链路和持久化实验仍需 root 继续完成。

