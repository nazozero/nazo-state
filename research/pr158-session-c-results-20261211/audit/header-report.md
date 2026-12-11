# Header 首轮独立审计（run 48767846324）

## 判定

原始证据和重算一致；本轮不能支持自动集成 header 为整体性能优化。12 格中只有 `get-p1-resp2` 的 A/A 未通过；其余 11 格达到预先规定的可审阅门。通过门不代表收益成立。GET/hash50 的 P16 有小幅改善信号，SET/mixed P16 存在回退信号，全部配对的方向并不一致。

范围是同一台 2 物理核 / 4 logical CPU 的 AMD EPYC 7763 VM：server CPU `[0]`、client CPU `[2]`，TCP4 的四个驱动进程共享一个 client CPU。冻结 runner 在启动服务前设置单 CPU affinity；冻结 admission::serve 由 available_parallelism 取 worker 数，count==1 直接进入 reactor::serve。因此从源码与实记 affinity 推得本轮是单 reactor；没有逐样本 TID 清单，不能冒称逐线程实测。不能推广为 4 server core + 4 client core 性能，也不能把两个协议/流水线的窄面板解释成完整协议因果比较。

## 数据与来源

- 发布研究提交：`a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19`。
- Header job 原始 ZIP SHA-256：`e76f153ef7727164630f926b3dbd4eb41f3c081d524e2aa3992ebf653c96787f`，5,634,532 bytes；225,380,569 bytes 完整成员按原 ZIP 保留。选择性展开 16,831,390 bytes，未展开的 stdout/stderr 按 ZIP 成员只读。
- Baseline：`3207c15d75d926846fde6d3e368d4de81a4dca3d` / tree `c91a238e945668baa3a291efc6ee47609bcacc4b`。
- Header：`f6b5e43d8d6f1500807c8bca7a4635d2a0c64f61` / tree `a0c2ff7d4ff168be55ae4562fb11d365b8742ac8`。
- 两版各 513 个 production 文件与本地 Git 对象逐 blob SHA-256 一致；完整 tracked source 前后不变。各 138 项冻结依赖的名称集合与 Cargo build.jsonl 对应，copy hash 收据一致；两版 137 项依赖 hash 相同，仅 service rlib 变化。三项第一方 artifact 都 `fresh=false`。编译合同相同：rustc/Cargo 1.100.0、O3、LTO off、debug0、所有 CGU128、jobs2；core 8 / server 5 个完整 feature 相同。
- 两版 core rlib 的记录 SHA-256 完全相同：`4bead70689cdc5d6abc4c63bb801b6f5417c08688b1043676a5d4347bb341261`。baseline server `2495fe94afa478b123bf1ea87abec66216d6cfe1b5fb255f009efc9a687792bf`，candidate server `b41ec4335722795c960fb4c3ee6eeac021646e4c4132b41d7d6618de93564d97`。
- Wire ELF 所有角色相同：`66c2a1a357621f17d1db3a73ac1a7e6d2ccc3611982e29742a098275826a52bb`。其 driver 源为冻结 e2 版，三项定向 Rust 测试各恰好 1 passed。父/候选各 TCP101、tracking45 全过。
- ELF/deps 本体按工作流不上传，以上是源码及运行收据链的独立核验，不是本地重新 hash 缺失 ELF 或独立复现编译。

## 全部 12 格

以下均为 6 对 candidate/baseline 比值的中位数减 1；CPU/P99/PSS 正数表示成本增加，吞吐正数表示增加。`吞吐方向`是正收益配对数/6。时间和样本全部合格，但 A/A 无效格仍仅诊断。

