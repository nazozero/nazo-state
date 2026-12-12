# PR #158：2026-12-11 续接验证

main `6b95449d`；续接起点 `e4a40e4b`。PR 保持 Draft，不合并。

## 已独立验证的复制上下文修复

`Command::begin_enabled` 原本在暂时移走外层复制键集合与替代命令之后，先调用引擎元数据，再构造恢复 guard。元数据回调 unwind 时，外层已接受的效果会丢失，根调用也会遗留空的 active collector。

修复只把同一 guard 的构造移到元数据查询之前。正常查询、返回 I/O error、键观察不触发过期、复制顺序和持久化语义不变；没有在生产路径新增 catch_unwind。

相同 oracle 的父版准确失败 2 项（根调用和嵌套调用的元数据 unwind）；已有 2 项效果隔离/退出测试通过。候选整个服务 lib 测试 **116/116 通过**。嵌套用例验证异常后外层 owner、键覆盖和 canonical frame 完整保留，并能继续写入及发布。

这是 Rust 1.100.0、O0 的真实正确性结果。源码、ELF 身份与原始日志见 `effects-unwind.json` 中的内嵌原始日志。未以该结果代替 Release、跨平台、性能或全局验收。

## 当前验收边界

尚未完成全局性能与正确性复核。Lua 的惰性完成队列/线程、各能力编译边界和 Native 改进仍分别验证；未接受的候选不作为本提交生产改动。既有回退与否决结果继续保留。

## 否决：list payload 候选

补齐此前中断的 Native Memory 测量，共 9 负载 × 3 版本 × 3 轮，81/81 次最终状态、最少样本和计时门通过。复用已核验 SHA 的冻结 Release ELF，没有重复既有正确性测试。当前机器为 Intel Xeon Platinum 8573C；不拼接旧 AMD 主机数值。

相对 overwrite 父版，payload 的批量 LPUSH 吞吐三对分别下降 43.8%、31.5%、48.0%；CPU/命令分别上升 77.7%、46.3%、93.0%。队列 8 的吞吐配对中位仅上升 3.1%，且一对下降。因此否决 payload，不将它提交为生产优化。原始 81 条记录、所有九种负载的配对值、命令参数、源码/ELF/实际 feature 身份均保留在本目录的 payload-memory 两个数据文件中。

这是 Native 的最小实际功能集，未据此推断完整服务功能构建的收益。P99 为客户端观察的整批用时，Memory 不做 ACK 后持久化重开。

## 暂不接受：no-op accounting

在恢复的 `d99565f` 与候选 `638dd85` 之间完成 108 次 Native Memory 测量：最小 core feature 和实际服务 core feature union 各 54 次，两组分别报告。全部终态、计时与样本门通过；每负载三轮随机配对，1.5 秒，至少 1,000 批。此结果不代表单独重放的 e4 accounting 链、TCP、嵌入式命令接口或 Write/Sync。

Union 的失败 SET NX 三轮吞吐提升 4.95%、5.04%、8.27%，CPU/命令下降 4.69%、5.66%、7.35%，P99 下降 11.78%、16.18%、20.61%。同时 mixed50 三轮吞吐下降 1.43%、7.07%、2.56%，CPU 上升 0.98%、7.14%、2.69%；queue8 两轮下降，配对中位下降 5.51%。这些回退阻止接受该候选。

最小 feature 组存在较大的可用 CPU 时间差异。例如 GET 第 0 对按 CPU/命令和吞吐推算的进程 CPU 占比为 0.446 与 0.898；失败 NX 第 1 对为 0.853 与 0.485。具体外部调度原因未测得，所有记录保留，不事后剔除或合并两组。原始 108 行、所有配对结果、实际 core feature、ELF 身份和运行命令见 noop-memory 文件。

## 测试作用域 lint 修正

`089e6a4` 将两个测试中立即调用的闭包改为同等块作用域，不改变 guard 生命周期或断言。与远端相同 tree 的本地提交 `6aac474` 已通过 Rust 1.100.0 的 `cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings`，退出码 0。完整命令与日志摘要见 `effects-test-scope-clippy.json`。这项检查不代替测试运行，也不解决独立的 Redis replication-offsets CI 失败。

## 未结案：复制 ACK CI 异常与失败阶段收据

