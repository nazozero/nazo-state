# 第七轮报告数字与计费边界交叉检查

范围补充：本检查的性能表格及 558 项证据已固定在 `57f07a0`。随后正文更新了 Q R2 的完成状态，并增加 [测量后 P Drop 整合](../POST_MEASUREMENT.md) 的独立来源与语义验证；性能表格没有转移到新源码。最新 P/Q 状态以 [PQ_REFRESH](PQ_REFRESH.md) 第六、七节为准。

日期：2026-11-29，Asia/Shanghai。范围为 `REPORT.zh_CN.md` 第四、五节对 450 个完整路径进程及 108 个部署诊断进程的表格与关键描述，另核对 P R2 的最终交付身份。没有运行 workload、编译、重试性能或修改测量源。

审查者曾编写本轮 harness 与 deployment wrapper。本次从归档 CSV/JSON 独立编写临时读取/比较代码，没有导入 runner 的 summarizer；这是**报告与证据的作者交叉检查，不是独立作者或外部性能复现**。独立数值及合同审查另见 [NUMERIC_REVIEW.md](NUMERIC_REVIEW.md) 和 [DEPLOYMENT_REVIEW.md](DEPLOYMENT_REVIEW.md)。

## 固定输入

| 文件 | SHA-256 |
|---|---|
| `results/complete-paths/summary.csv` | `b739a233651d4630a3aaf1bd47e5ee85ebf3d97b99bcf1a868e387beb067249e` |
| `results/complete-paths/runs.jsonl.gz` | `fbb647fd7353c346e7a617f66ecb091a37b3fafda4227cc262523bbdf63471d3` |
| `results/deployment/summary.csv` | `c05d34aa207bc2f6081cea33cdc25d1f333cbe93afb82dd661e91fdd06bb329d` |
| `results/deployment/runs.jsonl.gz` | `6b6ee4bbe04e6fb6fdd392530e1ea3123d578e8da743c92855b134c6589a97b8` |

以上 runs 摘要针对 gzip 文件；各目录 receipt 另保留原始未压缩 JSONL 的 SHA-256，不应混用。两份 summary 分别含 1,479 与 288 个 metric rows。

## 数字检查结果

逐项比较了报告第四、五节 **291 个格式化表格单元**，涵盖 native 平均耗时与三个尾分位数、1/4 worker 公共字节吞吐、四 worker 的 CPU/RSS/PSS/全部尾分位数、六种 engine/value 生命周期行、以及 36 行部署诊断的完整指标。数字与归档一致。

唯一初始格式规则差别是四 worker Baseline miss 的 PSS：52,864 KiB / 1,024 = 51.625 MiB。初稿显示 51.63 是通常的 half-up；临时比较代码的 Python 格式化显示 51.62 是 ties-to-even。正文已统一为 51.62；原差别是恰好半位的舍入规则差别，不是数据不一致，不影响任何结论。

生命周期总时间从每一条原始 run 先加四个阶段，再取三轮中位数，未将四个阶段的独立中位数相加。Scalar/Owned64 每轮实际 created = dropped = 131,072，Inline4096 每轮为 8,192；Inline4096 四阶段 wall 范围 Baseline 43.676017–105.780518 ms、candidate 37.876361–104.744360 ms，与正文相符。

关键算术与异常也逐项复核：

- 450 条的分类为 252 native、180 bytes、18 life；207 个 latency 进程合计 34,200,000 个 pooled 样本，最少一组有 100,000 个样本。
- native 256-shard 普通读平均耗时增加 11.4169819%，正文 11.42% 正确。无到期 sweep 与完整稀疏周期的倍率分别为 22.7409925、3.7882034，正文 22.74 与 3.79 正确。
- candidate native miss 的三个 wall ns/op 为 193.708013、22.978779、22.513883；不利一轮 CPU 同样为 193.815429 ns/op，不能只解释为未占 CPU 的等待。
- candidate tx2 的 wall 范围 140.142341–282.575692 ns/op；单 worker TTL read 的不利 P99.9 为 339,154 ns，均未从报告删除。
- 108 条分类为 72 memory、24 ack_sync、12 pipeline32。24 个 durable 运行的实际样本范围为 **598–4,063**；正文已用这个精确范围替代“约千至数千”。所有 durable P99.9 都不进入标准汇总。
- pipeline32 每轮实际 batch 样本范围 31,035–43,232；单 worker 服务端普通操作样本为 35,356–58,751，均未达到 100,000 门槛。四 worker Valkey mixed50 三轮分别为 95,583、105,641、139,431，整组 P99.9 留空正确。

