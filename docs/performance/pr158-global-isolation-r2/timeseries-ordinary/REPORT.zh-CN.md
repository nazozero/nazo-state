# R6 原生 TimeSeries：普通路径 378 cell 实际结果

**四个普通 Memory 表面均完成并通过其独立原始审计，汇总计数一致；结果存在多项重复不利方向，尚不能接受“普通路径无实质性回退”或帕累托优势。Native 两臂是完全相同的 ELF，其变化只能作为 A/A 反例，不能归因于 TS 优化。**

本报告独立重算已关闭实验的 runs.jsonl、实际顺序、owner 回执、数值 CPU/内存字段及全部配对 CSV。原始直方图、协议结果和进程收尾已经由独立 raw reader 完整检查；这里保留它们的来源与哈希，没有用本汇总替代 raw reader，也没有再次读取大 ELF/ZIP、重新扫描 hist 或运行产品。

## 身份、完成数与原始审计

固定 parent `c776ac89d4a645539c3fa47358a83733aeb9d73c` / tree `a3f328bb3c94eb1d1337841874361bf4d675f60d`，候选 `ec86cb65ba8d9733c42106495a9ace0e43ab317e` / tree `d318b840bc25ed1d5470937a35405b0c2b89e083`。正常 helper 为 `0030ed83d44f147963fa3fa2c663ad7f94fbe662`，run `48944076503`；两 artifact ID 为 `16604751537` / `16605165263`。正常 full、O3、CGU1、ThinLTO、debug1，未关闭可选功能。正常产物的完整正文、实际 producer/profile/features/exit 已在 [normal 独立报告](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-audit-kit/normal-audit/REPORT.zh-CN.md) 中核验；本报告没有重新哈希未归档 rlib。

该身份不等于后续 PR head；它也不是 main 对照。p0/p1 复用同一 parent ELF 与 inode，实际执行顺序按原 seed158 保存，不能把所有块描述为固定先 p0、后 c0、再 p1。跨臂 inode、文件页状态或物理核隔离不作等价推断。

| 表面 | cell | client / histogram | 合同内命令 | batch | 配对指标 / 逐父本比较 | 不利逐父本比较 | 独立原始审计 |
|---|---:|---:|---:|---:|---:|---:|---|
| native | 81 | 81 | 489,672,592 | 27,960,816 | 189 / 378 | 172 | [audit.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-independent/native/audit.json) |
| tcp | 135 | 297 | 70,454,848 | 3,971,981 | 315 / 630 | 321 | [audit.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-independent/tcp/audit.json) |
| commands | 81 | 81 | 50,762,880 | 2,630,243 | 189 / 378 | 208 | [audit.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-independent/commands/audit.json) |
| request | 81 | 81 | 55,390,864 | 2,887,821 | 189 / 378 | 210 | [audit.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-independent/request/audit.json) |
| 合计（仅覆盖计数） | 378 | 540 | 666,281,184 | 37,450,861 | 882 / 1,764 | 911 | 四表面各自闭合 |

540 份 histogram 共 5,828,631 B。各 client 均满足原 500 ms 目标与至少 1,000 batch；实际最小 batch 数为 Native 27,905、TCP 4,419、Commands 7,993、Request 8,218。1,764 条比较中的 911 条不利包含相关指标与同一 block 的两个 parent，不能当成 911 个独立统计事件。命令总数或吞吐也不跨表面池化成总体性能值。

四个 outer owner 均 complete、exit 0、waited/quiescent，无 timeout、interruption 或升级信号；原 runner 与 raw reader 均保留 378 个 final-state 和生命周期验证。完整原始清单、每 client 计数及每块结果保留在四个 independent 目录；本报告另核对每条 histogram 的已保存 bytes/SHA 与其原始清单一致，未声称本次又读取了 histogram 正文。

## 计量范围与读表方式

