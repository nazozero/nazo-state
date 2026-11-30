# Keep-callers v2 独立静态审查

审查者：`durability_audit`。实现及运行验证：`evidence_device`。

**结论：所审 v2 停止协议与统计路径没有未解决的阻断项。**本审查只读代码、讨论反例并复核修改；
未编译、运行测试或性能进程，未修改生产代码、冻结的 benchmark 代码或原始结果。
原 S1 最终正确性 10 门的执行结果仍由 `evidence/final-correctness-v1` 独立记录，未在此重跑。

## 审查身份

以下四个文件是本次完整静态审查的固定输入，SHA-256 与 v2 构建/验证摘要相同。

| 文件 | SHA-256 |
|---|---|
| `bench/main.rs` | `ffa2ecb2d73a72571abc0dc146056030e505886c06d31bb5cbe63581b04e858e` |
| `bench/run.py` | `c059698dc407cf5eeee0f4775b136139c7fa0b6aace8d9948210e43ffd6ba856` |
| `bench/tail_plan.py` | `3f7eef2175e1a1ac0daa5a099d928680349de2208f0e67121d416b430f08959a` |
| `bench/tail_smoke.py` | `ba6c22febad3e9bfe8f47711f6aeee004e1990336580d1b731025b766ff91dfb` |

Rust 最后的编译修正为 crate `recursion_limit = "256"`，用于扩展 JSON 宏；不改变运行时协议。
审查中也阅读了 `review_results.py` 的 keep-callers 分支及共同停止摘要修正
（当时文件 SHA-256 为 `9bedc2120f5efb3bceecde318a895ed1e07c54a3b7d0e607d7489bd20d59af6c`）。
执行者随后增加 pair 集合与每 pair 指标集合的完整性校验，形成验证摘要中的
`284443f109224fc1ed21515d653dd6679b5c40ee1b9fe10a772d0575159f58d0`；
本报告不把该后续完整性补丁列为已逐行审查的输入。

## 协议与口径核对

### 共同停止和进展

每个 worker 完成第 N 次成功操作后，先更新 API/request histogram、角色计数和 mutation ledger，
再仅一次登记阈值。提前达标的 worker 继续发起真实请求，没有等待其他 caller 的空转阶段。
最后一个达标者以 Release 写入 `common_stop_ns`；其他 worker 通过 Acquire 读取该时间标记后停止。
时间本身是停止标记，避免“先观察全部达标、先退出、最后才写共同停止时间”的竞态。

初始化在 `catch_unwind` 内。初始化失败的 worker 仍参加 `ready/go` 两个 barrier，随后发送失败
Counts，避免缺失参与者使其他线程永久等待。请求循环的 error、panic、cancel 发布 abort；
其他 worker 在下一轮观察它。异常退出 guard 提供补充保护。错误行返回非零，输出失败进度，
不会生成成功 oracle 或排名样本。

### 最低样本与全部实际工作

N 在 tail 计划中向上取为 4 的倍数。每个 worker 的首 N 次请求保证 mixed50 的 read/write
各 N/2，mixed_tx 的 read 为 N/2、write/transaction 各 N/4；跨 worker 的最低角色样本量
由此计算。计划字段明确为 `minimum_role_samples_per_process`。

超出 N 的每个成功请求仍完整计入两个 latency histogram、实际角色数、逐键 mutation ledger，
以及操作总数。CPU/op 使用这些实际操作总数作分母；CPU 窗也覆盖生成、验证、histogram、
ledger 和停止协调成本。live/full-payload 与 clean-reopen 验证使用实际 mutation ledger。
独立检查按各 worker 的 `actual_operations` 和角色周期偏移重算角色，不用总操作数简单整除。

### 时间与 RSS/PSS

每个 worker 保留 start、threshold、threshold ordinal、stop-observed、end 和实际角色计数。
检查要求 `start ≤ threshold ≤ common_stop ≤ stop_observed ≤ end`，ordinal 集合恰为
1 到线程数；不假设 ordinal 顺序必然等于采时顺序，因为采时与原子递增之间可能发生抢占。

共同停止后的剩余时间取 `last_worker_end_ns - common_stop_ns`。首个 worker 达标后的
额外工作区间仍维持所有 caller 发请求，不算成并发衰减。共同停止后允许已经在途的请求完成，
并将这些请求完整计入结果。

逐次 RSS/PSS 原值与采样起止时间全部保留，包含 join 后最后一次采样；`memory_before` 单列，
不混入 sampled peak。检查器重建采样最大值并核验采样时间位于记录的 CPU 窗内。
采样值仍只代表实际采样时刻，不能证明两个采样点之间没有更高峰值。

## 审查发现及修正

1. **Smoke 的 P99.9 假设。**原检查无条件要求 P99.9 为 null；keep-callers 的额外工作无固定上限，
   N=32 不能保证实际角色样本少于 100,000。已改为 null/nonnull 与实际
   `samples >= p999_min_samples` 对应，并保留 bucket 总数校验。
2. **Drain 摘要含义。**原摘要统一使用 first-worker-end 到 last-worker-end。已增加独立的
   `four_worker_common_stop_drain`，明确表示共同停止到最后完成；旧 `four_worker_drain`
   保留 v1 的退出跨度定义，避免混改历史口径。

## 另行执行的验证证据

以下由 **`evidence_device` 执行**，本审查者只读取其小型摘要，没有重跑：

- [tail-v2-validation.json](evidence/tail-v2-validation.json)：记录双源 strict Clippy 均 exit 0、
  生产 `src` 与 v1 构建逐文件同 SHA、旧 fixed-work ELF 保留，以及 v2 固定输入身份。
- [功能 smoke 摘要](evidence/tail-v2-functional-smoke/summary.json)：28 项检查全部通过，
  包括 **20 个成功案例、8 个预期失败案例**；成功案例合计记录 **144 次真实额外操作**。
  该摘要标记 `ranking_eligible=false`。

本次读取的验证摘要 SHA-256 为
`596fb090c47217053db5cfb604960ee2c243a099378e7497da0ca5329688d570`，
smoke 摘要 SHA-256 为
`05717b98be3aa262537104ef8fde2daea766e10bcec9cf718fb968b125180117`。
前者是正式长尾执行前的构建/功能验证快照，不是后续 24 个正式进程的当前进度或结果。

## 解释边界

本报告不产生性能排序或物理断电结论。v2 的总体 latency population 包含所有实际请求，
快 caller 因继续工作而贡献更多样本；这是按请求计数的总体分布，不是各 caller 等权分布。
不同 source 的实际工作量可能不同，不能将 v2 与 v1 的 fixed-work 样本混池。
正式 P99.9 是否具备每进程、每角色、每边界的足够样本，仍应按正式原始收据逐项判定。
