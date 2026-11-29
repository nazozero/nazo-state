# C1 轻量审计结果

本目录只有已完成审计的平面观测、分段统计及收据，没有未压缩大直方图。

- `IO_RECOVERY_AUDIT.json`：独立 gap 审计原字节，282 次尝试完整清点；281 条成功结果、164 唯一 unavailable。`measurements_complete=false` 保留。
- `ATTEMPT_LEDGER.json`：上述审计生成的 `attempt-ledger.json` 原字节副本，列出原固定 282 项及协议段，缺失项不推算完成操作。
- `C1_OBSERVATIONS.csv`：上述审计生成的 `summary.csv` 原字节副本，281 条全部观测。
- `C1_PAIRS.csv`：上述审计生成的 `paired_summary.csv` 原字节副本，186 个原计划配对，185 可用，164/165 对明确缺失；165 的单独观测仍在。
- `C1_SUMMARY.csv`：按 segment/case/backend/pass 的 188 组统计。无跨段合并、无直方图拼接。
- `C1_RECEIPT.json`：生成器、输入、输出及 Markdown 的精确 SHA。
- `C1_SUMMARY_RECHECK.json`：同一审计 agent 用独立算术实现复算 40,608 数值格、1,692 元数据条件及 3,885 配对值检查。不是第二人审查，也未重新读取大型原始记录。

原审计输出目录 `/tmp/nazo-p8-io-audit-9a14c82de1a3` 是历史路径。这里的四个原字节映射分别保留审计收据中的 `attempt_ledger_sha256`、`summary_sha256`、`paired_summary_sha256` 和生成收据中的独立 gap 审计 SHA；没有为重定位改写原收据。

`ORIGINAL_NONEXCLUSIVE` 段的 164 条记录只能作为非独占观察，不能作因果或采纳依据。`IO_RECOVERY_LOCKED` 段有 117 条记录，但每个 case/backend 的 throughput 只有 repeat 2 一次。原始 lock 失误、ENOSPC 和 164 的状态缺口均不可由后续成功抹去。

读取 [完整 C1 表](../../MEASUREMENTS_C1.md) 时应保留这些边界。F7 退休复用 C1 的数据也不能转给另一个源码/ELF 的 C2，F8 接收端移植更只有独立正确性 gate，没有本目录的性能身份。
