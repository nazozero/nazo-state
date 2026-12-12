# TS R6：公开嵌入式入口的实际 18 格结果

## 结论

在这次冻结的 **远端 Memory TimeSeries、单连接 P1、固定 1,024 次完整调用** 合同下，native 对照在 command 和 request 两种公开入口均有明确收益：三块逐对比值的中位数显示，完整调用完成率约为 parent 的 **12.7–13.4 倍**，API 返回 P99 下降约 **94%**，包含 peer、embedded driver 与 observer 的 phase 总 CPU 下降约 **92%**。driver 自身的 CPU 也下降，没有只报告 peer 降幅。

这不是最大吞吐测试，不是 open-arrival TCP 公平性测试，也不是普通未使用 TS 路径的复测。**既有 ordinary 378 的不利结果依然约束采用决定；本报告不宣布候选采用、全局隔离完成或最新 PR head 通过。** 原表仍有 7 项单基线不利比较，全部保留在下文及完整 CSV。

## 冻结合同与真实闭合

产品对照为 parent `c776ac89d4a645539c3fa47358a83733aeb9d73c` / tree `a3f328bb3c94eb1d1337841874361bf4d675f60d`，native `ec86cb65ba8d9733c42106495a9ace0e43ab317e` / tree `d318b840bc25ed1d5470937a35405b0c2b89e083`。Actions 是新 run `48985924414`；addon helper `da703fc5b8f0c3ae4d73eaf64f3b0e305644c785` 与正常 producer `0030ed83d44f147963fa3fa2c663ad7f94fbe662` 分别绑定，未以旧 normal run 冒充新构建。完整默认功能、纯 Rust、O3/CGU1/ThinLTO/debug=1 的原正常配方保持。

执行源码 index `84e43163770d86d959d4587c21667926ef1ef1de9d13976798e5fbe95318f4d0`，实际完成 binding `011677ee7bba70a22677b44b0d9cc16c2387522ec59c3ce038f365963ce3c90c`。14 ELF 审计和四运行文件物化的完整 SHA/CRC/来源证明见独立 artifact/materialization 报告；其中 addon 原始 Git header 不可得、仅它使用官方 API pin 的边界继续保留。

每个入口三块，块内原顺序分别为 p0→c0→p1、p1→p0→c0、c0→p1→p0。共 **18 格、18,432 次调用**，每次返回 **272,390 字节**，固定 128 系列×128 样本、COUNT128、原标签/ACL/DB0/AUTH→SELECT/TTL。两臂通过公开 command/request 及真实产品 RESP 编解码；没有私有 shortcut 或关闭 feature。peer 使用 CPU0–2 的默认三个 reactor，driver CPU3–5，observer CPU8；每格原 300 秒门限、失败收尾和 128 MiB raw 预算保持。48 MiB 是物化阶段另外明确的余量，不冒称原执行合同要求。

外层 session **77443 实际 exit 0**，18 个 owner 均 waited/quiescent，无 timeout、signal、interruption、失败格或重跑。面板区间 **1,195.883 秒**。原独立 `read_raw.py` 的 session **26505 同样实际 exit 0**，owned reader 2.802 秒并已回收。它从原始文件逐项验证：

- **6,411 个 raw 文件、34,258,205 字节**，完整哈希 inventory 保留。
- 18,432 行唯一序号/时间/回复大小/exact 证据及正常退出。
- **36** 份完整预检 RESP，**2,304** 对逐字节相等 DUMP、**2,304** 条 TTL。
- **54** 个 worker/peer/driver 进程实例的生命周期与回收。
- **17** 对相邻 owner Unix 时序、raw monotonic 时序，以及所有 cell 均处于真实 panel bounds。
- 面板开始/结束的四运行文件完整 hash、路径、mode、device、inode 相等。

独立总审计 `audit.json` 为 240,949 字节，SHA256 **`6c1131cbb4e76c8cea50ea5c12c3f9db61bf50759ae14aa9b768ddc12f83a2b3`**。本报告随后只读该审计与小 CSV，从 18 个 cell 值重算全部原配对表，**3,498 项数值／布尔检查通过**，没有重跑产品或以 summary 替代 raw 读者。闭合/source/raw inventory pins 见 `evidence-pins.json`。

