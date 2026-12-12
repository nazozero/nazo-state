# 稳定发布 owner + R2 components：378 普通格与 162 新鲜 main 对照

## 本轮结论

全部授权执行已完成：原 Native81、TCP135、Commands81、Request81 及其独立原始 reader 均返回 0；随后 candidate-vs-main81 与 common-vs-main81 也返回 0。六个产品 owner、五个缓存 owner 全部 waited/quiescent。540 个测量格对应 702 份直方图；各阶段的记录完整，未因性能负项删除或重跑格子。

当前证据不支持采用这个组合。Native 对 R2 common 的 SET、混合写入、小/大队列有局部收益，但 TCP HASH50、Commands queue8/HASH50、Request GET/NXfail 等出现具体退化；直接 main 对照仍显示普通 SET、混合写入和小队列的严重差距。该结果不能结案，也不证明帕累托占优。

## 固定源码与计量合同

- common `eb896eca56e89e4f6876efd102185ef0bb38cfc1`，candidate `6abea29a94c919dc2aada2929b7db5b6c57b6a8b`，两叶 sole parent `2885836d1f424d83d5b5a7922aa1bdfbfb35ba53`。common 是未采用的 R2；candidate 只增加稳定 PublishedTable owner/私有三字段 contribution，保留已有 components。没有叠加 singleton、alignment、Tracking 或其他未采用研究候选。
- main 固定 `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`，两份新面板直接使用同一个原 main Native inode。main 与新版本的正常默认 feature 闭包不同；公共 API、数据和 O3 配方等价，不能声称依赖集合相同。
- normal run 48998563863 的 12 份 ELF 已在先前 actual audit 中流式核验；本次产品 runner 保留执行前/后正文哈希。独立性能 reader 读取实际原始数值并核当前路径 stat，不重新散列大 ELF；本报告只读小 JSON/CSV。
- 原三 block、实际随机 role 顺序、每格约 500 ms、64 key/8-byte key/32-byte value/P16、原 minimum samples/budgets/预热和全部 reply/state 断言保持。每个表面都保留 Native shards 预检。
- 本文每个百分比格为三轮 `c0/p0` 与 `c0/p1` 各自的配对百分比中位；Q 越高越好，CPU/P99 越低越好。双亲本同时较差轮数逐 block 计算，不能从中位符号推导。不同面板不合并或连乘。
- CPU 为 `cpu_ns`：TCP/TCP4 只含服务进程，Native/Commands/Request 含整个嵌入式驱动及分派/验证/直方图；TCP 客户端和调度器 CPU 未采集。P99 是整批直方图的 nearest-rank upper-bound，TCP4 合并四个 client 的原始直方图；不是单命令 P99。
- PUSH 原计时内含 33 次操作（DEL + 32 LPUSH），原分母 32 未改变；queue 批 64 次，scalar 批 16 次。直方图样本不等于独立实验重复。
- 所有面板为 Memory。Write/Sync、重开、崩溃恢复、百万 resident、活跃可选模块和多读多写争用不在此计时合同内。先前 64 个普通语义/layout gate 仍是子集，不替代完整正确性验收。

## 实际执行闭合

| 面板 | 格数 | hist | 声明命令 | 批数 | owner wall s | 产品/reader |
|---|---:|---:|---:|---:|---:|---|
| native | 81 | 81 | 554,535,696 | 31,800,190 | 42.470 | 0 / 0 |
| tcp | 135 | 297 | 71,094,240 | 3,971,853 | 73.527 | 0 / 0 |
| commands | 81 | 81 | 55,962,480 | 2,911,279 | 43.116 | 0 / 0 |
| request | 81 | 81 | 61,152,432 | 3,192,817 | 43.055 | 0 / 0 |
| main-native | 81 | 81 | 742,892,368 | 43,816,371 | 43.937 | 0 / 0 |
| main-parent | 81 | 81 | 738,928,912 | 43,633,937 | 43.901 | 0 / 0 |

原 378 共 **742,744,848** 声明命令、**41,876,139** 批、**540** hist；另外两份 main 对照共 **1,481,821,280** 声明命令、**87,450,308** 批、**162** hist。这里只汇总证据数量，不汇总性能。

## candidate 相对 R2 common：全部普通 case

Native 的 queue8/queue8192 吞吐与 CPU 在三轮均优于两个 common 观测，GET 则在两轮同时更差。跨到 TCP 与命令 API 后，方向不统一：单 TCP HASH50 的 CPU 与 P99 三轮都较差，Commands HASH50 的 P99 三轮较差，Request GET/NXfail 的吞吐与 CPU 三轮较差。具体值全部列出。

