# Q → F：最小存储方案与采用边界

继承 F 最终包 `564a15be867ba8c7c8d2f621bf1d637641317dce`，并恢复 Q6 R3
`dcd79a70eea2dbd3939fddb242e87d7d79342efc`。本交接来自 Q7 的 403 个计时进程与
31 个独立计数进程，全部完成并复算；详细证据见[报告](REPORT.zh_CN.md)与
[精确来源映射](SOURCE_MAPPING.json)。研究入口为 [PR #47](https://github.com/nazozero/nazo-state/pull/47)。

## 交付决定

**保留当前 Baseline 的成熟 inline `HashTable<Record<K,V>>`，不新增存储结构或默认策略。**
记录继续直接拥有完整 Key、原生 Value、resident hash 和必要的 deadline。
普通查询先计算一次 fresh-query hash 并选择 shard；随后在 shard 的借用保护下完成
control 筛选、精确 Key Eq、条件 TTL 检查及 Value 借用。已有 PreparedRead 可以复用正确绑定的稳定查询。
仅缺失且 `Change::Put` 才插入；保留旧资源的正确锁外析构、原子回调及事务合同。

这是一份得到具体实验支持的最小选择，不是通用最优性证明。绝大多数路径已由当前
Baseline 实现；没有需要 F 机械合入的新引擎或六谓词补丁。

## 本轮删除了什么工作，以及为什么没有全面采用候选

| 问题 | 证据 | 给 F 的决定 |
|---|---|---|
| 长 Key 重建 hash | 同布局生命周期少 26,108 次 resident Hash；256B 少 6,892,512B Hasher 接口输入 | 保留现有 resident hash；普通新查询仍须 hash，不能外推为免哈希查询 |
| 完整 hash 过滤 | 4,096 次 64B miss 的 Eq 从 250 降到 0；真实 hit 与完整碰撞仍比较 Key | 六处过滤未通过通用默认门，保留研究补丁，不新增按键长自动切换 |
| 命中替换预留 | 满 capacity56 时 Entry 对照扩大至112，lazy 保持56 | 保留 Baseline 的 absent-only 路径，避免直接改写为 Entry |
| 大 native Value | 16,384 个 256B Value：Box 降低申请峰值，但多16,384次分配 | 普通 owner inline；大值由完整成本决定是否 Box，不强加永久地址稳定 |
| 重复查询 hash | 现有 PreparedRead 绑定 store/query，无旧 bucket 坐标 | 调用方确有复用才采用；不新增全局查询缓存 |

完整 Store 的配对 CPU 比率（候选/基线）揭示过滤的范围：256B miss **0.9323**、
1024B miss **0.9150**，均6/6轮更快；u64 mixed50 **1.0997**、256B双键事务
**1.1357**、较高容量压力的256B双键事务 **1.2912**。u64 mixed50 的四轮
P99.9由基线286/291/293/313ns变为307/308/298/374ns，全部反向。
这些配对观测支持拒绝无条件采用，不支持把共享环境差异归因于某一条指令。

同布局缓存与重算只隔离 rebuild 回调；真正 lean/direct 仍不可删除。
131,072 个 bucket 的8B字段差额为1MiB，不是按live数简单乘8。
Box的目录大小不包含payload，requested-live也不等于RSS/PSS。

## 完整执行路径准入

F下一项实验只针对已见的成本差距：固定live量churn中的实际容量演化、大值移动与
删除后的保留、稀疏TTL和普通操作之间的取舍。任何缩容/更小预留都同时计费再次增长、
分配、销毁、CPU和P95/P99/P99.9；不凭一次reserve或sweep获胜就改变默认路径。

最终竞品验收须在相同业务语义、调用边界、并发、TTL、事务及持久化确认/恢复保证下，
同时考察完整吞吐、固定目标吞吐下的CPU、完整内存及尾延迟。保留原生嵌入与字节服务
接口差异；不得用本轮裸表或单线程内存API的优势替代该验收。

本轮共享guest有真实wall/进程CPU/OS内存观测，但没有物理独占、PMU或多核竞争证据；
[#35](https://github.com/nazozero/nazo-state/issues/35)仍是未通过的正式硬件门。
逐操作直方图包含时钟开销，未实例化durable提交链。**尚未证明超越Kevy Embedded、
Redis或Valkey。** 不修改F分支，不合并main，不强制融合Q/F/P的历史结构。