生产提交 `312645e8` 的 Redis behavior CI（run 48694495664）在 replication ACK ownership / paused propagation 步骤失败。归档中 Memory RESP2/3、Sync-group RESP2 三组各 14 项相同；Sync-group RESP3 没有整组结果，不能判断失败发生于参考或候选。原 harness 异常只去 stderr，而该 step 的 tee 只收 stdout，导致 artifact 中缺失原异常。

定向诊断在冻结 e4 Release 服务上按同一 Sync-group 进程执行 RESP2→RESP3，28 项均通过。这个本地结果未包含 Redis，也不代表 `312645e8` 通过或原 CI 根因已知。

本提交增加可选阶段 JSONL：记录实现、模式、协议、最后阶段与原异常栈；workflow 同时归档 stderr。成功结果 JSON、执行顺序、等待时限与成功判定不变。3 项针对性验证通过，包括真实 loopback RESP3 握手失败、异常记录写入失败时保持原异常、成功结果字节/顺序/退出码不变。源码 SHA、AST 等价检查和原始测试日志见 `replication-offset-observability.json`。

随后远端新增 `316e64eb`：Replica 握手在 FULLRESYNC 与 RDB 长度头之间接收 Redis keepalive 空行。本修正已接在该提交之后，保留这段新历史。新增真实 socket oracle 验证无空行、单空行、混合多个空行三种握手，确认快照前 keepalive 不进入后续复制流 offset；旧 a40e375 在两个含空行子场景准确失败，合并后 4 项验证全部通过。它证明该握手缺陷及修正，不据此推断缺失原始日志的 CI 根因；独立记录见 `replication-offset-integration.json`。

## Cluster 切换失败诊断

`316e64eb` 的 Redis CI 在最后由 Nazo 副本发起的反向手动切换中超时；该运行的 ACK 步骤已通过，Linux/macOS/Windows 正确性也通过，Release 后来被新提交取消，不能写作通过。单次冻结 e4 Release + Redis 8.12 诊断完整通过相同分支，但不能解释先前 CI 的失败。

远端 `cbc1078` 在发出最后 FAILOVER 前新增 Redis 集群拓扑已识别该副本的就绪条件；`9466152` 修正 Search catalog fixture 的 client/bus 端口选择。两项历史均保留。前者的提交描述报告了就绪竞态；本目录的独立诊断未复现原 CI 失败，不把作者描述替代为已核验根因。

本次仅补齐失败现场：对新增拓扑就绪等待和原反向切换等待分别记录原异常栈；逐项读取双方 ROLE/INFO replication 及四节点 CLUSTER INFO/NODES，并在 fixture 清理前保存各节点各次启动日志尾部。某个节点、日志或 stderr 写入失败均不替换原异常。所有原请求、断言、等待时限和成功 JSON 保持不变；5 项 Python oracle 通过，包含实际 wait_for 超时、记录故障及真实子进程日志隔离。源码 SHA、原始日志和 AST 对照见 `cluster-failure-observability.json`。这不代替真实 Cluster 场景通过或全局验收。

## Sentinel 独立能力边界

服务端 `sentinel` Cargo feature 默认开启。关闭时 Sentinel runtime、目录和 Waiters 的 Sentinel 字段不参与构建；显式 Sentinel 启动参数在监听或打开存储前返回能力错误。常规 RESP2/3 数据服务、普通参数值、复制和原生持久化继续保留。此提交只完成 Sentinel 这一项编译边界，不声称其余八项模块已经完成，也不把 reduced 构建当作 full-feature 性能验收。

相同 oracle 在父版默认、候选默认、候选关闭 Sentinel 三格实际执行，各 3 项全部通过。覆盖 HELLO/INFO/COMMAND/data mode、看起来像 Sentinel 参数的普通密码，以及默认功能的 MYID 跨进程重启与配置落盘；关闭后覆盖四种 Sentinel 启动参数、占用的监听地址及既有状态文件不变。独立符号检查确认关闭构建没有 Sentinel 模块符号；这只证明代码边界，不代表运行时内存收益。

