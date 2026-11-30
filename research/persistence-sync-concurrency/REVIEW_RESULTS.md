# S1 同步并发候选：独立结果复核

本文保留原 screen、设备、诊断和 fixed-work v1 的独立复核结果。随后执行的
24 过程共同停止长尾已全部完成，单独见 [TAIL_RESULTS.zh_CN.md](TAIL_RESULTS.zh_CN.md)；
两种测量口径和原始身份不合并。

审查对象是以 `af3f425c13d345e168eddb91dec60ee53baee237` 为基线的 S1（epoch drain）候选。本文只引用已完成的设备控制、36 个原 acceptance 进程、8 个同步插桩进程和 192 个 fixed-work 进程；不包含后续 S2 或尚未执行的长尾结果。

**设备层允许同一 inode 的同步重叠，已在本环境重复得到收益；S1 尚未把这个收益稳定转化为主要目标的引擎收益。** 原 3 秒闭环、四调用者 4 KiB screen 的候选/基线吞吐配对中位为 **0.978158**，CPU/op 为 **1.167689**，CPU/op 三轮都升高。fixed-work 同格吞吐中位为 **1.034281**，但基线与候选的 worker 完成时间分布显著不同，不能把它当成持续四调用者的等价确认。混合事务有值得保留的正向结果，不能据此宣称所有工作负载改善。下文保留正反结果，不授予 S1 性能通过资格。[原 screen 配对](evidence/screen-epoch-v1/pairs.json)、[fixed-work 配对](evidence/fixed-work-screen-v1/pairs.json)

## 1. 复核范围与身份

| 证据 | 完成范围 | 能回答的问题 |
|---|---|---|
| 继承 #64 | 旧引擎目标格 5 对；文件控制 20 进程 | 重算 65.2% 和 3.11 倍，并还原原控制条件 |
| 本次 device gate | 80/80；1/4 调用者、64 B/4 KiB、四种文件/锁组合、5 轮 | 当前文件系统是否支持同 inode 同步并发收益 |
| 原 acceptance screen | 36/36；两格、两 pass、三个引擎、3 轮 | 维持原 API adapter 的有限闭环筛选 |
| 同 ELF 同步诊断 | 8/8；四调用者 4 KiB 三对，单调用者 64 B 一对 | 每操作同步次数与调用重叠的机制观察 |
| fixed-work v1 | 192/192，72 个相邻配对 block | 所有请求格的有限筛选、逐角色分位数、CPU/内存、完整 bytes oracle |
| 原 qualified-tail v1 计划 | 24 个进程只注册，未执行 | 尚无合格 P99.9；因 fixed-work drain 问题转向另立共同停止模式 |

独立复算从原始 stdout/receipt 读回数据，未重新运行引擎或故障实验。192 份 receipt 与汇总 rows 一致；480 个 worker 的真实角色计数正确；360 个非空 request/API HDR 人群的桶计数、P95/P99 全部重算一致；56 组、1,288 项配对统计无差异。全部 192 轮均报告 live 与 clean-reopen 的 1,024 键全 bytes、精确版本 oracle 成功，退出码为 0，自有数据目录已删除。这验证的是成功运行的 oracle 收据，不是再次独立恢复原 WAL。[复算脚本](review_results.py)、[完整复算收据](evidence/results-review-v2.json)、[矩阵原始 rows 归档](evidence.tar.xz)（解包路径 `evidence/fixed-work-screen-v1/rows.jsonl`）。

原 screen 和同步诊断使用完全相同的 ELF：基线 `56f0ba02…`，候选 `066bcd69…`。新 fixed-work 使用同一份 Rust harness/依赖/编译器配置分别链接基线和候选，ELF 为 `9592d1c2…`、`aaeaf487…`。两类 harness 的工作生成与边界不同，结果不合并。[screen 身份](evidence/screen-epoch-v1/identity.json)、[诊断身份](evidence/sync-diagnostic-v1/identity.json)、[fixed-work 构建收据](evidence/fixed-work-screen-v1/builds.json)

