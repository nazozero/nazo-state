# 最新固定交接审查：P、Q、TTL 与持久化

本次刷新截止 **2026-11-29 17:45:22 UTC**；随后读取该截止时已存在的固定文件。审查只读取 GitHub 主来源、固定源码、补丁和收据，并在 CPU 8 做文件摘要、内存中补丁应用及小规模离线核对。没有编译、引擎运行、生产修改或 F 测量重跑。机器可读身份及核验范围见 [LATEST_HANDOFF_REVIEW.json](LATEST_HANDOFF_REVIEW.json)。

## 固定源与结果状态

| 研究 | 最新固定交付与实际测量源 | 已核验状态 | 对 F 当前冻结结果的影响 |
|---|---|---|---|
| P / #33 / Draft #53 | 交付 `1704eff06ff0c0e5034d3de834fe76cc67cfbb3b`；原 C1 源仍为 `68c0777e523d7790cf0be2b379184b6be9d8baa6` | retirement 源码未变；原 282 项发生 I/O 中断及隔离协议失误；reverse 控制另有固定源/计划 | 已有等价 retirement 思路可继承；不借用未完成或非独占计时作采用结论 |
| Q / #34 | `77c844da8009131f89fba02628f563c28c0d0503` | 分支与最新固定公告仍为 R1；sweep 退休缩减和显式 shrink 源码已读；342 项是计划 | 没有新的已固定完整性能结论可赋予 F；不自动带入维护策略 |
| TTL / #50 / Draft #54 | 证据 `e22c17046d0b2ab455f8aa9f027d6c95c98379e7`；最终被测源 `30c0b49348c69b36f74a5bd006098730a9633ca1` | 最终接口补丁、源码和 108/108 收据相互绑定；四项源绑定 CI 均成功 | 可单独审查 `set_expiration`；C1/C2 clock/transaction/sweep 组合不采用；性能仍属于其单线程 TTL 合同 |
| D / #49 / Draft #55 | 最新交付 `fea801e0e62a8936300f9520768d37836c7986ab`；正式实验源 `64edb1cb2b4b1203873b284272819c745368bd77` | 替代 CI `46287709266` 已成功；75 次主矩阵、8 次 lifecycle 的执行步骤成功，原始 artifact 已下载且摘要匹配 | 不能再写成 CI 尚待完成；离线完整结果审查另行进行，不把 D 数据归给 F ELF |

