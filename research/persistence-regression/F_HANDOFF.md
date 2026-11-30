# F 交接：完整验收后的最小 WAL 研究候选，不晋级默认

测量源：`835a35653b9030727714eb058f1da8a579257e26`。
继承源：`fea801e0e62a8936300f9520768d37836c7986ab`。
接收基点：F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`。

## F 当前应采取的动作

**保持 F 既有生产实现；本轮没有可无条件吸收的性能改动。**
新 prefix-frame 已完整实现、正确性验证和全负载测量，但通用采用门未通过。
不要因为 write/realloc 次数减少就合入，不要从消融中选 writev-only 或 lazy-only
充当尚未完成五负载验收的替代赢家。main 和 F 分支未被本轮修改。

交接给 F 的有效成果是：最小可复现 patch、准确的成本变化、完整正负数据、
通过的语义/故障/接收测试，以及“目前不采用”的明确边界。

## 最小实现与接收方式

只有 `src/journal.rs`、`src/commit.rs`、`src/durable.rs` 三个文件：在原 Postcard
buffer 预留20字节，编码一次，随后算原 CRC 并回填头；完整 frame 在入队前
准备。单帧 write、多帧每帧一个 iovec，仍四帧分块，整组仍一次成功 sync 后
才完成并发布。格式、checkpoint、同步义务及恢复规则保留。

| 接收端 | 可重建 patch | SHA256 |
|---|---|---|
| 原 baseline 或当前 F8 | [from-baseline.patch](adoption/from-baseline.patch) | `a848bcda3f2b6e28d328ed21c646e0b0f9ac45aaa6a27912b88e2755c2c58543` |
| 已含完整 prior 候选 | [from-prior.patch](adoption/from-prior.patch) | `e7b12de12b342007917a8f4d8c2d3747c12831cdcac38d397c793dbfc8016b24` |

这两份 patch 是**已拒绝默认采用的研究源码**，并非推荐执行清单。F8 尚未吸收
prior，不能直接套 prior 增量。只按 hunks 对接，不覆盖 F 整份 durable/store。

## 已完成 gate

- 正式数据完整：90 主矩阵 + 40 固定拓扑 + 10 独立诊断 + 12 lifecycle，
  **152/152**，17,040 校验无错误；六个 VmHWM 警告保留。
- 冻结源普通测试 45 + doc 2，fmt/strict Clippy/no-default/debug/release 通过。
- 实际 write/writev/sync/rename/directory-sync 故障 **23/23**，本地与 CI 通过。
- F8 精确隔离快照实际应用 baseline patch：**59 ordinary + 2 doctests**通过。
  F 原 store/lib/测试与构建输入原字节保留，F/P 拒绝值锁外 Drop 保留。
- P8 正常 guard 释放 patch 两种应用顺序逐字节相同，只证明源码兼容。

[F 源审查](audit/F_RECEIVER_SOURCE.md)、
[F 接收收据](adoption/f-receiver-source.json)、
[实际测试输出](adoption/f-receiver-tests.txt)、
[完整 CI](https://github.com/nazozero/nazo-state/actions/runs/46328869692)。
F 测试完成于源审查之后；源审查的“未运行测试”只指该审查自身，不否定这里的
后续实际测试。

## 必须带走的反证

以下为 candidate/prior 同轮直接比值中位；不是 F8 的性能结果。
CPU 是 `CLOCK_PROCESS_CPUTIME_ID` 的高精度本进程所有线程口径。

| 条件 | 吞吐 | CPU/调用 | P99 | P99.9 | 关键反向 |
|---|---:|---:|---:|---:|---|
| 默认单线程64B | 0.983427 | 0.969557 | 1.009540 | 1.129102 | 吞吐3/3下降 |
| 默认四线程64B | 1.012138 | 1.014576 | 0.989875 | 0.992729 | CPU3/3增加 |
| 默认四线程4KiB | 1.146221 | 1.004097 | 0.866048 | 0.806896 | 吞吐仍有1/3反向，CPU2/3反向 |
| 默认tx2 | 0.995778 | 1.015122 | 1.013393 | 1.001778 | CPU3/3增加 |
| 默认mixed50 | 0.999093 | 1.021770 | 1.004647 | 1.023353 | P99.9三轮更差 |
| 固定拓扑四线程4KiB | 0.988679 | 1.006660 | 1.020511 | 0.958482 | 吞吐/CPU/P95/P99各3/4更差 |

64 B 少一次 realloc，却使 allocator 请求 408→460 B/调用；4 KiB 少两次，
20,568→14,412 B。不能把这写成全尺寸内存收益。

## 根因和公平性边界

单线程最慢1%中 sync span占96.50%–97.41%，零follower等待；4KiB慢cohort
condvar占68.68%–74.14%，包含必要持久化等待。旧运行缺少阶段/拓扑，原回退
唯一根因仍未被还原。main是Intel/AWS，固定拓扑是AMD/Azure，不能将跨面板
变化归因于固定哈希。

正式 host 均为 ext4，含 `journal_async_commit,nobarrier,commit=30,data=writeback`。
同步API/故障状态机/声明范围恢复验证通过，不声称真实掉电等价。跨产品严格限
成功同步确认与所选原子操作；Kevy错误可见性、跨shard部分恢复及不同完整性
合同继续单列，不削弱Nazo保证换成绩。

**没有 F8 全负载性能矩阵，也没有完整跨产品故障/compaction/物理掉电等价实验。**
因此接收正确性不能替代接收性能；固定S源码成绩也不能平移到F新组合。

[完整报告](REPORT.zh_CN.md) · [全部比率/范围](evidence/analysis/summary.md) ·
[机制](MECHANISM.zh_CN.md) · [独立数值审核](audit/FINAL_NUMERICAL_REVIEW.md) ·
[恢复入口](RESUME.md)
