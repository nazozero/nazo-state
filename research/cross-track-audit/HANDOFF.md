# 综合研究恢复入口

父任务：[Issue #21](https://github.com/nazozero/nazo-state/issues/21)。
独立分支：`research/cross-track-audit-20261129`。

## 当前阶段

八路线固定证据审查、原始数值复算、新数学构造与独立反方复核已完成。
完整报告见 [REPORT.zh_CN.md](REPORT.zh_CN.md)；证明图见
[CONNECTIONS.md](CONNECTIONS.md)；精确恢复命令见 [VERIFY.md](VERIFY.md)。
本次没有证明通用引擎突破，#19 仍未完成且只读固定 `1b5bcdf...`。

最近已发布的完整证明／证据检查点是
[`522fbed8cec6ab703bab7207d5e85e222182eb42`](https://github.com/nazozero/nazo-state/commit/522fbed8cec6ab703bab7207d5e85e222182eb42)（C8）。
后续综合文稿正在作为 C9 保存；一个文件不嵌入它自身所在提交的 SHA，
最新精确分支头以 #21 正文为准。

## 独立后续任务

[NEXT_RESEARCH.md](NEXT_RESEARCH.md) 已给出五项主要任务的完整模型、输入、
验收、负控与成本账本。独立 Issues 正在创建，编号随后登记于本页：

1. R1：2／4 residual 的局部发现与原子阶段绑定。
2. R2：精确物理表示的可赢闭合族与真实可达轨道。
3. R3：图割评价器支持的新稀疏编码构造。
4. R4：保留 exact identity 的固定模板 marked-Graver 模型。
5. R5：在线依赖前沿的有限改派与可恢复证书。

这五项从新独立分支开始，不修改原研究者的分支、Issue 或工作现场，不接管
#19 的 H=5 活动研究。原有 #6/#7/#8/#11/#12/#13/#14 继续作为关联问题，
没有被关闭或覆盖。

## 下一位研究员的入口

先读 [CONTRACT.md](CONTRACT.md) 与 [ASSUMPTIONS.md](ASSUMPTIONS.md)，
再按 [VERIFY.md](VERIFY.md) 只恢复所选任务需要的正负控。每个有效新步骤提交
推送并更新自己的 Issue；高耗时操作前固定源码、目标模型、预算、失败输出
和恢复状态。早期正确的慢构造可通过其阶段验收；完整工程语义和最终性能
标准不能降低，也不能提前代替数学探索的准入标准。