- 普通工作集为 64 个 key、8 B key、32 B value。scalar batch 16；queue batch 64。push 的 reset DEL 加 32 LPUSH 全部计时，原命令分母仍为 32，未改成另一合同。mixed20 / mixed50 是原驱动写比例，NX 为失败路径；所有真实命令与最终状态规则沿原 driver。
- P50/P99 是完整 batch 的 nearest-rank 上界，不能称为单命令尾延迟。TCP4 汇合四份完整 histogram 求分位，不能平均四个 P99；其 QPS 分母是保存的 coordinator wall interval，没有另存 raw 单调时钟端点。
- TCP/TCP4 的 CPU/命令和 RSS/PSS 仅覆盖服务进程；TCP client 与 orchestrator CPU 未计入，不能推出总系统 CPU 节省。Native、Commands、Request 覆盖整个嵌入式 driver，包括产品、回复核验与 histogram 成本。
- RSS/PSS 为 after-barrier 观察；VmHWM 字段也按原合同取 after 值。没有本面板的 Anonymous、heap、allocation 或连续线程普查；Cold census 与历史同 body/不同文件状态反例不用于修正这些普通内存值。
- 只有 Memory。未测 Write/Sync/reopen 或主动 TS 调用。Commands 和 Request 用同一 control-commands ELF，原 runner 通过 COMMAND_API 选择不同公开入口；没有单独保存每进程环境快照，身份依据原执行源、保存 surface、真实 argv/结果与退出记录。Native 不能替代这两个入口。

以下每格均为“c0 相对 p0 的三个逐块百分比中位数 / c0 相对 p1 的三个逐块百分比中位数”。QPS 越高越好，其余越低越好。最后一列为三个块中同时劣于两个 parent 的块数，不是置信度或显著性。原逐块 c0/√(p0·p1)、三块几何均值、全部绝对值和逐父本数据均另存 CSV，不拿它们互换。

## TCP 与 TCP4

TCP mixed20 / mixed50 的 QPS 均在 2/3 块同时低于双 parent；mixed50 的中位变化为 −9.54% / −7.14%，CPU/命令为 +7.49% / +9.49%。GET 的 QPS 中位为正，但其 batch P99 在 2/3 块同时更差（+15.46% / +6.05%）。不能只保留吞吐改善而略去尾延迟。

### 单 client TCP

| 工作负载 | QPS % | batch P99 % | CPU/命令 % | RSS % | PSS % | 双父本同向不利块：QPS / P99 / CPU |
|---|---:|---:|---:|---:|---:|---:|
| get | +4.90 / +1.22 | +15.46 / +6.05 | -6.71 / +2.82 | -1.44 / -3.26 | -1.53 / -3.52 | 0 / 2 / 0 |
| set | +20.03 / +7.64 | -12.09 / +23.23 | -16.48 / -1.40 | +3.92 / +3.14 | +4.34 / +3.49 | 0 / 0 / 0 |
| mixed20 | -7.71 / -4.33 | +7.60 / -13.33 | +1.31 / +2.45 | +2.47 / -1.42 | +2.74 / -1.51 | 2 / 1 / 1 |
| mixed50 | -9.54 / -7.14 | +1.16 / -17.97 | +7.49 / +9.49 | -0.70 / +0.50 | -0.73 / +0.59 | 2 / 0 / 2 |
| nx_fail | -3.09 / +6.90 | -3.45 / -17.46 | -2.96 / -1.96 | +2.50 / +2.42 | +2.78 / +2.70 | 0 / 0 / 0 |
| hash50 | -5.57 / -4.23 | -13.07 / +9.92 | +9.49 / +2.93 | +1.06 / -1.34 | +1.20 / -1.42 | 1 / 1 / 1 |
| push | -4.67 / +0.44 | +11.22 / -2.78 | -2.52 / -5.04 | +0.41 / +0.49 | +0.49 / +0.57 | 1 / 1 / 0 |
| queue8 | -1.27 / +3.33 | +3.60 / +28.21 | -2.36 / -10.09 | -0.14 / -1.81 | -0.11 / -1.91 | 1 / 2 / 0 |
| queue8192 | +3.87 / -5.45 | -4.05 / -8.58 | -2.90 / +6.21 | +0.90 / +0.90 | +1.00 / +1.00 | 1 / 1 / 1 |

### 四 client TCP4

TCP4 mixed20 的 P99 在 2/3 块同时更差，中位 +25.85% / +10.40%；mixed50 的 QPS 中位 −6.11% / −2.42%，但只在一块同时劣于双 parent。SET、NX 与 hash50 也有局部有利结果，全部保留。

