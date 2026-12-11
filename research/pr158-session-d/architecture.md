# PR #158：会话 D 的 Lua 架构备忘

> 本文保留2026-12-11 18:01的历史截面。后续实际源码身份、完整实验、失败反例与采用边界见[results-20261211.md](results-20261211.md)；本文较早的CI/待办状态不覆盖这些新记录，历史原文不删。

记录身份：会话 D 的解释器审查助手；证据更新：2026-12-11 18:01（Asia/Shanghai）。
冻结研究基线：`3207c15d75d926846fde6d3e368d4de81a4dca3d`。
本文记录代码边界、候选动机及证据范围，供 A 集成和 D 补入实测结果。
未注明候选 SHA 的源码判断均指上述基线，不代表持续变化的 PR head。
“静态”表示读源码推导；“历史”表示恢复的方案；“本轮”表示本次验证。
本文件作者没有执行构建或性能实验；CI 状态独立核对 GitHub 原始日志，研究构建据父会话的冻结 manifest。
不把历史数字、通过编译或局部测试解释为端到端性能收益。

## 1. 能力分层与研究对象

服务命令层位于 `crates/nazo-state-server/src/script.rs` 及其子模块。
它负责脚本缓存、函数目录、准入、执行上下文与原生事务的连接。
解释器由仓库内的 `nazo-lua-runtime`、`nazo-lua-vm`、`nazo-lua-parser`、
`nazo-lua-types`、`nazo-lua-gc` 等 Rust crate 组成。
服务通过 omnilua 的 rooted API 使用解释器，底层 GC 指针不是服务缓存格式。
`crates/nazo-lua-libraries` 提供 cjson、cmsgpack、struct、bit 等兼容能力。
纯 Rust 是实现约束；库是否第三方、是否自行实现，不能代替语义与成本证明。

研究应区分解析编译、解释循环、对象分配、命令桥接、原生提交及网络调度。
每一层都能成为瓶颈；删除某层的局部开销可能增加另一层的常驻量或尾延迟。
完整功能构建的 Embedded 与 TCP 路径必须分别观察。

## 2. 解释执行与中断边界

文本通过 parser 生成 `LuaProto`，包含指令、常量、嵌套原型及完整调试信息。
VM 根据指令操作寄存器式栈槽，并维护调用帧、saved PC、闭包与 upvalue。
服务固定选择 Lua 5.1；底层复用现代指令与 synthetic `_ENV` 实现其环境语义。
Lua 5.1 的数值模型、字节字符串、错误和 coroutine 行为属于兼容边界。
不能因为字节码内部形状不同，就改变脚本可观察行为。
依据：`crates/nazo-lua-types/src/proto.rs`、`crates/nazo-lua-vm/src/vm.rs`、
`crates/nazo-lua-vm/src/api.rs`、`crates/nazo-state-server/src/script/vm.rs`。

服务安装每 10,000 条指令的检查，并通过 execution observer 接入 BUSY/KILL。
原始 count hook 在普通指令上仍进入完整 `trace_exec` 判断路径。
本轮 hook 候选只旁路“已启用 count、允许 hook、没有 line hook、count 大于 1”的区间。
该分支仍写入 `saved_pc = pc + 1` 并递减 countdown。
边界触发、hook 禁止、line hook、yield/reentry 等状态继续走原来的实现。
这不是减少检查频率；改变 countdown 或忽略 yield 重入将破坏中断语义。
依据：`crates/nazo-lua-vm/src/debug.rs`、`crates/nazo-lua-vm/src/state.rs`。

## 3. 所有权与 VM 生命周期

| 对象 | 所有者与存续期 | 不能混淆的行为 |
| --- | --- | --- |
| Native 数据 | 宿主提供的 store | 超出一个脚本或连接的生命周期 |
| Session | 一条 Embedded/TCP 连接 | SELECT、WATCH、MULTI、RESP 等连接状态 |
| Scripts | 一个服务 runtime | 源码缓存、运行控制、函数 VM 目录 |
| EVAL VM | 一次 Prepared 执行 | EVALSHA 也会创建新 VM、重新编译源码 |
| Library VM | 同一个函数库的 live Mutex | FCALL 复用闭包，upvalue 可以跨调用变化 |
| Bootstrap 候选 | VmCatalog 或 Snapshot owner | 仅持固定程序字节，不持 Lua handle |