接到 `035f130` 后，集成源码 `c5ed4fb` 又通过完整 workspace/all-targets/all-features 的 Clippy `-D warnings` 和 3 项真实 TCP 检查。CI 已增加关闭 Sentinel 的 TCP 检查。共 9 项独立场景测试及 3 项集成测试，均为 O0 真实执行；完整命令、实际 core/server feature、源 tree、ELF SHA 和原始测试日志见 `sentinel-capability.json`。生产源在归档收据时未再修改。全功能性能、跨平台与全局复核仍未完成。

## Vector 独立能力边界

原生 crate 与服务端的 `vector` feature 默认开启。服务端显式选择原生 feature，关闭时同时去掉 Vector API、算法、命令路由、目录、配置、Waiters 字段及 vectorset RDB codec。Search 向量字段继续使用独立实现；共享的维度上限归入中立定义。完整功能构建的命令元数据与父版逐字节相同，公开 catalog/documentation 保留原始源字节；关闭时仅移除 vectorset 的 13 条命令。

原生恢复继续保留不透明 Vector 字节、绝对期限和通用键操作。缺少 codec 时明确拒绝不能完成的 RDB 导入、DUMP、RESTORE、SAVE 和完整复制快照。失败 RESTORE 的原值与期限、失败 SAVE 的原文件、复制失败后的连接与普通写均有实际断言。覆盖浮点、Q8、二值三种向量表示；本次 no-evict 字段实际为 false，未单独覆盖 true。

| 独立构建 | TCP 能力测试 | EmbeddedCommands 能力测试 | 额外既有 TCP 测试 |
|---|---:|---:|---:|
| 父版，默认功能 | 2 | 1 | 2 |
| 候选，默认功能 | 2 | 1 | 2 |
| 候选，关闭 Vector、保留 Sentinel | 3 | 1 | 1 |

上述共 10 个能力测试配置、5 个既有测试配置全部通过。EmbeddedCommands 同时覆盖 Memory/Write/Sync、RESP2/3、直接参数与借用请求入口。Write/Sync × RESP2/3 的四格跨构建检查均完成：完整构建写入，关闭构建恢复并 COPY/RENAME/checkpoint，再由完整构建重开；公开 Native 探针确认原始字节和期限一致。关闭构建的核心 Vector、服务 Vector、RDB Vector 定义符号均为零，默认构建对应数量为 1,788、296、91。这项符号检查用于核对代码边界，运行时内存和性能仍待测量。

原始失败完整保留。首次构建因 ENOSPC 未进入测试；清理已完成的自有缓存后恢复。关闭构建的初版 MULTI oracle 错把事务内错误写成直接未知命令错误，实测为 2/3 通过。冻结父版的真实未知命令与候选 VADD 在 RESP2/3 四格中均返回既有的 `command not supported in MULTI` 并使 EXECABORT；修正精确测试预期后通过，原生 rlib 和服务 ELF 的字节未变。跨构建初版脚本已完成 Write/RESP2，随后在解析 RESP3 INFO 的 verbatim text 时中断；只修正 INFO 专用解码，保留 DUMP 等二进制 bulk 断言，并仅执行剩余三格。两份原始请求/回复报告保留在 `vector-roundtrip-initial.json` 与 `vector-roundtrip-remaining.json`。

接到最新生产历史及源码清单修正 `4893c2ae` 后，集成源码 `6be6717` 通过全 workspace/all-targets/all-features Clippy `-D warnings`。Sentinel 与 Vector 同时关闭的实际 TCP 6 项和 EmbeddedCommands 1 项也全部通过。CI 新增关闭 Vector 的 TCP/EmbeddedCommands 检查。全部命令、实际 features、O0/debug assertions/overflow checks、ELF 身份、控制实验与原始失败见 `vector-capability.json`；归档时仅添加说明与证据，没有再修改已测生产代码。

`smallvec` 的 `const_generics`/`union` 显式声明固定其依赖所有权。冻结 e4 的 Native 最小功能和完整服务构建原本已经通过 `rustc_apfloat` 启用相同两项、使用同一 smallvec 产物，故此处未引入 e4 的布局切换；不把它记作新性能收益，也不将结论外推到依赖图不同的旧 main。

同期继承 `2607b489` 的 Lua bit32 roster 测试修正：实际服务 feature 与额外 bit32 feature 两组各 77/77，原父版 76/1、候选 79/1 的历史失败也已核验保留。该提交唯一新增的源码清单失配已由 `4893c2ae` 单独更正，其他 2,378 条条目不变。全局 Release、跨平台能力执行及完整功能下 TCP/Native/EmbeddedCommands 的性能复核仍未完成，PR 继续保持 Draft。