| 工作负载 | QPS % | batch P99 % | CPU/命令 % | RSS % | PSS % | 双父本同向不利块：QPS / P99 / CPU |
|---|---:|---:|---:|---:|---:|---:|
| get | -4.59 / +1.65 | +2.43 / +4.07 | +3.28 / -2.89 | -3.92 / +0.49 | -4.23 / +0.58 | 1 / 1 / 1 |
| set | -0.74 / +3.12 | -12.27 / -7.17 | -0.33 / -5.64 | +0.51 / +1.83 | +0.60 / +2.04 | 0 / 1 / 1 |
| mixed20 | +0.95 / +2.30 | +25.85 / +10.40 | -4.18 / -2.22 | -0.82 / +1.75 | -0.85 / +1.96 | 1 / 2 / 1 |
| mixed50 | -6.11 / -2.42 | +3.74 / -8.05 | +4.06 / +0.10 | -0.12 / +0.28 | -0.09 / +0.35 | 1 / 0 / 1 |
| nx_fail | +2.72 / +4.24 | -1.89 / -11.32 | -1.75 / +0.80 | -1.37 / -0.16 | -1.45 / -0.13 | 1 / 0 / 1 |
| hash50 | +3.62 / +1.14 | -3.44 / -8.80 | -6.20 / -1.37 | +1.64 / +2.16 | +1.82 / +2.38 | 1 / 0 / 1 |

内存不利不是只见于单次比较：单 client SET 与 NX-fail，以及 TCP4 hash50 的 RSS/PSS/VmHWM 在三个块均高于双 parent。它们是本次保存的驻留观测；本报告没有将其归因为匿名分配或某段新增源码。

## EmbeddedCommands.command

SET 的 QPS 中位 −10.39% / −3.33%，CPU/命令 +10.98% / +8.13%，两项均在 2/3 块同时不利；其 batch P99 在 **3/3 块**同时更差，中位 +13.40% / +16.28%。GET、push 和 queue8192 也有重复吞吐不利。GET 的 P99 更低与吞吐、CPU 更差并存，不能归并为单一改善。

| 工作负载 | QPS % | batch P99 % | CPU/命令 % | RSS % | PSS % | 双父本同向不利块：QPS / P99 / CPU |
|---|---:|---:|---:|---:|---:|---:|
| get | -3.81 / -2.21 | -7.24 / -22.97 | +3.83 / +2.17 | -0.19 / -0.96 | -0.22 / -1.07 | 2 / 0 / 2 |
| set | -10.39 / -3.33 | +13.40 / +16.28 | +10.98 / +8.13 | +0.54 / -1.01 | +0.60 / -1.12 | 2 / 3 / 2 |
| mixed20 | +4.86 / -0.77 | -7.03 / +0.84 | -3.56 / -0.70 | +0.53 / +0.48 | +0.59 / +0.54 | 1 / 0 / 0 |
| mixed50 | -3.37 / +8.65 | +8.71 / -12.86 | +3.37 / -8.06 | +1.32 / +1.28 | +1.46 / +1.42 | 1 / 0 / 1 |
| nx_fail | +0.59 / +0.25 | +4.82 / -8.29 | -0.52 / -0.25 | +2.05 / +0.53 | +2.27 / +0.59 | 1 / 1 / 1 |
| hash50 | +1.32 / +7.60 | -10.58 / -3.04 | -1.38 / -6.93 | -0.22 / +2.71 | -0.25 / +2.99 | 0 / 0 / 0 |
| push | -0.40 / -2.11 | +13.71 / +16.15 | +0.50 / +2.24 | -1.44 / -0.20 | -1.56 / -0.21 | 2 / 1 / 2 |
| queue8 | +0.79 / +1.00 | -2.60 / -9.24 | +0.89 / -0.01 | -0.17 / +0.52 | -0.19 / +0.57 | 0 / 0 / 1 |
| queue8192 | -2.99 / -1.64 | +0.32 / -4.44 | +4.72 / -0.45 | -0.17 / +0.92 | -0.19 / +0.99 | 2 / 0 / 1 |

## EmbeddedCommands.request