## 调用完成率与 P99

以下每个绝对值列是三个块各臂的中位数，顺序 **p0 / c0 / p1**；百分比列是三个块逐对比值的中位数，因此不能拿绝对值中位数再相除来复原它。command/request 分开报告，没有跨入口合池。

| 入口 | 指标 | p0 / c0 / p1 中位数 | c0 对 p0 | c0 对 p1 |
|---|---|---:|---:|---:|
| command | 完整调用完成率（次/s） | 10.572 / 142.650 / 10.670 | +1241.18% | +1224.06% |
| command | API 返回 P99（ms） | 149.423 / 8.760 / 153.088 | -94.14% | -94.31% |
| command | 验证及 drop 后 P99（ms） | 154.856 / 14.148 / 159.268 | -90.86% | -91.12% |
| request | 完整调用完成率（次/s） | 11.105 / 140.658 / 10.871 | +1173.14% | +1209.21% |
| request | API 返回 P99（ms） | 146.684 / 8.763 / 142.475 | -94.35% | -93.85% |
| request | 验证及 drop 后 P99（ms） | 152.784 / 13.249 / 147.578 | -91.08% | -91.06% |

每格 P99 来自该格 **1,024 个**实际样本，未合并 p0/p1 或借用其他格补足样本。这里只有三块描述性对照，没有显著性或跨环境稳定性声明。

计时边界来自冻结 driver：`api.invoke()` 前记 begin，返回后记 api_return；随后完整解析并验证回复、读取大小、drop 回复，再记 verified。完整调用完成率用整个 1,024 调用循环耗时计算，**包含验证/drop 和循环成本**；写 CSV/屏障在循环之后。API P99 不含这些后处理，verified P99 包含。二者都是逐样本独立分位数，**不能用两个 P99 相减作为验证/drop 的 P99**。

每格只保留两份完整 preflight wire；全部 timed 回复由固定、真实链接的 Rust driver 逐次完整检查。独立 raw reader 重放 CSV exact/序号/时间/大小和自然退出，不声称解码了 18,432 份被完整保存的 timed wire。64 KV/pulse、嵌入式 DBSIZE/PING 最终检查由同一 driver 与 exit 0 支持，未伪称额外 final wire transcript。

## CPU：分开列组件，并核对总量

Phase 表单位为 **CPU 秒**，仍按 p0 / c0 / p1 中位数排列。它覆盖 ready→measured 观察边界，包含输出/observer 屏障开销；不等同于只给 `api.invoke()` 记账。

| 入口 | phase 组件 | p0 / c0 / p1（CPU s） | c0 对 p0 | c0 对 p1 |
|---|---|---:|---:|---:|
| command | peer | 84.239559 / 0.806707 / 83.151835 | -99.03% | -99.02% |
| command | embedded driver | 10.720828 / 6.047016 / 10.841055 | -43.60% | -43.59% |
| command | observer | 0.003260 / 0.005217 / 0.004829 | +52.80% | -2.70% |
| command | 三者合计 | 94.948178 / 6.856235 / 93.998252 | -92.73% | -92.58% |
| request | peer | 80.062085 / 0.803333 / 82.126840 | -99.01% | -99.04% |
| request | embedded driver | 10.137505 / 6.155041 / 10.125746 | -39.28% | -39.15% |
| request | observer | 0.003299 / 0.002026 / 0.002630 | -14.44% | -14.60% |
| request | 三者合计 | 90.201562 / 6.961653 / 92.244133 | -92.31% | -92.51% |

peer、driver 与 observer 来自不同主体，phase 合计包含三者，未把 driver 的验证或协议消费成本移出总量。作为另一个范围核对，原 `whole_waited_child_tree_cpu_ns` 覆盖已经等待回收的 worker 及其 peer/driver 后代；它与其中的 driver/peer 组件重叠，**不能再次相加**。本报告只把它加上不重叠的 supervisor CPU，单列为 6 行派生表 `derived-lifecycle-total-cpu.csv`，不悄悄增加原 318 行指标口径：