`SCRIPT LOAD` 使用临时 VM 验证源码，再保留源码；它不保留该验证 VM。
EVAL 的“新环境”与 FCALL 的“库内状态持续存在”是两种既有语义。
`Library::with_function` 的互斥保护同时约束函数 VM 的可变状态与线程使用。
重新打开 runtime 后，持久函数源码可重新加载，旧 VM 的 upvalue 不会持久化。
依据：`crates/nazo-state-server/src/script.rs::Prepared`，
`crates/nazo-state-server/src/script/library.rs::Library`。

## 4. 三类缓存分别承担什么

基线 `Scripts::Cache` 用 SHA1 索引 `Arc<[u8]>` 源码。
EVAL 加入的源码参与 500 项 LRU；显式 SCRIPT LOAD 的源码不参与该淘汰。
SCRIPT FLUSH 清除脚本源码缓存并重置相应库配置。
函数目录的内存表示包含源码与注册信息；持久行保存源码，live VM 属于 runtime 派生状态。
这些缓存不把用户脚本编译结果跨 Lua state 共享。
依据：`crates/nazo-state-server/src/script.rs`、`crates/nazo-state-server/src/script/library.rs`。

历史方案本轮恢复为 `3353f53`、`c041549`：只缓存固定 BOOTSTRAP 的字节码。
`Bootstrap(OnceLock<Vec<u8>>)` 的最大保留 capacity 为 64 KiB。
冷路径编译源码、计数 dump、分配并写出 dump、尝试发布，再执行原始 chunk。
暖路径复制固定字节输入、binary load 出独立 GC graph，再执行 chunk。
两条路径随后都运行 protection factory，绑定当前 VM 的 base/api。
SCRIPT LOAD、EVAL、库加载和 Snapshot 可以各自使用其 owner 的固定字节。
这不等同于缓存用户程序、函数闭包、整个已初始化环境或 Native 数据。

## 5. 内存、GC 与 bounded dump 的证明范围

GC 管理的 `GcRef` 是底层能力，不是凭 Rust 引用计数自动保活的对象。
runtime 的 Function/Table 等 handle 通过 external root 持有 Lua owner 与 root key。
`with_state` 安装 heap guard；`with_saved_stack` 在错误和 unwind 后恢复栈顶。
服务配置 64 MiB Lua heap ceiling；`BudgetBuffer` 将外部容量计入相应 heap。
预算 trip 是粘性中断状态；可选优化不得吞掉它并伪装执行成功。
依据：`crates/nazo-lua-runtime/src/lib.rs`、`crates/nazo-lua-gc/src/budget.rs`、
`crates/nazo-lua-gc/src/heap.rs`、`crates/nazo-lua-types/src/gc.rs`。

`try_dump_lua51` 第一遍检查长度上限，第二遍禁止超过预留长度。
它先检查可用预算，再分配 Vec，并按实际 capacity 调整 reservation。
oversize、预算不足、可选分配失败返回 None，继续源码路径；不重置 trip。
完整 Function 始终 rooted；导出的纯字节及 OnceLock 不持有 GC 原型。
竞争失败的 producer 丢弃自身字节后释放 reservation，不保留其 VM。
发布成功后 reservation 退款，但 owner 仍实际持有缓存 capacity。
这一常驻资源必须计入架构成本，不能把退款描述成物理内存已释放。
依据：`3353f53:crates/nazo-lua-runtime/src/bounded_dump.rs`、
`c041549:crates/nazo-state-server/src/script/vm/protected.rs`。

预算结论只覆盖这份固定 artifact；不能声称通用 undump 已全面预扣内存。
继承的 `undump::load_string_n` 仍使用普通 `vec![0u8; size]` 作字符串暂存。
该文件的 BudgetBuffer 类型别名不会改变 vec! 宏；V51 header 也有 3 字节暂存。
本缓存的可信编码与 64 KiB 上限限制了单个暂存长度，不构成任意 binary 的界限。
该 loader 问题应独立验证与修复，不计入 bootstrap 已证明的预算成果。

## 6. 函数环境与原生命令桥接

只读环境由 BOOTSTRAP 的代理表和私有 backing 表实现；不修改用户自建表语义。
库加载阶段只暴露受限注册 API；调用阶段恢复普通脚本可用的能力。
保留完整调试名不仅影响 traceback，也参与 Lua 5.1 synthetic _ENV 的重新绑定。
缓存加载后必须执行 factory，才能创建当前 VM 自己的代理、闭包和 loading 状态。
依据：`crates/nazo-state-server/src/script/vm/protected.rs`。