Request 的 SET、hash50、push、queue8 存在有利项；mixed50、NX-fail、queue8192 的 QPS、CPU 和 P99 则都在 2/3 块同时劣于双 parent。NX-fail 的 QPS 中位约 −6.31% / −6.31%；queue8192 为 −5.89% / −10.10%，CPU/命令 +6.37% / +7.39%，P99 +4.75% / +35.29%。这是不同于 command 的入口合同，不能用一个入口的结果抵消另一个入口。

| 工作负载 | QPS % | batch P99 % | CPU/命令 % | RSS % | PSS % | 双父本同向不利块：QPS / P99 / CPU |
|---|---:|---:|---:|---:|---:|---:|
| get | +0.54 / -0.98 | +1.82 / -13.65 | +1.57 / +0.81 | -0.96 / -0.20 | -1.06 / -0.22 | 1 / 1 / 2 |
| set | +3.83 / +4.52 | +60.22 / -3.70 | +0.44 / -4.27 | +0.59 / -0.24 | +0.65 / -0.27 | 0 / 1 / 0 |
| mixed20 | -1.03 / +1.44 | -3.50 / -34.63 | +1.03 / -1.28 | +0.05 / +0.05 | +0.05 / +0.05 | 1 / 0 / 1 |
| mixed50 | -1.49 / -8.26 | +0.30 / +16.05 | +3.57 / +9.01 | +0.53 / -1.76 | +0.59 / -1.94 | 2 / 2 / 2 |
| nx_fail | -6.31 / -6.31 | +61.94 / +4.32 | +6.28 / +6.89 | +0.52 / +0.58 | +0.58 / +0.64 | 2 / 2 / 2 |
| hash50 | +4.16 / +6.87 | -24.13 / -29.12 | -3.89 / -8.45 | +1.95 / -0.97 | +2.14 / -1.06 | 0 / 0 / 0 |
| push | +3.72 / +3.41 | -10.29 / -10.70 | +1.79 / -3.31 | -0.81 / +2.36 | -0.88 / +2.57 | 1 / 1 / 1 |
| queue8 | +3.30 / +0.36 | -21.29 / -22.93 | -1.60 / -0.29 | +0.48 / +1.19 | +0.53 / +1.30 | 1 / 0 / 1 |
| queue8192 | -5.89 / -10.10 | +4.75 / +35.29 | +6.37 / +7.39 | +1.51 / +0.95 | +1.63 / +1.02 | 2 / 2 / 2 |

原始 seven-metric CSV 同时保留 P50 与 VmHWM。未在上表逐格显示的连续三块不利包括 Commands queue8 / queue8192 的 P50、Request GET / queue8192 的 P50；它们没有被排除出 911 条不利清单。

## Native：同一 ELF 的 A/A 反例

两臂 control-native-driver 均为 **51,112,560 B**，完整 body SHA256 均为 `45449566a5a15df87235512a4aeae047988ee9bc095b269d14c4bcf3f3d1a1f3`。这里没有 TS 产品机器码差异；即使出现三个块同向的 GET/hash50 吞吐变化，也不能称为 TS 优化。下面的 172 条不利逐父本比较同样保留，用于展示测量与文件状态边界，而不解释成原生 TS 回退。

| 工作负载 | QPS % | batch P99 % | CPU/命令 % | RSS % | PSS % | 双父本同向不利块：QPS / P99 / CPU |
|---|---:|---:|---:|---:|---:|---:|
| get | +4.45 / +17.15 | +0.00 / -2.89 | -4.23 / -11.92 | -0.84 / -0.32 | -1.06 / -0.40 | 0 / 0 / 0 |
| set | -7.41 / -4.57 | +35.77 / +0.06 | +6.62 / +4.62 | -0.72 / -0.72 | -0.91 / -0.91 | 2 / 2 / 2 |
| mixed20 | +4.90 / +0.69 | -3.03 / +4.40 | -4.92 / +2.35 | +1.65 / +0.10 | +2.06 / +0.13 | 1 / 1 / 1 |
| mixed50 | -0.95 / -7.44 | +3.96 / +16.99 | -2.49 / +4.35 | +1.26 / +0.83 | +1.58 / +1.05 | 2 / 2 / 1 |
| nx_fail | -0.74 / -1.71 | +0.97 / +3.29 | +0.76 / +1.11 | +2.96 / +2.40 | +3.69 / +2.98 | 2 / 2 / 2 |
| hash50 | +11.78 / +13.65 | -7.79 / -6.27 | -10.56 / -11.99 | -0.49 / +1.10 | -0.61 / +1.36 | 0 / 1 / 0 |
| push | -3.10 / -4.36 | -7.42 / -6.81 | +2.72 / +4.37 | +1.31 / +2.38 | +1.57 / +2.87 | 2 / 1 / 2 |
| queue8 | +3.74 / +3.56 | +32.94 / +1.30 | -3.77 / -3.56 | -0.41 / +0.00 | -0.51 / +0.00 | 0 / 2 / 0 |
| queue8192 | +10.47 / +1.56 | -44.90 / -11.97 | -9.47 / -1.57 | -0.07 / +1.91 | -0.08 / +2.22 | 1 / 0 / 1 |

