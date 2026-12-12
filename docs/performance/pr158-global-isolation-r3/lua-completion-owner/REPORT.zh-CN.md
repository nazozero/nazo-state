# Lua 完成队列按需创建与本地 outstanding：实际正确性复核

## 结论与采用状态

两个实际源叶完成了全部六个指定正常 oracle，共 **12 pass、0 failed、0 expected refutation**。两份保留其他八项能力的 no-Lua 构建成功；这两份服务只编译，没有运行。28 个远端构建/测试阶段以及六个本地只读摄取/独立审计 owner 均实际 exit 0、waited、quiescent。所有五个 ZIP 保留，四份完整 ELF 正文共 **766,082,072 B** 已流式核验；没有在本地物化或执行测试 ELF。

这些结果支持候选的指定正确性边界，**不构成性能采用或全局正确性结论**。完整功能的正常 O3 性能、冷启用成本及 Lua 活跃路径尚待原合同实测。没有将该生产改变纳入 PR head。

## 独立源码与机制

| 对象 | 实际身份 |
|---|---|
| 共同源叶 | `24c74a384d6d83e59a1b9e4bac52a61421512346`；tree `9606f97aff93145c40bae923c99c5fccb07a116e` |
| 候选源叶 | `89b05daba547e8ed7a645a7a768051fafb8e4ea1`；tree `d8749b503d5e85b8f1439a7671dd3a55275a1b7d` |
| 两叶唯一 parent | `e055ad10574c3c5e7cf5ac4a3bfd40444dbb6ae6` |
| 门禁 helper | `f74582b8793b9102568b55bdb0a05b98b7125c9b`；tree `468f1add568893cc04af57ef52d91322d3528380` |
| 实际 CI | [run 49007343891](https://github.com/nazozero/nazo-state/actions/runs/49007343891) |

两臂测试、Cargo 闭包与 worker 源码相同；生产差异只有 `reactor.rs`。原实现每次 reactor 循环都从完成队列取锁，并在 reactor 创建时分配 Arc 队列。候选以 reactor 私有的 `Option<(Arc<Completions>, usize)>` 保存真正启用后的队列及已接受但尚未消费的任务数：首次实际 dispatch 才初始化；成功移交后递增；消费完成列表后减去实际长度；计数为零时跳过 `take()`。没有新增跨线程计数、原子、锁、线程或独立存储。

计数归属同一 reactor，空 take 不减计数。worker 即使在 dispatch 返回前发布完成，当前 reactor 也先完成递增再到下一轮消费。原 dispatch 失败、普通回复、连接释放、reentry 与完成处理逻辑保持。该候选不叠加尚未采用的 Lua lazy worker、WorkerState 布局或诊断 cfg。

## 实际测试与覆盖

每臂实际 libtest inventory 为 **251** 项；每次 exact 运行报告 1 passed、0 failed、0 ignored、250 filtered out。六个固定目标如下，两臂各运行一次：

- `panicking_worker_disconnects_before_releasing_its_claim`
- `failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`
- `failed_dispatch_keeps_reactor_connections_alive`
- `accepted_task_is_retired_when_source_panics_before_entering_its_view`
- `healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive`
- `real_reactor_retires_script_completions_and_reuses_idle_connections`

前五个是既有普通 worker 测试。原有两个 worker 内部 panic 的 thread、源码位置与第一条消息精确匹配发布源；没有接受无关 panic、失败测试、超时、零测试命中或 watchdog。没有执行已停止的 compact exception/unwind 复现。

新增用例运行真实 Assigned reactor，在两轮中使用两个 Lua TCP 客户端，核 EVAL/PING、普通错误回复、QUIT/EOF、旧连接释放、重新连接、普通 SET/GET、Source/Waiters 的自然归还。每臂收到 21 个 EVAL 回复，包含 17 个成功回复与四个普通 RESP 错误回复。其固定 marker、健康任务三个生命周期 marker 均从原 stdout 独立解析并逐字核对。

覆盖限制：用例没有强制多个 completion 同时积压，也不保证每次 `take()` 返回多项；普通 SET/GET 在本轮脚本客户端 join 后执行。marker 中的 `ordinary_interleaved=true` 表示跨轮穿插，不能扩张为已证明执行时间重叠或公平性。同步持久化、崩溃恢复与完整模块交互也不由这六项替代。

## 编译与原始证据

完整构建含 Lua、JSON、Search、Vector、TimeSeries、Probabilistic、Replication、Cluster、Sentinel；no-Lua 构建保留其他八项能力及真实依赖闭包。实际 Cargo JSON、`rustc -vv`、特性集合、first-party fresh=false、本地 manifest、registry lock checksum、O0/CGU256/debug0/LTO off 和每份 ELF 全文均独立核对。这里的 O0 用于语义验证，不能替代 O3 性能产物。

本地摄取复用此前实际通过的 R6 流式 ZIP/tar/gzip 读者，仅替换固定 run、artifact 身份及文案。Cargo/rustc/ELF 原始绑定解析块逐字保留；测试部分改为本候选真实六项、14 阶段及实际 inventory，无旧 cold/layout/refutation 条件。三个本地 Git commit header 确实缺失，因此明确使用官方 canonical API 核 commit/tree/唯一 parent；所有实际 tree/blob 仍来自本地 Git 对象，没有构造 header 或伪造 commit。

| Artifact | ZIP bytes | SHA256 |
|---|---:|---|
| parent raw `16631191045` | 56,919,444 | `9b724bf2304d3a6de2a736e6cff924ebfda454b652c22a7a0b0b3d70d8961373` |
| candidate raw `16631336112` | 56,915,985 | `817861a581bb8ce19a6c3fee43154f1de4ce6cd997f3c94ff41e281a443c6247` |
| parent summary `16631300650` | 59,478 | `d4f693bbe4640b5f52510bac9c2a14b64c168e9c7adc1d7d3e93711a1b493952` |
| candidate summary `16630983705` | 59,422 | `4915af7fdeea4221406318a926d0652d06c5b277409c5190062dd49c14efe5b6` |
| pair `16630324750` | 663 | `6927cc5f84519958034a4ed45325d6d5473c99386fcfaae4f96dff4963727745` |

五个 ZIP 共 113,954,992 B。两 raw 各 33 个 archive member 均读到 EOF，所有 ZIP CRC、压缩正文、完整 ELF、独立 summary 与 raw summary 相等。独立 pair 审计 5,670 B，SHA256 `7aa1425bf81870c5b66ad24a62e972448ae38cd49cc7ab278e1672e2d64847c6`。原始数据、阴性覆盖限制和初版 source-only fixture 修订记录均保留。

下一门槛是正常全功能构建下的原 144 格冷/热 TCP、四客户端和 embedded Commands 合同：普通 KV、EVAL、EVALSHA、FCALL 分别测量，保留首次启用、原 CPU 统计口径及全部负项，并明确各口径覆盖的进程与阶段。该门槛尚未执行，不能由这里的正确性成功提前采用。
