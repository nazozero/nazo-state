# S 持久化候选的性能与接收门预审

## 接收结论

**这批材料可以作为有效研究证据接收；当前生产候选不应晋级。** `fixed-work-screen-v1` 的 192 个计划进程完整、参数和二进制身份可追溯，正向故障注入、并发 SIGKILL 恢复和错误协议负控也提供了实质证据。但并发同步候选没有显示可重复的通用净收益：四线程 CPU/op 多数场景持续增加，混合读写写入 P99 在两个 payload 下均连续三轮变差；部分吞吐收益不足以抵消这些代价。

据用户“仅采用具有可重复、通用性能收益的最小改进”的限制，建议保留 PR #63 固定生产实现，整合 S 的收据、失败边界和负结果。无需为了得到正结果再更换 WAL 架构、减少安全屏障或扩大这项性能搜索。源码初审未发现 blocking correctness bug，不能据此推断它已达到性能晋级条件。

本次是**预审**：S 仍未提交冻结候选，也未交付最终报告。性能快照截至 **2026-11-30 19:25:27 UTC / 北京时间 2026-12-01 03:25:27**；完整正确性收据在 **19:29:51 UTC** 补充复核。后续 S 的冻结成果须按最终身份另行对齐。本文不触发合入。

## 1. 证据完整性与固定身份

独立检查脚本为本目录 `performance_receipt_audit.py`；其唯一执行内容是读取、核对和复制本地收据。完整检查结果为 [`performance-receipts/AUDIT.json`](performance-receipts/AUDIT.json)。没有编译、执行候选、运行基准、读取大型 syscall trace 或修改 S 工作区。

检查结果：

- 192/192 计划进程完整，192 个唯一 ID；baseline 72、candidate 72、官方 Kevy 48。没有缺失、非零退出或 `incomplete` 收据。
- 每个进程的原始 stdout JSON 与 `rows.jsonl` 相同；参数、1024 次/线程固定工作量、角色计数、逻辑修改计数、CPU 与吞吐算术、直方图计数、完整 live/reopen oracle 均一致。
- 56 个配对结果共 **1288 项指标**逐项从原始行重新计算，三轮比值和中位数与 `pairs.json` 一致。
- baseline 的所有 `src/*.rs`、根 Cargo 文件和 toolchain 文件与 `af3f425c13d345e168eddb91dec60ee53baee237` 逐字节一致。候选只改变先前审查的 `commit.rs`、`durable.rs`、`journal.rs`；`store.rs`、`lib.rs` 及根依赖文件保持一致。
- baseline/candidate 的 benchmark `main.rs`、Cargo.toml、Cargo.lock、Rust 编译器和记录的构建配置一致；release、thin LTO、单 codegen unit、debug symbols 均相同。runner 在每一进程启动前检查 ELF SHA。
- benchmark 使用 crates.io 的 `kevy-embedded = 7.0.0`，`core,persist`，无私有 patch。已把当前默认 Cargo registry 的 **15 个 Kevy crate、607 个源文件**与 Cargo.lock 指定 checksum 的原始 crate archive 对照，全部相同；各 archive 的 VCS 信息指向官方 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。不是修改路由后的参考实现。

| 身份 | SHA256 |
|---|---|
| 测量候选 `src/commit.rs` | `95a5708e8ba55712b7e6c4ec6f304e3dd10d72087a56fe60c50682cba30cceba` |
| 测量候选 `src/journal.rs` | `a1936090d79a5778e34d83e63d6071aaa06175b0ce14d7750bfe28e4dddec305` |
| 测量候选 `src/durable.rs` | `0308a6a36a24788325be96e6150d488d7e58a242124eb9f8ddfbd0cbfbce62c8` |
| 共用 benchmark `main.rs` | `4ac817d29ffda743c9cfae4134f486ed74dd1b50f8faf821238c32bb9e6232de` |
| baseline / Kevy benchmark ELF | `9592d1c261f8dc8e1d0914874658bc0af52210765069ac64b0ddb4739fccf8aa` |
| candidate benchmark ELF | `aaeaf48788abe1694cd61148cf4bf3d730e39dac44b96ce70abadd88d80432ee` |

Kevy 在 baseline ELF 中由 `--engine kevy` 选择；两种 Nazo 使用各自 ELF 的相同 adapter。不是把 baseline 的 Nazo 结果重标为 Kevy。构建 receipt 记录 Rust 1.100.0（`0ef1bc386`，LLVM 23.1.5）。

