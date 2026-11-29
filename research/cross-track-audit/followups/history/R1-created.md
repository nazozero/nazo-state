# Initial created body: https://github.com/nazozero/nazo-state/issues/25

## Origin and fixed recovery entry

Independent follow-up to #21. This is a foundational science task, currently specified but not executed. Fixed parent checkpoint: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.

- [Complete scientific assessment](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/REPORT.zh_CN.md)
- [Exact task and staged acceptance](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/NEXT_RESEARCH.md)
- [Mathematical connections](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/CONNECTIONS.md)
- [Portable verification runbook](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/VERIFY.md)
- [Research contract](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/CONTRACT.md)

Priority `R1`: originality potential 4/5, correctness checkability 4/5, possible performance benefit 4/5, implementability 3/5; initial research cost medium. These are research judgments, not probabilities or established performance gains.

## Scientific task

R1：有界残差的可发现发布协议

**起点。** `encoding/tree_locator.rs`、`encoding/ordered_tree_locator.rs`、
`lifecycle/PATH_BOUNDARY_CERTIFICATES.md` 和 `lifecycle/CROSS_PROOF_REVIEW.md`。
树上边存储给出 ≤3 probe／O(log n) 修改；部分写入可用 2 或 4 个残差位置描述。

**第一步。** 固定树、固定 label 集、有限原子 word、无 wrap 的 generation，先定义
一名写者与读者。并列写出 two-ended 与 ordered 的完整可见状态机：边数组、
活动描述符、pending 单步、phase、局部指针和回收状态全部计入。读者访问一个顶点
时必须解释它在哪里发现相关修复；不得授予免费全局 descriptor scan。

**M/C 验收。** 给出每一次分离原子写入之后仍可解释的 invariant，或最小失败历史。
保留三顶点 ghost、n=5 四残差例、metadata-first 与 edge-first 负控；正控至少覆盖
两个不同标签读、重叠修复、读者暂停、ABA。证明读到的证书与边处于同一个可解释
阶段。可先接受多字状态或较多读取，只要它是首次正确且成本完整的构造。

**P 验收。** 标量 safe Rust 实现与独立历史检查器；记录每次读取的 raw/hint/
descriptor、RMW、重试、存储字、临时路径容量和最大未回收描述符。之后再尝试
降低成本。不得把 O(1) 代数证书称为 O(1) 总空间，或把 O(log n) 当前路径缓冲
称为必需下界。

**后续门槛。** 多写者局部冲突、原生 V 的稳定位置及借用、事务原子性、WAL
完成与发布边界。可以暂时慢；必须知道是哪项新能力已被证明。

## Isolation, evidence and checkpoint discipline

- Create a new independent research branch from the fixed parent. Do not edit the original eight researchers' branches, Issues or workspaces.
- #19 remains independent and unfinished. Only its fixed `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120` may be read; do not inspect live recovery or rerun/take over its H=5 search.
- Rust **1.100.0**, **Edition 2024**. Preserve exact native identity and all claimed semantics. Mathematical discovery/construction/prototype/mature algorithm/complete engine are separate gates. A slower initial correct construction may be a successful scientific result.
- Final engine claims must preserve native borrowed values, FnOnce, exact TTL, declared-footprint isolation, panic staging and sync-before-publication durability; do not demand those later gates as admission criteria for the finite mathematical stage.
- Credit prior work; do not claim worldwide priority from this repository's new combination alone. Keep every accepted assumption, counterexample, failed search and model-specific limit.
- After every effective step commit and push the checkpoint, update this Issue body with its exact SHA and next executable action. Before expensive work save the frozen hypothesis, source, command, budget, partial evidence and recovery instructions. No automatic main merge.

## Current state and next action

**Specified, not started.** Read the fixed task above, create an isolated branch, reproduce only its smallest relevant positive and negative controls using VERIFY.md, then write one precise hypothesis and an independent acceptance checker before new expensive work.


