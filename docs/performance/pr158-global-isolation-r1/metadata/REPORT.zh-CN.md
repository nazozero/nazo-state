# Search metadata 入口分离：普通路径 378 窗口结果

**当前不采用该 metadata 候选。** Native 部分写入和大队列路径有收益，但全功能构建下 TCP、Commands、Request 没有得到一致改善。TCP4 mixed50 吞吐、Commands GET 吞吐与 CPU、Request NX 失败路径吞吐与 CPU，均在三个块中同时劣于两个父本；Request PUSH 的整批 P99 也三块均更差。Native PUSH 有吞吐和 CPU 负项，多个 Native 普通负载的 RSS/PSS 三块均高于两父本。语义门禁通过不消除这些性能结果。

本报告重新核对已完成独立 raw replay 产生的小型 CSV/JSON：378 个有效窗口、540 份客户端结果与原直方图，882 个逐块 metric 配对、1,764 个逐父本比较、其中 1,008 个不利比较。四面板分别报告；这些不同指标的计数没有被合并成性能评分。本次没有执行产品、编译、重读 ELF/ZIP 或重新解析大直方图。

## 冻结身份和测试对象

| 项目 | 身份或合同 |
|---|---|
| 共同父本 p0/p1 | `2205a94c8bf1692cd995c6487f5436ecc7d4077e`；tree `fe42060e9165d8290960c683f9aa3f530f52b7fd` |
| 候选 c0 | `f51e0ba404584bb961b29bb01c85b43ecf1a88dc`；tree `903cd1a40c16d25365c5836a9661446e0649f083` |
| 两叶基底 | Native-only `3213d1caf9c53f4765212f7211ca6ac4badfb5c7`；不包含 Bridge、TimeSeries 或后续 Lua/PR 组合 |
| 正常产物 | parent artifact `16609940174`，candidate `16609720458`；完整功能，Rust 1.100、O3、CGU1、ThinLTO、debug1 |
| Native 正文 | parent 50,962,008 B，`c616c951713a1ebea54a2aff6a9688c548f556381eb51ba87cbd08361d9b4615`；candidate 50,968,272 B，`ced2b50a7403f182d0c7249c072eb058f6e0cf4625240556f91863dd74ae2a64` |
| Commands/Request 正文 | parent `126d020b178cbfd370ff1a69dd7d43533f889757dbe1e5d66f31612d4f8772ec`；candidate `295585668673475fd3f63404376b09a49f0d069e56242ab3a51d9ba41b907022` |

生产改动只把 `Cache::note_metadata` 的原键长度/文档前缀检查留在 `#[inline]` 入口，并把原活跃主体放入 `#[inline(never)] note_document_metadata`；源码没有新增 `#[cold]`。共同 oracle 在 full 和 Search-only 均可达。既有实际语义审计完成 268 个正例与 2 个精确负控，单独证明该固定组合的相应正确性范围，不是本报告的性能接受依据。

**此处 Native 是真正的不同机器码 A/B。** p0/p1 是同一父本正文的两次测量；candidate 与它们的 SHA、大小都不同。不能套用之前 TS Native 或 Bridge Native 的同正文 A/A 结论。

| 面板 | 负载 × 块 × 角色 | 窗口 | 客户端结果/直方图 | 声明命令数 | 批次数 |
|---|---|---:|---:|---:|---:|
| native | 9 × 3 × p0/c0/p1 | 81 | 81 | 610,500,208 | 35,248,091 |
| tcp | TCP 9 + TCP4 6；各 3 × p0/c0/p1 | 135 | 297 | 72,134,256 | 4,061,370 |
| commands-retry2 | 9 × 3 × p0/c0/p1 | 81 | 81 | 55,022,144 | 2,869,026 |
| request | 9 × 3 × p0/c0/p1 | 81 | 81 | 58,155,552 | 3,044,630 |

每客户端按原合同至少计时 0.5 秒。实际最少批次为 Native 24,233、TCP 4,533、Commands retry2 8,558、Request 8,249，均满足原 1,000 样本门槛；批次数不是独立实验重复数，每个负载只有三个时序块。p0/p1 在原 runner 和当时独立审计中确认使用同一路径、同 inode 的父本正文；角色顺序有轮换，不能把每块都描述成固定 p0→c0→p1。