## 计费与解释边界

1. Native 的 churn 单位是删除加重插这一对操作，tx2 是一次完整双键事务；sweep 是全分片 sweep，稀疏过期包括设置、sweep 和重插。密集过期分母是 64 个完整批次，每批 4,096 keys，不能把 batch 与单键成本混称。
2. 四 worker 字节吞吐分母是 4,000,000 个合计操作，尾延迟来自另一组 4 × 100,000 样本进程。报告按 run/metric 取中位数，不构造一个同时达到全部中位指标的“代表运行”。
3. `memory_populated` 在键/payload 建立和 store 预填充后、trace 与 worker 创建前读取。正文先前的“线程状态”描述已修正。吞吐结束端点才包含四份约 30.52 MiB 的 trace 及线程/allocator 保留状态；两者均不是净引擎分配。
4. 原生生命周期计时含值构造、插入/增长、owned remove 与真实 Drop 以及空 Store Drop；不含 Store 初始构造或完整 payload 校验。相同 CREATED/DROPPED 原子计数的成本也在其相应阶段内。没有给 Kevy 伪造任意 non-Clone native 所有权或同步 Store Drop 的等价合同。
5. 部署诊断使用每操作 HDRHistogram(3)，pipeline 尾延迟为整批 32 请求的完成时间。其 CPU 端点含 worker join/直方图合并等收尾，wall 截止最后一个 worker 完成；CPU/RSS/PSS 只覆盖 client 与直接 server PID 的全部线程，不能称递归进程树或纯引擎 CPU。
6. 108 进程的 payload 长度/首末字节只消费进未与预期比对的 checksum，错误但非空 payload 可能通过。配置同步确认不是 CONFIG GET 回读、逐次同步 syscall 跟踪、介质断电或跨引擎持久事务等价证明。正文保留这些边界，因此它没有被冒充成 450 的 exact-state 强对照。
7. 42/450 个 VmHWM 下降端点仍是未解释读数；本检查不把它们改写成单调峰值，不据此推断引擎泄漏或回收保证。共享 guest、不可用 PMU、有限闭环样本仍限制因果及服务 SLO 结论。

## P 最新完成身份与后续补丁

已完整读取 P 的 `8250e7456092ccb880f4ef38478255d44b47d9f5` 的 RESUME、完整报告、F_HANDOFF、adoption/REVIEW、实际 patch 和 VALIDATION。R2 的 390 进程 / 258M 操作已完成；其计时 source 仍为 `5caadf003f938fecbd262fdb0e618f2c823fde15`，最终 R-return Drop patch 没有被回填到旧计时 ELF。Q branch 在本次刷新时仍为 `1d5ba7a773ef1c4c690d31e2d2380175165bccb1`。

本报告已更新为只采用范围很窄的 rejected-candidate 锁外同步 Drop 候选，不采用 guard-array 的默认替换。P 新的普通 fixed-mix 90:10 正例、热点混合/CPU/尾延迟反例、最终 patch 的 durable health-check 窗口边界均保存在 [PQ_REFRESH.md 第六节](PQ_REFRESH.md)。这些外部研究数字未被加入 F 的 450/108 样本。

若随后将最终 P patch 集成到 F，应使用单独 post-measurement commit 与实际合同验证身份；本轮 450/108 的性能结果只属于原固定源码，不能转移给新 HEAD。普通 read 的新增静态代码生成调查由其独立文件及审查者负责，本检查没有重新运行反汇编归一化。

**结论：未发现需要推翻“不晋级默认”决定或阻断当前 558 进程证据发布的数字问题。** 少量单位/端点文字澄清不改变不利观察，不能被用作已达成最终跨引擎目标的理由。
