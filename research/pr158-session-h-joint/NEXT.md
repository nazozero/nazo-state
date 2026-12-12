# 下一组预设 · 2026-12-12 17:39 UTC，655

J4 换到 A 的 H3 组合 f8528fa4f3557bde7b89352c5254baedbc622367（hbase），绝不把 3737 单项测量直接赋给该组合。A 保留最终整合决定。锁定默认 cargo build --locked --release -p nazo-state-server，连接命令和嵌入式驱动链接同次构建。只改观测和参数准备。

- tally 只将原有 calls 改为无直方图样本数。在读统计本来就有的逐桶循环里恢复总数。独立统计每条命令时间、错误和拒绝。用即时读取、跨切换、多写者、重置和旧测试约束，统计查询也要测。
- inline8 只在 flat 的基础上对偏移使用现有 SmallVec，同 pipeline 的 8 项内联，其余溢出。保留原始 argv 范围及非连续输入合同，测试大参数、排队后复用及 Write/Sync 重开。
- pack 叠加 flat、tally、A 的 tick。flow 再以同一个探针贯穿普通直接执行。压测和测试必须比较实物。在两个组合间检查误差、拒绝、嵌套观察、监控及读写差别。
- 服务同时列出主线及 PR 产品控制，前者无 EmbeddedCommands。TCP 用 J1 八格，嵌入式用 J2 的 short / large，加相同可执行程序的自对照，三次乱序及逆序。优先判定 64 B GET/SET、MGET4、混合，保留 4 KiB 单人 request GET 批尾反例。维护及观测工作独立披露。

目标是消掉实际工作并在完整操作上获益。既不以关闭统计作采用臂，也不以单一方向判决。优先复核超过自对照绝对偏移和 5%、且六对至少五对同向的不利项；即使未达到筛选线也保留原始结果。区分 CPU、尾部、内存和吞吐。反向项有独立对照时才归因。无综合收益的机制不进入建议组合；不在看过结果后追加相同轮次找过线点。

## J5 · 2026-12-12 18:22 UTC，655，构建阶段

固定 hbase 和 J4 的 flow。neat 用单次分配、时钟和探针复用，移除 tally。self 与 neat 指向同一个文件。settled 在确认 tracking 没有待处理读取时避开空的提交与取消，awake 再分离未开启跟踪的 read 分支。leanlog 从 neat 出发缩短慢日志查询临界区，检查强制写入、读回和清空全部成本。grain 在同一 OS 线程的极短窗口复用 CPU 估计起点，仅用于成本对照，时间区间和实例隔离边界变化使它不能直接采用。

沿用 J4 口径，默认 TCP 八格、嵌入式 short、独立命令驱动均测八臂，large 移除 flow、settled。增加真实 CLIENT TRACKING NOLOOP 开启后的 GET、MGET 和混合，对照 neat、self、settled、awake、hbase。强制慢日志与关闭对照测 neat、self、leanlog。观测读取测 neat、self、flow、awake。采取事先生成顺序的六轮反向配对。不以多改动组合证明某一项单独收益，严格保留跟踪、错误、直方图、重置、内存及读回开销。