有一处结果标签需要在最终报告纠正：harness 给所有 engine 输出相同的 `measurement.hash = default RandomState per store` 文本，这句话只适用于 Nazo；官方 Kevy 源码使用自身 KevyHash。没有看到源码哈希被改成 RandomState 的证据，不能按该共用标签描述 Kevy 的安全语义。应保留原始收据并在解释中勘误。

复制到 `performance-receipts/` 的源文件、关键 JSON、runner、fault case 结果均保存 SHA 和读前/读后相等性；所复制文件在各自读取窗口内未变化。192 个单进程 receipt 保存原路径、大小和 SHA，完整 stdout 指标保存在复制的 `rows.jsonl`。这提供可审核的时点材料，但不把 S 的未提交工作树变成正式冻结提交。

## 2. 方法审查：这个矩阵实际测了什么

配置为 256 shards、1024 keys、64 B / 4096 B payload、1 / 4 调用线程，每线程 1024 请求，三个 rep，seed 490064–490066。`changing_write` 为纯写；`mixed50` 为每个线程交替 50% 读、50% 直接写；`mixed_tx` 为 50% 读、25% 单键 update、25% 两键 transaction。后者只比较 Nazo baseline/candidate，未强行宣称 Kevy 的事务持久化合同等价。

每个配对 block 的相同 rep 使用相同 seed 和参数；block 顺序随机化，variant 顺序随 rep 轮换；同一个协作锁跨完整 block 持有。worker 固定至可见 CPU 0–3，主进程 affinity 也限制在该集合；不是物理独占性保证。文件位于 `/workspace` 的 `/dev/vdb` ext4，而非 tmpfs。隐藏调度、设备控制器缓存、实际物理拓扑和独占性仍未知。

源码中的公平性边界合理且显式：

- 两方获得同一个逻辑请求模型和复用的输入 buffer。直接写先共同填充 buffer；Nazo 接受 owned Vec 所需复制、旧值析构计入 public adapter，Kevy 使用原版 borrowed `set` 并承担其内部复制。
- 所有 baseline/candidate 仍用默认 RandomState，未强制相同 shard 碰撞；没有采用特殊预计算读取。16 B key、1024 keys 的读写混合面板不等价于 #64 的普通只读矩阵，不能覆盖或替代 #64 的结论。
- 混合读取计时内检查身份、版本、长度和末字节；计时前、完成后、clean reopen 后对全部 key 做完整 payload 和精确最终版本检查。每次计时读不消费完整 payload，这一限制已经记录，不能声称完整扫描应用读取性能。
- 吞吐 pass 不逐请求取时钟；latency pass 独立测 request 与 API 两个边界。request 包括 key 选择、buffer 填充和 adapter；API 从 adapter 入口开始。角色直方图包含该角色全部成功请求。
- process CPU 从 barrier release 到全部 worker join，包含请求生成、检查、记录和 20 ms 资源采样，也包含库的其他线程。worker CPU 单独保留。不能把 Kevy worker CPU 单独当作它的总成本。
- 总固定工作量除以最后一个 worker 完成时间。先结束的 worker 不补发请求，因此这不是稳态恒定并发吞吐；所有 worker 的开始、结束和 drain 时间保留。
- 预热为 preload 和完整 live 校验，没有额外 warmup。数据目录只在完整 live/reopen 校验成功后删除。

## 3. 相对固定 Nazo 基线的完整吞吐 pass

以下每格均为三个 **同 rep 比值的中位数**；方括号为最小、最大。吞吐越高越好，CPU/op 越低越好。不能把列中位数相除当成配对估计，也不能把 throughput 与 latency 两个 pass 混合挑选。