四面板均为 Memory 合同。Native 是直接核心入口，Commands 与 Request 是同一 control-commands 正文的两个已有 API 合同；原 runner 依 surface 选择 `COMMAND_API=command/request`，没有另外保存每进程环境快照。一个入口的结果不能代替另一个入口。这里未测 Write/Sync/reopen，也未运行 Search 活跃查询或其他可选模块的操作。

## 指标口径与逐负载结果

每个单元为 **相对 p0 的三块百分比中位数 / 相对 p1 的三块百分比中位数〔同时劣于两个父本的块数，分母为 3〕**。每块先算 `100 × (c0 / parent − 1)` 再取中位数；不等于绝对中位数之比。QPS 越高越好，其他表列指标越低越好。逐块 p0/c0/p1 原值、`c0/sqrt(p0*p1)`、三块几何汇总及全部不利比较在附带 CSV 中。

**P99 是整批次 nearest-rank 上界分位数，不能解释成单条命令 P99。** 标量批次为 16、队列为 64；PUSH 每批实际执行 DEL 重置和 32 次 LPUSH，原声明分母保持 32。TCP4 合并四份原直方图，不平均四个客户端的 P99。单客户端 QPS 用声明命令数除以 driver 秒数，TCP4 用总声明命令数除以已保存的协调器区间；原始单调时钟端点没有另存。

**CPU 的范围随入口不同。** TCP/TCP4 为服务器进程 CPU 增量/声明命令数，未计客户端和调度器；Native、Commands、Request 为整个嵌入式 driver 进程，含分发、回复检查和直方图。不能把它们混算成全系统 CPU，也不能据此排除尚未计入的成本转移。

### Embedded Native

| 负载 | QPS Δ% | 批次 P99 Δ% | CPU/命令 Δ% | RSS Δ% | PSS Δ% |
|---|---:|---:|---:|---:|---:|
| get | -0.79 / +0.82 〔1〕 | -6.05 / +0.00 〔1〕 | +0.77 / +0.81 〔1〕 | +23.56 / +24.87 〔3〕 | +29.58 / +31.30 〔3〕 |
| set | +2.86 / +3.73 〔0〕 | +3.29 / +2.81 〔2〕 | -4.05 / -3.84 〔0〕 | +20.35 / +21.71 〔3〕 | +25.53 / +27.23 〔3〕 |
| mixed20 | +0.92 / +0.13 〔0〕 | -3.94 / -1.37 〔0〕 | -2.43 / -1.55 〔0〕 | +21.94 / +24.48 〔3〕 | +27.42 / +30.72 〔3〕 |
| mixed50 | +5.13 / +6.83 〔0〕 | -7.45 / -25.55 〔0〕 | -3.76 / -4.46 〔0〕 | +18.94 / +20.46 〔3〕 | +23.61 / +25.63 〔3〕 |
| nx_fail | -0.05 / -2.56 〔2〕 | -4.75 / +5.67 〔1〕 | -1.20 / +0.83 〔1〕 | +20.18 / +20.06 〔3〕 | +25.10 / +24.95 〔3〕 |
| hash50 | -0.68 / -3.08 〔2〕 | -6.86 / +1.58 〔1〕 | +0.61 / +3.09 〔2〕 | +22.82 / +22.64 〔3〕 | +28.26 / +28.05 〔3〕 |
| push | -10.97 / -7.63 〔2〕 | -21.02 / -6.11 〔0〕 | +12.30 / +10.17 〔2〕 | +14.98 / +15.78 〔2〕 | +18.01 / +19.00 〔2〕 |
| queue8 | +1.46 / +3.04 〔1〕 | +2.68 / -3.39 〔1〕 | -1.37 / -2.88 〔1〕 | +16.15 / -3.33 〔1〕 | +20.08 / -3.95 〔1〕 |
| queue8192 | +10.81 / +12.17 〔0〕 | -33.94 / -38.76 〔0〕 | -9.74 / -10.77 〔0〕 | -0.67 / -3.43 〔0〕 | -0.76 / -3.87 〔0〕 |