## TimeSeries 独立能力边界

原生 crate 和服务端的 `timeseries` feature 默认开启。关闭时 TimeSeries API、算法、命令路由、目录、协调资源、Waiters/Blocked 字段和 RDB codec 不参与构建。共享拓扑与数值格式化移到中立模块，Search 拓扑、Probabilistic 回复及普通 XREAD 继续工作。原生格式的类型标识与不透明值恢复不依赖算法是否编译。

父版默认、候选默认、候选关闭 TimeSeries 而保留 Sentinel/Vector 三组各通过 TCP 2 项和 EmbeddedCommands 1 项，共 **9 个实际测试配置**。覆盖两种 RESP、目录/文档、普通 Stream、MULTI 压缩规则原子性，以及关闭后的直接、事务和 Lua 执行入口。EmbeddedCommands 的同一测试实际覆盖 Memory/Write/Sync、RESP2/3 和参数/借用请求入口。这里的 Lua 是尚未拆分的既有完整实现，不将它计作 Lua 可选能力验收。

Write/Sync × RESP2/3 的 **4 组跨构建恢复完成，保留 842 次原始协议观察**。完整构建写入压缩与非压缩源序列、压缩规则、已超过 retention 的历史贡献；关闭构建恢复并 COPY/RENAME/checkpoint，完整构建随后重新读取并继续关闭聚合桶。Native 探针逐字节核对原始值、绝对过期时间，以及实际覆盖的 no-evict true/false。缺少 codec 时，RDB 启动在就绪前拒绝，DUMP/RESTORE/SAVE/PSYNC/SYNC 返回失败；失败 RESTORE 的旧值和期限、失败 SAVE 的旧文件及失败复制后的普通连接均保持原约定。

首次 full→full RDB 检查在 `TS.INFO memoryUsage` 上失败：目标序列 189→181（另一目标 191→183）。冻结 e4 Release 与候选 O0 的真实对照得到完全相同结果，其余 INFO、TYPE、TTL、DUMP、GET、RANGE、LATEST 及重开后的继续聚合均一致。源码核对确认 RDB 省略目标原生表示中的 8 字节 latest 缓存，再由源规则状态恢复逻辑读值。这不是分配器容量变化，也不是本次能力拆分引入的变化。修正仅限 full-memory RDB 导入比较中的唯一非负整数字段 `memoryUsage`，原回复全部保留；Native 往返和 full-after 比较依旧严格。44 项纯 Python 范围与反例检查在两份共同脚本上分别通过。

另一项初始失败发生在独立 Native 探针的 `Ok` 错误类型推导，生产库、服务与测试 ELF 当时已成功构建，测试尚未执行。仅给探针添加明确的 `io::Error` 类型后，复用 SHA 完全相同的生产及测试产物，完成默认组测试；原失败收据继续标为未完成，不覆写为成功。

默认构建生成的 metadata/catalog/documentation 与父版逐字节相同；关闭构建仅去掉 TimeSeries 的 23 个名字，693→670，其余目录和文档行完全相同。原生、服务命令、协调器和 RDB 的 TimeSeries 定义符号分别由 2,560/6,401/667/86 降为 0。这只核对代码边界，没有将符号数量当作运行时内存或完整构建性能收益。

集成到 `64e0a986` 的源码 `33e7a55` 已通过完整 workspace/all-targets/all-features Clippy `-D warnings`，同时关闭 Sentinel/Vector/TimeSeries 的实际 TCP **8/8**、EmbeddedCommands **2/2** 通过。随后继承 `76ecbc09` 的 CI 调整：优化测试在 PR 上执行一次，O3/LTO-off/debug=0；默认 ThinLTO 发布构建与故障门不变。此接续只改变 CI 和上述 Python 比较，`src`、`crates`、Rust `tests`、Cargo 两文件与已测集成树完全一致，未重复运行同一测试。