| Case | AA | 吞吐Δ | Server CPU/命令Δ | Client CPU/命令Δ | 总 CPU/命令Δ | 批次 P99Δ | 总 PSSΔ | 吞吐方向 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| get-p1-resp2 | **无效** | +0.24% | -0.17% | -0.48% | -0.03% | -2.12% | +0.05% | 3/6 |
| get-p16-resp3 | 通过 | +1.35% | -1.11% | -0.87% | -0.96% | -2.18% | +0.63% | 5/6 |
| set-p1-resp3 | 通过 | +0.74% | -0.51% | -0.39% | -0.57% | +0.52% | -0.23% | 4/6 |
| set-p16-resp2 | 通过 | -0.92% | +0.89% | -0.02% | +0.60% | +0.59% | +1.09% | 1/6 |
| nx_fail-p1-resp2 | 通过 | -0.17% | +0.09% | -0.38% | +0.04% | +0.48% | +0.36% | 2/6 |
| nx_fail-p16-resp3 | 通过 | -0.55% | +0.40% | +0.31% | +0.42% | +0.10% | +0.88% | 2/6 |
| mixed50-p1-resp3 | 通过 | -0.21% | +0.28% | -0.39% | -0.05% | -0.08% | -0.11% | 2/6 |
| mixed50-p16-resp2 | 通过 | -1.09% | +1.29% | -0.31% | +0.84% | +0.92% | +0.02% | 2/6 |
| hash50-p1-resp2 | 通过 | -1.22% | +0.70% | +0.56% | +0.68% | +4.38% | -0.83% | 3/6 |
| hash50-p16-resp3 | 通过 | +1.98% | -1.01% | -1.55% | -1.13% | -1.29% | +0.74% | 4/6 |
| tcp4-get-p16-resp2 | 通过 | +1.57% | -1.47% | -0.18% | -1.01% | -2.54% | +0.27% | 4/6 |
| tcp4-mixed50-p16-resp3 | 通过 | +0.49% | -0.48% | +0.07% | -0.47% | -0.94% | -0.02% | 3/6 |

## A/A 反例和可归因程度

`get-p1-resp2` 同 ELF A/A 的吞吐比值为 `[0.87959, 1.06397, 0.78910, 0.98518]`，中位数 0.93239；client CPU 中位数 1.05540。它违反两个 ±5% 门。其 AB 有单对吞吐 1.45534，必须原样保留，不能拿来宣称 45.5% 提升、删掉后重判或用 AA 扣除漂移。其余 AA 都过预定中位数门，但也应看完整四对波动；例如 nx_fail/hash50 P1 的 AA 四对吞吐均偏同一方向，并不等于候选效果。

较有利的局部信号：GET P16 RESP3 吞吐 5/6 对增加、server CPU 5/6 对减少、client CPU 6/6 对减少；hash50 P16 RESP3 吞吐 4/6、server CPU 4/6、client CPU 6/6 有利；TCP4 GET P16 吞吐仅 4/6 有利。这些信号未显示客户端 CPU 成本转移，但只有单 job、六对、1 秒以上的窄面板，不能据此宣称整体帕累托改进。

反向控制必须一起报告：SET P16 RESP2 吞吐 5/6 对下降，server CPU 中位数 +0.89%；mixed50 P16 RESP2 的 server CPU 5/6 对增加，中位数 +1.29%、总 CPU +0.84%。NX-fail P16 也有轻微负向中位数。效应约 1%，与同机运行散布量级接近；这里记录反向证据，不将其包装成确定的语义或架构退化。

所有 96 条 AA 与 144 条 AB 按预声明顺序完整。共有 360 个性能客户端样本，最短 1.000000126 秒、最少 6,850 批次，未把 smoke 当性能。逐客户端 commands=batches×pipeline、直方图 count、最近秩 P50/P99、client before/after CPU 差、总 CPU 恒等式、RSS/PSS 求和均匹配。所有行是同一 boot_id，CPU affinity 与 quota 记录未变。

## 计量局限

P16 P99 是整批往返上界，不是单命令 P99；这是闭环负载，没有开放到达或 coordinated-omission 修正。TCP1 使用 Rust loop seconds，TCP4 使用协调者墙钟区间。

`cpu_ns` 已是 server ns/command。原始 server before/after counter 和 TCP4 wall 端点没有保存；审计可独立重算客户端 CPU，但不能从缺失端点重算服务 CPU。额外客户端采样在 server/wall 区间外，包含循环、屏障和短暂串行采样偏差。“总 CPU”只含服务与被测 Rust clients，不含 Python 协调者/spectator 或全主机。总 RSS 可能重复计算共享页，PSS 是 after 采样而非峰值。

本轮 header 全部 Memory，未在本面板证明 Write/Sync。其正确性套件和已冻结完整功能构建仍按原合同通过。后续不应为了消除一个 AA 漂移而直接重复整轮；优先由 A 依据本轮完整正反证据决定是否有必要做针对性的确认实验。