mixed50 和 queue8192 的吞吐、CPU、P99 中位值均向好；SET 的吞吐和 CPU 改善，但 P99 有两块同时不利。PUSH 吞吐中位 −10.97% / −7.63%，CPU +12.30% / +10.17%，各有两块同时更差。NX 失败与 HASH50 的吞吐也各有两块同时更差。GET、SET、mixed20、mixed50、NX 失败、HASH50 的 RSS/PSS 三块均高于两父本；这些值没有因部分吞吐收益被删除。

### TCP 单连接

| 负载 | QPS Δ% | 批次 P99 Δ% | CPU/命令 Δ% | RSS Δ% | PSS Δ% |
|---|---:|---:|---:|---:|---:|
| get | +5.67 / -9.85 〔1〕 | -1.13 / -5.43 〔0〕 | -3.81 / +8.31 〔1〕 | -4.98 / +12.90 〔1〕 | -5.29 / +13.87 〔1〕 |
| set | +0.44 / +20.13 〔0〕 | +36.66 / -5.02 〔0〕 | -2.58 / -5.61 〔0〕 | +9.06 / +7.42 〔2〕 | +9.76 / +7.97 〔2〕 |
| mixed20 | -0.72 / -8.01 〔2〕 | +14.43 / +10.72 〔2〕 | -2.97 / +5.77 〔1〕 | +27.10 / +10.74 〔2〕 | +29.10 / +11.41 〔2〕 |
| mixed50 | -3.97 / -18.43 〔2〕 | -3.15 / +27.72 〔1〕 | -1.82 / +13.64 〔1〕 | +12.34 / +14.22 〔3〕 | +13.12 / +15.14 〔3〕 |
| nx_fail | -3.90 / -4.65 〔2〕 | +4.59 / +30.24 〔2〕 | +0.79 / +5.16 〔1〕 | -3.45 / -2.65 〔1〕 | -3.66 / -2.82 〔1〕 |
| hash50 | -4.96 / -3.07 〔2〕 | +33.94 / +23.50 〔2〕 | -3.42 / +2.01 〔1〕 | +6.81 / +12.04 〔2〕 | +7.25 / +12.83 〔2〕 |
| push | -18.51 / -16.66 〔2〕 | +25.82 / +28.99 〔2〕 | +18.50 / +19.55 〔2〕 | -3.38 / -2.11 〔1〕 | -3.58 / -2.24 〔1〕 |
| queue8 | +5.60 / +1.38 〔0〕 | -2.45 / +2.67 〔1〕 | -2.79 / -1.39 〔0〕 | +13.00 / -1.45 〔1〕 | +13.84 / -1.53 〔1〕 |
| queue8192 | +11.56 / +0.43 〔0〕 | -20.92 / +4.60 〔0〕 | -1.10 / +1.55 〔0〕 | +6.82 / +8.93 〔1〕 | +7.23 / +9.46 〔1〕 |

mixed20、mixed50、NX 失败、HASH50 和 PUSH 的吞吐各有两块同时更低。PUSH 的吞吐中位 −18.51% / −16.66%，CPU +18.50% / +19.55%，P99 +25.82% / +28.99%，三项各两块同时不利。GET 的吞吐相对两个父本方向不同，P99 则改善；SET 吞吐向好但 P99 相对 p0 的中位增长，不能只报告单一指标。

### TCP 四连接