公开 redis.call 等是稳定 forwarding function，可被库 upvalue 保存。
它们查询当前 registry callback；实际借用 Engine 的函数只在本次 Lua scope 有效。
scope 负责失效这些宿主借用，防止闭包跨调用保留悬空的存储上下文。
每次调用重新建立键/参数表、selected DB、RESP 内层版本与传播策略。
EVAL 把表放入 KEYS/ARGV；FCALL 将表作为函数实参，不混用两种环境约定。
命令路径执行 arity、ACL、只读/副本/OOM/路由检查，再进入统一 Engine 命令实现。
参数字节化、RESP 解码及 Lua 返回值构造也是实际成本，不能在总账中省略。
依据：`crates/nazo-state-server/src/script/vm.rs::invoke_inner`、
`crates/nazo-state-server/src/script/vm/api.rs`。

## 7. 原子性来自原生提交边界

`script::run` 创建 ScopeRows/Staged，并通过 Engine::command_scope 执行脚本。
该路径让脚本内原生命令读取已暂存修改，不创建第二套数据库。
基线 Native scope 当前持有全部 shard guard，允许脚本动态发现访问键。
完整 Lua 编译和执行仍可能位于这个范围内；换解释器不会自动缩短锁占用。
函数定义也在同一 scope 内解析选定，避免查找与并发替换之间出现脱节。
EXEC 中的脚本沿事务已有的 ScopeRows/Staged 执行，不能再嵌套获取同一套 shard guard。
依据：`crates/nazo-state-server/src/script.rs::run`、
`crates/nazo-state-server/src/transaction/scope.rs`、`src/byte_memory/scope.rs`。

普通 Lua 错误会形成错误回复，之前已接受的写入仍进入 rows.finish 并提交。
因此脚本原子可见性不等于“任意 Lua 错误都撤销整段执行”。
原生 scope 的 I/O 错误和编辑校验失败则具有不同的失败边界。
KILL 与写入许可通过 Running 的原子状态协调；写后不能按只读脚本方式终止。
FCALL upvalue 可能已变化，不能靠 speculative rerun 再执行一次来补偿存储探测。
WATCH、跟踪失效、搜索和 pubsub 还各自参与 scope 完成后的发布顺序。

## 8. 持久化保证与函数目录

Memory、Write、Sync 共用原生命令语义，持久级别由宿主 store 决定。
持久 Engine 的 command_scope 把编辑交给 Native transaction_scope_with_publish。
`src/durable.rs` 在行发布前写入事务 WAL；Sync 要求完成对应同步后再发布。
提交回调失败不得发布部分行；通知回调也不能重入仍被锁住的存储。
关闭、checkpoint 和 durability barrier 仍由 Native/Persistence 层负责。
依据：`crates/nazo-state-server/src/engine.rs`、`src/durable.rs`、
`crates/nazo-state-server/src/persistence.rs`。

函数源码存于私有物理行 `b"\xffFN"`；它不是某条用户连接的私有 Lua 数据库。
RDB 的函数记录经隔离 Snapshot 解析，再参与数据替换与目录重新加载。
bootstrap 字节只在本进程解释器构建内使用，不进入 Native WAL 或函数持久格式。
替换引擎不能更改该行身份、TTL/no-evict 元数据、提交顺序或恢复保证。

## 9. Embedded 与 TCP 的执行所有权

EmbeddedCommands 借用宿主 store，由调用线程执行，不启动 listener/reactor。
同一 Embedded runtime 的连接共享 Scripts，但各自保留 Session。
TCP reactor 处理网络；基线把待执行脚本的整条 Connection 交给专属 worker。
socket、Session、permit 与 completion slot 必须始终只有一个实际执行所有者。
依据：`crates/nazo-state-server/src/embedded.rs`、`crates/nazo-state-server/src/reactor.rs`、
`crates/nazo-state-server/src/script/work.rs`。

`2903c895` 把 completion 容器和无任务时的轮询移出未使用 Lua 的常规路径。
`50966da` 将 worker 线程创建移到首次实际 offload；configured 必须区别于 started。
网络 runtime 先 configured 才能让首次脚本 offload；Embedded 默认保持同步。
成功 dispatch 后才增加 in-flight 数，dispatch 失败不会产生 completion。
本轮修正要求 panic worker 先关闭 receiver，再释放 busy，防止丢失后继任务。
初始化/断开错误只关闭该失败连接并归还 slot，不能退出整个 live reactor。
修复整理版本：`ea21d29`、`f486df0`；不会在 reactor 内同步兜底执行 Lua。

