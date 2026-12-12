# TS R6 活跃 TimeSeries：observer R4 完整 27 窗口实际报告

本轮 27/27 窗口及独立原始回放均实际 exit 0，所有拥有的服务、客户端和 worker 已收回。B/C 条件的 KV 端到端 P99 中位改善约 96%；服务端 CPU 明显下降，但客户端 CPU 在 B/C 的全部三块、相对于两个父本都增加。把已测服务端与客户端相加，B 的 CPU 中位下降约 32%，C 约 20–23%，不能把约 73–77% 的服务端下降说成整条链路的总成本下降。
A 的延迟和 CPU 方向不一致；C 仍有 service-only P99 不利项，控制命令也不是全面改善。此结果只支持下述固定负载和冻结 c776/ec86 对照。普通未使用路径的 378 窗口负项、旧实验的 service P99 负项和原 observer 21/6 失败轮全部保留；本报告不作全局采用或任务完成结论。

## 身份、合同与本报告复算范围

- 父本 `c776ac89d4a645539c3fa47358a83733aeb9d73c`；候选 `ec86cb65ba8d9733c42106495a9ace0e43ab317e`。正常构建 helper `0030ed83d44f147963fa3fa2c663ad7f94fbe662`，原 Actions run `48944076503`，full/default、O3、CGU1、ThinLTO、debug1。p0/p1 是同一父本 ELF 和同一实际 inode。未用后来的 PR head 冒名。
- 每条件 A/B/C × 3 块 × p0/c0/p1，总 27 个固定 30 秒窗口；各块顺序依次为 p0,c0,p1；p1,p0,c0；c0,p1,p0。每窗恰好 60,000 个全局固定到达槽，2,000/s，80/20 GET/SET，64 键按键固定分给 3 个 FIFO lane；每 lane 数量 20,538 / 19,880 / 19,582，三 lane 并集与每键顺序实际回放。
- 每节点默认 3 个 reactor，peer CPU 0–2，coordinator 3–5，KV/控制 CPU6，TS/witness observer/orchestrator CPU7；根控制与本次报告 CPU8。双方 128 系列 × 128 样本、COUNT128、同 label/ACL/AUTH→SELECT DB0/TTL 和精确响应合同。
- B/C 每窗 120 个 TS 槽，4/s，最多一个在途；忙则保留 missed_busy，不突发补发、不延长窗口。C 另外固定每种 PING/CLIENT ID/BLPOP20ms 各 1,000 样本及 32 次 PAUSE WRITE 循环。A 也已完成 TS setup、preflight 和固定六次 witness 查询，因此不是 never-TS 冷启动实验。

根独立 reader 已逐个重放 1,026 个原始文件（364,954,966 B）、1,620,000 原始 lane 行与同数 union 行，核验协议/逐键 FIFO/排程/归属/资源/生命周期。本报告另外读取小型 audit、paired JSON、执行回执和源码，重新计算原 58 个指标系列全部 174 个按块配对行、348 个候选对父本比较，并逐数与原 reader 对照；原指标的 71 个不利比较全部保留。新增总 CPU、分进程 CPU、P50/max 等明确列在 CSV 的 additional-explicit-accounting 范围，合计 342 配对行，不能将指标行数当独立统计重复。没有再次读取 365 MB raw、没有重哈希 ELF/ZIP、没有新产品执行。

KV 每格 60,000 全部正确且在固定 drain 内完成；30 秒内完成数为 59995–60000，即 1999.833–2000.000/s。这里测的是固定 offered-load 下响应与干扰，不是最大吞吐。nearest-rank P99 每格使用 60,000 个 KV 样本；arrival→send queue、send→complete service 和 arrival→complete e2e 分开计算，P99 之间不能相减。

## KV 延迟、CPU：每块原值与成对变化

每个三元值均为 **p0 / c0 / p1**。延迟单位 ms，CPU 是窗口采样间 CPU 秒。

