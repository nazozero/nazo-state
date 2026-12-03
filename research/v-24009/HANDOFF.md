# 既有 V 职责的恢复入口

下次会话先读 VERDICT.md、REPORT.md、EVIDENCE.md，校验 SHA256SUMS，再检查 #100 的远端 head。V 负责正确性、原生对象和资源生命周期、并发原子性、恢复合同、架构与证据身份。U 负责独立性能。当前状态是 **24009 已裁决，e9531b91 暂缓采用，V100-1 待实现者处理**。原候选保持冻结。新提交到达才重新打开该问题，优先用两份小 WAL 做 32/64 位新旧差分。无需重新运行历史性能矩阵。

## 已恢复并沿用的裁决

| 来源 | 与本次接续有关的边界 |
|---|---|
| [#77](https://github.com/nazozero/nazo-state/issues/77)、[#76](https://github.com/nazozero/nazo-state/pull/76) | ce961375 的限定原生 Memory、Linux 回环字节服务与完整泛型 Sync、全面客户端兼容、全面非回归及竞品替代具有不同资格。G3 独占对象重复构造、真实时钟、宿主与持久设备限制仍在。历史收据缺失不补造。 |
| [#81](https://github.com/nazozero/nazo-state/pull/81)、[#83](https://github.com/nazozero/nazo-state/pull/83)、[#85](https://github.com/nazozero/nazo-state/pull/85)、[#89](https://github.com/nazozero/nazo-state/pull/89) | pipe 兼容及持久故障回调准入修复未解决 G3。G1 有界键数、全碰撞 Eq、重复键顺序、原子可见性、非 Clone、解锁后析构属于各自候选的功能资格。#85 短批次收益未跨越 64 键删除门。#89 默认采用暂缓，不能把两份研究实现及其性能直接转授。[G1 裁决](https://github.com/nazozero/nazo-state/issues/77#issuecomment-7321712654) |
| [#49](https://github.com/nazozero/nazo-state/issues/49)、[#69](https://github.com/nazozero/nazo-state/pull/69)、[#74](https://github.com/nazozero/nazo-state/issues/74) | 帧 CRC 不能见证已确认后整个尾部消失，独立文件间存在历史回滚与依赖完整性反例。可用容量不是可信提交边界。Write 成功、显式屏障及 Sync 各有不同保证。#69 为历史工程候选，生产合同以 #92 为准。 |
| [#75](https://github.com/nazozero/nazo-state/issues/75)、[#78](https://github.com/nazozero/nazo-state/issues/78)、[#90](https://github.com/nazozero/nazo-state/pull/90) | 保留服务有界输入、连接顺序、错误传播与同步发布合同。原生恢复中“先释放前任”与“前任须继续存活”的要求冲突。AOF v2 对特定独占资源的先定位再构造控制通过；通用 G3 继续保留。 |
| [#92 独立采用裁决](https://github.com/nazozero/nazo-state/blob/46c57bebd9e590a3d78bcea0f2725afe50f2fc4a/docs/audits/92-independent-adoption/REPORT.md) | 实例级 Memory、Write、固定 completed 前缀屏障和严格 Sync 限定正确性签收。产品所有者接受短窗 Memory 吞吐 -10.3%、CPU/op +24.6%、P99.9 +46%，Sync 单轮 P99.9 +66.7%。进程崩溃与真实掉电分开。Checkpoint 准备错误与终结性 journal I/O 错误合同不同。 |
| [#95 V 裁决](https://github.com/nazozero/nazo-state/blob/01aa13cd50eb9179548dfb3f7fa7042ddd5eda0f/research/v-95-gather-write/VERDICT.md) | 固定单路 Linux WAL 的跨 iovec 短写与增量正确性通过，全模式生产采用暂缓。本轮不重开 gather-write。 |
| [#99](https://github.com/nazozero/nazo-state/pull/99) 与 GPT 会话 24004 | 从原 V 会话实际读回暂缓采用裁决。目录枚举 EIO 后仍发布 clean、双时钟采样间延迟使已过期值仍可 PERSIST，两项继续阻断其原申请范围。保留 63 个键位置计重复、AOF rewrite 同步设置、可信部署围栏、漏键拒绝、32 键与 64 KiB 总量等边界。#100 不含迁移工具。 |
| [INTEGRATION](../../docs/convergence/INTEGRATION.md)、[HANDOFF](../../docs/convergence/HANDOFF.md)、[criteria](../../acceptance/criteria.json)、[生产合同](../../README.md) | 身份、源码与实际运行物逐一对应；有限功能、性能、故障注入及真实掉电分级裁决。四轮性能对照不自动升级为正式全引擎性能通过。 |

**GPT 资料恢复范围。** 已从现有资料源读取 [24004 原裁决](chatgpt-conversation://6b10ca21-5cf8-83e8-9356-bb479929e637) 和 [原 24009 职责入口](chatgpt-conversation://6b10d72a-5b68-83ec-8b96-00e75cf189a8)。前者列出 sandbox 报告与 22 条独立观察的证据 ZIP；当前可读记录未提供可重新下载验签的持久附件，故继承具名裁决，不声称已检验原 ZIP。后者的可读记录只有任务指令，没有可继承的已签 24009 结论。GitHub 已公开的材料优先以冻结提交及原始 PR / Issue 为准。

**职责独立性。** 同一会话有此前 C 的交付历史，本包披露这一点。本次所有 V 检出和构建来自远端，作者的构建容器、工作树、缓存和测量进程均未用于自身构建。技术裁决可由任何后续审查者用归档 ELF 和 34 字节输入重复。