### Native

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| push | +0.62/+1.62 | +0.40/-1.55 | +18.83/-0.86 | 0/1/1 |
| mixed20 | +4.68/-3.01 | -3.93/+3.15 | -2.59/+8.94 | 1/1/1 |
| mixed50 | +5.21/+8.75 | -4.93/-7.24 | -15.67/-18.90 | 0/0/1 |
| queue8 | +7.06/+8.61 | -6.68/-8.00 | -22.75/-41.04 | 0/0/1 |
| queue8192 | +9.03/+12.94 | -8.64/-11.34 | -22.79/-23.97 | 0/0/0 |
| get | -8.14/-7.14 | +2.87/+6.40 | +16.90/+24.55 | 2/2/2 |
| set | +0.97/+3.68 | -0.99/-3.56 | -0.65/-17.43 | 0/0/0 |
| nx_fail | +1.78/+7.31 | -1.80/-6.85 | +0.00/-5.63 | 0/0/1 |
| hash50 | +4.37/+4.18 | -2.70/-4.07 | -35.61/-0.57 | 0/0/0 |

### TCP 单 client

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| push | -1.18/+16.99 | +2.40/-9.90 | +22.97/-15.34 | 1/1/1 |
| mixed20 | +8.72/+5.19 | -1.87/-5.49 | +0.60/-17.15 | 0/0/0 |
| mixed50 | -0.17/-14.17 | +2.08/+18.36 | +21.24/+10.53 | 2/2/2 |
| queue8 | -4.60/+5.86 | +3.82/-6.75 | -9.58/-4.53 | 1/1/1 |
| queue8192 | +7.30/-2.46 | -5.64/+4.39 | +13.64/+43.35 | 1/1/1 |
| get | -4.86/+16.22 | +4.83/-7.74 | +14.08/+15.21 | 1/1/2 |
| set | -1.62/+7.72 | +8.89/-6.17 | -11.82/-10.32 | 1/1/1 |
| nx_fail | +1.73/+16.13 | +5.93/-11.71 | -2.65/-23.36 | 0/1/0 |
| hash50 | -16.81/-19.02 | +12.70/+17.57 | +37.25/+15.08 | 2/3/3 |

### TCP 四 client

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| mixed20 | +6.71/+4.73 | -2.70/-1.28 | -18.13/-25.33 | 0/0/1 |
| mixed50 | -5.10/+2.39 | +2.24/-2.75 | +6.10/-3.62 | 1/1/1 |
| get | -1.17/+3.80 | +2.90/+1.13 | -1.11/-4.67 | 1/1/0 |
| set | -3.78/-2.77 | +3.27/+5.23 | +2.25/-4.79 | 1/3/1 |
| nx_fail | -3.14/+2.81 | +0.33/-5.66 | +2.08/-5.57 | 1/0/1 |
| hash50 | -5.40/+0.78 | +5.77/-2.79 | +17.41/-3.45 | 0/0/1 |

### Commands

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| push | -6.04/-1.02 | +6.61/+2.86 | +13.21/-5.18 | 2/2/1 |
| mixed20 | -5.88/-9.36 | +2.98/+6.92 | -6.15/+14.39 | 2/2/1 |
| mixed50 | +5.41/-1.83 | -3.13/+1.86 | -10.67/+10.61 | 1/1/1 |
| queue8 | -14.29/-11.30 | +16.70/+12.76 | +132.36/+60.76 | 2/2/2 |
| queue8192 | -4.55/+5.98 | +4.88/-4.27 | +17.21/-35.48 | 1/1/1 |
| get | -4.40/+3.75 | +2.76/-5.33 | +9.70/-51.54 | 0/0/0 |
| set | -1.93/+1.82 | +1.96/-1.92 | +24.15/-16.79 | 1/0/1 |
| nx_fail | -2.21/-0.83 | +2.25/+0.98 | +4.45/-6.40 | 2/2/0 |
| hash50 | -0.39/-4.14 | -1.25/+3.06 | +56.45/+78.62 | 2/1/3 |

### Request

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| push | -0.75/+3.77 | +0.48/-3.65 | -4.07/-19.52 | 1/1/0 |
| mixed20 | +1.99/-4.07 | -2.02/+1.47 | +0.76/+11.58 | 1/0/1 |
| mixed50 | +1.83/-1.03 | -3.50/+1.06 | -27.75/+10.67 | 0/1/1 |
| queue8 | +3.64/-2.89 | -3.34/+6.52 | -17.10/+23.52 | 1/1/1 |
| queue8192 | -5.35/-1.27 | +5.65/+3.60 | +3.24/-8.09 | 2/2/1 |
| get | -2.39/-7.10 | +2.44/+7.78 | -26.97/+11.50 | 3/3/1 |
| set | +2.24/-2.64 | -1.17/+2.60 | +34.62/+38.93 | 0/1/2 |
| nx_fail | -2.44/-1.58 | +2.35/+1.74 | +11.75/+5.04 | 3/3/2 |
| hash50 | +4.75/+5.06 | -4.91/-4.18 | -44.19/-39.08 | 0/0/0 |