| 条件/块 | KV e2e P99 | KV queue P99 | KV service P99 | 服务+客户端 CPU s |
|---|---|---|---|---|
| A0 | 2.024 / 7.152 / 3.220 | 1.518 / 6.532 / 2.579 | 0.506 / 0.478 / 0.526 | 4.49 / 4.87 / 4.57 |
| A1 | 3.030 / 1.861 / 3.910 | 2.491 / 1.311 / 3.143 | 0.614 / 0.506 / 0.774 | 5.22 / 4.41 / 5.09 |
| A2 | 1.707 / 2.478 / 2.574 | 1.173 / 1.983 / 1.961 | 0.395 / 0.720 / 0.550 | 4.52 / 4.95 / 4.85 |
| B0 | 101.931 / 3.924 / 97.256 | 100.567 / 3.156 / 95.803 | 0.968 / 0.819 / 1.198 | 25.54 / 17.17 / 25.41 |
| B1 | 91.520 / 6.150 / 101.646 | 90.141 / 5.619 / 100.220 | 1.116 / 0.670 / 1.278 | 25.77 / 17.35 / 27.01 |
| B2 | 95.815 / 2.530 / 101.626 | 94.390 / 1.938 / 100.137 | 0.835 / 0.738 / 0.946 | 26.59 / 17.75 / 25.34 |
| C0 | 102.919 / 3.424 / 95.607 | 101.305 / 2.396 / 94.104 | 1.681 / 0.784 / 1.506 | 26.82 / 19.04 / 27.25 |
| C1 | 109.953 / 4.026 / 111.207 | 108.490 / 3.020 / 109.487 | 1.178 / 0.844 / 1.190 | 26.81 / 20.60 / 25.85 |
| C2 | 98.215 / 9.246 / 120.911 | 96.730 / 8.228 / 119.390 | 1.165 / 1.410 / 1.685 | 25.81 / 22.90 / 25.23 |

以下为逐块比例的三块中位数，未先池化。负数表示该成本/延迟下降；不利数为 6 次 c0 对单个父本比较中严格变差的次数，不作显著性检验。

| 条件 | 指标 | c0/p0 | c0/p1 | 父本 A/A：p1/p0 | 不利数 |
|---|---|---|---|---|---|
| A | KV e2e P99 | +45.18% | -3.76% | +50.85% | 3/6 |
| A | KV queue P99 | +69.12% | +1.12% | +67.24% | 4/6 |
| A | KV service P99 | -5.61% | -9.22% | +25.95% | 2/6 |
| A | 服务 CPU | +6.88% | -2.10% | +9.17% | 3/6 |
| A | 客户端 CPU | +7.95% | +6.07% | +0.84% | 4/6 |
| A | 服务+客户端 CPU | +8.46% | +2.06% | +1.78% | 4/6 |
| B | KV e2e P99 | -96.15% | -95.97% | +6.07% | 0/6 |
| B | KV queue P99 | -96.86% | -96.71% | +6.09% | 0/6 |
| B | KV service P99 | -15.36% | -31.61% | +14.56% | 0/6 |
| B | 服务 CPU | -76.97% | -76.41% | -2.46% | 0/6 |
| B | 客户端 CPU | +11.67% | +14.29% | +1.65% | 6/6 |
| B | 服务+客户端 CPU | -32.77% | -32.43% | -0.51% | 0/6 |
| C | KV e2e P99 | -96.34% | -96.38% | +1.14% | 0/6 |
| C | KV queue P99 | -97.22% | -97.24% | +0.92% | 0/6 |
| C | KV service P99 | -28.32% | -29.05% | +1.02% | 1/6 |
| C | 服务 CPU | -73.12% | -72.37% | -1.13% | 0/6 |
| C | 客户端 CPU | +20.48% | +25.93% | -3.55% | 6/6 |
| C | 服务+客户端 CPU | -23.16% | -20.31% | -2.25% | 0/6 |

A 的 e2e P99：块0相对于两父本均更差，块2相对于 p0 更差；A service P99 块2相对于 p0/p1 为 +82.21% / +30.95%。C 块2整体 service P99 对 p0 为 +21.00%；此外 B lane0 及 C 三 lane 各有一个 service P99 单父本负项。所有 lane 原值和逐块 A/A 保存在 CSV。A 的 e2e 父本 A/A 三块分别 +59.10%, +29.03%, +50.85%，不能把这类波动作候选修正因子。

## CPU 成本没有只算服务端