| 入口 | waited child tree + supervisor（CPU s，p0 / c0 / p1） | c0 对 p0 | c0 对 p1 |
|---|---:|---:|---:|
| command | 95.543598 / 7.034095 / 94.495285 | -92.57% | -92.42% |
| request | 90.620254 / 7.146863 / 92.794042 | -92.14% | -92.35% |

该 lifecycle 合计涵盖每格进程建立、等待、回收及其原 final 检查范围；不包含全局 source/ELF 前后 hash、离线 raw reader、报告生成或 root 的其他工作。它与 phase 统计是两个范围，不能互相叠加。本轮 phase 总量与包含回收的上述总量均降低，仍保留下列 observer/worker 分项不利。

## 所有不利项与 A/A

原指标表 **318 个配对行、636 个单基线比较**；其中 5 行合计 **7 项 adverse**：command 6 项、request 1 项。两行同时劣于两个 parent，另外三行各劣于一个。下表列全量 5 行；绝对值均为 **毫秒 CPU**，两个百分比仍完整显示，包括不属于不利项的另一基线。

| 入口 | 块 | 指标 | p0 / c0 / p1（ms CPU） | c0 对 p0 | c0 对 p1 |
|---|---:|---|---:|---:|---:|
| command | 0 | `phase.observer_cpu_ns` | 3.414002 / 5.216521 / 5.361185 | +52.80% | -2.70% |
| command | 2 | `phase.observer_cpu_ns` | 2.333187 / 6.384055 / 2.385995 | +173.62% | +167.56% |
| command | 0 | `lifecycle.worker_function_cpu_ns` | 24.557000 / 28.165000 / 29.212000 | +14.69% | -3.58% |
| command | 2 | `lifecycle.worker_function_cpu_ns` | 20.343000 / 30.244000 / 21.822000 | +48.67% | +38.59% |
| request | 0 | `lifecycle.worker_function_cpu_ns` | 29.823000 / 27.329000 / 19.947000 | -8.36% | +37.01% |

例如 command block2 的 observer 比两 parent 多约 4 ms，worker function 多约 8–10 ms，均是实际观测，没有删除或归零。没有把它们直接归因于产品实现，也没有用 A/A 摆幅宣布这些差异不存在。对应成本已包含在各自 phase 或 lifecycle 总量中；原表和全部 636 比较随报告保留。

父本 p1/p0 的三个块摆幅如下，完整 53 指标的中位数与 A/A 范围在 `metric-medians-and-aa.csv`：

| 入口 | 指标 | 三块 p1/p0 变化范围 |
|---|---|---:|
| command | 完成率 | +0.92% … +4.62% |
| command | API P99 | -0.82% … +8.49% |
| command | 验证/drop 后 P99 | -1.12% … +10.19% |
| command | phase 总 CPU | -4.62% … -1.00% |
| command | measured driver Anonymous | +1.08% … +49.75% |
| request | 完成率 | -2.75% … -1.16% |
| request | API P99 | -8.13% … +4.40% |
| request | 验证/drop 后 P99 | -8.82% … +2.49% |
| request | phase 总 CPU | +1.09% … +2.70% |
| request | measured driver Anonymous | -17.73% … -3.35% |

这些 A/A 差异说明单块结果并非无噪声。这里没有做噪声扣除、基线择优、不同块拼接、显著性推断或跨面板池化。

## 内存与线程：有实际 smaps，但不等于分配计数

每格在 ready 与 measured 两个屏障，各对 peer/driver 做一次观察，共 **72 个进程快照**。两臂每个观察点都是 peer **5 个线程**（server、nazo-lua、nazo-io-0/1/2），driver **1 个线程**；完整 smaps 的可执行文件 inode 与本轮实际正文相符，线程枚举 transient 为 0。这个结论只覆盖观察点，不能证明连续运行的线程峰值或从未发生临时线程。

下面是 measured 屏障的 KiB 中位数，每格仍按 p0 / c0 / p1。两臂在 ready 前已经使用 TS 完成预检，因此这不是 never-TS 冷态，也不能替代另行完成的 9 格冷态 census。

