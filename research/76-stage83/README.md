# ce961375 阶段性独立性能校验

本报告记录完整引擎与服务候选的短时独立配对。生产候选是 ce9613752e4dcde5eaca050302e612e53300a7e2。原生历史对照 af3f425c13d345e168eddb91dec60ee53baee237，服务历史对照 fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746。所有测试均使用冻结源码的独立构建。结果提交只归档证据和运行器，测量对象仍由 Draft PR #76 固定。

本轮阶段性结论是 **整合候选具备明确的局部性能优势，仍有可重复的回退项与未过资格的比较**。分开评价原生、Memory 服务与 Sync 服务。关键七项比值和所有样本门槛在 [关键对照](KEY-TABLES.md) 和 [完整数据索引](DATA.md)；复核线和最小复验在 [回退清单](history-breaches.csv) 与 [交接](REVIEW.md)。

- **原生嵌入式。** 常用内存命中、未命中、覆盖、混合与两键成功事务相对 af3f425 的无逐笔计时吞吐在已测格总体接近，单调用者命中的 P95、四调用者 64B 覆盖的 P99.9，以及安全存活 TTL 读 P99/P99.9 超过尾部复核线。公开接口补充另保留插入和 TTL 设置的 P99.9 回退。相对官方 Kevy，负查询、部分内存写入及成功两键事务有明确局部优势。4 KiB 四调用者普通读接近，而原生 Sync 覆盖吞吐为 Kevy Always 的 0.636×，相对 af3f425 的 CPU/op 为 1.101×。
- **独立 Memory 服务。** 单调用者 64B GET 和四调用者 64B 80/20 的短测吞吐领先两个官方服务，但其合计 PSS 较高。双键 EXISTS 相对旧版总 CPU 为 0.965×。普通 GET P95/P99/P99.9、单键 EXISTS P99（1.123×）、未命中 P99（1.116×）以及 4 KiB Pipeline32 无逐笔计时容量均有警戒线，后者吞吐中位 0.687×、五轮均落后。独立计时回合中该容量排序改变，原因未证实。
- **独立 Sync 服务。** 在 F 的小工作集 Pipeline32 形状下，GET 和单键 EXISTS 的容量与服务 CPU/op 未复现 F 冒烟所见的双位数中位回退。独立 100,000 批次每轮的 GET P99.9 达历史基线 1.330×，同期单键 EXISTS P99.9 为 0.991×。四调用者逐请求 64B GET P99.9 为 0.890×。单调用者 4 KiB 覆盖 P99 为 1.127×。四调用者成功同步覆盖相对两家 AOF always 吞吐约一半，64B 的合计 PSS 较低，4 KiB 的总 CPU/op 和 P99 较高。每轮只有 1,536 个服务写样本，P99.9 不合格。
- **部署资格。** 有限来宾短测、进程正常退出后的逐键重开和 U/V 长期及故障审计是独立边界。未发现全面胜出的证据，亦未验证所有命令的直接替代资格。短计划到达探针中的拒绝完整保留，只呈现固定到达计划下的阶段延迟。V 独立审计已记录泛型 Sync 恢复反例，参见 [交接](REVIEW.md)。

## 源码及验收合同