## 新鲜 main 直接对照

以下来自新执行的两份 Native81。candidate SET 的绝对 CPU 中位为 75.345 ns/声明操作，该面板 main 两个观测分别为 25.465/25.616 ns；common 对照面的 common 为 79.622 ns，main 为 25.292/26.978 ns。不能把这两面的绝对差当作三路同窗实验，也不能用旧 singleton 的百分比修正本次结果。

### candidate 6abe 相对 main

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| push | +62.11/+60.57 | -38.23/-37.70 | -43.26/-40.55 | 0/0/0 |
| mixed20 | -30.04/-34.27 | +39.52/+48.24 | +38.19/+51.87 | 3/3/3 |
| mixed50 | -47.00/-46.40 | +88.66/+86.50 | +105.96/+122.66 | 3/3/3 |
| queue8 | -40.93/-41.12 | +65.75/+66.16 | +211.40/+180.50 | 3/3/3 |
| queue8192 | +9004.75/+8812.95 | -98.90/-98.86 | -97.94/-98.03 | 0/0/0 |
| get | -11.87/-6.96 | +9.51/+7.48 | +15.49/+1.66 | 2/3/3 |
| set | -66.87/-65.43 | +195.88/+189.48 | +348.04/+223.64 | 3/3/3 |
| nx_fail | -22.71/-26.37 | +29.40/+35.68 | +60.83/+49.89 | 3/3/3 |
| hash50 | -27.42/-21.16 | +37.63/+26.98 | +29.13/+30.94 | 3/3/3 |

### common eb896 相对 main

| Case | 吞吐 % | CPU ns/声明操作 % | batch P99 % | 双亲本同时较差轮数 Q/C/P |
|---|---:|---:|---:|---:|
| push | +50.58/+58.41 | -33.60/-35.96 | -38.46/-31.47 | 0/0/0 |
| mixed20 | -30.53/-31.74 | +42.64/+45.24 | +46.59/+69.10 | 3/3/3 |
| mixed50 | -44.64/-47.58 | +80.79/+90.58 | +86.17/+77.82 | 3/3/3 |
| queue8 | -42.96/-39.98 | +75.34/+71.96 | +107.99/+141.90 | 3/3/3 |
| queue8192 | +7825.43/+8102.76 | -98.74/-98.78 | -97.20/-97.83 | 0/0/0 |
| get | -8.16/-11.19 | +9.00/+10.06 | +7.98/+10.18 | 2/2/3 |
| set | -68.24/-65.81 | +214.81/+195.14 | +295.64/+227.60 | 3/3/3 |
| nx_fail | -24.20/-26.12 | +31.92/+35.35 | +51.16/+47.39 | 3/3/3 |
| hash50 | -26.58/-25.08 | +35.24/+33.86 | +35.23/+38.42 | 3/3/3 |

PUSH 与 queue8192 的既有有效优化仍明显保留；SET、MIX50、queue8、NXfail 等普通路径距离 main 仍大。源码边界复核另确认：本驱动是 Native::set，当前 full Search 未使用时走 borrowed_update → observed Table::update → put；并非直接 ByteStore::put/upsert。四个 capture_access(self.find(...)) 不在此普通 SET 路线上，不能仅凭源码四点将主回退归因于它们。[源码路线报告](SOURCE.zh-CN.md)给出 main 与独立 singleton 的逐路径对照。

## A/A 与内存的解释边界

| 面板/表面 | Q A/A 中位/最大倍数 | CPU A/A 中位/最大倍数 | batch P99 A/A 中位/最大倍数 |
|---|---:|---:|---:|
| native/native | 1.0345/1.2102 | 1.0340/1.2173 | 1.1096/1.9034 |
| tcp/tcp | 1.1271/1.4488 | 1.1062/1.3452 | 1.1667/1.7880 |
| tcp/tcp4 | 1.0450/1.1389 | 1.0499/1.1070 | 1.0895/1.3811 |
| commands/commands | 1.0397/1.2263 | 1.0439/1.2292 | 1.3231/2.4345 |
| request/request | 1.0501/1.1285 | 1.0417/1.1335 | 1.2588/3.7014 |
| main-native/native | 1.0578/1.2189 | 1.0525/1.2188 | 1.1151/2.1808 |
| main-parent/native | 1.0352/1.1806 | 1.0286/1.1807 | 1.1135/1.7371 |

