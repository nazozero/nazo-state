# #67 A2 最终交付恢复检查点

日期：2026-12-01（Asia/Shanghai）。本次只恢复已有交付；没有重跑性能、正确性、故障或崩溃实验，没有合并 main。

## 当前结论

保留生产基线 `af3f425c13d345e168eddb91dec60ee53baee237`。A2 只交付为必须显式选择确认级别和后台同步策略的研究 API，不晋级默认、不替换严格强持久化。

源码、最终报告、60 项性能摘要和已有审计收据已恢复。正常 Git 推送的凭据探测失败：`could not read Username for 'https://github.com': No such device or address`。已停止完整制品传输，不尝试二进制/Base64 分片。此分支先固定可低成本发布的文本；**三份完整归档和完整证据树仍待 Codex 正常 Git 推送，不能将本检查点称为完整制品已发布。**

## 源码和原环境

| 身份 | 固定值 |
| --- | --- |
| A1 公共核心 | `925a0e7b12674ee8a19c16886a885c6c44a4b1a5` |
| A2 公共核心 | `5729c1784b0f0784243f1eed4b6b7be11565305c` |
| A2 历史被测提交 | `7d7c39bd55708e81141c93fc29c9494973ffaa5e` |
| A2 两个身份的共同完整 tree | `abab3b0015d479b4c4e67f8185bfdfc4dab54611` |
| 原报告和证据工作树 | `/workspace/scratch/aa65c106dd42/nazo-state` |
| 原冻结 A2 工作树 | `/workspace/scratch/aa65c106dd42/nazo-state-explicit` |
| 本次独立交付工作树 | `/workspace/scratch/22b76f2e11e1/nazo-state-a2-delivery` |

已对原工作树的七个生产源文件 SHA-256 与历史 `validation/a2-source-audit.json` 核对，全部相符。公共 A2 Git tree 已从 GitHub 回读，与历史被测 tree 相同。没有改写历史收据中的源码、ELF、命令或结果身份。A1 与 A2 数据不得混池。

## 阅读顺序

1. [最终研究报告](REPORT.zh_CN.md)和 [F 交接结论](F_HANDOFF.md)。
2. [A2 策略实现](EXPLICIT_SYNC_RESULT.md)、[60 项性能表](summaries/sync-policy-v1/TABLES.md)及[逐单元配对摘要](summaries/sync-policy-v1/paired-summary.json)。
3. [恢复出的既有审计摘要](A2_RECOVERY_SUMMARY.json)、[源码审计](validation/a2-source-audit.json)和[崩溃审计](validation/a2-crash-audit.json)。
4. [制品清单](ARTIFACTS.json)、[SHA-256 清单](SHA256SUMS)和[Codex 接手范围](CODEX_HANDOFF.md)。

报告原文保留不变。其 `results/`、完整逐项审计、原 ELF 及其他原始证据引用需要完整归档；不能因为此文本检查点可读就假定这些原件已上传。

## 语义与性能的采用边界

- Memory：原 Store，不创建后台持久化状态，无崩溃保留保证。
- Accepted / Async：发布前完整编码并按有界 FIFO 准入，再原子内存发布；ACK 不是 written 或 durable。后续后台失败不回滚已经被观察的状态。
- Write：同一提前发布 API 的 receipt 确认完整前缀已写入 OS；不等于设备同步，不具备原 DurableStore 的同步前不可见保证。
- Durable receipt / barrier：确认所请求固定前缀同步成功，但不能撤销此前的提前可见性。原严格 DurableStore 仍是 sync → publish → ACK。
- EachBatch：默认逐自然批同步，健康额度覆盖 A−D。OnBarrier：显式选择，仅由 durable 等待、公开 barrier、finish/close 等请求同步，健康队列额度覆盖 A−W；A−D 可以不受限增长。

60 项 A2 政策对照已完成，原独立复算为 60,991 检查、0 差异。计入最终同步排空后，OnBarrier/EachBatch 的 Write 吞吐三对比值中位数为 24.392 / 13.371 / 17.885 / 7.509（1 caller 64 B / 1 caller 4096 B / 4 callers 64 B / 4 callers 4096 B），CPU/op 比为 0.275 / 0.390 / 0.363 / 0.649。这是显式改变后台保留策略的有限负载收益，不是等价强持久化击败竞品。

未通过或未覆盖的门继续保留：Async 的 P95/P99/P99.9 三轮全部恶化，中位比 2.326/1.911/1.778；Write 的 EachBatch 人口不足，不能给出合格 P99.9 比较；普通内存端到端回退门未关闭；未建立超越官方强持久化控制的结论。4 次 A2 SIGKILL 的 9,188 个外部见证 ACK 全部恢复，每例另恢复 1 笔未 ACK 事务；D 均为 0，原始尾部均为空，不构成掉电、硬时间 RPO 或非空 torn-tail 覆盖。

没有在线 Async checkpoint。队列上限不约束内核脏页、总 RSS、WAL 磁盘、未同步历史或秒级损失窗口。成功样本尾部不覆盖 WouldBlock 拒绝人口；阻塞 I/O 下也没有关闭硬时限。其余原有局限以最终报告和审计为准。

## S4 / P2 最新交付状态

S4 已在 [Draft PR #68](https://github.com/nazozero/nazo-state/pull/68) 发布，最终提交 `45b515461e7272e7afa7be01894d1e2a0b1ee658`；S3 归档提交 `ede36cb758581b7155b37966fee3409e7a28d3fa`。两者均不晋级。此状态更新覆盖原报告关于 S 尚未完整发布的历史措辞，研究数值和采用结论不变。[S 最终验收](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7299423963)

P2 原最终本地提交 `97645a6f66e83ff96dd7a80f7abf6a69e40583ad`，本次远端仍未见对应研究分支或 Draft PR；P2 不采用。[P 最新交接](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7298667540)

**A2 与 S4、P2 均未做组合验证。** S4 的先驱闭包依赖 durable(A) → publish/unlock(A) → observe(B)；A2 提前发布，依赖发布前 FIFO 准入与单日志前缀恢复。直接换成独立双日志完成不能沿用证明。P2 的成功 durable 修改后公平释放，也不能直接等同于 Accepted 出口。可在接口职责上分离研究，但本次不实现、不测试新组合。
