# P10 → F：只读意图分离已验证，通用性能采用不通过

## 接收决定

**建议合入 F 的生产增量为 0 行。** 冻结的 `read_many` 候选语义与正确性验证通过，但完整混合验收有重复吞吐、CPU 和写尾反例，不能作为通用加速合入。本轮没有交付一个已证明满足通用收益要求的实现；保留研究源和最小 patch，避免把未通过的候选混入生产。

### 为什么值得继承这次研究

1. 当前普通单键 read 没有事务 guard Vec、全分片锁、事务注册或无 TTL 时钟；不能把 F/U 的无事务普通负载解释成这些成本。
2. 通用 `transaction` 的 callback 到执行后才表明是否 all-Keep。显式 readonly 接口能删除这类调用的独占准入，普通 read 和 readonly 可以同持相关 shard 共享保护。源级证明与 exclusive 负控确认这一差异，但不能由它推出完整引擎普遍更快。
3. “准备阶段 U 保留、发布时才升 W”是成熟且值得准确分析的相位拆分；其原样通用替换遇到精确 TTL + 条件更新的两操作线性化反例。无 TTL 专门分支等仍未验证，不是本轮采用方案。
4. 同一 inline 表中不同键未必物理独立；换 key-level locks、MVCC、RCU、Arc 必须同时支付稳定寻址、callback 不可重跑、原生同步退休与唯一 owning-remove 的完整义务。

完整解释见 [REPORT.zh_CN.md](REPORT.zh_CN.md)、[COORDINATION.md](COORDINATION.md) 和 [UPGRADE_SEMANTICS.md](audit/UPGRADE_SEMANTICS.md)。

## 性能验收：16 条件 × 两模式 × 三轮 × 两种计时 pass

192/192 成功；2,496,000,000 次正式公共调用，62,400,000 次预热，1,248,000,000 个精确延迟样本。0 CPU 窗口资格失败；独立审查确认全部原始流、计数、分位、CPU、510 行配对值及源/ELF 身份一致。大样本数量不代替进程重复或消除共享 guest 变化。

同一正常 ELF/Store/worker；只有只读 pair 分支在旧 all-Keep transaction 与新 read_many 之间切换。ordinary read、single write、write transaction 绕过该分支。65,536 键、256 shards，普通分布，真实 non-Clone Payload、分配、内容填写、callback、旧 owner 同步 Drop 均留在完整公共调用内。1/4 worker、64/4096-byte、stable 和生产 RandomState 分层；吞吐和全样本角色延迟分别测量。没有热点特选、外部引擎新矩阵或 durable 性能移植。

下表为每轮“候选 / 基线”比值的中位数；吞吐高好，其余低好。全三轮及所有绝对值见 [TABLES.md](results/processed/TABLES.md)。

| 条件 | 吞吐 | CPU/op | 必须保留的反例 |
|---|---:|---:|---|
| stable64 mixed_ro10 / 4 workers | 0.8606 | 1.1517 | 吞吐、CPU 各三轮更差；普通读/独立写/可写事务 P99 各三轮更差 |
| stable4096 mixed_ro5 / 4 workers | 0.9637 | 1.0513 | 吞吐、CPU 各三轮更差 |
| RandomState mixed_ro5 / 4 workers | 1.3111 | 0.7628 | 单写 P99.9 中位 1.5981、写事务 P99.9 1.3724，各三轮更差 |
| RandomState mixed_ro10 / 4 workers | 1.0632 | 0.9063 | 两项和只读 pair P99.9 三轮改善；r0 其他三角色 P99.9 反向 |
| stable64 ro50 / 4 workers | 1.1691 | 0.9056 | 普通读/写/可写事务 P99 各三轮更差，单写 P99.9 三轮更差 |

stable64 mixed_ro5 / 1 worker 的四种操作 P99.9 也各三轮更差。最大比值连同尺度保留：r2 只读 pair 651→14,602ns，写 pair 771→15,884ns。RandomState mixed_ro5 的 r1 写事务为 2,394→15,063ns。