fixed-work 实际执行的 controller SHA256 为 `3196e4ea68e66f9bb9015e7a763f52c80a5ca2883b6ac69831d0cd92d8023e93`，已保存为 [run-source.py](evidence/fixed-work-screen-v1/run-source.py)。后来已注册 tail 使用的 `6e275abf…` 版本只增加每个子进程完成后的 `ROLE_QUALIFICATION` 打印。不能将当前 runner 身份回填到旧测量；旧环境记录与 Rust/ELF 身份保持不变。[实际环境](evidence/fixed-work-screen-v1/environment.json)、[原 tail 计划](evidence/qualified-tail-1rep/tail-plan.json)

## 2. #64 的数值正确，但 3.11 倍来自四个文件

逐轮重算得到 #64 四调用者 4 KiB 的 Nazo/Kevy 吞吐比中位 **0.652365**，范围 **0.628825–0.662430**。原隔离控制的 parallel/serial 中位为 **3.114933**，范围 **2.906213–3.786000**。原源码为每个 worker 独立创建 `lane-i` 文件：串行组用一个全局锁覆盖写入和 `fdatasync`，并行组各自用锁。两组均每次请求执行一次真实同步，4×1,024 个预生成记录，结束逐字节校验四个文件。**原控制没有测试同 inode。** 它支持调查同步串行化，不能直接说明单 WAL 的可得倍数，更不能把 3.11 乘到引擎吞吐上。[#64](https://github.com/nazozero/nazo-state/issues/64)、[继承 CSV](evidence/inherited-cnb64/formal-durable.csv)、[控制 CSV](evidence/inherited-cnb64/io_control.csv)、[原控制源码](evidence/inherited-cnb64/io_control.py)、[档案校验与复算](evidence/inherited-evidence-review.json)

两轮研究的运行环境不同。#64 是 Linux 5.4.241、EPYC 9K65/KVM、调用者 CPU 144/146/148/150、`/workspace` overlay；本次是 Linux 6.18.57、可见 CPU 0–8、调用者 0/1/2/3、`/workspace` 挂载 `/dev/vdb` ext4。当前 CPU 拓扑、物理独占性、隐藏资源限制和控制器掉电保证未知。`/tmp` 为 tmpfs，只放协调锁；测量数据在 `/workspace`。不能跨环境把绝对吞吐差当代码收益，亦不能把该虚拟块设备环境称为已经验收的目标物理持久设备。[#64 环境](evidence/inherited-cnb64/environment.compact.json)、[当前设备环境](evidence/device-gate/environment.json)、[当前详细环境](evidence/current-environment-detail.json)

## 3. 当前设备门：同 inode 能重叠，同步本身仍有尾部代价

以下为四调用者的逐轮比值中位；方括号是五轮的最小/最大值。吞吐越大越好，其余比值越小越好。

| 比较 | 大小 | 吞吐比 [最小, 最大] | CPU/op | P95 | P99 |
|---|---:|---:|---:|---:|---:|
| 同 inode parallel/serial | 64 B | 2.296698 [1.645283, 2.548470] | 0.898662 | 1.880701 | 0.828003 |
| 同 inode parallel/serial | 4 KiB | 2.303403 [1.902282, 2.983172] | 0.815248 | 1.665164 | 0.611274 |
| 四文件 parallel/serial | 4 KiB | 2.638165 [1.484818, 2.934687] | 0.748508 | 1.493917 | 0.747971 |
| 四文件 parallel/同 inode parallel | 4 KiB | 0.944061 [0.585000, 1.333404] | 0.892542 | 1.157894 | 1.399287 |