| 负载 | QPS Δ% | 批次 P99 Δ% | CPU/命令 Δ% | RSS Δ% | PSS Δ% |
|---|---:|---:|---:|---:|---:|
| get | +3.99 / -1.83 〔1〕 | +9.15 / +8.98 〔2〕 | -4.17 / -0.87 〔1〕 | +11.76 / +8.44 〔3〕 | +12.61 / +9.03 〔3〕 |
| set | -1.16 / -1.90 〔1〕 | -0.30 / +0.34 〔1〕 | -2.70 / -1.17 〔0〕 | +10.90 / +10.54 〔2〕 | +11.70 / +11.31 〔2〕 |
| mixed20 | +2.29 / -1.64 〔1〕 | -4.15 / +0.00 〔1〕 | -2.60 / -1.20 〔1〕 | +10.42 / -6.04 〔1〕 | +11.18 / -6.41 〔1〕 |
| mixed50 | -5.11 / -2.51 〔3〕 | +9.08 / +0.91 〔2〕 | +1.50 / +1.55 〔2〕 | -3.88 / +9.84 〔1〕 | -4.13 / +10.56 〔1〕 |
| nx_fail | +1.87 / -0.90 〔1〕 | +7.95 / +8.27 〔2〕 | -0.73 / +1.00 〔0〕 | +11.90 / +11.73 〔3〕 | +12.76 / +12.57 〔3〕 |
| hash50 | +1.70 / -4.12 〔1〕 | -0.06 / +4.91 〔1〕 | -0.81 / +0.82 〔1〕 | +20.12 / +18.42 〔3〕 | +21.40 / +19.61 〔3〕 |

mixed50 吞吐三块均低于两个父本，中位 −5.11% / −2.51%；CPU 与 P99 各有两块同时更差。GET 和 NX 失败的 P99 也各两块同时不利。GET、NX 失败和 HASH50 的 RSS/PSS 三块均更高。

### Embedded Commands：完整 retry2

| 负载 | QPS Δ% | 批次 P99 Δ% | CPU/命令 Δ% | RSS Δ% | PSS Δ% |
|---|---:|---:|---:|---:|---:|
| get | -3.06 / -9.38 〔3〕 | +25.45 / +25.03 〔2〕 | +2.20 / +9.20 〔3〕 | +0.72 / +30.96 〔2〕 | +0.76 / +33.26 〔2〕 |
| set | -0.66 / +7.14 〔1〕 | +2.92 / -25.70 〔1〕 | +0.45 / -7.26 〔1〕 | -1.14 / +29.94 〔0〕 | -1.21 / +32.16 〔0〕 |
| mixed20 | +2.23 / -3.70 〔1〕 | -12.57 / +14.03 〔0〕 | -3.20 / +2.04 〔0〕 | +0.10 / +0.18 〔1〕 | +0.11 / +0.19 〔1〕 |
| mixed50 | +0.14 / +4.57 〔0〕 | -23.54 / -21.35 〔1〕 | -0.27 / -4.33 〔0〕 | +32.19 / +4.56 〔2〕 | +34.50 / +4.82 〔2〕 |
| nx_fail | -4.88 / -6.75 〔2〕 | -9.19 / +21.77 〔1〕 | +5.18 / +8.34 〔2〕 | +1.84 / +1.15 〔1〕 | +1.94 / +1.24 〔1〕 |
| hash50 | +9.20 / +4.45 〔0〕 | +34.01 / +43.25 〔2〕 | -6.64 / -4.20 〔0〕 | +9.48 / +9.75 〔3〕 | +10.09 / +10.36 〔3〕 |
| push | +0.80 / -2.03 〔0〕 | -15.89 / +12.42 〔1〕 | -1.27 / +2.67 〔1〕 | +4.32 / -12.47 〔1〕 | +4.60 / -13.13 〔1〕 |
| queue8 | +6.06 / +1.37 〔0〕 | -12.61 / -4.96 〔1〕 | -5.71 / -1.11 〔1〕 | -3.88 / +22.47 〔1〕 | -4.09 / +23.94 〔1〕 |
| queue8192 | -0.83 / +5.03 〔1〕 | +4.57 / -1.56 〔1〕 | +2.08 / -4.69 〔1〕 | +1.93 / +20.68 〔1〕 | +2.02 / +21.86 〔1〕 |

GET 吞吐与 CPU 三块均劣于两个父本：吞吐中位 −3.06% / −9.38%，CPU +2.20% / +9.20%；P99 +25.45% / +25.03%，两块同时不利。NX 失败的吞吐和 CPU 各两块同时更差。HASH50 的吞吐和 CPU 有改善，但 P99 +34.01% / +43.25%，两块同时更差，RSS/PSS 三块均更高。

