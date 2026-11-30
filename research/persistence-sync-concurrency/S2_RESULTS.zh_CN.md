# S2 结果：拒绝，停止批次调参

**S2 未通过预注册门。** 4 callers / 4 KiB 的吞吐三轮均低于固定基线，CPU/op
三轮均高于基线；同步批次摊销也未达门槛。本轮不调整阈值、不重试、不启动 S2
大矩阵，不建议吸收 S2 生产修改。

计划为 [S2_PLAN.zh_CN.md](S2_PLAN.zh_CN.md)，机器判定为
[s2-decision-v1.json](evidence/s2-decision-v1.json)。每个比值先在相同 repetition
内计算，再求中位数；以下均为 S2 / 固定 baseline，吞吐和 CPU 来自无逐请求时钟的
throughput pass。

| 指标 | r0 | r1 | r2 | 中位数 | 登记门 | 判定 |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| 4 callers / 4 KiB 吞吐 | 0.931738 | 0.731244 | 0.895178 | **0.895178** | 三轮均 > 1，且中位数 ≥ 1.10 | 未过 |
| 4 callers / 4 KiB CPU/op | 1.240036 | 1.616073 | 1.832076 | **1.616073** | 中位数 ≤ 1.05 | 未过 |
| 1 caller / 64 B 吞吐 | 0.980779 | 0.995533 | 0.789275 | 0.980779 | 中位数 ≥ 0.95 | 通过 |
| 1 caller / 64 B CPU/op | 0.958127 | 0.962448 | 1.003957 | 0.962448 | 中位数 ≤ 1.05 | 通过 |

4 caller 三轮诊断的 S2 sync/op 为 0.569307、0.550611、0.559283，中位数
**0.559283**，未达到 ≤ 0.50 的登记门。平均在途 sync 为 1.561737、1.515408、
1.533783，中位数 **1.533783**，确有同步调用区间重叠。同期 baseline 的 sync/op
中位数为 0.409400，平均在途 sync 中位数为 0.926588。少一次可并行的 sync 并不
自动保住基线的 batch 摊销；计划事先列出的“一请求首批 + 两请求次批”反例没有被
准入条件排除。

同步调用墙时之和除以测量窗口只是平均重叠调用数。baseline 每次 sync 平均墙时的
三轮中位数约 0.941 ms，S2 约 1.301 ms；因此不能用在途数增加直接宣称设备完成了
更多有效操作。诊断吞吐与正式吞吐分开，不互换或混合。

## 延迟与内存

这些是独立 latency pass 的同轮配对中位比，未用于更换原登记门：

| workload | P95 | P99 | P99.9 |
| --- | ---: | ---: | --- |
| 1 caller / 64 B | 1.023133 | 0.983607 | 样本不足，null |
| 4 callers / 4 KiB | 1.274929 | 1.111654 | 样本不足，null |

throughput pass 的 sampled peak RSS/PSS 配对中位比分别为：1 caller / 64 B
1.018332 / 1.021828；4 callers / 4 KiB 1.008761 / 1.009049。这里继承原 PR #63
acceptance harness 的窗口与采样合同，不能与新 fixed-work harness 的内存窗口
混为一套。完整三轮数据见原始 rows、pairs 和各进程 stdout。

本轮 S2 / Kevy 的 4 caller 吞吐中位比为 0.880105，但这不能与旧 #64 的 0.652
跨轮拼接为 S2 改进：同轮固定 baseline 对 S2 的比较已经三轮全负。环境变化和
独立 RandomState 仍是局限，不能靠换分母绕过登记门。

## 完整性、源码范围和进程状态

- 新增三个准入活性测试全部通过：单 pending 在 active 归零后推进；两个 pending
  合并为第二个同步；不能准入第三个 active batch。
- 36/36 screen 与 8/8 diagnostic 进程均 exit 0，live 与 clean reopen oracle
  全部通过。评估器复核 stdout 哈希及 ops/CPU 字段，并从 raw sync events 的
  CPU 窗口端点重新计算 sync/op 和平均在途数。
- S2 相对 S1 的生产差分恰好是登记的准入条件及 `release_writer::notify_one`；
  finish/poison 仍 notify_all。`src/store.rs` 与固定基线逐字节相同。根 S1 的三个
  生产文件哈希未变。
- 测试 8.264 s，release 构建 40.089 s，screen 父阶段 799.879 s，diagnostic
  父阶段 38.063 s。screen 父阶段包含初始化、reopen 和共享锁等待；没有为了时间
  预算截短任何已登记过程。
- 测试、构建、screen、diagnostic 及评估会话均已结束，全部父阶段正常退出；S2
  不再持有计时锁，也没有 S2 后台任务在运行。这里不描述其他代理的独立任务。

S2 ELF SHA-256：
`9066d520e43df140d83e9f3fb3023a3894b9388949046c3ffc9a944597e5babf`。
登记计划 SHA-256：
`b6ed43b2c2ca37d7d594f09a6e65f8ce8af300bd82dc3814f71f2b62a0b83d90`。

完整构建收据、源码快照、S2 相对 S1 / 固定 baseline 的 patch 与父进程输出均在
[build-epoch-two-v1](evidence/build-epoch-two-v1)。原始筛选与诊断分别位于
[screen-epoch-two-v1](evidence/screen-epoch-two-v1) 和
[sync-epoch-two-v1](evidence/sync-epoch-two-v1)。这些记录保留负结果，没有覆盖 S1。

此次有限测试与成功 reopen 不代替 S2 的完整故障恢复验收；因为筛选已拒绝 S2，
按计划没有为它扩大验证矩阵。F 可吸收假设、最小差分和反证，不能把它当作已通过
完整性能验收的生产优化。