无 readonly 的同路径控制同样波动：stable write_tx5/t4 吞吐比值 0.7079–1.7347。因此上述完整观察足以阻止通用采用，但不能将每一个正反差值都精确归给 read_many。不能用 ro50 或某个中位收益覆盖 5%/10% 的负例，也没有删坏轮、重试相同 ID 或事后追加获胜负载。

## 正确性及精确实现

- all-features debug/release 各 90 tests + 3 doctests；no-default 47 + 3；fmt 与严格 all-target Clippy 通过。
- independent sequential-history oracle 包含 read_many；borrowed/non-Clone、collision、panic、统一 TTL、跨 shard 原子观察、writer 排斥、普通 read 进展、同步退休及 owning remove 均覆盖。
- durable 覆盖不序列化/不写 WAL、pre/post healthy、真实 I/O 失败、sync 和 reopen。保持旧 all-Keep transaction 的健康检查窗口，没有新增第三次锁内检查或物理掉电性能主张。
- 12 项独立准入中 4 项为单独 census ELF；各自 69,536 births=deaths，并核对每 call 的同步退休。其计时不进入性能面板。
- exclusive 负控只改新方法的 guard 模式，受控 reader 进展测试按预期失败；先释放 gates/join 后报告失败，watchdog 未触发。它证明准入性质，不是性能归因百分比。

新增生产 diff 为 **67+/0−，两个方法，含文档**。不增加 Store 字段、原子变量、全局登记、队列、unsafe 或依赖。旧 read/write/transaction/WAL/commit/retirement 正文未改。N=2 仍有一次 32B guard Vec 分配；不宣称零分配，不默认把它用于单键 read。pending writer 仍可挡住新 reader，没有无等待/无饥饿承诺。

## 源与复核入口

| 项目 | 身份 / 文件 |
|---|---|
| 公共祖先 | F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5` |
| 接收基线 | `654e70c`：F8 + F9 生产 Q/T APIs/tests，未复制 F9 未发布研究历史 |
| 固定被测源 | `1b8be0e032726016f4327ec70a4fd7781330f3de` |
| 实际正常 ELF SHA-256 | `e0d9aa15e540a948b51a6e729e7560bcb5cf3aa36db3f10436461eeb2d1ccacc` |
| 完整源/计划/执行绑定 | [FROZEN.json](audit/FROZEN.json) |
| 独立全量复核 | [NUMERIC_REVIEW.md](audit/NUMERIC_REVIEW.md) / [JSON](audit/NUMERIC_REVIEW.json) |
| 最小生产研究补丁 | [core-only.patch](handoff/core-only.patch)，SHA `97aae4d5652b76fa796d4364e04ef3babcd2b3cda34e5648a84e77e2551a5e0c` |
| 测试/文档完整研究补丁 | [adoption.patch](handoff/adoption.patch)，SHA `3b15a18912dc34cbc4c2710c71bf622131e2acfb2e9f3e25cccd8113d8ecd764` |
| 接收检查 | [RECEIVER_CHECKS.json](handoff/RECEIVER_CHECKS.json) |
| 证据恢复、原始观测与实际 ELF | [EVIDENCE.md](EVIDENCE.md) |

core-only 已在 F8/F9 隔离副本通过 apply-check、实际应用和源核对；不依赖 Q/T 新 API。完整补丁针对 T/F9 的测试和 README 上下文，不能假定直接应用到 F8。F10 独立 failure-cleanup 两处 hunk 与本候选 apply-check 无冲突，但没有应用、编译或测试组合版本；不借用另一源的结论。

研究分支保留候选供逐字节复核，**不代表建议合入或将其设为生产默认**。F/U/main 均未被修改。P9/F9/U9 的既有拒绝继续继承；不为追求正结果重做其热点或组合候选。最新完成及发布边界见 [LATEST_PEERS.md](audit/LATEST_PEERS.md)。