## 10. Lua feature 的真实模块边界

Lua feature 候选保持默认完整能力，同时允许完全不编入解释器和 Lua libraries。
它需要一起移除脚本状态、worker/completion、命令目录、配置项及专用 TLS 成本。
不能只隐藏 EVAL 命令，却仍让普通请求承担 Lua owner 与辅助路径的费用。
本轮静态审查起点为 `baa8cce2`；本次已推送并通过 push CI 的最终模块版本为
`0519256af128d0ca0652efa6c6045c64cae98fcf`，不再以中间整理版本 `7ab4450` 代表当前远端成果。
最终集成必须采用同一冻结 SHA 的构建、功能和资源证据。

无 Lua 构建仍保留原生函数目录行；恢复 Lua 后应能再次读取原函数定义。
无法处理的 RDB/AUX 函数输入须在替换数据前拒绝，导出错误须在写目标文件前出现。
full → no-Lua → full 的 Native 轮转不能静默删除目录或重写其元数据。
已知 TimeSeries 远端 EVAL_RO 依赖需要 G/A 协调；此处不重复计作 D 的新发现。
关闭 Lua 后其他能力是否独立，须看调用依赖和真实执行，而非只看 Cargo feature。
依据：候选 `crates/nazo-state-server/src/function_catalog.rs`、
`crates/nazo-state-server/src/replication/rdb.rs`、`crates/nazo-state-server/src/persistence.rs`。

## 11. 本轮证据截面

以下四个专项分支的 push run 均为 completed/success；每个 run 的 correctness 与
release-correctness 均 success，optimized-correctness 与 native-service 均 skipped。
跳过项不能写成优化测试或 macOS/Windows 已通过。