| 工作 | 线程 | payload | 吞吐 candidate/baseline | process CPU/op candidate/baseline |
|---|---:|---:|---:|---:|
| 纯写 | 1 | 64 B | 0.994 [0.907, 1.095] | 1.067 [0.965, 1.187] |
| 纯写 | 1 | 4096 B | 0.846 [0.811, 1.159] | 1.041 [0.714, 1.502] |
| 纯写 | 4 | 64 B | 1.051 [0.994, 1.130] | 1.468 [1.367, 1.492] |
| 纯写 | 4 | 4096 B | 1.034 [0.918, 1.177] | 1.282 [1.171, 1.586] |
| mixed50 | 1 | 64 B | 1.119 [1.032, 1.213] | 0.739 [0.659, 0.970] |
| mixed50 | 1 | 4096 B | 1.093 [0.951, 1.113] | 1.045 [0.882, 1.221] |
| mixed50 | 4 | 64 B | 1.110 [1.032, 1.280] | 1.359 [1.225, 1.442] |
| mixed50 | 4 | 4096 B | 0.997 [0.852, 1.088] | 1.424 [0.901, 1.606] |
| mixed_tx | 1 | 64 B | 0.969 [0.952, 1.008] | 0.838 [0.793, 1.045] |
| mixed_tx | 1 | 4096 B | 1.070 [1.009, 1.308] | 1.043 [0.666, 1.142] |
| mixed_tx | 4 | 64 B | 1.004 [0.857, 1.102] | 1.409 [1.379, 1.598] |
| mixed_tx | 4 | 4096 B | 1.165 [1.086, 1.197] | 1.083 [1.023, 1.157] |

这里最可靠的结论不是某个单线程中位数，而是多线程成本反例：四线程六个 cell 的 CPU 中位数全部上升，其中五个 cell 的三轮 process CPU 都退化。相同五个 cell 的 worker CPU 也三轮全部增加；例如纯写 64 B worker CPU 为 **1.479 [1.394, 1.525]**，4096 B 为 **1.311 [1.257, 1.624]**。因此不能把 CPU 回退解释成主线程的资源采样成本。

mixed_tx / 4 threads / 4096 B 是实在的正向局部结果：吞吐三个 rep 都增加约 8.6%–19.7%；但 CPU 三轮仍增加约 2.3%–15.7%。该场景的 latency pass 也显示吞吐收益，见下节。应保留它，不能把它扩大成全矩阵或通用改善。

## 4. 官方 Kevy 比较

以下是同一个 throughput pass 的完整 candidate/official-Kevy 比值。Kevy 使用原版 `AppendFsync::Always` 和 manual TTL reaper。它具有自己的 hash、安全和内存语义；这里是公共持久写/读 adapter 对照，不证明所有 API 合同等价。

| 工作 | 线程 | payload | 吞吐 candidate/Kevy | process CPU/op candidate/Kevy |
|---|---:|---:|---:|---:|
| 纯写 | 1 | 64 B | 1.038 [0.996, 1.054] | 0.850 [0.847, 1.063] |
| 纯写 | 1 | 4096 B | 0.834 [0.813, 1.234] | 1.041 [0.554, 1.698] |
| 纯写 | 4 | 64 B | 0.767 [0.759, 0.770] | 1.872 [1.738, 2.050] |
| 纯写 | 4 | 4096 B | 0.907 [0.882, 0.911] | 1.289 [1.134, 1.389] |
| mixed50 | 1 | 64 B | 1.180 [0.884, 1.253] | 0.704 [0.563, 0.995] |
| mixed50 | 1 | 4096 B | 1.106 [0.986, 1.252] | 0.833 [0.741, 1.149] |
| mixed50 | 4 | 64 B | 0.766 [0.634, 0.862] | 1.653 [1.464, 1.954] |
| mixed50 | 4 | 4096 B | 0.847 [0.700, 0.934] | 1.254 [0.943, 1.941] |

四线程四个公开可比 cell 的三轮吞吐都低于 Kevy。这个结果无需改动其 shard 路由或使用私有实现才能得到。它也不能单独作为接受或拒绝 S 的依据：S 是否值得引入，主要应看其相对固定 Nazo 基线的净收益和回退。

## 5. Tail 与混合负载反例

独立 latency pass 的关键结果如下。CPU 与 P99 越低越好；P99 指 **request** 边界。API P99 在下面主要写/事务反例上数值几乎相同，差异不来自共同 buffer 填充。

| 场景 | 吞吐比 | CPU/op 比 | 角色与 P99 比 |
|---|---:|---:|---|
| mixed50，4线程，64 B | 0.968 [0.824, 0.995] | 1.696 [1.508, 1.746] | 写 1.222 [1.191, 2.796]；读 0.185 [0.082, 1.180] |
| mixed50，4线程，4096 B | 0.992 [0.925, 1.008] | 1.530 [1.316, 1.731] | 写 1.209 [1.127, 1.346]；读 0.840 [0.608, 0.841] |
| mixed_tx，1线程，4096 B | 0.909 [0.761, 1.020] | 1.413 [0.993, 1.566] | 写 1.915 [1.172, 2.003]；事务 1.362 [0.917, 2.412] |
| mixed_tx，4线程，64 B | 1.072 [1.049, 1.193] | 1.462 [1.306, 1.528] | 写 1.210 [0.773, 1.296]；事务 0.982 [0.666, 1.142] |
| mixed_tx，4线程，4096 B | 1.182 [1.059, 1.278] | 1.197 [1.128, 1.412] | 写 0.760 [0.577, 0.815]；事务 0.714 [0.709, 0.741] |

