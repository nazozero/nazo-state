# 综合研究恢复入口

父任务：[Issue #21](https://github.com/nazozero/nazo-state/issues/21)。
独立分支：`research/cross-track-audit-20261129`。

审查交付：[Draft PR #30](https://github.com/nazozero/nazo-state/pull/30)，保持 draft、未合并。

## 当前阶段

八路线固定证据审查、原始数值复算、新数学构造与独立反方复核已完成。
完整报告见 [REPORT.zh_CN.md](REPORT.zh_CN.md)；证明图见
[CONNECTIONS.md](CONNECTIONS.md)；精确恢复命令见 [VERIFY.md](VERIFY.md)。
本次没有证明通用引擎突破，#19 仍未完成且只读固定 `1b5bcdf...`。

完整证明／证据检查点是
[`522fbed8cec6ab703bab7207d5e85e222182eb42`](https://github.com/nazozero/nazo-state/commit/522fbed8cec6ab703bab7207d5e85e222182eb42)（C8）；
完整综合评估与恢复文稿检查点是
[`e4743a0748e783bebbd7746edddb78c878ee7ef4`](https://github.com/nazozero/nazo-state/commit/e4743a0748e783bebbd7746edddb78c878ee7ef4)（C9）。
最终修正和五个后续 Issue 的固定检查点是
[`96c9c978516afa69615369c1ce6ced93b29bea36`](https://github.com/nazozero/nazo-state/commit/96c9c978516afa69615369c1ce6ced93b29bea36)（C10）。
本页的最终登记作为 C11 保存。一个文件不嵌入它自身所在提交的 SHA；最终精确
分支头以 #21 正文及 PR #30 head 为准。

## 独立后续任务

[NEXT_RESEARCH.md](NEXT_RESEARCH.md) 已给出五项主要任务的完整模型、输入、
验收、负控与成本账本。五个独立 Issues 已创建，状态均为 **已定义、尚未开始**：

| 顺序 | 独立 Issue | 精确保存的任务正文 |
|---:|---|---|
| 1 | [#25：2／4 residual 的局部发现与原子阶段绑定](https://github.com/nazozero/nazo-state/issues/25) | [R1.md](followups/R1.md) |
| 2 | [#26：精确表示的可赢闭合族与可达轨道](https://github.com/nazozero/nazo-state/issues/26) | [R2.md](followups/R2.md) |
| 3 | [#27：图割评价器与新稀疏编码构造](https://github.com/nazozero/nazo-state/issues/27) | [R3.md](followups/R3.md) |
| 4 | [#28：exact identity 与 marked-Graver recourse](https://github.com/nazozero/nazo-state/issues/28) | [R4.md](followups/R4.md) |
| 5 | [#29：在线前沿有限改派与可恢复证书](https://github.com/nazozero/nazo-state/issues/29) | [R5.md](followups/R5.md) |

GitHub 返回的编号、URL、创建时间和父检查点在 [issues.json](followups/issues.json)。

这五项从新独立分支开始，不修改原研究者的分支、Issue 或工作现场，不接管
#19 的 H=5 活动研究。原有 #6/#7/#8/#11/#12/#13/#14 继续作为关联问题，
没有被关闭或覆盖。

## 已完成与仍未完成

本轮固定证据审查及限定模型中的新推导阶段完成。后续五项科学任务仅创建并定义，
没有冒称已经执行。#19 H=5、unrestricted `(4,4,1)`、残差的并发发布、精确身份
Graver 归约、完整原生事务／持久化，以及全球原创性优先权均保持未决。

[artifact-checks.json](evidence/artifact-checks.json) 保存交付链接／JSON／Python
语法和 retained hash 检查；[review-pr.json](evidence/review-pr.json) 保存创建 PR
时的返回状态。CI 是否运行与本次独立有限验证是两种证据，本轮没有声称 PR CI
已经完成。所有新增内容都在本独立 research 目录，生产和 main 未改。

## 下一位研究员的入口

先读 [CONTRACT.md](CONTRACT.md) 与 [ASSUMPTIONS.md](ASSUMPTIONS.md)，
再按 [VERIFY.md](VERIFY.md) 只恢复所选任务需要的正负控。每个有效新步骤提交
推送并更新自己的 Issue；高耗时操作前固定源码、目标模型、预算、失败输出
和恢复状态。早期正确的慢构造可通过其阶段验收；完整工程语义和最终性能
标准不能降低，也不能提前代替数学探索的准入标准。
