# U9: tail stability and minimum checkpoint exclusion

[中文报告](REPORT.zh_CN.md) · [给F的最小交接](HANDOFF_TO_F.md) · [恢复/复算](RESUME.md) · [预注册计划](PLAN.md)

84/84 formal observations, source-bound ledgers and compact joint trace evidence.
The two-file checkpoint candidate is **not recommended for adoption**: a proven
reduction in I/O-time reader exclusion did not satisfy the repeated CPU/tail gates.
Memory mixed20 pacing/FIFO evidence and checkpoint correctness are distinct.

- [All rows](results/summary.csv), [parent/candidate](results/checkpoint-pairs.csv), [CP/noCP](results/checkpoint-no-cp-pairs.csv).
- [Joint trace review](TRACE_JOINT_REVIEW.md), [durability review](DURABILITY_RESULTS.md), [source audit](SOURCE_AUDIT.md).
- [Checkpoint review](CHECKPOINT_RESULTS.md), [local empty profiles](PROFILE_RESULTS.md), [independent CI profiles](CI_PROFILE_REVIEW.md).
- [Fixed-source patch](checkpoint-io-release.patch), [build receipt](results/build/receipt.json), [environment](results/environment.json).
- [Real I/O controls](results/io-gate-attempt-01/), [negative controls](results/lock-negative-controls-01/).

Historical U8 missing rows and unexecuted exact-ELF profiles keep their original
identities. New experiments do not repair historical evidence retroactively.
No merge to main; see the linked report for unproven host/PMU/power-loss limits.