截止时三份 PR 均为 open draft、未合并。D 在本次读取过程中从 `e8676080c37230c159f8a04925826ec27417c676` 推进到上述最终交付；对比 `64edb1c…` 到最终交付没有改变生产或 benchmark 源码，新增的是报告、证据及单独 profile 工作流/脚本。P/Q 分支和最后公告已在截止时再次读取。[P 最新说明](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7259810541)；[Q 最新固定说明](https://github.com/nazozero/nazo-state/issues/34#issuecomment-7259211560)；[TTL 最终说明](https://github.com/nazozero/nazo-state/issues/50#issuecomment-7259804659)；[D 最终交接](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/F_HANDOFF.zh_CN.md)。

## P：代码继承与测量协议分开判断

P R2 的 `src/store.rs` 与 R1 逐字节相同，SHA-256 为 `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b`。与 F 当前生产区比较，仅有注释及首次实际 Delete 分配判别的表达差异：P 用 `retired_records.is_empty()`，F 用 `capacity() == 0`。向量从空开始、第一次分配后立即 push 且本循环不 pop，因此这两处在现有控制流中等价；这不是二进制布局或性能相同的证明。两者都复用既有 Change 数组持有旧 V，missing Put 才移出新 V，真实 Delete 才分配记录向量，并在完整 guard 集释放之后同步 Drop。[固定补丁](https://github.com/nazozero/nazo-state/blob/1704eff06ff0c0e5034d3de834fe76cc67cfbb3b/research/33-full-engine-round8/audit/retirement-production.patch)。

新的 reverse 控制是独立 engine 副本：补丁只在全 Keep 正常返回和成功发布正常返回两个位置逆序释放 guards，六行新增、一行删除。内存中应用该补丁精确产生已发布副本 `6780fea4f099b91fabbf5dbc486741b60f6d93d0ff43d22ef4549493feb56468`；error/unwind 路径没有被此补丁改变。144 进程、180M 操作属于已固定控制计划，不是完成结果。固定 `SOURCE_BINDING.json` 仍保留 pre-admission 状态、`binary_sha256: null`；较新的 issue comment 报告了准入测试通过。应分别标为固定源中的状态和作者后续声明，不能把尚未读取到的正式结果补成既成事实。[reverse 补丁](https://github.com/nazozero/nazo-state/blob/1704eff06ff0c0e5034d3de834fe76cc67cfbb3b/research/33-full-engine-round8/unlock-order/reverse-normal-release.patch)；[source binding](https://github.com/nazozero/nazo-state/blob/1704eff06ff0c0e5034d3de834fe76cc67cfbb3b/research/33-full-engine-round8/unlock-order/SOURCE_BINDING.json)。

P 原采集在 ENOSPC 中断：**ID 000–163 共 164 条完整结果；ID 164 已尝试但引擎状态和结果不可恢复；只有 165–281 共 117 项允许续跑。** 原 164 条没有接入同 host 公共 flock，已明确降级为非独占描述观测、`adoption_eligible=false`。不能将 unknown 记为失败、成功或零值，也不能把前缀与后来持锁续段混为一个采用统计。即便后续 117 条全部通过，也只能有 281 条可核验结果加一个 unavailable attempt，不能写成 282 条完整测量。[恢复协议](https://github.com/nazozero/nazo-state/blob/1704eff06ff0c0e5034d3de834fe76cc67cfbb3b/research/33-full-engine-round8/audit/IO_RECOVERY_PROTOCOL.md)；[恢复入口](https://github.com/nazozero/nazo-state/blob/1704eff06ff0c0e5034d3de834fe76cc67cfbb3b/research/33-full-engine-round8/RESUME.md)。

### 对 F 同 host 证据的限制

P 公布的 16:34:02.766958–16:56:18.229410 UTC 是 manifest/archive/log 的文件时间，**不是逐进程测量起止**。#51 另公布 16:52:22–16:54:47 UTC 的未持锁前缀、随后中断调用及更早未持锁编译/预检。后来接入 flock 不能追溯修复隔离缺口。[#51 协调更正](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7259316553)。

F 原生 135 条原始记录没有逐行绝对 UTC，无法精确排除重叠。F primary 的 360 条记录有起止信息，重算范围为 17:01:37.478887–17:22:35.945149 UTC；它与上述已给出的窄窗口不同，但不能用 P 的近似 mtime 或本方持锁推导所有未协调活动都已结束。**F native/external 均保留共享 host、可能受外部工作扰动、未证明物理独占的边界。** 原始完成数、oracle 和源/ELF 身份仍是有效事实；CPU/吞吐/长尾不能因此升级为无干扰因果采用证据。此审查不选择性删除或重跑不利行。

## TTL：最终只有一个新增操作

逐字节读取最终 `adoption.patch`，SHA-256 为 `509521ff047da2e475d8d0f7f2d7eac3316ccd310d402dc7d73d5a441ec07cd9`；在内存中应用到 F7 的两个原始文件后，结果精确等于远程最终源码。`store.rs` 增加 40 行生产代码及 17 行 hook 失败测试，`durable.rs` 增加 31 行生产代码，既有行零删除。因此生产新增 **71 行**，只含 `Store::set_expiration`、私有 `change_expiration` hook 和 `DurableStore::set_expiration`。[最终补丁](https://github.com/nazozero/nazo-state/blob/e22c17046d0b2ab455f8aa9f027d6c95c98379e7/research/ttl-minimum-cost/adoption.patch)。

原生接口 hash/定位/写锁之后检查当前实例存活，absent/expired 不复活；before-publish 成功后才更新摘要与期限。既有 K/V 不 Clone、不重建；设为过去期限返回 true 后不可见。持久化接口仍借当前 K/V 编码完整 Put，若新期限在编码时已过则写 Delete；仍支付序列化、WAL 和 sync。有限旧期限的活性检查、调用者相对期限换算和可能偏早的 TTL 摘要债务都保留。hook 失败不发布；跟既有 Durable API 一样，最终健康检查还可能观察到另一分片的并发故障，不能把所有 `Err` 扩写成全局回滚保证。

最终 C3 的两源码摘要与 build before/after 完全一致，summary 原始 CRLF 字节的 SHA-256 精确匹配完成收据。收据为 **108/108**，完成于 17:22:51 UTC，ELF `e5557561bbd4584d251f4723d33de359a07fe9d567b4d3eedfdcf4504f5144cc`。四项 CI 均实际查询为 success，且 head 精确为 `30c0b493…`。本审查核对已发布 900 行汇总与关键表值，**没有把本次摘要核对说成再次独立复算全部 108 条直方图**；作者完整数值审计另有固定来源。[C3 收据](https://github.com/nazozero/nazo-state/blob/e22c17046d0b2ab455f8aa9f027d6c95c98379e7/research/ttl-minimum-cost/results/external-c3/receipt.json)；[汇总](https://github.com/nazozero/nazo-state/blob/e22c17046d0b2ab455f8aa9f027d6c95c98379e7/research/ttl-minimum-cost/results/external-c3/summary.csv)。

其合同为单线程、8,192 live keys、256 shards、64B/4KiB、完整公开 TTL action。4KiB renewal 的 F7/C3/Kevy 中位 ns 为 537.369/108.315/363.263，取消再续期为 624.763/134.786/422.434；这是该新增能力去掉重建 V 的局部合同收益。TTL query 并未改善；64B renewal 的 C3 P99.9 上端 12,137ns 对比 F7 360–491ns，完整不利样本保留。较早 C1/C2 clock、transaction、sweep 组合不采用，891 条旧观测不借给 C3；这些数值也不能赋予 F 当前 ordinary read/write/tx2 或同步持久化合同。[最终交接与边界](https://github.com/nazozero/nazo-state/blob/e22c17046d0b2ab455f8aa9f027d6c95c98379e7/research/ttl-minimum-cost/HANDOFF_TO_F.md)。

## D：必要持久化工作保留，交付已经前进

固定两文件 patch SHA-256 为 `0c6a031c842116adf461bdb79730d7a202b7a56be38e36c13075bd0120f88cbc`。源码审查确认：最多聚集四个**已经就绪的** frame，以栈上八个 iovec 写原 header/payload；没有增加等待、队列或 payload 拼接。短写只推进实际完成字节，Interrupted 重试，零进展或其他错误沿用 poison/fail-stop。CRC、20 字节逐事务头、恢复边界、group-commit ticket、整批 `sync_data` 和同步后发布均保留。惰性 clock 只删除没有 TTL 的 Put/Delete 的持久化编码层两个时钟读取；同事务第一次有限 TTL Put 捕获一对 wall/monotonic clock，其余有限期限复用。四 frame 聚集不是新的四事务原子承诺。[两文件补丁](https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/evidence/f-handoff.patch)。

本审查只在内存中把该补丁套到 F 当前冻结源码：所得 durable SHA-256 为 `79729e43f07a723ae94bccc51f7981c748a288edcd9fa2a50a0222564d752b5d`，journal 为 `a97efbdc2cc0d28c26200a2e370df617564e155f42b6fe01eb79117ee7b680b1`，二者精确匹配 D 已发布 F8 集成收据。F `store.rs` 不受影响，`insert_if_absent` 的 rejected-value Drop 方法逐字不变。D 的 57 ordinary + 2 doctest 执行收据仍属于其在 `b5ef6e8…` 上应用补丁后的那次测试；本审查没有重新执行测试，也没有将其写成 F 最终 ELF 已吸收。[集成收据](https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/evidence/f-handoff-check.json)。

首次 CI 的 Valkey LOADING readiness 缺陷和两条已成功 tx2 记录保留在 aborted-ci 目录；替代 run **46287709266 / job 141424032617** 精确绑定 `64edb1c…`，于 **17:20:41 UTC completed/success**。75-run 主矩阵、8-run lifecycle、22 syscall fault、readiness、syscall 和初次 profile 步骤成功均已从 GitHub 作业状态读回。但“步骤成功”不自动表示取得有效 CPU samples。该 run 的 ZIP artifact **15320674588** 已下载，1,144,094 bytes、SHA-256 `cbbeb3d53d4b910f3598951789bc35bbae71fde4a64731bd483535ecdb90e64c` 与 GitHub digest 相同。完整离线矩阵/诊断审查是随后独立工作，不能在本报告中提前冒充完成。[替代 CI](https://github.com/nazozero/nazo-state/actions/runs/46287709266)。

D 的同步双键盲写／RESP MSET 与 F 内存 `+1/-1`／Lua tx2 不同；其 Kevy 对照还收窄到单 shard 共同原子写合同，并保留跨日志 crash recovery、失败后可见性与格式完整性差异。F 的 12-case SIGKILL 单写 ACK 下界见证不推翻这些差异。任何 D 的主矩阵或后续软件采样数值，都须绑定其源、ELF、host、工作负载及 sync 合同；**不得归给 F 已测 ELF `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4`**。

## Q：固定源码继续保留，性能采用仍待完成证据

最新分支仍为 `77c844d…`。逐字节源码审查确认相对 F7 只增加 sweep 的 `filter_map`（仅将需要 Drop 的 K/V 保留到锁外退休集合）、显式每 shard `shrink_to_fit` 及 durable healthy-checked 转发；没有新增普通读写字段或自动策略。shrink 使用既有 HashTable 与 resident hash，可能移动原生记录、分配并阻塞该 shard，后续增长重新付费，不是跨 shard 原子维护，也不改变逻辑 deadline/WAL。源级 no-Drop 分支不能单独替代完整执行的分配、吞吐或尾部证据。[固定 Store](https://github.com/nazozero/nazo-state/blob/77c844da8009131f89fba02628f563c28c0d0503/src/store.rs)；[固定恢复入口](https://github.com/nazozero/nazo-state/blob/77c844da8009131f89fba02628f563c28c0d0503/research/capacity-round8/RESUME.md)。

截止时所读取的公开恢复入口仍是实现及准入阶段，342 次是固定计划；没有新的完成报告供本次采用。Q7 的成熟 inline SwissTable、resident hash、absent-only 惰性插入及 full-hash 过滤不作默认的判断继续继承。后续发布时应再次刷新 P/Q 固定 head 与公告，不以本截止时的“尚无公开完成证据”推断作者本地执行不存在。

## 后续离线核验完成

本报告原始远程截止点保持 17:45:22 UTC。随后已完成 D 的 75 + 8 原始 CI 工件独立复算与 syscall / profile 审核，见同目录 `DURABLE_HANDOFF_ARTIFACT_REVIEW.md` 及 JSON。两个原始 ZIP 的哈希和保留绝对路径、58 + 22 个 source blob、166 HDR、完整回退场景、不同 host 及 D/F 合同边界均已绑定；不把后续结果倒填为原截止时已经完成的工作，也不归给 F 冻结 ELF。

## 最终刷新：2026-11-29 18:11:59–18:14:14 UTC

这一节更新前文 17:45:22 截止点，原检查事实和 D 后续工件核验仍分别保留。完整只读返回值、两份新文件的 Git blob/SHA 核验、PR 状态与八项 CI 结果在 `FINAL_CHECKPOINT_REFRESH.json`。本次无构建、性能测量、补丁应用或集成。

**Q 确有新的固定交付，不能再将 77c844d 称为当前分支 head。** 当前 `research/34-capacity-round8` 是 `f9f2b2a97a8af29ed75a9583852884c1eae1808c`，[Draft PR #57](https://github.com/nazozero/nazo-state/pull/57) open、unmerged。组合被测源码仍为 `77c844da8009131f89fba02628f563c28c0d0503`，后续提交不替换该测量身份。新交付把显式 capacity API 拆为 24 行新增（含文档）和独立的一行 sweep retirement 候选；组合 25 行补丁只用于重建被测源码。`explicit-capacity.patch` SHA 为 `b15376261acf1ecc4a55749b1b2f7b82016552d217c6a26f198eaac75fd5b71b`，来源为读取并验证 Git blob 的 [PATCHES.json](https://github.com/nazozero/nazo-state/blob/f9f2b2a97a8af29ed75a9583852884c1eae1808c/research/capacity-round8/adoption/PATCHES.json)，本次未重新本地应用 patch。组合 ELF 不能改名为 maintenance-only ELF；PR 明确 retirement 候选已有完整周期与普通路径反向，当前不建议默认晋级。

新 head 的 8 项 GitHub workflow run 均实读为 completed/success，包括 [独立 API-only CI 46293064512](https://github.com/nazozero/nazo-state/actions/runs/46293064512)；该维护独立 CI 只做干净应用、fmt/Clippy/debug/release语义门，没有性能测量。CPU profile 工作流的成功在本刷新里只记工作流状态，没有检查其 artifact 或将其视为有效 sample/性能证据。

**采集状态也已前进，但尚无新的完整性能交付供此处吸收。** PR #57 最新正文披露已保留 181 份成功观测；协调进程因 exit130 结束、原 Python 未写收尾。第 182 项以恢复观测执行，不能排除一次无归档先前尝试；183–342 原序续跑；目标有效归档 342，物理尝试可能 342 或 343。原 running manifest / 362 gzip 保留，预先固定剔除含 181/182 整对的四对敏感性检查。上述为当前作者公开协议披露，本次没有离线重算这批文件，不能写成已独立核验或全部完成。旧 RESUME 仍停在 implementation/verification，Issue #34 评论仍只公告 R1；本刷新以新固定 adoption 文件和 PR 最新状态作补充，不能因旧恢复入口滞后而否认新源码交付，也不从公开“仍在收集”推断本地无活动。

P 的 [PR #53](https://github.com/nazozero/nazo-state/pull/53) head 仍 `1704eff06ff0c0e5034d3de834fe76cc67cfbb3b`，open/draft/unmerged；Issue #33 最新仍为 R2 披露。原 164 个完整非协调前缀、id164 unknown、只续 165–281、reverse 144 窄候选尚无可采用性能交付的边界不变。TTL PR #54 仍 `e22c17046d0b2ab455f8aa9f027d6c95c98379e7`；D PR #55 仍 `fea801e0e62a8936300f9520768d37836c7986ab`，均 open/draft/unmerged。#51 最新公开评论仍为五个持锁完整记录、等待协调方式修正及 93 项后续计划，不是已完整 93 项。F 自身持公共锁不证明整个共享 host 的物理独占，所有此前披露的潜在扰动边界继续保留。
