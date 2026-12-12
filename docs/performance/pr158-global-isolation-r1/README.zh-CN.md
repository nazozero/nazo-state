# PR #158：全局性能隔离研究的已完成对照

**任务继续，尚未消除相对 main 的实质性回退。本提交只保存已经完成独立原始复核的结果，不采用下列性能候选，也不表示 PR 可合并。** 每一组均保留两个父本观测和所有配对结果；不会只展示有利指标。

## 当前判断

| 独立方向 | 已完成测量 | 采用判断 | 主要边界 |
|---|---:|---|---|
| 原生 singleton 写入路径 | 378 个普通窗口，另有 162 个 fresh main 对照窗口 | 未采用 | 原生 SET/MIX50 改善仍伴随 TCP MIX50、PUSH、Commands HASH50 退化；相对 main 的 SET/NX/小队列仍明显落后。 |
| 服务桥接改动 | 297 个窗口 | 未采用 | TCP4 SET 及 Request 大队列 CPU/P99 有重复不利结果；Native 二进制相同，不把 A/A 称为优化。 |
| Search 元数据准入薄入口 | 378 个窗口 | 未采用 | TCP4 MIX50、Commands GET、Request NX 与 PUSH 尾延迟出现重复退化；更薄的源码入口未等价于更好的实际生成代码。 |
| Lua EVALSHA 名称复用 | 144 个窗口 | 不采用此微优化 | 全部达到样本门槛；没有热指标在三轮同时优于两个父本，TCP4 FCALL 和 Commands KV 尾延迟存在一致不利结果。 |

这些窗口不能跨组汇总成一个性能提升百分比。来源、构建、工作负载、CPU/P99 范围、首次使用成本及不覆盖的合同都在各自报告中。所有候选使用完整默认功能正常构建；编译期减功能门仅用于语义/资源边界验证，没有被当作这里的性能证据。

## 必须继续解决的 main 差距

冻结 main 为 `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`；本证据提交的 PR 父本为 `493ae079bae68d83fcee81c67a25ab261b977554`。两个 ref 在提交准备时再次读取，PR 仍 open、unmerged。下面是 **c776 基底的独立原生候选** 相对同合同 fresh main 的结果，不能改称最新 PR 组合版本的实测。

该候选原生 SET 相对两个 main 观测，三 block 配对比值中位数 QPS -51.34% / -50.05%，CPU/op +105.40% / +100.26%，P99 +197.61% / +179.43%；NX QPS -39.71% / -39.40%，小队列 QPS -45.74% / -47.20%。同时保留 PUSH 和大队列的有效改善，不把已经有效的实现整体回退。当前证据明确不满足结束任务的条件。

## 文件与复核范围

- [原生路径与 main 完整报告](native-put-and-main/REPORT.zh-CN.md)，以及所有逐轮指标 `round-effects.csv`。
- [服务桥接完整报告](bridge/REPORT.zh-CN.md)，以及 `all-paired-metrics.csv`。
- [Search 元数据准入完整报告](metadata/REPORT.zh-CN.md)，以及 `all-paired-metrics.csv`。
- [Lua 144 窗口完整报告](lua-evalsha/REPORT.zh-CN.md)，以及全部 31 指标的 `all-paired-metrics.csv`。

这里保存报告、完整配对数值、校验收据和来源索引。原始进程日志、直方图、执行器与源快照仍在研究工作区；本目录并非包含所有原始字节的独立重放包。远端正常构建 artifact 的具体 run、源叶和散列由报告绑定。压缩 ELF 有期限；缓存释放不等于删除原始测量结果，也不能声称远端永远可用。

原报告保持逐字不变，所以其中历史可用性陈述需要结合附录读取。Bridge 的 `availability-r2/availability-addendum.json`、Metadata 的 `availability-r30-r31-addendum.*` 与 Lua 的 `availability-r32.json` 记录实际缓存状态。Metadata 的首次回收 R29 在比较处退出，未删除文件；R30/R31 是修正后的独立成功回收。Commands 首轮执行退出 120、reader 首次路径错误及重试都在原报告保留，未被改成成功运行。

## 正在继续的架构验证

独立候选继续检查：Lua worker 首次使用时初始化、存储 usage 组件维护、将 cacheline 对齐放到分片及快照实际所有者、Tracking 未启用入口，以及 TimeSeries 路径。它们的 source gate、实际正常构建、性能证据与组合验证分别判断；不能叠加未验证收益。

下一阶段继续覆盖未启用与已启用能力、TCP/嵌入式、并发读写/尾延迟、TTL、百万键、内存增长与回收，以及 Write/Sync 的既有持久化保证。最终仍需最新 main 与最终组合 head 的完整性能和正确性复核；不另开 PR，不合并。
