# Initial created body: https://github.com/nazozero/nazo-state/issues/27

## Origin and fixed recovery entry

Independent follow-up to #21. This is a foundational science task, currently specified but not executed. Fixed parent checkpoint: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.

- [Complete scientific assessment](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/REPORT.zh_CN.md)
- [Exact task and staged acceptance](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/NEXT_RESEARCH.md)
- [Mathematical connections](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/CONNECTIONS.md)
- [Portable verification runbook](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/VERIFY.md)
- [Research contract](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/CONTRACT.md)

Priority `R3`: originality potential 3/5, correctness checkability 5/5, possible performance benefit 3/5, implementability 4/5; initial research cost low to medium. These are research judgments, not probabilities or established performance gains.

## Scientific task

R3：稀疏图码的精确评价与新构造

**起点。** `complexity/GRAPHIC_DECODER.md`、Rust 评价器、40,735 case receipt，
两份不使用该图割代码的 adaptive 检查。

**第一步。** 用参数化生成器给出新的固定 G、目标、禁读集合和非负 cell costs。
评价器输出收缩分量、割、q、实际 raw support 与代价，可由简单 XOR verifier
检查。对小实例继续用完整 q 枚举和决策树 DP作区别性对照。

**第二步。** 研究有结构的图族而非只扩大黑箱矩阵搜索：允许读域的几何约束、
多个查询共用支持、动态可用集合的复用、允许一次额外 hint 后的 cost tradeoff。
每个对象必须满足全部所声明查询；一个目标成功不是完整编码成功。

**验收。** 给出一个扩大可行区、改善被证明的读写权衡或严格障碍的新族，并保留
参数、构造工作、查询支持存储与发现工作。目标 raw 不允许读是模型前提；对普通
直接数组读取不宣称胜利。固定独立 raw 输入的自适应最优性不用于排列承诺。

**隔离。** 不接管、不重复运行 #19 的活动 H=5 搜索；只引用 `1b5bcdf...`。
它的 H=5 UNSAT 仍未获得本审查认证。本任务先做新的固定码族和验证接口。

## Isolation, evidence and checkpoint discipline

- Create a new independent research branch from the fixed parent. Do not edit the original eight researchers' branches, Issues or workspaces.
- #19 remains independent and unfinished. Only its fixed `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120` may be read; do not inspect live recovery or rerun/take over its H=5 search.
- Rust **1.100.0**, **Edition 2024**. Preserve exact native identity and all claimed semantics. Mathematical discovery/construction/prototype/mature algorithm/complete engine are separate gates. A slower initial correct construction may be a successful scientific result.
- Final engine claims must preserve native borrowed values, FnOnce, exact TTL, declared-footprint isolation, panic staging and sync-before-publication durability; do not demand those later gates as admission criteria for the finite mathematical stage.
- Credit prior work; do not claim worldwide priority from this repository's new combination alone. Keep every accepted assumption, counterexample, failed search and model-specific limit.
- After every effective step commit and push the checkpoint, update this Issue body with its exact SHA and next executable action. Before expensive work save the frozen hypothesis, source, command, budget, partial evidence and recovery instructions. No automatic main merge.

## Current state and next action

**Specified, not started.** Read the fixed task above, create an isolated branch, reproduce only its smallest relevant positive and negative controls using VERIFY.md, then write one precise hypothesis and an independent acceptance checker before new expensive work.