### Embedded Request

| 负载 | QPS Δ% | 批次 P99 Δ% | CPU/命令 Δ% | RSS Δ% | PSS Δ% |
|---|---:|---:|---:|---:|---:|
| get | +0.88 / +9.21 〔0〕 | -12.90 / -44.68 〔0〕 | -0.82 / -5.72 〔1〕 | +28.67 / +0.65 〔2〕 | +30.72 / +0.69 〔2〕 |
| set | +15.60 / -2.79 〔1〕 | -19.08 / +25.43 〔1〕 | -14.31 / +1.88 〔1〕 | -0.24 / +0.17 〔1〕 | -0.26 / +0.18 〔1〕 |
| mixed20 | -8.10 / -7.05 〔2〕 | -1.32 / +0.93 〔1〕 | +6.72 / +5.49 〔2〕 | -0.13 / +3.27 〔0〕 | -0.14 / +3.51 〔0〕 |
| mixed50 | +4.36 / +5.56 〔0〕 | -24.05 / -17.47 〔0〕 | -4.26 / -5.22 〔0〕 | -2.46 / +1.28 〔1〕 | -2.60 / +1.37 〔1〕 |
| nx_fail | -4.72 / -6.44 〔3〕 | +14.06 / +27.38 〔2〕 | +9.33 / +7.12 〔3〕 | -1.48 / +29.89 〔1〕 | -1.56 / +32.08 〔1〕 |
| hash50 | +4.96 / +1.87 〔0〕 | +1.54 / +25.69 〔2〕 | -4.72 / -1.76 〔0〕 | +0.13 / +10.42 〔1〕 | +0.14 / +11.08 〔1〕 |
| push | -2.95 / -8.31 〔2〕 | +47.27 / +57.12 〔3〕 | +3.04 / +10.18 〔2〕 | -1.45 / -0.76 〔1〕 | -1.53 / -0.80 〔1〕 |
| queue8 | -0.44 / -0.64 〔1〕 | +1.74 / +37.46 〔2〕 | -1.58 / +0.62 〔1〕 | -21.88 / +0.86 〔1〕 | -23.04 / +0.92 〔1〕 |
| queue8192 | -1.16 / -2.40 〔1〕 | -5.71 / +14.04 〔0〕 | +1.17 / +2.54 〔1〕 | -16.99 / -16.14 〔1〕 | -17.78 / -16.90 〔1〕 |

NX 失败吞吐和 CPU 三块均劣于两个父本：吞吐中位 −4.72% / −6.44%，CPU +9.33% / +7.12%；P99 两块同时更差。PUSH 的 P99 三块均更高，中位 +47.27% / +57.12%，其吞吐和 CPU 各两块更差。mixed20 吞吐和 CPU 也各两块不利。GET、mixed50 的吞吐与 P99 中位改善，不能抵消上述负载退化。

## 全部不利项与父本 A/A 摆幅

以下分别计每块 c0 对 p0、p1 的不利比较。指标相关，RSS/PSS/VmHWM 尤其如此；这些数量不是独立样本数、退化概率或跨入口总分。

| 面板 | QPS | 批次 P99 | CPU/命令 | RSS | PSS | 批次 P50 | VmHWM | 不利项/全部比较 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| native | 20/54 | 18/54 | 21/54 | 45/54 | 45/54 | 14/54 | 45/54 | 208/378 |
| tcp | 53/90 | 53/90 | 41/90 | 63/90 | 63/90 | 39/90 | 63/90 | 375/630 |
| commands-retry2 | 26/54 | 29/54 | 27/54 | 36/54 | 36/54 | 24/54 | 36/54 | 214/378 |
| request | 30/54 | 31/54 | 29/54 | 29/54 | 29/54 | 34/54 | 29/54 | 211/378 |

同一父本的 `100 × (p1/p0 − 1)` 在各入口全部负载/块中的实际范围如下：