mixed50 两个四线程 cell 的写 P99 连续三轮退化；64 B cell 还在三轮中同时出现更低吞吐与更高 CPU。改善读 P99 不能抵消这些写角色反例，角色混合一个直方图会遮蔽这一点。

mixed_tx 四线程 4096 B 的事务 P99 三轮改善，保留为局部收益。但同一 pass 的 CPU 仍三轮增加 12.8%–41.2%，读 P99 也没有稳定改善。单线程 mixed50 / 64 B 的读 P99 比值甚至跨 **0.052–45.468**；这样的短样本波动不适合给出精确尾延迟胜负。P95、全部角色的 API/request 指标和各 rep 原值都保存在复制的 `pairs.json`，没有只保留上述选中行。

## 6. 样本、内存与硬件归因的限度

所有 192 个进程的服务测量窗口只有 **0.401–2.299 秒，中位 0.907 秒**。每角色单轮样本数为 256–4096；因此 P99 有时仅对应约 3–41 个尾部观测。这是一轮完整的短筛查，不是三轮长时间稳态验收，也没有提供置信区间。单线程 4096 B 纯写的 CPU 比值从 0.714 到 1.502，正好说明不能把小效应中位数当作稳定因果。

所有角色、全部进程的 **P99.9 均为 null**，符合源码至少 100000 样本才报告的门。不能把 0 / null 解释成“无长尾”，也不能把三轮桶简单拼起来冒充已达到该门。

四线程 drain 占比中位约 1.259%，但最大 **50.439%**（baseline mixed50 / 4096 B / latency / rep2）。部分基线 run 在近一半总时间内已经不足四个活跃 worker。这不使“完成这一批固定工作花了多久”无效，但它限制了对恒定并发能力和具体同步机理的推断。

RSS/PSS 是带预生成输入和测试结构的完整进程采样峰值，不是单独存储引擎开销。采样目标间隔 20 ms，实际最大间隔约 51.489 ms，每进程 21–111 个样本，无法保证捕获每个瞬时峰。candidate/baseline 大部分接近 1；mixed_tx 四线程 4096 B 约下降 3%，不能仅凭这一面板认定稳定 allocator 或驻留收益。Nazo 相对 Kevy 的较小内存也不能计成 S 对原 Nazo 的改进。

设备 probe 的同 inode 并行/串行吞吐约 2.3×是文件系统控制，每操作独立 sync；原引擎已经会 group commit。不能把设备控制的收益直接投射到 S 的 engine 协议。共享 descriptor 的 epoch 屏障等待所有已 admission 的 write/sync 结果分类，可能增加等待或协调成本；**当前材料不能量化把每一点 CPU、调度或尾延迟变化分配给这个机制**。

另有 `sync-diagnostic-v1` 的独立插桩面板显示四线程 4096 B 时，候选平均 sync 在途数增加，同时 sync/operation 由约 0.41 增至约 0.65–0.73。这与“并行增加但批合并减少”的解释一致，但它使用另一对 ELF 和定时 harness，并非本固定工作量 ELF；本文不把它并入上述配对表，也不以它完成物理硬件归因。无需读取大 trace 来改变当前不晋级决定。

## 7. 先前接收门的实际进展

以下替代先前 `REVIEW.zh_CN.md` 中“尚未查看运行收据”的状态；该文的源码推理仍有效。S 的 production 三文件 SHA 与本轮性能、fault-validation-v2、fault-handle-boundaries-v1 记录一致。后两个 fault 运行的 helper 测试源码不同，是新增 dup 边界测试所致，已各自记录 helper ELF SHA，不能混成同一 binary。