[Draft PR #76](https://github.com/nazozero/nazo-state/pull/76) 状态 OPEN/Draft，head 与整合分支一致。分支 [CI](https://github.com/nazozero/nazo-state/actions/runs/46682778644) 和 [PR CI](https://github.com/nazozero/nazo-state/actions/runs/46682862218) 均通过。U 的 d0811ce 和 V 的 cb0c83d 只在冻结提交之上增加各自验收工具与工作流，生产输入一致。U/V 原长期性能及正确性验收继续独立评估。

| SHA-256 对象 | 摘要 |
|---|---|
| source-manifest.json，独立工作树检查 130 项通过 | 8235451b8ba0bfc04b41f104421c16cefb4a236e0ec1db62c23ee90f6b078d99 |
| 根 Cargo.lock | 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02 |
| acceptance/Cargo.lock | 48daf4e1c457ac1ca3870fde4b193ee7eef2a1268ab0d1c6b48c34d63c24f5d7 |
| criteria.json | b9ea5753e379a60e2a4f6dda4a394ef6c25b1f68d4139cf9a0de58ddd827dc32 |

按冻结的 [INTEGRATION](https://github.com/nazozero/nazo-state/blob/ce961375/docs/convergence/INTEGRATION.md)、[HANDOFF](https://github.com/nazozero/nazo-state/blob/ce961375/docs/convergence/HANDOFF.md)、[验收门槛](https://github.com/nazozero/nazo-state/blob/ce961375/acceptance/criteria.json) 识别工作量、发布边界和证据等级。每个主面板先固定有限计划，再执行五次独立重复并保留全部不利观测。配对比先按相同面板、pass、负载和重复编号计算，再统计中位数、极值和有利重复数。P99.9 每角色与窗口必须至少有 100,000 样本。按合同吞吐低于 0.95×，CPU/RSS/PSS 高于 1.05×，或同角色尾延迟高于 1.10×均阻断该格的无回退判定。记录的警戒线是工程标准，非统计显著性检验。

## 可比较范围

| 面板 | 对照 | 比较合同 |
|---|---|---|
| 原生 | ce961375、af3f425、官方 Kevy Embedded 7.0.0 | 同进程 typed/native API 测量范围。实际锁、默认随机安全哈希、对象生命周期、维护和校验计入对应范围。Kevy 保留官方默认安全属性。 |
| 内存服务 | ce961375、fc14d56a、官方 Redis 8.12.0、官方 Valkey 9.2.1 | loopback RESP2，同一个客户端和相同预算。只比较支持的共同命令，实际服务器及完整客户端资源分开保留。 |
| 同步服务 | ce961375 Sync、fc14d56a Sync、Redis/Valkey AOF always | 直接比较同合同的 Nazo 两版读写。跨竞品仅比较成功的单键替换在同步请求发生后返回成功，并验证有效配置及 clean reopen。发布顺序、EIO、ACK-crash、物理掉电资格各自独立。 |

Kevy crate SHA-256 为 577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4。Redis 8.12.0 固定 215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2。Valkey 9.2.1 固定 d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef。原始顺序、实际 ELF、CPU 配额与 affinity、Linux 版本及缓存/存储观测随各面板记录。三个容器上的绝对值不拿来跨机排名。可见来宾逻辑核资格和共享计时锁不能证明宿主机物理核独占。没有把任何不可见的 PMU、调度或存储因素当成差异根因。

无逐请求计时的吞吐 pass 和各自计时 pass 各自报告。原生 API wall 包含公开调用及适配器中已记录的校验、拷贝、Drop 和调度。网络计时是客户端请求或批次发起到实际解析响应，包含网络、服务排队和执行；发起完成之间没有采集实际引擎内部时钟。Pipeline 延迟的单位是批次，保留批次样本数。客户端 CPU 和服务端 CPU 都纳入部署成本。按工具保存测量期峰值、实际端点或生命周期值，不将不同定义混算。计划到达探针分列到达至发送、发送至响应及到达至响应，并随原始结果保留在途队列峰值、拒绝和排空；没有独立 producer 的署名排队事件，不能推导独立 FIFO 停留时长。

Nazo RESP2 服务没有脚本、多键网络事务、MGET/MSET 或 ACL/HA，无法给这些能力评定相对性能。公开原生动态只读快照与全 Keep 静态事务分别报告。在 Redis、Valkey 的不同配置、未测试功能、未通过正式物理资格及 U 长期负载上不作推断。

## 接口覆盖和缺项

原生与 Kevy 的共同接口包括命中、缺失、插入、已有值覆盖、删除、GETDEL、EXISTS、整数更新、存活 TTL 读/设置/续期、成功双键事务、80/20、50/50 与同步写。静态全 Keep、动态快照和四次独立借用分别记账。Memory TCP 对照包括 GET、缺失、单键与双键 EXISTS、替换、INCR、存活 TTL 读与 PEXPIRE、GETDEL + TTL SET 组合，以及混合和 Pipeline32。原生补充有独立插入/DEL/GETDEL，网络面板未给独立插入、DEL 或 GETDEL 排名。Sync 服务只覆盖普通读取及成功同步替换。覆盖 1/4 调用者和 64B/4KiB 的定向组合，非全维度矩阵。未测项、独立维护/过期压力、目标部署最大可持续到达率、网络事务等仍无对应验收结论。

## 开放负载的阶段延迟

Memory 另用历史服务负载生成器做四臂、每臂五轮的 60,000/s GET 探针。20 轮各完成 150,000 个，零拒绝和请求错误。候选发送至响应 P99.9 的轮中位为 35.519 µs，真实 FIFO P99.9 为 5.480 ms，到达至响应为 5.513 ms。到达至响应相对历史服务的配对比范围是 0.005–69.902，不能用边际中位数取代配对，或将此波动归到引擎执行。实际 FIFO 的开始戳取在 try_send 前，终点是 worker dequeue。包括负载发生器忙等成本，诊断不等同长期稳定性或正式开放 CPU 资格。[Memory FIFO 数据与复现](memory/MEMORY_OPEN.md)

Sync 探针对应 15,000 GET/s 与 40 写/s，候选和旧版均触发客户端在途限额。仅报告生成、传输端到端及排空后的完整计数，没有合格的等完成工作量配对。 [探针收据与分段尾部](offered/OFFERED.md)