同 inode 组每 worker **独立 open** 同一个文件，未使用 `dup`；串/并两组均对完整 append 保持短锁，串行组另将同步放在锁内。80 轮共 204,800 个记录的完整 bytes、身份、顺序、长度与数量校验通过。同 inode parallel 的吞吐在两种大小均 5/5 更高，但 **P95 也均 5/5 更差**。单调用者负控分散较大，不宣称单线程收益；四文件相对同 inode 在 4 KiB 只 2/5 更快，未建立分区日志的必要性。[控制源码](device/sync_control.c)、[逐轮原始收据](evidence/device-gate/rows.jsonl)、[完整设备结果](device/RESULTS.md)

这些是预生成 payload、每操作一次同步的文件系统控制，非引擎 group commit；未模拟事务协调、提交发布、失败毒化或恢复，也没有 cold-cache、O_DIRECT、物理掉电实验。RSS/PSS 为控制程序本身的端点数据，不是数据库内存。每轮最多 4,096 样本，没有 P99.9 资格。[设备方法](device/README.md)、[设备审计](evidence/device-gate/audit.json)

## 4. S1 确实增加同步重叠，同时降低了每次同步覆盖的操作数

从 8 轮诊断原始 `events.txt` 按测量记录的进程 CPU 时钟两端精确差分，8/8 唯一匹配、同步错误为 0。四调用者 4 KiB 的三轮描述性列中位如下；这些列中位不能彼此相除来代替配对统计。

| 指标 | 基线 | S1 | S1/基线配对中位 [最小, 最大] |
|---|---:|---:|---:|
| sync/op | 0.412946 | 0.658118 | 1.571878 [1.569482, 1.768874] |
| 每次同步覆盖的操作数 | 2.421622 | 1.519484 | 0.636182 [0.565331, 0.637153] |
| 平均在途同步调用数 | 0.919632 | 2.072833 | 2.251376 [2.206170, 2.527983] |
| 每次同步调用 wall time | 1.127637 ms | 1.627944 ms | 1.443677 [1.317670, 1.511395] |

同期插桩吞吐比中位只有 **0.991989**，范围 **0.945483–1.066773**；它只用于解释机制，不参加未插桩性能排名。单调用者 64 B 的基线与候选都是 1 sync/op，没有 group commit 的节省。[诊断原始数据](evidence/sync-diagnostic-v1/rows.json)、[计数器源码](sync_probe.c)、[诊断执行器](observe_sync.py)、[独立事件复算](evidence/results-review-v2.json)

“平均在途数”是同步调用 wall time 之和除以测量窗口，重叠时可以大于 1；不是耗时百分比。调用 wall time 包含内核等待和调度，不等于物理设备服务时间。对同一轮定义 `N` 为操作数、`S` 为同步次数、`T` 为窗口、`L` 为平均同步调用时长、`C` 为平均在途数，恒等式为 `N/T = C / ((S/N) × L)`。增加 `C` 并不自动提高吞吐；本诊断同时观察到 `S/N` 和 `L` 增大。这个算术关系与较低的合并密度一致，**不能单独证明多出的 syscall 解释了全部 CPU 代价，也不能把独立 pass 的时间拼成因果分解**。[原测量窗口](../../acceptance/closed/main.rs)、[诊断复算](evidence/results-review-v2.json)

## 5. 原 3 秒 acceptance screen：主要目标没有稳定收益

同一 rep 的候选/基线比值先算，再取三轮中位。吞吐/CPU/内存来自 throughput pass；P95/P99 来自独立 latency pass。

| 格 | 吞吐比 [最小, 最大] | CPU/op 比 [最小, 最大] | adapter/API P95 比 | adapter/API P99 比 |
|---|---:|---:|---:|---:|
| 1 调用者，64 B | 1.064992 [0.934804, 1.097097] | 0.968598 [0.796628, 1.283970] | 1.116606 | 1.113376 |
| 4 调用者，4 KiB | 0.978158 [0.693088, 1.029529] | 1.167689 [1.158843, 2.081051] | 0.987882 | 1.086565 |