| 接收门 | 当前证据与状态 |
|---|---|
| 固定 production 提交、最终交付 | **未通过交付门。** HEAD 仍 af3f425，生产三文件未提交，尚无正式冻结候选/最终报告。现有文件 hash 是有效预审身份。 |
| Epoch 三个确定性测试 | **已实际通过。** debug/release 原始日志明确列出延迟错误或 sync-phase unwind、queued 未写 ticket、seal 时仍在 write 的 admitted batch 三个测试为 ok。 |
| 提前 ACK 错误协议负控 | **通过。** 负控仅去掉 `active == 0` 的完成屏障；同一 `error-race` oracle 观察到 B 提前 OK，退出非零并报告 `ACK escaped while another epoch sync result was unclassified`。负控源码和失败日志保留。 |
| 11 类 syscall schedule | **通过合成故障层。** error-race、reverse、write-short/EINTR/zero/partial-EIO、sync-EIO，以及 checkpoint temp-write/temp-sync/rename/dir-sync，全部有实际 case receipt；error-race 保持第一结果未分类约 250.7 ms，A/B 最后均 ERR，fail-stop 通过。不是实际设备 writeback EIO。 |
| 新句柄 dup 失败 | **通过受控边界层。** `open-dup` 注入 EMFILE 并通过重新 open；`cp-dup` 在 replacement 后注入 EMFILE，观察 ERR、全局 fail-stop 和恢复检查。 |
| 并发 ACK/SIGKILL 恢复 | **通过五个受测 cohort。** 独立 Python verifier exit0；64 B 的早期 ACK3/ACK17，以及 64 B/4096 B 的 checkpoint/no-checkpoint 均覆盖。ACK 数分别 3、17、18、258、258；全部 ACK 恢复完整，额外恢复 0–3 个已 START 未 ACK 事务符合合同。checkpoint cohort 实际记录 3 和 30 次 checkpoint。 |
| 原合同 debug/release、fmt/Clippy | **本轮完整 gate 已通过。** 19:29:51 UTC 补读时，10/10 gate 均 exit0、输入前后相同且与初始身份匹配；包括 root fmt/Clippy、no-default、all-features debug/release、目录 sync 故障重试、acceptance fmt/tests/Clippy/Python。debug/release 原始日志各为 83 个普通测试 + 2 个 doctest；no-default 为 40+2；acceptance Rust 为19、Python为11。汇总器将第二段 compile-fail doctest 误列为普通，显示84+1（no-default41+1）、`suite_name_count_matches=false`；这是计数分类缺陷，不是测试失败。完成收据与原始日志另存 `performance-receipts/final-correctness-complete/`，其 summary 在19:27:06 UTC 已标记 complete/passed=true。 |
| write-phase active=true unwind | **仍缺直接受测覆盖。** 原 ownership unwind 构造的是 active=false；新增 unwind 覆盖 writer 已归还的 sync 阶段。源码 RAII 在 active=true 且 writer 仍持有时的路径合理，但当前源码未看到专门直接执行该组合的测试。不得由“测试总数通过”消除此缺口。 |
| 公平 engine 性能矩阵 | **完整短筛查通过方法核对，优化晋级不通过。** 上述 CPU、混合写尾延迟反例足以阻止通用收益声明。P99.9 和长时稳态没有证据。 |
| 设备/掉电边界 | **限本可见 ext4/虚拟设备。** 无物理断电、真实介质错误或用户最终部署设备的证明；原声明边界保持。 |

独立 verifier 对外部 START/ACK ledger、唯一事务 witness、依赖闭包、最终 state 和完整 payload 的确认，连同提前 ACK 负控，是这次值得吸收的 S 成果。正向 fault receipt 的真实顺序也支持早先源码分析：第二次真实 sync 已成功返回、第一次结果仍未分类时，正确候选没有发 ACK；错误负控则立即被拒绝。

这些收据不证明所有可能调度，也不把 SIGKILL 等同物理断电。上述剩余正确性覆盖在源码拟晋级时才需继续补齐；当性能筛查已经不满足本轮目标时，不必为了凑齐生产晋级流程继续扩张研究范围。

## 最终建议

等待 S 的正式冻结报告并将其与这里的测量源码身份对齐。若最终交付没有改变这批反例，**接收研究结果，保留 PR #63 的原持久化实现，结束这一候选的性能研究**。不要通过降低 epoch 错误屏障、改默认安全哈希、替换普通读取基线或增加新的 WAL 架构来解释掉既有回退。

当前没有发现需要紧急修复原固定候选的问题，也没有出现满足“最小、可重复、通用性能收益”的生产变更证据。