例如 Request 的 P99 A/A 最大倍数 3.7014，Commands 为 2.4345，说明三轮尾部估计存在明显波动。该事实随所有负格子一起保留，不用来自动撤销一致退化。三 block 不建立显著性、等效界限或全局收益证明。CPU affinity 与本任务独占窗口也不证明物理核隔离或整台宿主独占。

RSS/PSS 是测量屏障后的进程快照，VmHWM 含进程生命周期；没有独立保存 Anonymous/heap/executable 分量。直接 main 对照的 RSS/PSS 普遍升高，原全功能 pair 也有正负混合；新旧 inode 与页驻留效应没有被哈希或其他 RSS 反证校正。因此不能把该差值直接等同堆分配或 Table 布局变化。所有 RSS/PSS/peak RSS 两亲本配对中位、原始绝对观测及逐轮方向均在 [420 项完整指标表](all-case-metric-medians.csv)中，未过滤。

原始 driver ready/result 为保存的解析后 JSON，server readiness/runner progress/stderr 保留原字节；独立 reader 重解这些记录。最终状态证据是原驱动完整断言、true result 与退出 0，并无本轮额外状态读取。/proc 只保留数值快照，未另存原始文本；TCP4 未另存原始单调时钟端点。这些限制与旧 reader scope errata 一致。

## 缓存与窗口交还

阶段只物化所需文件：Native2 一直保留，TCP 阶段增 server+wire 共四份，Commands/Request 共用两份 Commands ELF。所有相关阶段原始 reader 完成后，缓存回收重新验证 ZIP 整体 SHA、完整 CRC EOF 和全部选定 bare SHA，才 unlink；没有删除源码、raw、负项或 ZIP。TCP4 与 Commands2 分别回收 712,157,840 B 与 506,927,336 B。

保留两份 Native 的路径/inode 为 parent 51,122,400 B / inode 1065886、candidate 50,839,176 B / inode 1065912，供根代理下一次有限只读机器码检查。产品与大 I/O 窗口已经交还；本报告阶段只读取小文件。

## 证据入口

- [实际闭合摘要](actual-summary.json)：六面实际 audit SHA、plan SHA、owner/计数/源码身份。
- [全部 420 项配对指标](all-case-metric-medians.csv)：60 case × 7 metrics，含两亲本中位、绝对观测、每轮几何配对及 A/A。
- [全部 49 项 A/A 摘要](aa-summary.csv)。
- [输入证据索引](input-index.json)：六份原 audit、配对 CSV、单亲本 CSV、adverse CSV、raw inventory、owner 和 plan 的全文 SHA。

六份独立原始 reader 的 audit：

- [native](sandbox:/workspace/scratch/9b095fa4a08b/native-usage-owner-components-r1-ordinary-independent/native/audit.json) — `39347973feba24c3b6965e3df1cf0b8d8c52b33c00d27bda6dee0a6016eb371f`。
- [tcp](sandbox:/workspace/scratch/9b095fa4a08b/native-usage-owner-components-r1-ordinary-independent/tcp/audit.json) — `be63a179523ef96b33f160035f3078fa7189caac396524c6c0f688f0e578491d`。
- [commands](sandbox:/workspace/scratch/9b095fa4a08b/native-usage-owner-components-r1-ordinary-independent/commands/audit.json) — `f210ed2991453eb96099518718895a78c729f696642e1abadfc95bd17eee0e17`。
- [request](sandbox:/workspace/scratch/9b095fa4a08b/native-usage-owner-components-r1-ordinary-independent/request/audit.json) — `47c77649aee784669f5c688547d7dffe7cf8d27740210b79e095c2f5da31e59e`。
- [main-native](sandbox:/workspace/scratch/9b095fa4a08b/native-usage-owner-components-r1-ordinary-independent/main-native/audit.json) — `bb5df8ae9673671e422288826257df0cd371e9e49f88564aec362e91c57f9a1f`。
- [main-parent](sandbox:/workspace/scratch/9b095fa4a08b/native-usage-owner-components-r1-ordinary-independent/main-parent/audit.json) — `bda1eb13dccb66afbc3f992a82c8cb5a2ee67fe626919b347f8505fd1ddb2535`。

所有既有 R1/R2、resident、Growth 与其他研究候选的正负证据保持原身份；本轮不把普通 gate 或产品计时成功重标为全局任务完成。
