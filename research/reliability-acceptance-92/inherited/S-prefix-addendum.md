# S signed completed-prefix addendum

Source: existing reliability-contract chat `6b0fdb28-0b6c-83e8-9a88-a9cc2c68e54f`, turn `14635f9e-4d3e-43e9-8ed7-635fcb526e81`, message `aa7d6cd3-dfe6-5273-b58f-caf3fdabb847`.

The adjacent S-CONTRACT/HANDOFF/model are the original downloaded versions. This later addendum supersedes their admitted-next_ticket default only. No runtime qualification is inferred from S's semantic signoff. Sandbox download links are retained as original provenance, not repository files.

**签收通过。** 对固定 Draft #92 `3c439011f05ada6fac7a11abcede1ac4f17c712d`，`written_prefix()` 捕获已完成 OS 写入的连续前缀，足以满足“在此前已完成的操作之后，确认指定事务前缀”的实例级最小合同。原报告第 3 节把 `next_ticket` 列为默认目标，多要求了对已入队、尚未写完事务的覆盖。这是一项更强的入口语义，本次验收应以 `completed` 为准。[冻结公开合同](https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/docs/RELIABILITY.md#L24-L45)

理由在于成功返回的先后关系。对于票号为 `i` 的 WAL 修改，整批写完且 `completed ≥ i` 后，该修改才能发布并成功返回。`written_prefix()` 在同一把提交锁下读取 `t = completed`，所以**捕获前已成功返回的每笔修改都满足 `i ≤ t`**。调用者保留这个绑定当前实例的 receipt，就指定了要确认的前缀。随后 `receipt.sync()` 独占 journal，真实同步成功即确认至少 `t`；中途成功的 checkpoint 会稳定安装承接该前缀的新文件。这个结论无需额外记录持久水位。[提交完成与捕获](https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/src/commit.rs#L40-L125) · [receipt 实现](https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/src/durable.rs#L37-L68) · [checkpoint 安装](https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/src/journal.rs#L158-L175)

**验收分界只有一笔在途写。** A（票 1）已成功返回，B（票 2）已入队但尚未写完，此时捕获 `t=1` 合格。等 B 成功返回后再捕获，若仍得到 `t=1`，才违反最小合同。原有限模型中“B 一入队，第二个屏障就必须捕获 2”的预期不适用于 #92。

已将补充裁决写入原合同，修正第 3 节和 V5，并更新 HANDOFF。本次仅签收这处语义边界，未修改候选或新增实验。:chatgpt-content-reference{index="0"}[RELIABILITY-CONTRACT.zh-CN.md](sandbox:/workspace/scratch/5d6934f46d06/deliverables/RELIABILITY-CONTRACT.zh-CN.md) · :chatgpt-content-reference{index="1"}[HANDOFF.md](sandbox:/workspace/scratch/5d6934f46d06/deliverables/HANDOFF.md)

::chatgpt-content-reference{index="2"}