| 条件/块 | peer CPU s p0/c0/p1 | coordinator CPU s | 所有已测客户端 CPU s | 其中 TS worker CPU s |
|---|---|---|---|---|
| A0 | 2.07 / 2.25 / 2.13 | 0.03 / 0.04 / 0.03 | 2.39 / 2.58 / 2.41 | 0.00 / 0.00 / 0.00 |
| A1 | 2.18 / 2.07 / 2.37 | 0.03 / 0.02 / 0.05 | 3.01 / 2.32 / 2.67 | 0.00 / 0.00 / 0.00 |
| A2 | 2.16 / 2.30 / 2.35 | 0.02 / 0.03 / 0.03 | 2.34 / 2.62 / 2.47 | 0.00 / 0.00 / 0.00 |
| B0 | 12.26 / 2.52 / 11.89 | 1.16 / 0.57 / 1.20 | 12.12 / 14.08 / 12.32 | 10.08 / 11.47 / 10.17 |
| B1 | 11.78 / 2.43 / 12.53 | 1.14 / 0.57 / 1.13 | 12.85 / 14.35 / 13.35 | 10.87 / 11.84 / 11.15 |
| B2 | 11.96 / 2.36 / 11.47 | 1.17 / 0.61 / 1.12 | 13.46 / 14.78 / 12.75 | 11.36 / 12.20 / 10.64 |
| C0 | 12.13 / 2.66 / 11.98 | 1.13 / 0.60 / 1.13 | 13.56 / 15.78 / 14.14 | 11.00 / 12.59 / 11.46 |
| C1 | 11.45 / 2.73 / 11.04 | 1.05 / 0.63 / 1.12 | 14.31 / 17.24 / 13.69 | 11.56 / 13.92 / 11.06 |
| C2 | 10.40 / 3.31 / 10.42 | 1.06 / 0.64 / 0.97 | 14.35 / 18.95 / 13.84 | 11.58 / 14.88 / 10.75 |

客户端合计包含三个 KV lane、orchestrator，以及 B/C 的 TS worker、C 的 controls/pause worker；所有分项都在 27-cells.csv。TS worker 还执行公开回复读取、解码和精确校验，候选完成更多查询时这部分实际工作也不同。本报告没有把新增客户端成本归因成已证明的产品成本转移，也没有将其漏记。CPU 取 31 次约每秒 /proc process 采样的首末 utime+stime 差，100Hz（10ms 粒度）；按进程累计，包含其线程。不同进程采样时刻并非原子同刻。

上述合计只覆盖固定窗口首末采样间，不包含 setup、归属 witness、35秒以内的 drain 尾部、最终校验/退出、外层 owner/root 和离线回放开销。预检 witness 观察另留记录：27 格逻辑扫描合计 CPU 2.350070 秒、wall 2.544280 秒，不混进 30 秒总量，也不称全生命周期总 CPU。

## TS 固定槽、完成数与控制路径

| 条件/块 | scheduled p0/c0/p1 | exact completed | missed_busy |
|---|---|---|---|
| B0 | 120 / 120 / 120 | 112 / 120 / 115 | 8 / 0 / 5 |
| B1 | 120 / 120 / 120 | 116 / 119 / 114 | 4 / 1 / 6 |
| B2 | 120 / 120 / 120 | 113 / 118 / 105 | 7 / 2 / 15 |
| C0 | 120 / 120 / 120 | 110 / 120 / 112 | 10 / 0 / 8 |
| C1 | 120 / 120 / 120 | 97 / 118 / 103 | 23 / 2 / 17 |
| C2 | 120 / 120 / 120 | 96 / 116 / 82 | 24 / 4 / 38 |

这些完成数差异属于同一预定 offered schedule 的实际结果。没有把 missed 槽算成成功吞吐、没有闭环改变 offered 数量；候选也有 missed 槽。每格 TS 只有最多120个样本，故不计算或宣称 TS P99。原始 event checkpoint 与最终 slot 行已由独立 reader 对照。

| 控制命令 | P99口径 | c0/p0 | c0/p1 | 父本 A/A | 不利数 |
|---|---|---|---|---|---|
| PING | service | +33.76% | -13.97% | -12.48% | 3/6 |
| PING | end_to_end | -97.30% | -95.42% | -35.38% | 0/6 |
| CLIENT_ID | service | -12.54% | +2.21% | -1.66% | 3/6 |
| CLIENT_ID | end_to_end | -97.27% | -95.37% | -35.37% | 0/6 |
| BLPOP_20MS | service | -81.57% | -80.61% | -2.72% | 0/6 |
| BLPOP_20MS | end_to_end | -91.74% | -86.69% | -33.81% | 0/6 |

每个 C 格、每种控制命令恰好 1,000 个正确样本；三种调用按固定串行顺序执行，e2e 包含该控制流的排队。PING service P99 的 6 次比较有3次不利，CLIENT ID也有3次，不能从 e2e 大幅下降推断每条命令执行延迟均改善。BLPOP 实际至少19ms并返回预定 null array，保留20ms名义超时语义。32次 PAUSE WRITE 都实际验证暂停ACK、旧值、写仍未ready、UNPAUSE ACK、新值与写ACK，并在原5秒自动截止之前解除；32个样本只报 max，候选三块 max 为 13.962 ms, 40.902 ms, 34.117 ms，不报 PAUSE P99。C 存在主动暂停，不冒充 B 的纯 TS 干扰公平性。