| 入口 | QPS A/A Δ% 范围 | 批次 P99 A/A Δ% 范围 | CPU/命令 A/A Δ% 范围 | RSS A/A Δ% 范围 | PSS A/A Δ% 范围 |
|---|---:|---:|---:|---:|---:|
| native | -22.34 … +8.07 | -46.95 … +52.73 | -7.60 … +28.77 | -3.28 … +26.44 | -4.10 … +32.88 |
| tcp | -20.57 … +44.45 | -51.25 … +71.41 | -27.52 … +17.89 | -17.48 … +17.23 | -18.38 … +18.51 |
| tcp4 | -9.04 … +10.03 | -24.56 … +16.90 | -9.33 … +7.60 | -12.50 … +17.83 | -13.28 … +19.12 |
| commands | -10.73 … +10.90 | -44.10 … +38.52 | -9.73 … +12.06 | -25.51 … +31.94 | -26.90 … +34.28 |
| request | -16.99 … +18.92 | -39.98 … +88.85 | -15.90 … +20.41 | -25.72 … +31.15 | -27.09 … +33.44 |

例如 Native queue8192 block0 的父本批次 P99 为 42.975→22.799 μs（−46.95%）；TCP mixed50 block2 为 107.839→52.575 μs（−51.25%）；Request queue8192 block1 为 114.751→216.703 μs（+88.85%）。原值与最大/最小对称因子都保留。父本噪声限制三块结果的解释，但不能成为删除三块重复不利项的理由；这里没有预先规定等价界限、建立统计显著性或证明帕累托支配。

## 内存、机器码与归因边界

RSS/PSS 是屏障之后的进程观测，VmHWM 包括启动至观测的整个寿命。Native 每项内存指标有 45/54 个逐父本比较更高，TCP 每项 63/90，Commands retry2 每项 36/54，Request 每项 29/54。原面板未拆分 Anonymous、堆、可执行文件映射、分配次数，也未做线程 census。因此不能直接把 RSS/PSS 变化归因为新增匿名存储，或声称未使用能力没有线程。

另一固定 bbf 身份的同正文文件状态实验观察到，旧/新 inode GET RSS 约 10.1/19.1 MiB，而 Anonymous 约 1.15 MiB；fsync 后差异仍在。该独立反例只限制 RSS 的因果解释，不是本面板的修正因子，也不消除这里的 CPU、吞吐或 P99 负项。

主控此前报告当前正常产物的私有非内联活跃主体 `note_document_metadata` 为 16,975 B，而父本 `note_metadata` 为 10,257 B（0x2811→0x424f）。该观测按主控消息原样保留；本报告未获得对应新候选的原始符号输出路径，也未重新读取 ELF，因此此处不冒充本次独立机器码核验。它是需要保留的代码体积负项，不是整库增加量或执行周期测量；普通面板没有测活跃 Search 吞吐。入口拆分是否改变特定活跃路径的效率，不能由这些普通结果推出，更不能凭代码体积或布局猜测 GET、PUSH 等回退原因。

## Commands 两次准备失败和实际重试边界

原 Commands attempt 的 plan 为 `6898db62c05f7e9234fa0645fc7822accd439b357a9bccd9393b1ff63d64cdfa`，实际只留下 20 行，outer exit120、complete=false，但 waited=true、quiescent=true；最终 execution.json 为零字节。同一时段记录了 ENOSPC，原 runner stderr 为空，不能据此单独断言产品发生了哪种失败。该 attempt 全部保留，不计入 378 有效窗口，也不拼接到 retry2。

完整 retry2 使用 plan `b0e768105d3ed9c332fb3192ea738f0705c22f7139761d30114bae7a2ca1b6b3`，81 窗口重新完整执行，exit0、complete=true、quiescent=true。本次实际按字节逆替换验证：新旧 plan 只有输出目录的 8 处变化，源身份、ELF、runner、工作量、顺序、时长、样本门槛与亲和性合同未改。

retry2 首次独立 reader 又因旁侧 plan-identity.json 遗漏 `path` 字段而 exit1；该失败和部分 reader 输出独立保留。补全旁侧绝对路径后，原 raw/plan/运行正文没有变化，也没有再次执行产品。随后成功的 commands-retry2 audit SHA 为 `c3e49470c2852c444e2b3fc4215f3dbc89c3c2c7cef58efa2df7790caeebbb8f`；本报告固定该 SHA，并只引用这次完整重审。