| 入口 | 主体 | RSS（KiB） | PSS（KiB） | Anonymous（KiB） |
|---|---|---:|---:|---:|
| command | peer | 34412 / 23916 / 34644 | 33555 / 23078 / 33787 | 15816 / 7776 / 15820 |
| command | driver | 17288 / 10940 / 18216 | 16432 / 10087 / 17360 | 7116 / 3464 / 8520 |
| request | peer | 34444 / 21916 / 34352 | 33587 / 21075 / 33495 | 15740 / 7828 / 15768 |
| request | driver | 18100 / 10560 / 18172 | 17244 / 9707 / 17316 | 8404 / 2836 / 7280 |

RSS/PSS 与 Anonymous 是分别观察的原值，均没有用旧 same-ELF/inode 反例做校正。完整 smaps 另保存了实际映射分组；例如 measured 的 executable text RSS，以及 executable-other 映射中仍计入 Anonymous 的数值如下：

| 入口 | 主体 | executable text RSS（KiB，p0/c0/p1） | executable-other Anonymous（KiB，p0/c0/p1） |
|---|---|---:|---:|
| command | peer | 15216 / 12888 / 15408 | 668 / 668 / 668 |
| command | driver | 6944 / 5376 / 7120 | 636 / 636 / 636 |
| request | peer | 15296 / 11356 / 15564 | 668 / 668 / 668 |
| request | driver | 7120 / 5544 / 8352 | 636 / 636 / 636 |

这表明可执行文件映射的驻留量也参与 RSS/PSS 差异，且有文件路径的私有 COW 页仍可贡献 Anonymous；这些类别不能按互斥集合简单相减。`smaps-groups.csv` 保存所有 18 格、两个观察点、两个主体的全部原分组。两主体观察并非原子同步，Anonymous 也不等同于活跃分配字节数、分配次数或连续峰值；本报告没有零分配声明。

## 保留的约束与缓存状态

本轮专门验证远端 TS 活跃路径的两种公开嵌入式入口，并保留完整默认功能及真实产品数据路径。它没有覆盖新的 local TS/Write/Sync 性能矩阵，没有改变先前正确性门或持久化承诺。普通 GET/三参数 SET 本来就绕过 `Session::transaction` 的 TS deadline 分支，不能把这次结果解释为消除了其普通路径耦合。

既有 ordinary 378 中 Commands SET 的 whole-batch P99 对两 parent 三块均不利、中位 **+13.40% / +16.28%**等负项原样保留；它们与本轮 P1 TS 调用是不同合同。活跃收益不自动抵消未使用能力时的回退，候选仍未据此采用。

四运行 ELF 的可恢复缓存共 **1,218,738,616 B**。`four-bare-retirement-plan.json` 只准备精确四路径身份和原四 ZIP（515,224,950 B）重建证明，**没有执行删除**。它核对本轮实际物化的全 ZIP/body/CRC 记录、panel 前后完整 body hash、当前 inode/stat；这项小准备没有再重读大正文。根可以审核后单独回收这四个缓存，原 ZIP、全部 raw、失败历史、source、审计与报告均不在删除范围。后续缓存可用性以独立回收回执为准，不修改本轮冻结结果。

## 交付索引

- `paired-metrics.csv`、`adverse-comparisons.csv`：原独立 reader 输出逐字复制，保留全部原比较。
- `metric-medians-and-aa.csv`：每入口/指标的三块中位数、A/A 范围及不利块计数。
- `18-cell-compact.csv`：每格主要 latency、CPU、内存和线程原值。
- `derived-lifecycle-total-cpu.csv`：明确单列的 6 行不重叠总 CPU 派生。
- `smaps-groups.csv`：实际映射分组原值。
- `analysis.json`、`analyze_small_results.py`：小结果独立复算及其边界。
- `evidence-pins.json`：待引用的源码、raw inventory、执行及闭合文件 pins；原始 6,411 文件仍保留在 run 目录。
- `four-bare-retirement-plan.json`：仅准备的缓存回收身份，未删除。
