# ce961375 性能、长稳与不利结果索引

唯一受测生产提交为 `ce9613752e4dcde5eaca050302e612e53300a7e2`。U 原分支的既有补充面板、V 的 `a0800737` 和 C 针对同一提交的交叉证据分别归属原有实验。V 的 `88d93317` 另行评定后续 G1 两项，原 #76 的发布裁决仍见 `a0800737`。Stock 的最终状态由本次逐 ID 清册给出。[冻结合同](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/acceptance/criteria.json) · [V 发布裁决](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/QUALIFICATION.md) · [G1 独立裁决](https://github.com/nazozero/nazo-state/issues/77#issuecomment-7321712654)

## 七项指标

候选除以该行对照，先同轮配对再取中位数。连续值取四位小数。吞吐越高越好，其余六项越低越好。U 原生表左四列来自固定工作量 throughput 进程，右三列来自独立计时进程，按聚合角色读取。CPU 纳秒/实际操作只含工作阶段，内存为该阶段的离散峰值。原生 API 的分母与网络命令的分母分开。[U 原始逐轮比值和分母](https://github.com/nazozero/nazo-state/blob/9741ef6e76ea11ce9f7c009bc44e500a621c0aaf/research/51-frozen/receipts/native/native-pairs.csv) · [V 独立重算](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/native/REPORT.md)

| U 原生固定工作量，五对 | 对照 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 四调用者，65,536 键 GET | af3f425 | 0.8421 | 1.2158 | 1.0000 | 1.0000 | 1.0660 | 1.0649 | 1.1350 |
| 同上 | Kevy Embedded 7.0.0 | 0.9030 | 1.1620 | 0.9765 | 0.9760 | 1.0846 | 0.9984 | 1.0000 |
| 8,192 键，四调用者，80% 读、20% 写 | Kevy Embedded 7.0.0 | 1.2013 | 0.9035 | 0.9109 | 0.9047 | 0.3011 | 0.3496 | 0.4287 |
| 8,192 键，四调用者，双键成功事务 | af3f425 | 0.9851 | 1.0592 | 0.9935 | 0.9929 | 0.9585 | 1.0312 | 3.9785 |

C 对同一候选的独立短时五对补充数据中，客户端和服务端合计 CPU、RSS/PSS，Pipeline32 计整批时间。每个角色/每轮/每窗 ≥100,000 样本方可报 P99.9。表中的空缺按原资格保留。[C 全部七项与不利轮次](https://github.com/nazozero/nazo-state/blob/fb75e2202e91c40a1806a00727cfdf7045f4d9ac/research/76-stage83/paired-metrics.csv) · [V 对主要反例的独立复算](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/c83/REPORT.md)

| C 的同连接方式对照，五对 | 对照 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Sync GET 1 B，单连接 P32 | fc14d56a | 0.979 | 1.012 | 0.992 | 0.990 | 1.042 | 1.080 | 1.330 |
| Memory GET 4 KiB，四连接 P32 | fc14d56a | 0.687 | 1.014 | 0.997 | 0.997 | 0.906 | 0.968 | — |
| Memory 80/20，64 B，四连接 | Redis 8.12.0 | 1.223 | 0.922 | 1.028 | 1.054 | 1.037 | 0.928 | 0.768 |
| 同上 | Valkey 9.2.1 | 1.184 | 0.924 | 1.120 | 1.159 | 1.066 | 0.951 | 0.944 |
| Sync 替换 64 B，四连接 | Redis AOF always | 0.506 | 0.960 | 0.794 | 0.693 | 2.068 | 1.728 | — |
| 同上 | Valkey AOF always | 0.520 | 0.964 | 0.820 | 0.738 | 1.953 | 1.893 | — |

## 三个一小时与 ACK-crash

| 工作负载 | 供给 / 截止前 / 最终完成 | CPU µs/操作 | RSS / PSS KiB | P95 / P99 / P99.9 µs |
|---|---|---:|---|---|
| 原生 Memory，16,000/s | 57,600,000 / 57,600,000 / 57,600,000 | 1.224905 | 生命周期最大 RSS 22,296，暖期/晚期 PSS 16,288/16,808 | API 0.719 / 0.908 / 1.693 |
| 服务 Memory，40,000/s | 144,000,000 / 143,999,998 / 144,000,000 | 55.081 | 服务暖期/晚期 RSS 均 11,868，PSS 均 10,205 | 到点至完整回复 49.599 / 77.311 / 2603.007 |
| 服务 Sync，250/s | 900,000 / 900,000 / 900,000 | 4073.503 | 服务暖期/晚期 RSS 均 12,740，PSS 均 11,076 | 到点至完整回复 385.791 / 580.607 / 1574.911 |

CPU 为完整进程生命周期加外部观察方；服务 Sync 中负载进程占 4028.456 µs/op。服务 RSS/PSS 是 10–19、50–59 分钟窗口中位数。原生计划至完成的总体 P95/P99/P99.9 为 70.719/73.727/83.391 µs，两种边界使用同一 57,600,000 条操作。原生 32,768 个跟踪值正常 drop 后均无法升级弱引用。服务两条均零拒绝、零错误，+65 s 端点 FD 分别回到 5、8。每个部署只有一次一小时，三组合计 202,500,000 次最终完成。服务五段直方图仅留摘要，无逐请求或分角色的分钟尾部分布。原生有分钟及角色分位摘要，无无损桶。[原生小时](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/native-hour/REPORT.md) · [服务小时和两个原始 ZIP](https://github.com/nazozero/nazo-state/tree/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/hour)

U 与 V 两次四引擎 ACK-crash 各 12/12。各臂在 17、257、4,097 次确认后 SIGKILL、再打开，每次四引擎合计复核 17,484 条 ACK 与 384 个逐键恢复位置，恢复一笔额外完整在途写符合单写者合同。两轮实际执行均有不可变收据。ext4 来宾为 data=writeback、nobarrier，物理掉电未验。[两次 ACK 收据与独立输出](https://github.com/nazozero/nazo-state/tree/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/gates/cross-engine)

## 已归档面板与逐轮不利结果

| 面板 | 证据及结论 |
|---|---|
| 原生 540 进程 | 360 普通、180 附加、1,620 原件，V 重算 2,616 个已发值。45 行指标越线，普通 21、附加 24，可含同一批样本的聚合和唯一角色。8 位置含 2 个不同键，动态/已知布局静态吞吐、CPU、P99.9 为 0.590/1.696/1.847。1,310 个旧期限失效触发首次 sweep 检查中位 130,081 项，删除零。双键事务相对旧核心 P99.9 五轮为 11.283、7.342、1.053、3.978、0.998。U 的两份 pairs.csv 和 V 归档内 pairs.csv 保留每一轮。 |
| W1 六对 | F 当初两轮 Sync GET 吞吐 0.892/0.842，服务 CPU/op 1.135/1.160。U 用同一静态对照 ELF，六对容量吞吐/服务 CPU 0.995/0.911。D1 Memory GET P99.9 1.139，Sync 单键 EXISTS 最不利一轮 13.264。D1 Sync 双键 EXISTS 吞吐 0.9432、总 CPU 1.06645。W1 对照为 d7277dd6 的静态构建，W2/W3 另用直接 fc14d56a 对照。 |
| W2/W3 | V 重算 W2 756 和 W3 2,646 项，W3 144 个十万样本的 RTT 向量。单连接 D32 Memory EXISTS 对 fc14 的吞吐/服务 CPU/总 CPU 为 0.910/1.105/1.075，D1 吞吐 0.894、P95 1.129；同场 D32 对 Redis/Valkey 吞吐 1.400/1.490。W2 闭环 Memory 80/20 对 Redis/Valkey 吞吐 1.626/2.064，总 CPU 0.624/0.478。Sync 混合写各有一轮总 CPU 不利。W2 标准替换测量的末态与初始值相同，四臂独立后续控制用两代 64 次可分辨写与即时读、32 键 clean reopen；W2 无请求尾分位。 |
| 开放 105 进程 | 在 120,000/s Memory 零拒绝的五对，读/写 P99.9 对 Redis 1.191/1.234，对 Valkey 1.457/1.415，两组 P99 均更低。候选/Redis 读 P99.9 五对 6.122、1.191、0.066、1.025、4.299。60k/s 读 P99.9 对 Redis 1.442。Sync 250/s 写 P99 对 Valkey 1.121，2k/s 读 P99 为 1.128。240k/s 三臂各供给 7,200,000，Nazo/Redis/Valkey 拒绝 556,695/1,227,491/1,350,323，缺同完成量的 CPU 和尾部排名。各阶段独立直方图不能定位首次排队原因。 |
| 集中过期/大响应压力 60 进程 | 每轮前景 102,000 次 GET。65,536 个同期限键对 Redis/Valkey 的前景 P99.9 比 0.744/0.726，等量持久键控制为 1.100418/1.290459。逻辑缺失仅检查前 63 个键。无后台大读的普通 GET P99.9 为 1.246/1.183。512 KiB 竞争组零前景丢弃，但两个竞品各 0/5 轮能同时匹配两类完成量。每组只保留分位摘要及八个极值。 |
| 额外资源控制 | Memory/Sync 各完整校验 256 个 512 KiB 回复、20,000 个普通 GET，截止前 19,998/19,999，排空后全部完成。FD 回到 5/8。单个普通窗口仅 4,000 次，不具 P99.9 资格。 |
| C 独立短时面板 | 原生四调用者 4 KiB Sync 覆盖相对 af3 的 CPU/op 为 1.101；4 KiB Sync 四连接替换相对 Redis/Valkey 吞吐 0.529/0.521、P99 为 1.808/1.701。公共同步请求和 clean reopen 不能证明各引擎内部提交与设备掉电语义相同。 |

[panel-index.json](panel-index.json) 按九个面板逐一给出 239 个不可变路径、Git blob、字节数及归档内逐轮成员。原生归档成员 `pairs.csv` 含不利轮次与越线标记。W1 的 `paired.csv`、`summary.csv` 记录逐轮及顺序分层。W2/W3、开放、压力和资源的 `paired.csv`、`open-memory.json`、`open-sync.json`、`pressure-expiry.json`、`pressure-large.json`、`resource-review.json` 均在 `paired-controls.tar.gz` 中，各成员 SHA-256 已核对。C 独立表同时保留有利与不利配对。[原生索引](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/native/archive-members.json) · [W1 成员及 SHA-256](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/wire/report-files.json) · [网络、开放与压力成员](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/comparators/archive-members.json) · [W3 原件](https://github.com/nazozero/nazo-state/tree/2bd836be4afc6964aa883554c7f8f07d1cdbd358/research/77-independent-audit/performance/comparators/w3-raw) · [C 全部配对](https://github.com/nazozero/nazo-state/blob/fb75e2202e91c40a1806a00727cfdf7045f4d9ac/research/76-stage83/paired-metrics.csv)

运行 `python3 replay_metrics.py` 读取 `metrics-evidence.json` 的 15 件固定证据，通过 Git blob SHA-1 和 SHA-256 核验，复核三个汇总包的每一成员摘要，从 U 的五轮结果重算表内原生七指标，从两份服务小时 ZIP 复算暖晚内存并读取已验证的延迟及交付摘要。命令只读既有产物，输出为小型摘要。[U 原有复现实验入口](https://github.com/nazozero/nazo-state/blob/9741ef6e76ea11ce9f7c009bc44e500a621c0aaf/research/51-frozen/REPRODUCE.md)