## 回收状态、证据和复现

四个有效面板 outer 均实际 exit0、waited=true、quiescent=true、无超时和清理信号，原各行回复/直方图/数值快照/生命周期检查全为真。本次核对的是这些原审计记录，不是把通过摘要代替一次新的 raw replay。保存的 driver ready/result 是解析后的 stdout JSON，不是逐字 stdout；原 runner 进度、server 就绪输出和 stderr 曾在 raw replay 中重读。最终状态依据不变 driver 的实际断言与结果/exit0，没有额外事后产品命令。原 /proc 保存数值快照，没有另存全部内核文本或原时钟读数。

R26 已在完整 gzip 正文复核后释放两个 server 裸文件 710,887,800 B。R28 又在完整 gzip 正文复核后释放两个 control-commands 裸文件 508,696,272 B；对应压缩正文、成功测量、原失败 attempt、源码和审计仍按回执保留。原独立审计的 `current_raw_present`/inode 只表示当时状态；本报告不声称这些裸文件现在仍存在，恢复后的 inode/页状态也不能冒称原计时状态。

关键证据：

- native：[audit.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-independent/native/audit.json)；对应 raw-inventory.json 固定原始输入 SHA。
- tcp：[audit.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-independent/tcp/audit.json)；对应 raw-inventory.json 固定原始输入 SHA。
- commands-retry2：[audit.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-independent/commands-retry2/audit.json)；对应 raw-inventory.json 固定原始输入 SHA。
- request：[audit.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-independent/request/audit.json)；对应 raw-inventory.json 固定原始输入 SHA。
- 正常完整构建：[normal-artifact-root-audit.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-normal-audit/result/normal-artifact-root-audit.json)；既有 268+2 语义实际审计：[REPORT.md](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-semantic-actual-audit/REPORT.md)。
- 逐块全部结果：[all-paired-metrics.csv](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/all-paired-metrics.csv)；逐父本全部比较：[all-individual-parent-metrics.csv](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/all-individual-parent-metrics.csv)；全部负项：[all-adverse-comparisons.csv](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/all-adverse-comparisons.csv)。
- 逐负载汇总：[workload-metric-summary.csv](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/workload-metric-summary.csv)；父本摆幅：[aa-spread.csv](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/aa-spread.csv)；源级派生记录：[derivation.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/derivation.json)。
- 原失败与重试：[owned-execution.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-memory-commands-panel/owned-execution.json)；[retry-provenance.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-memory-commands-panel-retry2/retry-provenance.json)；[commands-retry2-reader-r1-failure.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-independent/commands-retry2-reader-r1-failure.json)。
- RSS 因果边界：[rss-file-state-independent-audit.md](sandbox:/workspace/scratch/9b095fa4a08b/native-audit/rss-file-state-independent-audit.md)；[rss-file-state-wording-addendum.json](sandbox:/workspace/scratch/9b095fa4a08b/native-audit/rss-file-state-wording-addendum.json)。
- 当前回收状态：[artifact-space-recovery-r26.json](sandbox:/workspace/scratch/9b095fa4a08b/artifact-space-recovery-r26.json)；[artifact-space-recovery-r28.json](sandbox:/workspace/scratch/9b095fa4a08b/artifact-space-recovery-r28.json)。
- 代码体积主控消息来源与未取得 raw 符号输出的边界：[code-size-parent-report.json](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/code-size-parent-report.json)。

本报告的小表复算命令（仅分析，不启动产品）：

```bash
taskset -c 8 python3 /workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/aggregate.py
taskset -c 8 python3 /workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/make_report.py
```

原完整 raw replay 命令由相应 reader/source pins 与 audit 中的输入身份约束。重跑含当前 ELF stat 的旧 reader 前，需先按回执恢复并验证精确正文，并明确新 inode 状态；不能在正文已回收时声称复现当时映射。此固定 2205/f51 对照结果不迁移到后续 PR head，也没有触发采用或发布。