## A/A 摆幅与统计边界

下表是各表面所有 workload/block 中，同一 parent 的 p1/p0 有向百分比最小值与最大值。它描述观察到的摆幅，不是噪声校正量；没有用它从候选结果中相减，也没有据此消除重复不利项。

| 表面 | QPS A/A 范围 % | batch P99 A/A 范围 % | CPU/命令 A/A 范围 % |
|---|---:|---:|---:|
| native | -14.86 … +33.22 | -49.61 … +61.30 | -27.18 … +11.69 |
| tcp | -22.34 … +14.94 | -38.26 … +57.70 | -15.29 … +27.72 |
| tcp4 | -10.91 … +8.83 | -45.43 … +28.18 | -5.74 … +12.51 |
| commands | -15.47 … +8.70 | -27.57 … +65.88 | -6.58 … +16.59 |
| request | -9.16 … +10.73 | -37.91 … +86.93 | -9.25 … +10.15 |

实验重复单位是每 case 的三个时间块，不是数千万条 batch。CPU mask 保留为服务 0–3、clients 4–7、observer 8，但这不证明物理核互不共享或整机独占。三个块不足以建立显著性、性能等价区间或帕累托最优；存在 A/A 波动也不能自动把候选的不利项归为噪声。

## 原始记录与消费端修正

原 stdout 限制保持：driver ready/result 为保存的已解析 JSON，未另存其逐字节 stdout；progress/server readiness/stdout 与 stderr 由原 reader 重读。原 proc 为数值快照，没有另外保存完整 /proc 原文及内核时钟观察。最终状态依据未改 driver 的真实断言、成功结果和进程退出，不是本报告新增一次产品状态读取。

Commands raw reader 首次因 --panel 传绝对路径被 argparse 拒绝，exit 2；根仅改为冻结 CLI 允许的 panel 名后，实际 reader exit 0。原失败回执保留，未改 reader 或 raw，未重跑产品。

本报告的首轮附加交叉检查误要求 VmHWM=max(before,after)，实际 exit 1，源码与日志保留在 aggregation-r1-before-after-field-correction。原 run_cell 与 raw reader 明确取 after；9 个 Native push cell 的保存 after 值均比 before 低 4 KiB。修订只恢复准确的原字段合同，并保留全部 before/after 值与该观察边界，不改原数据、不推断内核或产品原因。修订后汇总实际 exit 0。见 [修正回执](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/after-field-correction.json)。

全部指标原值及 882 条配对：[all-paired-metrics.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/all-paired-metrics.csv)；1,764 条逐父本比较：[all-individual-parent-metrics.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/all-individual-parent-metrics.csv)；911 条不利：[all-adverse-comparisons.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/all-adverse-comparisons.csv)；294 个 workload-metric 汇总：[workload-metric-summary.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/workload-metric-summary.csv)；逐 case A/A：[aa-spread.csv](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/aa-spread.csv)。

原 runner 的执行前后完整 ELF hash 与当时 inode 证据已经保留。本报告引用这些历史证明，不重新读取大正文，也不把当时 materialized 状态写成持续可用的承诺。完整来源、源代码与本报告 hash 见 [source-index.json](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-ordinary-report/source-index.json)。

本次结果为未调用 TS 的普通路径补上四个实际表面，但仍有明确不利方向，不能因完成数和正确性通过而采用候选。主动 TS、cold census 与嵌入式远端 TS 是各自独立的合同；其收益不能替代这里的普通路径复核，也不能将本冻结 c776/ec86 结果改名为最新 head 的全局验证。
