# Session F：Cluster healthy 独立性能证据审查

审查时钟观测：**2026-12-11 11:48:19 UTC**（clock 工具）。CI 的执行时刻单独标为 runner UTC；未采用本机存在偏差的 wall clock。

## 结论

**原始证据复算通过，可支持隔离的 `healthy` 优化集成。** 实际执行 8 个场景，每格 2 对 A/A、4 对 A/B，共 96 个 cell。A/A 八格通过冻结的中位数门。Cluster 四格配对吞吐中位倍数为 **16.4724–18.4612×**，16 对 Cluster A/B 的吞吐、pooled batch P99、服务进程合计 CPU/command 全部向好。

**本次没有证明单机与内存全维度无回退，也没有证明全局帕累托最优。** 单机 MIX50 C1 配对吞吐中位 −1.3576%、CPU +1.5643%；block 1 吞吐 −16.3882%、P99 +9.3436%、CPU +5.9511%。各格 RSS/PSS 方向混合。没有删对、重跑、调门或从 A/B 扣除 A/A 漂移，全部不利值保留。

原始 run：[48771154880](https://github.com/nazozero/nazo-state/actions/runs/48771154880)，job `149935333497`，artifact `16517288262`。判断来自原始直方图、进程采样、拓扑/应答/身份收据，而非 CI success 标记。机器审查包含所有 cells 和配对：[health-review-48771154880.json](review.json)；独立复算实现：[health-review-48771154880.py](review.py)。

## 实验范围与原始复算

| 项目 | 实际证据 |
| --- | --- |
| 生产基准 | 3207c15d75d926846fde6d3e368d4de81a4dca3d |
| 冻结 harness | 7411d47f631994b5248470fb3f216ed2519fe898 |
| 生产差异 | 仅 `cluster.rs::State::healthy` 一个 hunk |
| 服务与负载 | Native Memory；单机控制和3个无副本 primary 的 Cluster；GET/MIX50；C1/C4；P16 |
| 工作集 | 每客户端64 keys、32-byte value；固定 `{f-bench}`，slot 8705，同一owner |
| 实际样本 | 96 cells；240 客户端 final-state checks；1,751,277 batches；28,020,432 measured commands |
| 预算 | 每客户端至少1s、最多5s；每格至少1000 pooled batches；每客户端至少ceil(1000/C) batches |
| 顺序 | 32个A/A cells过门后，才执行64个A/B cells |
| 测量时刻（runner UTC） | 2026-12-11T11:24:46.920056+00:00 → 2026-12-11T11:28:26.173284+00:00 |

独立代码从 `driver-events.json`、每客户端 histogram 和 `process-samples.json` 重建计数、P50/P99、吞吐、总CPU、owner CPU、RSS/PSS，逐 cell 核对 `result.json`、`runs.jsonl` 和 `summary.json`，全部匹配。未调用原 harness 的 gate/summarize 函数形成审查结论。

C1 吞吐分母是 driver measured seconds；C4 是所有 measured barrier 与首个 run release 之间的 wall seconds。CPU 是 ready 之后到 measured 之后的服务进程 CPU clock 差；最终键值验证在后采样之后。RSS/PSS 为后采样端点之和，Cluster 包含三个服务进程。

**P99 单位为 µs/batch**：合并计数直方图的 nearest-rank 第99百分位上界。它是闭环 P16 batch 延迟，包含精确 replies 检查，没有 coordinated-omission 修正；不能改写为单命令或生产 P99。

## 冻结 A/A 门

每格以两对 A2/A1 的中位数判定；吞吐/CPU 包容边界 `[0.95,1.05]`，P99 `[0.85,1.15]`。以下是对应百分比变化。门时间 2026-12-11T11:26:11.924886+00:00，独立核对位于最后 A/A 与第一个 A/B fixture 之间。

| 场景 | 吞吐中位变化 | CPU/op中位变化 | P99中位变化 | 结果 |
| --- | --- | --- | --- | --- |
| standalone / GET / C1 | +0.9981% | -0.9674% | -0.9955% | 通过 |
| standalone / GET / C4 | +0.4598% | -0.4603% | -0.7806% | 通过 |
| standalone / MIXED50 / C1 | +0.4004% | -0.1367% | -0.8145% | 通过 |
| standalone / MIXED50 / C4 | +1.1687% | -1.0738% | -0.2710% | 通过 |
| cluster / GET / C1 | -1.4912% | +1.5848% | +1.5078% | 通过 |
| cluster / GET / C4 | +3.2543% | -2.9833% | -14.1809% | 通过 |
| cluster / MIXED50 / C1 | +0.1515% | -0.1574% | -0.1920% | 通过 |
| cluster / MIXED50 / C4 | -0.1531% | +0.1581% | +0.0935% | 通过 |

门约束中位数，不能解释成每一对稳定。**Cluster GET C4 block 1** 单对吞吐 **+6.6615%**、CPU **−6.1384%**、P99 **−28.2804%**，单对均超出对应中位数门。另一对近于不变，故整格仍通过；P99 中位 −14.1809%，距 −15% 下边界仅0.8191个百分点。没有删除这些证据或改变门槛。

## A/B：吞吐、P99、CPU

变化先逐 block 算 B/A，再取四对中位数。A→B 列是两臂各自四个原始端点的中位数；端点中位数之比不等于配对比值中位数，表中明确区分。

### Cluster 三节点

| 场景 | 吞吐ops/s A→B | 吞吐配对中位 | batch P99µs A→B | P99配对变化 | CPU ns/op A→B | CPU配对变化 |
| --- | --- | --- | --- | --- | --- | --- |
| GET C1 | 5,108.19 → 85,168.51 | 16.6916× (+1569.1586%) | 4,189.183 → 245.951 | -94.1516% | 199,110.49 → 11,587.47 | -94.1828% |
| GET C4 | 5,123.18 → 94,323.77 | 18.4612× (+1746.1248%) | 20,013.055 → 1,148.415 | -94.2380% | 199,170.65 → 10,712.06 | -94.6359% |
| MIXED50 C1 | 5,072.22 → 83,702.78 | 16.4724× (+1547.2415%) | 4,431.871 → 245.439 | -94.5247% | 200,187.81 → 11,760.71 | -94.0995% |
| MIXED50 C4 | 5,097.47 → 93,905.32 | 18.4331× (+1743.3139%) | 20,111.359 → 1,126.399 | -94.3872% | 200,338.72 → 10,754.53 | -94.6369% |

### 单机控制

| 场景 | 吞吐ops/s A→B | 吞吐配对中位 | batch P99µs A→B | P99配对变化 | CPU ns/op A→B | CPU配对变化 |
| --- | --- | --- | --- | --- | --- | --- |
| GET C1 | 394,518.98 → 400,388.20 | 1.0083× (+0.8321%) | 65.855 → 65.023 | -0.4989% | 2,315.79 → 2,293.28 | -0.6212% |
| GET C4 | 737,137.53 → 749,882.15 | 1.0206× (+2.0557%) | 158.015 → 155.839 | -1.3832% | 1,356.19 → 1,333.07 | -2.0172% |
| MIXED50 C1 | 379,794.31 → 378,353.19 | 0.9864× (-1.3576%) | 67.263 → 67.199 | -0.0522% | 2,421.94 → 2,437.56 | +1.5643% |
| MIXED50 C4 | 692,981.07 → 693,038.46 | 1.0001× (+0.0110%) | 166.527 → 167.743 | +0.0066% | 1,442.62 → 1,442.42 | -0.0112% |

候选去除了对16,384个slot owner的重复 BTreeMap 查询，并合并 quorum 计数，保留原有 coverage 扫描。没有新缓存字段、状态副本或失效维护。此次整体收益有直接结构依据，但没有单独 profiler 证据将每一纳秒收益分配给某个子步骤。

## A/B：RSS、PSS

单位 KiB，为 measured-end 服务进程端点之和；不是平均、峰值或 allocation 计数。对不利方向不设事后阈值：吞吐下降，或其他指标上升，均记录。

| 场景 | RSS A→B | RSS配对中位 | 不利对 | PSS A→B | PSS配对中位 | 不利对 |
| --- | --- | --- | --- | --- | --- | --- |
| standalone / GET / C1 | 14474 → 14434 | +0.0563% | 2/4 | 12579.5 → 12532 | +0.0535% | 2/4 |
| standalone / GET / C4 | 14512 → 14540 | +0.3589% | 3/4 | 12591.5 → 12654 | +0.5404% | 3/4 |
| standalone / MIXED50 / C1 | 14436 → 14366 | +0.1379% | 2/4 | 12522.5 → 12471.5 | +0.3547% | 3/4 |
| standalone / MIXED50 / C4 | 14544 → 14736 | +1.0147% | 3/4 | 12629 → 12804 | +1.1698% | 3/4 |
| cluster / GET / C1 | 68448 → 68460 | -0.0817% | 2/4 | 40031 → 39909.5 | +0.1861% | 2/4 |
| cluster / GET / C4 | 68556 → 67192 | -1.9907% | 1/4 | 39802 → 39585.5 | -0.4213% | 2/4 |
| cluster / MIXED50 / C1 | 68380 → 68462 | -0.0810% | 2/4 | 40001.5 → 40085.5 | +0.1349% | 2/4 |
| cluster / MIXED50 / C4 | 67622 → 68328 | -0.2808% | 1/4 | 39373 → 39485.5 | +0.2781% | 2/4 |

单机 MIX50 C4 block 2 RSS **+18.7500%**、PSS **+21.9874%**，block 3 则为 −14.6597%、−16.8238%；单机 MIX50 C1 block 3 RSS/PSS 为 +16.6884%、+19.6975%。没有证据将这些端点波动归因于永久分配变化，亦不能据其中的下降宣称内存改善。Cluster 四格有三格 PSS 配对中位小幅上升。

## 样本数与实际时间

表列每格A/B按block0→3的pooled batches和实测秒数范围。全部commands严格为batches×16。JSON保留96格所有逐客户端count/seconds/P99 rank，不省略A/A。

| 场景 | A:四个batch数 | A:秒数范围 | B:四个batch数 | B:秒数范围 |
| --- | --- | --- | --- | --- |
| standalone / GET / C1 | 24819, 24499, 24454, 24817 | 1.000004–1.000029 | 25124, 25357, 24325, 24926 | 1.000021–1.000038 |
| standalone / GET / C4 | 46431, 45887, 46288, 44875 | 1.000347–1.000415 | 47298, 46917, 46741, 46857 | 1.000344–1.000438 |
| standalone / MIXED50 / C1 | 23545, 22085, 24016, 23931 | 1.000036–1.000036 | 23978, 18466, 23634, 23661 | 1.000007–1.000054 |
| standalone / MIXED50 / C4 | 43526, 43489, 42501, 43167 | 1.000363–1.000429 | 42276, 43247, 43420, 43418 | 1.000380–1.000438 |
| cluster / GET / C1 | 1000, 1000, 1000, 1000 | 3.102392–3.169256 | 5308, 5283, 5437, 5339 | 1.000000–1.000174 |
| cluster / GET / C4 | 1000, 1000, 1000, 1000 | 3.090543–3.138743 | 5851, 5913, 5888, 6000 | 1.000888–1.000902 |
| cluster / MIXED50 / C1 | 1000, 1000, 1000, 1000 | 3.127596–3.161881 | 5235, 5228, 5180, 5265 | 1.000007–1.000148 |
| cluster / MIXED50 / C4 | 1000, 1000, 1000, 1000 | 3.123868–3.141461 | 5836, 5863, 5885, 5896 | 1.000822–1.000941 |

全部32个baseline Cluster cells（含A/A）恰1000 batches；A/A约3.0587–3.2624秒、A/B baseline约3.0905–3.1693秒。P99 rank=990，仅10个序位在其之上。candidate Cluster每次5180–6000 batches、约1.0000–1.0009秒。**两臂执行相同的最低时间/样本预算，但不是等时实验**；不能写成两臂都固定1秒。

## 源码、features、二进制

每臂513个构建源码路径的hash均从不可变Git3207对象重建。candidate只有healthy一个hunk。prepared与actual patch精确上下文替换产生相同bytes；prepared行号比实际基准位置多2行，不造成额外内容差异。22个冻结harness输入与6个helper hashes也和对应Git对象一致。

| 身份 | SHA256 |
| --- | --- |
| builds/candidate/server | e6b5a94a523d1ed955319532ea1be22b07cfb2445a3ca155a6c52073b31573bd |
| builds/parent/server | c2789ef84f0bc0f652c24b6b1e4d1f45d56ac8777748f0bdf2eac161d77f75b4 |
| wire/wire-driver | 5b310592bc6a2b85651e26218bacb96070cd70cb72f3dcda7a6590d106dccd85 |
| driver.rs | 3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6 |
| actual production patch | 4ad7b22024b74ffc3b3f653cb4f08365febc3fdac1c3b5e005a51bbf6455df3e |
| prepared patch | f6ac9919fcdaab12930b46fff70fd769ad1781c51de9f1e89cea3461af9978ee |
| 完整ZIP | 01478a51d40c0eb1c07e2d49a9d1d393c77c07bd989bd25dff27ff644597765c |

完整ZIP 39,657,986 bytes，1958 members、未压缩178,009,674 bytes，全部逐项流式重哈希通过。1956个提取文件再次重哈希。两个server ELF只从ZIP流式检查，没有为审查再提取；与wire一起均确认ELF64 little-endian x86-64及声明SHA。

两次完整构建采用同一checkout/target路径、同一rustc 1.100.0（commit `0ef1bc386059596dada8fb65b50425aab2ea637a`，LLVM23.1.5）、全局Cargo环境 **O3/LTO off/debug0/CGU128/incremental0/jobs2**。实际Cargo JSON三项artifact都是edition2024、O3、debug0、debug_assertions=false/test=false。构建和测量串行，没有重叠。profile证据来自全局环境加实际artifact，不是逐条rustc invocation trace，也不同于仓库默认ThinLTO release。

| 构件 | 两臂实际features一致 |
| --- | --- |
| nazo_state | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector |
| nazo_state_server | default, probabilistic, sentinel, timeseries, vector |
| nazo-state-server | default, probabilistic, sentinel, timeseries, vector |

每臂冻结138个依赖产物，137个hash相同，唯一变化是`libnazo_state_server-b4141d0de6aec6a9.rlib`，core rlib完全相同。原manifest、Cargo artifact、preflight逐文件验证收据和最终inventory全部吻合。**276个dependency二进制按既定workflow未上传**，审查不能重哈希这些缺失bytes；它确认的是原CI测量前的逐文件验证及收据一致性。server/wire ELF的实际bytes已独立重哈希，二者证据强度没有混写。

## 连接、拓扑、应答与清理

192服务节点均以connection limit 128启动，每节点真实CONFIG GET maxclients精确返回128。每节点5条测试连接在全部节点上同时保持打开，每连接两轮PING都获PONG：共960条opened/closed记录、1920个PONG。ExitStack关闭全部池之后才完成preflight，每个结束时刻早于任何driver ready，测试池不进入测量。96份capacity收据与原wire traces逐项匹配。

48个Cluster cells均确认3个不同node ID及完整不重叠槽段0–5460、5461–10922、10923–16383；前后health/slot snapshots一致。slot8705仅owner接受SET，其他节点精确MOVED到owner。探测键负载前DEL，240个客户端都检查精确reply并验证最终状态。240份driver stderr为空，192份server log只有正确listener行，未发现failure receipt。

共432个记录PID（192server+240driver），彼此不重复；336个data/bus端口在schedule中不复用。每个driver显式wait并要求exit0；每格服务端在ExitStack中terminate→wait，必要时kill→wait，全部callbacks返回后才追加runs row。96次正常完成加orchestrator零退出支持同步清理完成。**没有独立最终OS process snapshot或专门的逐server退出码/时刻收据**，因此这是源码控制流+完成记录证据，不是另一次最终进程清单观测。

## healthy 等价性的前提与边界

证明依赖已发布State归一化：owner指向现有primary；primary位图和owners逐位一致；slot/role变更在state mutex下refresh后才被healthy读取。refresh从primary claims选出owners，再清空并重建primary位图。observe角色变化必设置changed，bus在同锁内save/refresh；slot指派/增删/清空、REPLICATE、promotion也过此边界。私有Pending的refresh在defer_save前，publish在control锁内。失败和liveness字段变化不破坏此映射。ping_extensions已在observe前验证gossip长度，后续重复校验不会泄露中间角色状态。

在这些条件下，去重owner集合就是非空primary集合。旧逐owner“self或未failed”检查可等价为每个非空primary一次；quorum同为primaries/2+1，live保留相同self例外及failed/elapsed条件。unclaimed撤回保留原owner和位图，不变成coverage gap。Replica复制位图与slotless primary不参与计数。新实现不新增缓存或状态失效机制。

共同health_tests源码SHA `bb380ec6c50b526de784347c62634bae0ef168cfa33c4879891b13122cfe22a5`，parent-source、parent-v2-source、candidate-v1-source收据相同。3节点角色/布局/缺槽/失败/新鲜度/fence共4096格，5primary布局/失败/新鲜度共2048格，总**6144格**，另有replica/slotless、assignment、withdrawal/unclaimed、import shielding、epoch、角色变更、stale quorum控制。四个parent与四个candidate日志均通过并保留。

这些是先前libtest的继承结果，不是对本次两个O3 ELF重编译测试。测试故意远离精确liveness截止点。静态复核未发现新的归一化边界阻断；这不是任意损坏State、全部时序或整个分布式系统的形式化证明。

## 环境及可推广范围

Runner可用逻辑CPU0–3，SMT groups为0–1和2–3；owner固定CPU0、两peer固定CPU1，共享一组物理资源。C1在CPU2；C4为[2,3,2,3]，共享另一组。型号字符串AMD EPYC 7763不代表拥有64个专用物理核；本runner实际暴露两组SMT，显式启用allow-cpu-sharing。

cpuset观测0–3，cpu.stat中的throttled counters为零，但**cpu.max未留存**，没有宿主竞争或全程throttling的独立测量。affinity不能证明独占物理核。每格仅4对A/B，结论是该受约束runner的描述性配对结果，无置信区间、生产P99或独占核扩展性主张。

负载仅Native Memory；配置正常持久化，但没有WAL/Sync吞吐、crash durability、故障转移负载、复制吞吐、多owner扩展实验。单机与内存不利值不能被目标Cluster收益掩盖。

## 附表：全部32对A/B变化

全部为(B/A−1)×100%；不利方向加粗。owner CPU单独保留；没有pair排除。JSON另含16对A/A全部指标与原始端点。

| 场景 | block | 吞吐 | P99 | CPU/op | owner CPU/op | RSS | PSS |
| --- | --- | --- | --- | --- | --- | --- | --- |
| standalone / GET / C1 | 0 | +1.2272% | -2.3369% | -0.8929% | -0.8929% | -0.1107% | -0.2465% |
| standalone / GET / C1 | 1 | +3.5015% | -2.0854% | -3.2073% | -3.2073% | **+0.5522%** | **+0.7233%** |
| standalone / GET / C1 | 2 | **-0.5295%** | **+2.8986%** | **+0.4273%** | **+0.4273%** | **+0.2232%** | **+0.3536%** |
| standalone / GET / C1 | 3 | +0.4371% | **+1.0875%** | -0.3495% | -0.3495% | -1.3406% | -1.6035% |
| standalone / GET / C4 | 0 | +1.8691% | -1.3136% | -1.8408% | -1.8408% | **+0.3858%** | **+0.4681%** |
| standalone / GET / C4 | 1 | +2.2422% | -1.4528% | -2.1936% | -2.1936% | -1.0908% | -1.3465% |
| standalone / GET / C4 | 2 | +0.9779% | -0.6504% | -0.9667% | -0.9667% | **+0.3320%** | **+0.6126%** |
| standalone / GET / C4 | 3 | +4.4143% | -3.9557% | -4.0909% | -4.0909% | **+1.1304%** | **+1.4229%** |
| standalone / MIXED50 / C1 | 0 | +1.8395% | -0.8662% | -1.2980% | -1.2980% | **+0.3870%** | **+0.6533%** |
| standalone / MIXED50 / C1 | 1 | **-16.3882%** | **+9.3436%** | **+5.9511%** | **+5.9511%** | -1.7539% | -1.7840% |
| standalone / MIXED50 / C1 | 2 | **-1.5877%** | -0.9506% | **+1.5948%** | **+1.5948%** | -0.1111% | **+0.0560%** |
| standalone / MIXED50 / C1 | 3 | **-1.1276%** | **+0.7619%** | **+1.5338%** | **+1.5338%** | **+16.6884%** | **+19.6976%** |
| standalone / MIXED50 / C4 | 0 | **-2.8750%** | **+2.0062%** | **+2.9507%** | **+2.9507%** | **+0.8491%** | **+0.9543%** |
| standalone / MIXED50 / C4 | 1 | **-0.5579%** | **+1.0085%** | **+0.5621%** | **+0.5621%** | **+1.1803%** | **+1.3853%** |
| standalone / MIXED50 / C4 | 2 | +2.1614% | -2.6568% | -1.9722% | -1.9722% | **+18.7500%** | **+21.9874%** |
| standalone / MIXED50 / C4 | 3 | +0.5798% | -0.9954% | -0.5844% | -0.5844% | -14.6597% | -16.8238% |
| cluster / GET / C1 | 0 | +1582.2390% | -94.3793% | -94.2349% | -94.1662% | -0.4556% | **+0.8199%** |
| cluster / GET / C1 | 1 | +1542.8005% | -94.1470% | -94.0780% | -94.0103% | **+0.3274%** | **+0.8103%** |
| cluster / GET / C1 | 2 | +1615.2316% | -94.1562% | -94.3369% | -94.2763% | **+0.2923%** | -0.4382% |
| cluster / GET / C1 | 3 | +1556.0783% | -94.0295% | -94.1307% | -94.0682% | -0.4721% | -2.6810% |
| cluster / GET / C4 | 0 | +1706.6564% | -94.0684% | -94.5230% | -94.4655% | **+0.0819%** | -2.2243% |
| cluster / GET / C4 | 1 | +1754.2914% | -94.5458% | -94.6678% | -94.6084% | -0.7404% | **+1.4641%** |
| cluster / GET / C4 | 2 | +1737.9582% | -94.0659% | -94.6040% | -94.5515% | -3.4740% | -0.8831% |
| cluster / GET / C4 | 3 | +1771.3873% | -94.4076% | -94.7157% | -94.6563% | -3.2411% | **+0.0406%** |
| cluster / MIXED50 / C1 | 0 | +1548.0480% | -94.5415% | -94.1012% | -94.0389% | -0.3200% | **+0.3422%** |
| cluster / MIXED50 / C1 | 1 | +1552.3973% | -93.8149% | -94.1489% | -94.0901% | **+0.1581%** | -0.0724% |
| cluster / MIXED50 / C1 | 2 | +1537.7125% | -94.5079% | -94.0639% | -93.9985% | **+2.7516%** | **+0.4078%** |
| cluster / MIXED50 / C1 | 3 | +1546.4349% | -94.5925% | -94.0979% | -94.0317% | -3.2601% | -0.4822% |
| cluster / MIXED50 / C4 | 0 | +1721.4541% | -94.3177% | -94.5748% | -94.5104% | **+2.8714%** | **+2.6164%** |
| cluster / MIXED50 / C4 | 1 | +1740.2669% | -94.3260% | -94.6259% | -94.5672% | -0.2698% | **+0.9950%** |
| cluster / MIXED50 / C4 | 2 | +1746.3609% | -94.5891% | -94.6479% | -94.5841% | -0.2919% | -1.2627% |
| cluster / MIXED50 / C4 | 3 | +1748.2150% | -94.4484% | -94.6478% | -94.5893% | -0.3790% | -0.4388% |

## 证据位置及复算

- [完整原ZIP](https://github.com/nazozero/nazo-state/actions/runs/48771154880/artifacts/16517288262)
- [1958项extraction清单](original-members.json)
- [原始metadata](raw-evidence.tar.xz)
- [原始runs](raw-evidence.tar.xz)
- [原始A/A gate](raw-evidence.tar.xz)
- [原始paired summary](raw-evidence.tar.xz)
- [source comparison](raw-evidence.tar.xz)
- [依赖前置收据](raw-evidence.tar.xz)
- [独立机器审查](review.json)
- [独立复算脚本](review.py)

复算脚本保存本审查实际使用的实现，具有显式输入参数。完整ZIP模式和retained-only模式均已对同一证据实际执行，只读重算通过；两模式的source、metrics、gates、capacity、全部配对结果完全相同。这些执行是证据重算，没有启动任何Rust二进制或负载。

**长期保留包模式**无需原39MB ZIP或两个server ELF。先将 `raw-evidence.tar.xz` 解到一个独立目录，传入 `original-members.json`；可同时传入压缩包，对1956个tar members再逐项流式重哈希。实际复核的XZ大小1,715,540 bytes、SHA256 `16502aef42fadec8b566da421ffb0081d9d2e5ffdbb8567998d934e89049d7cd`。保留的1956项包括wire ELF；两个server ELF在此模式中严格标为 `recorded_identity_only_NOT_rehashed`。两模式都不会把CI未上传的276个依赖产物当作本地重哈希。

```bash
mkdir -p /tmp/f-health-evidence
tar -xJf raw-evidence.tar.xz -C /tmp/f-health-evidence
python3 review.py --retained-only \
  --repo /path/to/nazo-state \
  --artifact-dir /tmp/f-health-evidence \
  --original-members /path/to/original-members.json \
  --retained-archive /path/to/raw-evidence.tar.xz \
  --output /path/to/retained-review.json
```

**完整ZIP强验证模式**额外校验原ZIP本身和两个server ELF bytes：

```bash
python3 review.py \
  --repo /path/to/nazo-state \
  --artifact-dir /path/to/health-run-48771154880 \
  --artifact-zip /path/to/health-run-48771154880.zip \
  --extraction-receipt /path/to/health-run-48771154880-extraction.json \
  --output /path/to/full-review.json
```

两个模式都需要本地Git对象中有base `3207c15` 与harness `7411d47`，用于独立重建source/harness hashes；脚本不联网获取、不编译、不启动服务。`--output`保存独立机器复算结果，本文后加的静态等价说明和结论不伪装成负载原始输出。未修改perf-f产品、harness或门槛，未开启新实验。