4 KiB 对 Kevy 的吞吐比中位 **0.920527**、CPU/op 比 **1.127636**；候选的 RSS/PSS 比 Kevy 为 **0.853212/0.849098**，相对基线约 **1.005071/1.005002**。4 KiB latency pass 的 CPU/op 也三轮均高于基线，但与 throughput pass 分开保留。该 screen 采用全局随机顺序而非相邻配对 block，只有三轮且波动明显，适合筛选，不构成小差异的确认性结论；所有 P99.9 均为空。[screen 方法快照](evidence/screen-epoch-v1/screen-source.py)、[逐轮数据](evidence/screen-epoch-v1/rows.jsonl)、[配对统计](evidence/screen-epoch-v1/pairs.json)

## 6. fixed-work v1 完整有限矩阵

每 worker 1,024 次完成，3 轮；1/4 调用者×64 B/4 KiB×三种 workload×两 pass。`mixed50` 每周期各一读一写；`mixed_tx` 为 50% 读、25% 独立递增、25% 两键事务，实际角色计数已从每 worker 循环重建。Kevy 只参加前两类工作，未冒充相同跨分片事务合同。两键由默认 RandomState 分片，benchmark 不强制每个事务跨分片；真正跨分片原子性的证明应查独立正确性实验。[方法与审计边界](BENCH_AUDIT.md)、[固定计划](evidence/fixed-work-screen-v1/plan.json)

### 吞吐、CPU 与内存

本表全部取独立 throughput pass。所有比值为 S1/基线；“更快轮数”只计实际三轮，不是统计显著性判断。

| workload | 调用者 | payload | 吞吐比 [最小, 最大] | 更快 | CPU/op 比 | RSS/PSS 比 |
|---|---:|---:|---:|---:|---:|---:|
| changing_write | 1 | 64 B | 0.994220 [0.906633, 1.095314] | 1/3 | 1.067472 | 1.001647 / 1.002292 |
| changing_write | 1 | 4 KiB | 0.845965 [0.811023, 1.158792] | 1/3 | 1.041476 | 1.000466 / 1.000486 |
| changing_write | 4 | 64 B | 1.051373 [0.994320, 1.130360] | 2/3 | 1.468177 | 1.004754 / 1.006518 |
| changing_write | 4 | 4 KiB | 1.034281 [0.917907, 1.177170] | 2/3 | 1.282212 | 0.998513 / 0.998457 |
| mixed50 | 1 | 64 B | 1.118792 [1.031819, 1.213251] | 3/3 | 0.739316 | 1.000000 / 1.000000 |
| mixed50 | 1 | 4 KiB | 1.092512 [0.951016, 1.112969] | 2/3 | 1.045236 | 1.000247 / 1.000257 |
| mixed50 | 4 | 64 B | 1.110078 [1.031945, 1.280029] | 3/3 | 1.359133 | 1.022187 / 1.030418 |
| mixed50 | 4 | 4 KiB | 0.996975 [0.851762, 1.088132] | 1/3 | 1.424419 | 0.999781 / 0.999773 |
| mixed_tx | 1 | 64 B | 0.968561 [0.952139, 1.008170] | 1/3 | 0.838391 | 1.001642 / 1.002282 |
| mixed_tx | 1 | 4 KiB | 1.069802 [1.009493, 1.308405] | 3/3 | 1.042727 | 0.999522 / 0.999502 |
| mixed_tx | 4 | 64 B | 1.003518 [0.856911, 1.102236] | 2/3 | 1.408665 | 0.996923 / 0.995827 |
| mixed_tx | 4 | 4 KiB | 1.164839 [1.085894, 1.196596] | 3/3 | 1.082997 | 0.972015 / 0.970988 |

四调用者六格的 CPU/op 中位全部大于 1，范围 **1.082997–1.468177**，18 个逐轮比较中 17 个升高。4 KiB `mixed_tx` 的吞吐三轮更好，但 CPU/op 亦三轮更高。内存量级相近，RSS/PSS 的小差异仍受采样与分配状态影响。[全部配对](evidence/fixed-work-screen-v1/pairs.json)、[独立复算](evidence/results-review-v2.json)

