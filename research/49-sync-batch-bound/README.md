# 四调用者 4 KiB 强同步写的批量上限与设备资格

2026-12-01，#49。生产基线 `af3f425c13d345e168eddb91dec60ee53baee237`。在独立研究分支固定诊断源码、模型及文本证据。生产接收 0 行。本轮用 #66 的成对诊断检验了一个源码边界，用当前 guest 做了小规模软件与同步控制。目标 overlay/XFS 完整引擎的新轮次仍缺。

## 一条可以排除的路线

四个闭环调用者，每次成功的变值写入产生一个事务帧，每人等本笔公开 API 返回后才提交下一笔。基线在同一把 mutex 下登记本批完成并归还唯一 WAL。此后，旧批某成员若能赶上下一次取批，它会在同一持锁段入队、取得 WAL、取走整个 pending，并成为下一批领队。第二个旧成员到达时已经封批。两个连续批次至多共享一个人，加上四个可用调用者，两个批次的大小之和至多五。**长期平均每次同步最多 2.5 笔。** 单个批次可有四笔，下一批此时只能有一笔。该证明允许通知后被其他线程抢先，也允许同批其他成员稍后才返回。流水线多笔、后台提交者、有意推迟取批或多条在途日志会改变前提。详见[源码对应与有限窗证明](model/README.md)和[状态枚举](model/closed_loop.py)。

在每个成功诊断窗口内，令 X 为完成数/秒，B 为完成数/同步数，L 为一次同步平均经过的秒数，O 为各次同步经过的时间总和/窗口时长。由计数有 X=OB/L。基线至多一个同步在途，O≤1。保持本轮真实批大小和平均同步时长，仅删除批间全部空档，吞吐提升上限为 1/O。若固定本轮 L，即使完全消除空档，想追平同一配对轮 Kevy 的诊断速率，也至少需要平均 B★=X_K×L_N。不同引擎在配对轮各有自己的窗口。这里所有推算逐轮完成。

| #66 挂载 | 无逐笔计时 N/K 吞吐，五轮中位 | 真实平均 B，三轮中位 | 理想 O=1 追平所需 B★，三轮范围 | 保持 B、L，仅删空档的最大增益，三轮范围 |
|---|---:|---:|---:|---:|
| CNB overlay | 0.674× | 2.060 | 2.956–3.065 | 1.142%–1.216% |
| CNB XFS | 0.650× | 2.055 | 2.731–3.294 | 0.936%–0.991% |
| WSL2 ext4 | 1.071× | 2.458 | 1.955–2.194 | 0.966%–1.017% |

在两个 CNB 挂载的 6/6 个 count 配对中，需求均超过 2.5，甚至超过每个实测窗口含奇数尾批的有限上界（≤2.502）。即使用满长期批量上限和同步窗口，单次同步平均时长也要分别降至约 **1.158 / 1.166 ms**（逐轮预算的中位数）才能追平。改变写入布局、批大小或并发本身可能改变 L。这个条件界约束了“保持原同步服务时间、只优化取批或唤醒”的解释。它没有预测重构后的速度。

| 三轮 count 的原始次数合计 | 1 笔/批 | 2 笔/批 | 3 笔/批 | 4 笔/批 | 完成笔数 / 同步数 |
|---|---:|---:|---:|---:|---:|
| CNB overlay | 540 | 1,793 | 740 | 6 | 6,370 / 3,079 |
| CNB XFS | 547 | 1,818 | 691 | 12 | 6,304 / 3,068 |
| WSL2 ext4 | 591 | 841 | 809 | 518 | 6,772 / 2,759 |

直方图逐轮校验了帧数、同步数和完成数。#66 count 探针用 128 键，正式闭环用 1,024 键，两者都是四调用者、256 分片、4 KiB。Kevy 用其实际同步数与操作数核对每笔一次同步。该探针对 Nazo 帧头的解析仅用于 Nazo。上表是事件计数，其他三轮数值均逐轮算后再取统计量。[原始测量、方法及小型数据包 SHA-256](https://github.com/nazozero/nazo-state/issues/66) · [逐轮复算](paired.csv)

## 为什么官方 Kevy 在两条 CNB 路径领先

