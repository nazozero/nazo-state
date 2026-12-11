# 会话 C：已有 TCP / tracking / array 复验完整归档

研究 run：[48774323348](https://github.com/nazozero/nazo-state/actions/runs/48774323348)。冻结研究提交 `d87c9117633b9a8caf272d63bcb3dc1c6cd21665`，tree `d7ed9865b7801ebc1c3b404ed243d0d47f9cf0e6`。本包只收取、核对和归档已经完成的实验，没有重跑产品负载。

## 结果与采用边界

三个 job 都完成为 `completed_diagnostic_aa`，不能记成性能验收通过。完整 21 格和各项限制见 [REVIEW.md](REVIEW.md)；逐对、逐窗口原始复算见 [evidence/independent-recheck.json](evidence/independent-recheck.json)。

- 独立 ZIP 读取器完成 **504 个性能窗口、252 对 AA/AB、2,011,192 项检查，0 不一致**。复算范围包括命令/批次、全部逐客户端及合并直方图、CPU 与墙钟边界、线程 stat、smaps、全部配对比值和中位数。检查数量包括逐 histogram bin 核对，不代表同样数量的独立产品语义测试。
- 504 个性能窗口均保存通过的终态检查；**96/96 个持久化窗口保存通过的重开检查**。没有性能客户端少于 1,000 批。计时外 36 个功能 smoke 另行保留，不能加入性能样本数。
- tracking isolated 的 peer RESP2/3 吞吐配对中位 **1.020072 / 1.022875×**，服务 CPU **0.980363 / 0.977761×**，两项均 6/6 对正向，AA 合格。两 reactor / SMT 没有复现 peer 的相同收益；ordinary none 控制吞吐 **0.969064×**、服务 CPU **1.015461×**，AA 合格但仍有个别对反向。**整体采用继续暂缓**，不把其中一格提升到所有调度布局。
- tracking Write 的 isolated **17/24**、two-reactor **19/24** 个窗口至少一个客户端未达原声明的 5 秒；它们达到 **56,667 批**的预估 WAL 批数 cap。实际 WAL 并未达到 512 MiB；这些短窗口中的最大记录分别为 103,025,840 / 117,055,472 B。原 quality=false 保留，不能改时长门或者算作有效提速。
- isolated Sync 的同 ELF AA 吞吐 **0.896494×**、P99 **1.282908×**，均越原阈值。AB 的 0.970489×吞吐与 1.184895×P99 只作诊断。
- array / SmallVec 单连接 n4/n8/n16 及 64 KiB 的吞吐接近 1。TCP4 n9 吞吐 **0.991097×**、CPU **1.008957×**、P99 **1.028333×**，5/6 对吞吐更低。TCP4 n8 同 ELF AA CPU **1.0512804779×**越 1.05 原阈值，不能四舍五入为通过。减少分配的机制事实不能替代全服务收益，**不建议整体采用 SmallVec**。
- 两 reactor / SMT 的 144 个 Memory/Sync 性能窗口都记录到两个 worker 的正 CPU tick 增量，server 在 [0,2]，client 在 [1,3]；实际为两个物理核共享 SMT sibling。Write 仍是单 reactor 控制。线程 CPU 活动不等于精确命令分配、连接平衡或跨 worker 合批证明。
- array 64 KiB 同 ELF PSS 双峰在本轮主要体现为文件页 PSS：匿名 PSS 仅约 1,432–1,440 KiB，AnonHugePages 均为 0。AB 两版各一个低档观察，配对 PSS 1.001123×。只描述实见分项，未证明原因，未删除首轮或本轮任何内存反面。

AA 仍是原吞吐与 CPU ±5%、批 P99 ±15% 门。没有做 AA 偏差扣除，没有跨轮、跨拓扑或跨 runner 合池。所有 AB 原值继续保留，包括 AA 不合格的格。P99 是闭环整批时延。

## 冻结产品身份与构建范围

| 角色 | 产品提交 |
|---|---|
| baseline | `3207c15d75d926846fde6d3e368d4de81a4dca3d` |
| tracking | `9e426c48db70d85ffaf9a74dccb7d412cedb6b8c` |
| array | `f8b1f20333d3e535996a6b93324d32ba67ac94cd` |

构建是这些冻结源码的完整功能集合，Rust 1.100.0、O3、LTO 关闭、CGU128。实际 Cargo features、源码和构建收据保留在原 ZIP；不把它们当默认 ThinLTO 或 A 最新合成树验收。

**原 artifact 没有冻结的产品 ELF / 完整依赖二进制字节。** 本包完整保留原 ZIP，不声称凭本包独立重编译了完全相同 ELF，也没有在本机重新核对不可得 ELF 字节。原 CI 构建收据与实际功能结果仍保留；独立统计检查的 0 错误不能扩成未执行的发布配置证明。

## 保留原 smoke 零 CPU checker 失败

旧审计 `tracking-isolated-audit-original.json` 的状态是 **`integrity_errors`**，837,939 项检查中有两项 `nonpositive/nonfinite metric`：

- `runs/baseline-smoke/runs.jsonl:6`：self TCP4，64 命令 / 4 批，server CPU 前后均为 8,438,294 ns。
- `runs/candidate-smoke/runs.jsonl:3`：peer TCP4，64 命令 / 4 批，server CPU 前后均为 7,977,441 ns。

两条原始记录都明确 `functional_only=true`、终态检查通过；相应 wall 仅 0.000242906 / 0.000204088 秒。旧 checker 对功能 smoke 也要求每个指标严格大于 0，从而留下上述失败。这里没有改写原 CPU 计数、原 checker 或原失败，没有把零 CPU 解释成服务不耗 CPU，也没有把这些记录算作性能收益。

旧审计原 JSON 与旧脚本逐字保存在 [prior-audit/](prior-audit/)，精确观察摘要见 [evidence/smoke-counter-boundary.json](evidence/smoke-counter-boundary.json)。新的独立 checker 只复算 504 个性能窗口，36 条 smoke 仍在原 ZIP，**没有把原 smoke integrity 状态悄悄改成通过**。

## 原 ZIP 的完整字节与恢复

三个原 ZIP 合计 **24,378,952 B**。为了单 Git blob 传输，将原始字节按 **4,194,304 B** 顺序切分成 **8 段**；未展开 ZIP 成员、未压缩重写、未删除失败成员。每个原 ZIP 的 size、SHA-256、Git blob SHA 和每个分块的顺序、偏移、size、SHA-256、Git blob SHA 都在 [artifact-manifest.json](artifact-manifest.json)。

| 原 ZIP | 字节数 | SHA-256 |
|---|---:|---|
| tracking-isolated | 8,976,352 | `3dafb7232df15fd6fc37d2daa14c5c70e7442ffb438003cee44c05a632c5ac49` |
| tracking-two-reactor-smt | 8,666,266 | `0d443cd0d7a3090dcce6ce964cff452b9d593951c2e1f5b0404ecef13a52e9bf` |
| array-isolated | 6,736,334 | `899b78b505797a533c26a3190accb8e94a1580080730176de315759d9fb6d9a2` |

只需 Python 3 标准库。以下命令从本目录运行，输出目录可以换成任意新目录：

```bash
python3 restore_archives.py --manifest artifact-manifest.json --output /tmp/c-repeat-archives
python3 independent_recheck.py --archives /tmp/c-repeat-archives --output /tmp/c-repeat-recheck.json
```

恢复器严格核对原始 roster、各段及拼接后的身份，完整校验后才发布输出；拒绝覆盖已有文件。输出原 ZIP，不展开成员。统计器直接读 ZIP，以独立解析和算术复算；遇记录不一致非零退出，不运行其中任何产品或脚本。

预期报告 SHA-256：

```text
2bf116afd2c3015a339735dc0c72b5fc0ec29b92202db1b1131c8794ba40f70e
```

这里已实际完成一次分块恢复和 portable checker 轻量复算：恢复后的三个 ZIP size/SHA-256/Git blob SHA 全同原件，报告与初始独立 checker 输出 **逐字节相同**，仍为 2,011,192 检查 / 0 错误。没有重复性能负载。恢复验证产生的临时 ZIP 副本已清理，不重复占用归档空间。

## Checker 版本保留

[independent_recheck.original.py](independent_recheck.original.py) 是初始独立检查器的逐字副本，含当时的本机路径，只作归档，不作为可移植入口。发布入口 [independent_recheck.py](independent_recheck.py) 仅将固定路径改为必填 `--archives` / `--output`，并让收集到 integrity error 时非零退出；解析、全部断言、统计和报告格式不变。原版与 portable 版 SHA、差异说明和实际逐字输出验证见 [portability-change.json](portability-change.json)。

整个包只增加研究与证据，不采用任何产品候选。后续仍从 C 独立 framing 分支和上述具体未决边界继续，不重跑已完成矩阵、不覆盖原结果。