官方 Kevy 比较也完整保留。以下是 S1/Kevy 的 throughput pass 配对中位，没有事务格：

| workload | 调用者 | payload | 吞吐 | CPU/op | RSS/PSS |
|---|---:|---:|---:|---:|---:|
| changing_write | 1 | 64 B | 1.038009 | 0.850235 | 0.507513 / 0.425962 |
| changing_write | 1 | 4 KiB | 0.834302 | 1.041339 | 0.835280 / 0.829741 |
| changing_write | 4 | 64 B | 0.767251 | 1.871903 | 0.519870 / 0.443005 |
| changing_write | 4 | 4 KiB | 0.906787 | 1.289164 | 0.850254 / 0.845589 |
| mixed50 | 1 | 64 B | 1.179844 | 0.704281 | 0.514382 / 0.432707 |
| mixed50 | 1 | 4 KiB | 1.106256 | 0.833350 | 0.827431 / 0.821311 |
| mixed50 | 4 | 64 B | 0.765754 | 1.652798 | 0.536606 / 0.460213 |
| mixed50 | 4 | 4 KiB | 0.846757 | 1.253792 | 0.846382 / 0.841489 |

本 harness 对两引擎使用相同的可复用 borrowed 输入缓冲，Nazo API 要求的 ownership clone 在其 adapter 内计时，Kevy 最短 borrowed set 的内部复制亦计入；旧 acceptance adapter 不同。因此不能把本表与 #64 或原 screen 合并成一条改进曲线。[输入/API 方法](bench/README.md)、[harness 身份](evidence/fixed-work-screen-v1/builds.json)

### 逐角色尾部

本表为独立 latency pass 的 request 边界配对中位，每格写作 **P95 / P99**。API 边界及每轮极差留在原始 pairs 中，并已一并重算。

| workload | 调用者 | payload | 读 | 写 | 事务 |
|---|---:|---:|---:|---:|---:|
| changing_write | 1 | 64 B | — | 1.1864 / 1.0325 | — |
| changing_write | 1 | 4 KiB | — | 1.0614 / 1.1293 | — |
| changing_write | 4 | 64 B | — | 0.9189 / 1.0169 | — |
| changing_write | 4 | 4 KiB | — | 0.9001 / 1.0292 | — |
| mixed50 | 1 | 64 B | 0.9613 / 0.9512 | 1.0206 / 0.8488 | — |
| mixed50 | 1 | 4 KiB | 0.9954 / 1.0124 | 1.0413 / 0.8993 | — |
| mixed50 | 4 | 64 B | 1.1816 / 0.1855 | 1.0810 / 1.2221 | — |
| mixed50 | 4 | 4 KiB | 0.9749 / 0.8401 | 1.0557 / 1.2085 | — |
| mixed_tx | 1 | 64 B | 1.1030 / 1.3275 | 0.9803 / 0.9616 | 1.0939 / 1.7049 |
| mixed_tx | 1 | 4 KiB | 1.0867 / 1.0570 | 0.9604 / 1.9153 | 1.1474 / 1.3616 |
| mixed_tx | 4 | 64 B | 0.8802 / 0.9882 | 0.9750 / 1.2102 | 0.9098 / 0.9823 |
| mixed_tx | 4 | 4 KiB | 1.0989 / 1.0886 | 0.8042 / 0.7598 | 0.7655 / 0.7141 |

4 KiB 四调用者 `mixed_tx` 的写/事务 P95、P99 四项均 3/3 更低；其他格没有一致的普遍改善。单个人群仅 **256–4,096** 样本，尤其 P99 可能仅对应少数尾部事件。全部 1,152 个人群输出的 P99.9 都为空，不将多个角色、pass 或轮次相加取得资格。[逐角色配对](evidence/fixed-work-screen-v1/pairs.json)、[逐桶重建收据](evidence/results-review-v2.json)

### 必须保留的两个测量边界

