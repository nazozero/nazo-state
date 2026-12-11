# Tracking 首轮审计判断

## 结论

本轮真实运行完整、收据一致，11 个场景均通过预先声明的中位数 A/A 门、最小时间及样本门。它支持继续把 tracking completion 作为独立候选，**目前不足以宣称稳定全链路性能收益或完整帕累托改善**。最强的 peer/TCP4/P16/RESP2 六对方向一致，但自身 A/A 的变化仍大于候选效应。普通 none 控制有多数轻微回退，需保留。

原 run 为 `48767846324`、job `149924037368`，精确研究提交 `a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19`。原 ZIP SHA-256 为 `4062f8a74072e56bf5f4242df40fb5a501973a517553db22640081fdb9b001a0`。这里没有编译、启动服务、性能负载、修改原研究或生产文件，也没有发表 GitHub 评论。

## 独立核验

通用离线脚本完成 599,567 项一致性检查，无发现不一致；其脚本没有导入或运行研究代码。额外 `summarize.py` 独立重算 88 条 A/A 和 132 条 A/B：700 个客户端测量、7,662,422 个完整批次、86,918,312 条命令。逐客户端和汇总的直方图数量、最近秩 P50/P99、命令数、客户端 CPU 原始差值及服务+客户端总 CPU 恒等式均匹配。40 条性能持久化行均保留实际 SIGKILL 后重开通过记录。

父版 `3207c15d` 与候选 `9e426c48` 的绝对 source/target 路径一致；Rust 1.100.0、完整 core 8 feature/service 5 feature、O3/LTO-off/debug0/CGU128 的合同一致。core rlib 的记录 SHA 两侧均为 `882b8bcbed9fcf2ef25167e3bdda0294d47933d4a0f93f44ad36dcb99bb593a9`。139 项冻结 artifact 收据中，仅 service rlib 与 server 两项变化，其余 137 项相同。server 尺寸 75,770,032→75,770,096B，增加 64B；这里审查的是远端计算的收据链，未上传 ELF，不能说本地重新 hash 了 ELF。

父/候选的网络 101 与 tracking TCP 45 个 fixture case 均完整通过；其中启动 case 也计入这两个 case 总数，不能把它们全称为独立行为断言。三个 wire 定向测试各实际执行 1 项。

## 收益与反面

`peer-tcp4-p16-resp2` 的 A/B 吞吐成对比值为 1.17714、1.00916、1.00697、1.02012、1.03107、1.02526，中位 1.02269；服务 CPU 中位 0.97801、客户端 CPU 0.99959、两者总 CPU 0.98241、批次 P99 0.97674，吞吐/服务 CPU/P99 六对均向好。候选在这轮没有将观察到的服务 CPU 节约转到客户端。

但是同一场景 A/A 吞吐四对为 0.95022、1.05050、1.08418、1.02948，中位 1.03999；A/A 服务 CPU 中位 0.96194，P99 中位 0.95009。原先阈值是**中位数门**，所以该格确实通过；这不等于每一对稳定，也不能据此把较小的 A/B 差异签成已超过噪声。未扣除 A/A 偏差，也未删除 A/B 的 1.17714 大幅变化。

`none-tcp4-p16-resp2` 吞吐中位 0.99209，六对中五对下降；服务 CPU 1.00533、总 CPU 1.00504、P99 1.00750。`mixed50-none` 吞吐 0.99421、服务 CPU 1.00411。它们幅度不大，仍处在本轮观测噪声量级，但不能从报告中去掉，更不能把全功能普通命令写成无回退。

`self` 两格分别约 0.99676/0.99883 吞吐，没有可证明的收益或显著退化。`peer` RESP3 四客户端格约 1.00956 吞吐、0.99271 服务 CPU，四对同向、两对反向。`mixed50-peer` 和 Write mixed50 接近 1。全表及每角色绝对中位数见 `table.md`，全部每对值和所有 CPU/内存指标见 `summary.json`。

Sync mixed50 吞吐中位 1.02050，同时服务 CPU 1.01088、总 CPU 1.00479，不能写成全指标改善。P99 中位 0.90265，但 A/A P99 四对 0.78267、0.95537、0.75440、1.39964；A/B 也有两对 P99 回退到 1.33300/1.19981。该格每客户端恰好 1,000 批，耗时约 1.51–1.78s，达到了原最小门，却不足以支撑稳定极端尾延迟判断。

本轮 RSS/PSS 没有统一下降。PSS 的小幅变化多数仅几十到几百 KiB，不能归因于候选；源码没有新增或删除常驻 tracking 状态。

## 实际资源及测量范围

runner 广告 4 logical CPU，但只有两个物理 sibling group：0–1、2–3。所有角色 server affinity 为 `[0]`，client affinity 为 `[2]`，四个 Rust 客户端共享一个物理核心。

单 reactor 结论来自冻结源码和记录的启动亲和性，而不是逐样本线程清单：`runtime/run.py::server` 在 exec 前调用 `sched_setaffinity`；`admission::serve` 由 `available_parallelism().min(maxclients)` 决定 count，count=1 时直接进入 `reactor::serve`。Write/write-group 本身也直接使用一个 reactor。`Persisted::open` 只在 workers>1 时实例化跨 worker `SyncGroup`，故本轮 sync-group 保留 grouped pipeline，却没有跨 worker SyncGroup。

这轮 TCP4 是四连接并发，不是四个服务端 reactor，不能证明候选移除跨 reactor Hub 争用后的伸缩收益。四客户端命令量也并非等分；一些格最少/最多客户端命令量约为 0.5，汇总 P99 按实际批次数加权。每个客户端直方图均保留；没有用四个客户端 CPS 相加替代协调墙钟吞吐。

服务端原始 before/after CPU counter 与 TCP4 wall 起止没有持久化。审计能独立相减客户端原始 counter，核查服务记录值和总量恒等式；不能声称从原始端点重算服务 CPU 或协调墙钟。这里的总 CPU 仅服务与四个被测 Rust 客户端，不含 Python 协调者、spectator 和全系统。P99 是闭环完整批次延迟，无开放到达模型或 coordinated-omission 修正。

## 建议下一步

只对 tracking 的具体未决问题做定向验证：none/peer/self 的 TCP4 P16、peer RESP3，以及 Write/Sync 的实际反面；使用更长测量窗口，维持同 ELF A/A 与原样完整配对，不自动重试到绿。若要归因跨 reactor 共享锁，必须真实启动多个 reactor，记录线程名/TID及亲和性；优先使用可独占的多物理核心窗口。若只能用低核 SMT，明确声明 server/client sibling 关系，保留同一几何的控制，不能当成四物理核扩展实验。

已有正确性因果反例仍然成立：inactive record 无需等待其他客户端持有的 Hub mutex。A 可以独立审查这项去耦的正确性和架构价值，但本轮性能结论应保持待定，不把上述机制事实改写成已经证明的稳定百分比收益。