完整命令、实际 features、构建 profile、源树和 ELF 身份、原始测试输出与两个失败过程见 `timeseries-capability.json`。三个 JSON 报告仅压缩空白，所有值完整保留并记录原/现 SHA：`timeseries-roundtrip-initial.json`、`timeseries-rdb-control.json`、`timeseries-roundtrip-complete.json`。独立原生分片查询/Lua 生命周期重构未包含在本项改动中；其他能力、当前提交的 CI 和全局性能复核继续进行。

## Probabilistic 独立能力边界

core/server 的 `probabilistic` feature 默认开启，拥有 Bloom/Cuckoo、Count-Min Sketch、Top-K 和 t-digest 的算法、API、服务命令、目录及 RDB codec。通用 `snapshot_read` 移到中立模块，开启时完整保留原 t-digest 表示规范化路径；关闭时仍可借读不透明原生值，由具体序列化器决定能否输出 RDB。HyperLogLog、排序集合合并、Search 数值字段及其他已启用能力保留自己的实现，不依赖这个开关。

| 独立构建 | TCP 能力测试 | EmbeddedCommands 能力测试 |
|---|---:|---:|
| 父版，默认功能 | 2 | 1 |
| 候选，默认功能 | 2 | 1 |
| 候选，关闭 Probabilistic、保留 Sentinel/Vector/TimeSeries | 3 | 1 |

上述 **10 项实际测试配置全部通过**。覆盖目录/文档、不可公开调用的内部命令、五族直接/事务/Lua 入口、HyperLogLog、排序合并和 Search 数值正向控制。EmbeddedCommands 同时走 Memory/Write/Sync、RESP2/3、参数与借用帧入口。

Write/Sync × RESP2/3 的 **4 组 full→reduced→full 恢复通过，938 次原始协议观察完整保留**。五类 sketch 的原生字节、绝对 TTL 与 no-evict true/false 在关闭构建重开、COPY/RENAME/checkpoint 和完整构建再开后精确相同。完整 RDB 导入作为正向控制；缺少 codec 的 RDB 启动、DUMP、逐类 RESTORE、SAVE、PSYNC/SYNC 明确失败，失败时旧目的值/期限和旧快照保留，复制请求未注册副本，连接仍能 PING。最终恢复算法后继续写入并读取，检查持续使用保留下来的状态。Native 探针在两种服务关闭后均使用共同格式的 WriteStore 重开；这不是另一次 Sync 故障注入或断电保证实验。

独立复核逐项验证了原日志、实际 features/profile、冻结 ELF 与无损归档、全部 938 次 wire 回复。生成 metadata/catalog/docs 的默认父版和候选逐字节相同，flat catalog/docs 仅删除 `bf` 模块的 52 条命令，693→641；实际 RESP2/3 顶层 COMMAND/DOCS 行数 461→409，其余整行回复保持一致。关闭后 Native Probabilistic、服务 Probabilistic 和五种 RDB codec 的定义符号全部为零，HLL/Search/TimeSeries/Vector 的正向符号仍在。目录行数包含层级时不同，两个口径分别记录，均不当作速度或 RSS 证据。

本轮附加审查最初误用 `nazo_state::search::` 作为正向符号前缀，实际前缀是 `nazo_state::native::search::`。该审查脚本失败与原始 partial 留存，已完成的测试和 938 次协议记录没有重跑或修改。此前 TimeSeries 的 RDB-only 比较修正保留在共同脚本中；对 Probabilistic 返回原观察本身，没有豁免任何 sketch 字段。

集成到 `fca666f8` 后的源码 `f9f3604` 通过完整 workspace/all-targets/all-features Clippy `-D warnings`，同时关闭 Sentinel/Vector/TimeSeries/Probabilistic 的实际 TCP **11/11**、EmbeddedCommands **3/3** 通过。随后继承 `aa627bb3` 的五个研究归档文件及清单条目，生产、Rust 测试、CI 和工具源码与已测树均不变。归档中其他会话的实验保持其各自源码/环境/覆盖范围，不并入本项结果，也未采用其中的未接受候选。

来源与完整限定见 `probabilistic-capability.json`；`probabilistic-roundtrip-complete.json` 仅压缩 JSON 空白，值完整保留并记录原/现 SHA。每项能力关闭的 CI 保留其余三项开启，另加四项同时关闭的门。当前提交自身 CI、剩余五项能力、完整功能构建的运行成本和全局正确性/性能复核继续进行。