**固定工作包含不同程度的并发下降尾段。** `drain_fraction=(last_worker_end-first_worker_end)/last_worker_end`。四线程数据分层如下：

| 来源 | 进程数 | drain 中位 | 范围 | 超过 10% |
|---|---:|---:|---:|---:|
| 基线 | 36 | 34.773% | 10.483–50.439% | 36/36 |
| S1 | 36 | 0.730% | 0.082–1.844% | 0/36 |
| Kevy | 24 | 0.818% | 0.224–2.556% | 0/24 |

最坏是 `0139-r2-baseline-mixed50-t4-s4096-latency`：最早 worker 在 491,971,365 ns 结束，最后 worker 在 992,653,054 ns 结束，后段占 50.4387%。这不是测量算错，而是此固定批任务真实完成形态；它不等于恒定四调用者的持续服务吞吐/尾部。本文不从端点直接归因于锁调度。原 3 秒 screen 仍是主要目标的独立参照。原 qualified-tail 计划未执行，将另立使达标 worker 继续发真实请求、直到所有 worker 达标才共同停止的 tail-only 方案；最后在途请求的 drain 仍须记录。[该轮原始收据](evidence/fixed-work-screen-v1/0139-r2-baseline-mixed50-t4-s4096-latency.json)、[全部 drain 复算](evidence/results-review-v2.json)

**RSS/PSS 是有限频率采样峰值。** 已核对 9,444 次采样的开始/结束时界均在记录的 CPU 窗内，最后一次采样在 worker 完成后、CPU 计数结束前；`memory_before` 在源实现中被排除。请求采样间隔为 20 ms，但实际最长开始间隔达到 **51.489 ms**，不能称连续监测。v1 只保存每次采样时界和汇总峰值，没有保存每次 RSS/PSS 数值，故可以复核时间窗口及 `peak >= final sample`，**不能从原始逐点序列独立重建最大值**。CPU/op 使用进程 CPU 除以真实操作数，吞吐使用最后 worker 结束时间，两者窗口差异已逐轮保留，不能混作同一个 wall 分母。[v1 内存/CPU 收据归档](evidence.tar.xz)（解包路径 `evidence/fixed-work-screen-v1/rows.jsonl`）、[源码审计](BENCH_AUDIT.md)、[复算限制](evidence/results-review-v2.json)。

## 7. 可吸收的结论与后续门槛

保留“同 inode 同步并发有效”这项设备结论、S1 的正反性能收据，以及每操作同步次数增加的机制证据。不能把设备控制收益当作引擎倍数；S1 在主要 screen 及 CPU 维度尚不满足提升理由。混合事务的正向格可以指导后续验证，但不能替代完整 P99.9、单线程回归与独立故障合同验收。[设备结果](device/RESULTS.md)、[完整矩阵](evidence/fixed-work-screen-v1/pairs.json)

本审查没有重跑故障注入、SIGKILL 或物理掉电。性能进程的 clean reopen 不足以证明 ACK 持久、跨分片原子和故障毒化合同；应分别引用独立故障研究。原长尾计划是未执行计划，不能计为样本或已通过门禁。新共同停止模式必须另冻源码、ELF、计划和输出，保留旧 fixed v1 的原始身份，所有 active role 的 request/API 人群在单个进程各达 100,000 后才发布 P99.9。[原未执行计划](evidence/qualified-tail-1rep/tail-plan.json)、[复算脚本](review_results.py)

复核既有数据（只读，不编译、不计时，输出文件须不存在）：

```sh
python research/persistence-sync-concurrency/review_results.py \
  --out evidence/results-review-recomputed.json
```

脚本还接受重复的 `--matrix <已完成的 run.py 输出目录>`，以及 `--matrix-only`，逐组审查而不拼接人群。后续 v2 已增加显式 keep-callers 分支，保留 fixed 的严格等量断言；共同停止/实际 extra 工作与原值内存重建另行验证。该工具更新未改变本文 v1 数据。[v2 方法、功能门与独立计划](TAIL_V2.md)