| 候选 | 已验证远端 HEAD | Push run | 日志中实际通过的专项测试 |
| --- | --- | --- | --- |
| Count-only hook | `f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d` | [48752824376](https://github.com/nazozero/nazo-state/actions/runs/48752824376) | `lua_trace_hooks` 4/4；指令位置、mask/interval/reentry、observer 边界、coroutine yield/resume |
| Lazy completion/worker | `bd3d480a8c3a7fbaa6bbf4531942d2cceb2cf85b` | [48754333600](https://github.com/nazozero/nazo-state/actions/runs/48754333600) | 新 worker 单测 5/5；冷首次 dispatch/shutdown、handoff/pipeline/reconnect、cancel/closed peer 的 TCP 测试 3/3 |
| Bounded bootstrap | `63de058b5d9c8de3d838a318c897e265eb5093b5` | [48754320559](https://github.com/nazozero/nazo-state/actions/runs/48754320559) | owner 单测 2/2；cold/warm/recovery、TCP/native reopen、并发首次加载的公开测试 3/3 |
| Lua feature | `0519256af128d0ca0652efa6c6045c64cae98fcf` | [48755932806](https://github.com/nazozero/nazo-state/actions/runs/48755932806) | worker 5/5、TCP lifecycle 3/3；Lua capability 3 项在 all-features 与 combined no-default 下各通过一次 |

完整原始日志、测试名、命令、计数、状态、行号及 SHA-256 保存在本轮 scratch 的
`validation/ci/ci-receipt.json`、`validation/ci/ci-receipt.md` 和七份 job log。
其中六份是 lifecycle/bootstrap/modules 的 correctness、release-correctness 原始日志，
另补 hook correctness 日志以独立确认 4/4。
workspace all-features 的服务单测汇总分别为 lifecycle/modules 128 passed、0 failed、1 ignored，
bootstrap 125 passed、0 failed、1 ignored；对应 TCP suite 为 66、69、66 passed，均无失败。
modules 的五个 reduced-capability gate 分别执行 3、4、3、4、17 项且全部通过；
最后一组的 17 项包含 embedded 的 3 项及 TCP 的 14 项。

覆盖缺口必须与成功结果同时保留：

- `omnilua` 以及其余六个 vendored Lua crate 在 `workspace.exclude` 中；作为依赖编译不会运行
  它们自己的 unit/integration tests。bootstrap 的 `bounded_dump_tests.rs` 三项
  `bounded_dump_bytes_outlive_the_producer_and_bind_each_new_environment`、
  `bounded_dump_declines_optional_cost_without_clearing_or_tripping_the_budget`、
  `bounded_dump_restores_the_stack_heap_and_root_after_errors_and_host_unwind` 未在这些 CI 日志执行。
- modules 的 `replication::rdb::function_snapshot_tests::unsupported_function_snapshot_keeps_live_native_rows`
  未执行：all-features 使其 `cfg(not(feature = "lua"))` 分支不参与，reduced gates 则只选
  `tcp`/`embedded_commands` integration targets，没有选择服务 `--lib`。
- 没有发现“仅关闭 Lua，同时启用 sentinel、vector、timeseries、probabilistic 全部能力”的
  单独 CI 命令。combined no-default 的 Lua 三项通过不能替代该组合门。
- release-correctness 是默认 ThinLTO release build 加 Linux admission、WAL/publication、
  Write/directory-sync 等故障契约检查；日志没有上述新增 Lua oracle 的命名测试执行。
- bootstrap 并发测试的 Barrier 在 Vm::new 前，不保证多个 producer 实际竞争 OnceLock::set；
  测试成功不能证明 loser 分支、所有分配失败或系统 OOM 均已发生。

A 后续指出固定参与人数 Barrier 在后续 scope.spawn 失败时可能阻塞 scope 清理。
lifecycle/modules 的两种 TCP 夹具，以及 bootstrap 的 owner/public 并发夹具，已在独立工作树
改用每 worker 可断连 start channel（四种夹具、六个源码位置）；发送端集合位于 scope 闭包内，
让 unwind 先断开发送端再 join 已启动的 worker。生产路径未改，三树 source manifest 已刷新，
格式与静态差异检查已通过；这些本地修改尚未编译或测试，不在上表已完成 CI SHA 的范围内。
缺失门的准备命令与最小 runtime harness 记于本轮 scratch 的 `validation/ci/pending-gates.md`；
检查器要求预期测试名实际出现且全部 ok，不将零测试或仅构建成功视作通过。

共同 hook oracle 已由父会话修正为既有 Memory 错误字符串，不能把断言修正当产品修复。
2026-12-11 17:53（Asia/Shanghai）的独立研究构建 `validation/build/hook-v3/manifest.json`
为 complete=true，源码 HEAD `22c72adb8f3307da4b93a8e5f9b623ed2b925013`；manifest 结束时间为
`2026-12-11T09:53:00.832636+00:00`。parent/candidate 的 driver 与 server ELF 均已冻结。
研究运行时 profile 为 O3/LTO off/debug 0/CGU 128，与 CI 默认 ThinLTO 分开记录；
B 既有 host/build-dependency O0 变体保持原身份，不声称所有产物均为 O3。
该构建完成截面尚未开始性能实验，不能据 CI 或构建成功推断吞吐、P99、CPU、内存净收益。
性能数据、A/A 校准、完整配对样本和最终 SHA 由父会话继续补入。

## 12. 纯 Rust 替换引擎与后续取舍

替换解释器、改写执行循环或原创实现都可研究，前提是先明确承担的语义。
Lua 5.1、cjson/cmsgpack/struct/bit、二进制安全字符串与数值转换必须保留。
错误值/traceback、GC、coroutine、只读环境、库 upvalue 和上下文失效也不能简化。
KILL/BUSY、ACL、只读/副本准入、原生命令、原子可见性和 WAL 必须继续衔接。
“纯 Rust”或“新引擎”本身不能证明更快；编译、分配、桥接和锁占用都要计入。
持久 EVAL VM 可能省去构造，却增加跨请求状态与清理责任，不能直接套用 FCALL 生命周期。
扩大字节码缓存可能减少编译，却增加保留容量、加载峰值及版本一致性责任。
共享 GC prototype 会跨越目前的 owner 边界，本轮没有实现或验证这条方案。

结果应区分 cold/warm、EVAL/EVALSHA/FCALL、Embedded/TCP 和 Memory/Write/Sync。
纯计算、原生命令密集与混合普通请求的负载，对候选的收益方向可能不同。
评估包括吞吐、P99、CPU、驻留/峰值内存与维护复杂度，并披露启动及保留成本。
本轮没有全局帕累托最优证明；每个有效改动应保留独立反例、测试和可撤销提交。