固定官方 `kevy-embedded=7.0.0`、`e756b61f68c90f889757914eed4ebe608e1ea0dd`、`core,persist`、Always。在单键 SET，调用者取得目标分片的写锁，复制传入值并更新内表，用 SET、key、value 切片编码 AOF 记录，flush、sync_data 成功后返回。各分片各自打开日志，不同分片无须等待同一个 WAL。同分片仍可能等待前一笔 I/O。该路径的内存变更发生在锁内，写 AOF 出错在这里以 Err 返回。Nazo 则先暂存变更，完整帧得到同步覆盖后才发布。源码入口见[SET](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L31-L36)、[记录写入](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs#L82-L112)、[AOF 同步](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs#L330-L379)、[分片打开](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs#L169-L193)。

在同属 #66 的 count 窗口，overlay 上 Nazo/Kevy 的 O 为 0.99/3.95，平均同步墙钟 1.40/1.83 ms。XFS 为 0.99/3.96、1.50/1.85 ms。Kevy 虽然每笔都同步且单次更久，却能使近四个调用者同时处在同步中。WSL2 ext4 上仍为 0.99/3.96，但单次耗时变为 4.55/8.73 ms，Nazo 自然批也扩大。#66 四文件 4 KiB 保持相同字节和每笔同步，串并行干预在 CNB 两挂载的配对收益分别为 3.126×、3.435×。这些计数、源码和隔离干预共同解释客体层吞吐机制。宿主调度、内核合并刷写及介质实际并发的份额没有辨识。

## 强同步的合同与已有反例

- **事务和恢复。** 一笔事务需要可验证的整体恢复决定，ACK 需要一项覆盖整笔的成功持久化证明。有依赖的 B 能观察 A 时，A 必须已持久并已发布，B 可以早于 A 的用户线程收到 ACK 继续。互不依赖的事务可以分别成功。基线以单 WAL 完整帧和有序完成前缀实现这些条件。已有 ACK 不可事后撤销，出现不确定 I/O 错误时停止后续发布，重开时未确认事务可完整存在。恢复修剪不完整尾部，完整帧校验失败则报错。checkpoint 的文件及目录同步和重放边界也须维持。[基线持久化](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/journal.rs) · [基线提交](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/commit.rs)
- **独立 ACK。** S1/S2 的同 inode 并发损失自然批，并支付同组排空。S3/S4 已用完整事务写入同一条 lane、按该批的同步证明 ACK。S4 中扣住 A 的真实同步成功返回，已准入的 B/C 能共用另一次同步并在释放 A 前各自 ACK。A 后续合成 EIO，重开仍能找回 B/C。只有 B 的对照则等到 A 释放。S4 的独立 ACK 发生在准入之后。两调用者低就绪时的准入等待、CPU 和普通路径守卫仍未通过。[S3/S4 正确性实验](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/FINAL_CORRECTNESS.zh_CN.md) · [PR #68](https://github.com/nazozero/nazo-state/pull/68)
- **共享分片。** #66 将四个无争用的双键事务改为共用第一个分片、第二个分片各自独立。overlay 的完整 API P99.9 从 12.45 ms 到 1,220.13 ms，共享组进入回调前 P99.9 为 1,218.59 ms。到 WAL 入队时这些请求已等过。P2 在另一客体改善了锁交接长尾，但共享组吞吐为基线 0.905×、CPU/op 为 1.204×。保留分片持有者、等待者及成功返回的关联观测。A2 的异步接受/写入确认与持久前缀 receipt 支持应用主动选择较弱确认，提前内存发布与本任务的同步后发布合同不同。[#66](https://github.com/nazozero/nazo-state/issues/66) · [P2 交接](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7298667540) · [A2](https://github.com/nazozero/nazo-state/pull/69)
- **公平强对照。** #64 的 4 KiB 同机、每键真实交替值、返回前同步对照为 Nazo/Kevy/Redis/Valkey 1,408/2,134/1,459/1,472 ops/s。Nazo/Kevy 配对 CPU/op 为 0.892×（5/5 较低），API P99.9 为 1.274×。Redis 8.12.0 和 Valkey 9.2.1 走 RESP、AOF always，部署 CPU 要合计客户端和服务端。#64 的 12 个 SIGKILL 对照和 #66 的 4,986 条 ACK 回读保留各自边界。Kevy 跨分片依次完成各 AOF。旧实验在首个分片完成同步、事务尚未 ACK 时退出，重开为 1/0。跨日志整笔恢复另行评价。#71 继承强同步组，新增 no/everysec 的组仅在对应确认级别比较。[#64](https://github.com/nazozero/nazo-state/issues/64) · [#71](https://github.com/nazozero/nazo-state/issues/71) · [Kevy 故障实证](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/REPORT.zh_CN.md)

## 新增完整引擎观测

在当前可写 guest ext4 上对原版公开 changing_write 做三轮轮换。每轮有原版 ELF、诊断 ELF 关闭追踪、同一诊断 ELF 开启追踪三组。所有进程限制在 guest CPU 0–3 的共享运行集，由 guest 调度各线程。这不同于把每个 worker 固定到各自的一个核。Rust 1.100.0，4 调用者、256 分片、1,024 键、4 KiB 交替值，1 秒暖机、5 秒测量。9 个进程共完成 203,136 笔测量写，全部通过存活值与干净重开的全键/全值核对。

- 追踪组共 68,992 笔写和 28,471 次成功同步。1/2/3/4 笔的真实批次分别有 4,395 / 10,937 / 9,833 / 3,306 个。三轮平均批大小为 2.423 / 2.423 / 2.424。28,468 对连续批次全部满足大小和 ≤5。有 25,376 对重用一个调用者，全部由此人领下一批，另 3,092 对无人重用。此处按 worker、ticket 和取批记录验证，包含测量结束前启动的最后一笔，排除跨暖机边界。
- 三轮封批时最老已就绪请求的年龄 P50 为 446 / 394 / 387 µs。前批 sync 成功返回至后批封口 P50 为 16.6 / 15.1 / 15.1 µs。各轮平均 sync 墙钟为 525 / 452 / 439 µs。“年龄”从 WAL 入队时刻算起，不含先前的分片等待。逐真实批大小的同步均值和 P50/P95 均保留。自然形成的批次大小和盘况可以相关，这个分组不能识别因果效应。
- 开启/关闭追踪在同一诊断 ELF 的配对吞吐范围 0.857–1.069×，CPU/op 0.824–1.379×。因此这些数据用来检验成员关系和计时边界，竞品排名仍取已有无探针窗口。tmpfs 的独立功能自验也只用于校验探针。当前 guest ext4 与 #66 WSL2 ext4 不是同一环境。[补丁、构建及采集命令](batch-trace/README.md) · [按轮结果与哈希](batch-trace/guest-panel.json)

## 设备资格与下一次目标测量

#73 在两台 EPYC 9K65/KVM 上给出了固定 guest 核的软件对照资格。两台 overlay 分别为 1.438、1.654 ms。第一台既有 XFS/md0（guest 20 盘 RAID0）为 1.220 ms。XFS 收据共 24 笔串行追加，每次写满 4 KiB 后只计 fdatasync，范围 0.977–2.370 ms，中位 1.2196265 ms。这与 #66 四调用者整引擎的每批同步平均墙钟在工作量、时钟边界和统计量上均不同。第二台只核验了 overlay。两台硬件与软件 perf 事件均 EPERM，sched_switch 不可读，cpuset 没有独占。零可见 throttle/steal 增量仍不能确定宿主调度。块节点、写缓存、掉电保护与物理故障域有待宿主及设备证据。[#73 资格](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304072358) · [S 的正式交接](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7304101949)

当前工作区仅有可写 guest ext4 /dev/vdb（254:16）。可见 overlay 均只读，未挂载 XFS。与 S4 同一 guest 身份/内核/挂载，本轮不增加独立宿主数。复用原 C 控制和 ELF，四调用者各 256 条，五轮，20 个进程逐字节回读共 20,480 条，每笔一次真实 fdatasync。

| guest ext4，配对五轮 | 并行/串行吞吐中位 [范围] | 平均在途，串→并 | 平均同步墙钟 µs，串→并 | 操作 P95 ms，串→并 |
|---|---:|---:|---:|---:|
| 同一 inode | 2.357× [2.050, 2.728] | 0.957 → 3.577 | 430 → 687 | 0.675 → 1.109 |
| 四个 inode | 2.424× [1.901, 2.727] | 0.961 → 3.842 | 485 → 805 | 0.786 → 1.208 |

逐轮 CSV 仅将原运行器的 CRLF 转成仓库的 LF。原字节 SHA-256 为 `42cf485b24ac17cf6013797997724028cd258cdcf6a589511fe3c2c6ff659209`。同文件组串行追加，改变 fdatasync 的互斥范围。四文件组放开 write+fdatasync。四文件并行/同文件并行中位 0.917× [0.818, 1.178]，仅 1/5 更快。计时包括系统调用内调度，20 组均为一帧一同步。单组只有 1,024 笔，P99.9 留空。[逐轮](guest_ext4.csv) · [运行器与构建身份](guest_ext4_environment.json) · [原设备控制](https://github.com/nazozero/nazo-state/blob/83c20d4ec35ec9aa86bb55a57e8fddd558936b3b/research/persistence-sync-concurrency/device/sync_control.c)

目标机上的最小测量按以下顺序进行。

1. 对确认过的挂载复核串并行 4 KiB 同文件/四文件控制，完整回读。固定 guest 核即可做软件对照。要归因真实设备并行，需要对应块层 issue/complete、写缓存与 flush/FUA 路径、后端和独占信息。要声称掉电保证，需要实际受控掉电或等价设备证据。分别保留各层的时钟和标识。
2. 同挂载运行 af3 与固定官方 Kevy，四调用者、256 分片、1,024 键、4 KiB、同键交替版本。无探针对照后另取同口径诊断。记录实际每批的成员和帧数、最老已就绪年龄、各批大小对应的同步服务时间、上一批完成至下一批开始、完成至各自 ACK，以及 CPU/op。争用时另将公开 API 进入、分片获取/前持有者、WAL 入队、同步、发布/返回关联到同一笔，排开同步前锁等待和已入队后的等待。S4/A2 已有结论不作为新基线。实际批大小改变后重新测 L。
3. 开放负载复用 #73 的计量法：排空暖机，先读 CPU 起始快照，再放行固定绝对到达。到期继续排空，CPU 覆盖完成的全体操作。同时列出 offered、截止完成、排空时长、API/等待/到达至 ACK 分位、逐窗债务与错误。网络合计客户端和服务端 CPU。测量快照的 1 ms 边界及外部服务样本均须纳入 CPU 资格。#73 的无追踪排空组 32/32 通过，同批连续暖机组 0/32，#71 历史连续组 1/60。连续积压单列，以保留用户实际遭遇的排队。#73 的 60k/200k 是 64 B 混合内存负载。持久写应以同设备测到的可持续速率定档，并保留空驱动控制。原计划到达可以精确重生，业务到达轨迹仍缺。[开放方法](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304074025) · [逐轮资格](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304079233)
4. 能复现且能改变完整引擎的成本才进入候选。重新核验 ACK 后恢复、跨分片整笔提交/依赖、注入 EIO 后失败封闭、独立 ACK 后遇到迟到错误、checkpoint。同机保留四引擎公平单键基准、普通内存/CPU/op及有足够样本的 P95/P99/P99.9 守卫。低样本与物理设备资格缺口保留在结论中。

## 已落地的 #73 开放负载驱动

[构建、用法和收据](open-handoff/README.md)。基于 #73 固定的绝对到达、排空栅栏及 CPU 资格代码，改为 4 KiB 强同步交替写，公开调用 Nazo Durable 和官方 Kevy Always。四个 worker 各自串行地提交所属键的请求，逐键跟踪两个可区分版本，并在计时结束后全量校验在线与重开状态。预定到达独立于完成，驱动排队可以累积。在这个模型里仍然最多四笔进入引擎，测量计划不能代替实际 WAL 就绪记录。物理设备及 Redis/Valkey 的新开放强同步轮次均待目标挂载。

低到达率可能让最后一个暖机请求在名义边界前就完成。原 #73 的排空路径此时可以提前重定测量原点，而以无符号时差导出的 trace 将该方向的位移压为 0。首次低速功能负控报 0，缺乏独立时间戳来精确反算提前量。新驱动在排空后先等到名义边界，读取 CPU 快照再放行。两引擎各 50 笔 measured、20 笔 warm 的 tmpfs 功能检查均通过。每臂 70 条预定到达逐条吻合，在线与重开的 16 个键逐字节一致。Nazo、Kevy 实测正移分别为 0.662、0.817 ms。另以 Nazo continuous 完成 200 笔测量，截止完成 195 笔，暖机跨界 57.854 µs，CPU 资格正确留空。上述检查只验证研究驱动与资格边界。#73 已发布的原高频工作量保持其原定义。

## 离线复算

已有 #66 小型数据包的 SHA-256 为 `75c5a8af16d4449d1f70b0587841adeccf52bd474f476761c8c613b49e1bf425`。以下操作读取其中两份 CSV。state model 仅依赖 Python 标准库。

```sh
python3 analyze66.py /path/to/issue66-data.tar.xz | diff - paired.csv
python3 model/closed_loop.py | diff - model/result.txt
```