## 采样内存、线程与观察器实际边界

| 条件 | 指标 | c0/p0 | c0/p1 | 父本 A/A | 不利数 |
|---|---|---|---|---|---|
| A | 双服务采样RSS峰值 | -27.15% | -28.10% | +1.33% | 0/6 |
| A | 双服务采样PSS峰值 | -32.80% | -32.14% | -0.97% | 0/6 |
| B | 双服务采样RSS峰值 | -26.26% | -26.26% | +0.00% | 0/6 |
| B | 双服务采样PSS峰值 | -35.49% | -34.69% | -1.23% | 0/6 |
| C | 双服务采样RSS峰值 | -27.96% | -27.86% | -1.65% | 0/6 |
| C | 双服务采样PSS峰值 | -37.22% | -34.26% | -3.01% | 0/6 |

RSS/PSS 数值按原 31 次 process snapshot 的同次双服务合计取最大，全部保留，不能称真实生命周期高水位；本轮没有 Anonymous/file-backed 分拆，不能把 RSS/PSS 下降归因于匿名分配减少。已有同 ELF 不同文件驻留状态反例不能作为数值校正因子。线程采样峰值由 audit 实际集合生成并断言：A 两臂均14，B/C两臂均15；不是零线程、零分配或持续 census 结论。独立 never-TS 9格 cold census 另报，不能用 A 代替。

81 个 READY KV socket→epoll→reactor TID 证明实际覆盖每窗 peer 三 reactor。固定六次 witness 查询/格共162次均精确成功，其中137次取得完整远端双端tuple+来源PID FD+epoll前后inode证明（p0=53，c0=30，p1=54）。未捕获的25次不是查询失败：13次缺少同一 TCP 读取中的精确双端配对，12次缺来源PID持有FD证明；不能一概推断连接关闭，更不能虚构owner。每格至少一个完整远端证明已经过原门槛，观测是非原子的，不能把预检 owner 推广成所有 timed TS 连接的逐请求归属。

R4 新观察策略实际保留12次单 task ENOENT/ESRCH 瞬态：B-1-c0=3, B-2-c0=1, C-0-c0=4, C-1-c0=1, C-2-c0=3。原必需 reactor/PID错误仍硬失败。READY、witness前端、drain后KV及 timed-worker 前端连接共243次 socket proof 尝试；全部一次成功，实际额外重试0，固定预算仍是 timed worker最多3次、间隔5ms、严格早于start−500ms，其他连接一次。远端短连接观察另有 42275 次逻辑poll、126906 次fdinfo读取、189 次TCP流式读取；最长单逻辑poll wall 31.533 ms。不能把这些计时外观察成本描述成无成本。

全部54服务、81 KV客户端、36 timed worker和27 witness worker均由独立reader核验实际wait/reap；outer exit0、quiescent、无signal升级或timeout。跨时钟offset漂移原值 −1092…−580 ns。最终GET/DUMP/TTL/PING真实检查由冻结runner/client的final_valid和正常退出支持；没有伪称另存全套最终wire transcript。原 21 complete / 6 incomplete 失败轮完整保留，本次是独立全部27格新运行，不拼接旧成功格。

## 可复核文件与剩余工作

- 完整独立 raw 结论：[audit.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-independent/audit.json)；全 raw SHA 清单：[raw-inventory.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-independent/raw-inventory.json)；实际 reader exit：[root-replay-invocation.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-full-run/root-replay-invocation.json)。
- 本次复算入口 [aggregate_report.py](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-report/aggregate_report.py)；逐格成本 [27-cells.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-report/27-cells.csv)；所有配对和 A/A [all-paired-metrics.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-report/all-paired-metrics.csv)；全部单父本比较 [all-individual-comparisons.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-report/all-individual-comparisons.csv)；所有不利项 [all-adverse-comparisons.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-report/all-adverse-comparisons.csv)。
- 普通路径负项：[REPORT.zh-CN.md](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/REPORT.zh-CN.md)；never-TS边界：[REPORT.zh-CN.md](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-report/REPORT.zh-CN.md)。

复现本小报告：`taskset -c 8 python3 /workspace/scratch/9b095fa4a08b/ts-native-r6-active-observer-r4-report/aggregate_report.py`。原始完整回放的准确命令保存在 root-replay-invocation.json；它需要读取365 MB raw，应由根协调I/O，不能把本报告小复算当成再次原始回放。嵌入式TS的公开command/request性能18格尚未执行；新的研究helper已单独发布，编译与结果仍待实际审计。本轮活跃改善不能替代嵌入式入口、最新组合及普通路径性能闭环。
