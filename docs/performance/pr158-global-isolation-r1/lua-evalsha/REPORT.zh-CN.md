# EVALSHA 名称复用：144 个真实窗口的完整对照

**本候选不采用。** 全部窗口已达到样本门槛，结果没有显示跨路径稳定的净收益；存在普通 KV 与 FCALL 对照的不利变化。正确性门通过、减少一次 SHA1 或少建一个 String，都不能代替端到端结果。这里关闭的是这个独立微优化的采用判断，PR #158 的全局性能工作仍未完成。

## 来源与测量合同

共同基底为 `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`。共同源叶 `d3569758448c6b810fcdeac5147ad67e0c178495`，候选 `eadf6025576493823f10c505c6548a36f7f5607b`。候选在私有脚本注册表中返回既有 canonical 名称，EVALSHA 在新的 VM 中编译之后复用该名称；EVAL、新 VM、脚本内容、错误/LRU/FLUSH/所有权语义不变。

实际构建 run [48958936748](https://github.com/nazozero/nazo-state/actions/runs/48958936748)，helper `c39f950cc8d309643c2441fdc54521158da6e7a1`。两个 O0 语义 ELF、8 个普通测试及十二个正常 ELF 的完整 body、源码、实际 rustc/Cargo/features/profile/fresh 已先独立审计。计时对象为完整默认服务功能、Rust 1.100、release O3、CGU1、ThinLTO、debug1；没有通过关闭功能得到这组结果。

原 Lua run/driver/fixtures/panel/summary 逐字复用。16 场景为 TCP 单客户端、TCP 四客户端、嵌入式 Commands、嵌入式 Request，分别运行 EVAL/EVALSHA/FCALL/普通 KV；Memory 模式，1 键、16B 键、32B 值、P16，只读工作负载。三个随机 block，每个 block 都有 p0/c0/p1；p0 与 p1 使用同一个父本文件及 inode。服务固定逻辑 CPU 0–3，客户端 4–7，owner 8；不声称物理核心互斥或整机独占。

旧 Arc144 面板的 TCP4 EVAL/EVALSHA 有 18 个未达样本门槛的窗口，原失败保留。本轮统一将所有臂和场景的 max_ms 从 15000 改为 120000、单窗口外层 timeout 从 120s 改为 240s；min_batches=1000、ms=1000、seed=158 及顺序不变。两轮的时长合同不同，不把这组数据用于证明旧 Arc 候选改善。

本轮共 **144/144 合格窗口、252 份客户端直方图、72 个新 TCP 服务、72 个嵌入式进程、1512 条原始协议记录、720 个资源快照**，累计 51,186,288 个逻辑操作、3,199,143 个 batch，每客户端至少 1,000 个 batch。owner 实际运行 1125.178s，exit0、已 wait、全部子进程退出，无超时/中断/发信号清理。每个窗口回复与最终状态均核验。

原始审计重新读取协议、计数、执行参数、所有直方图，并独立按累计桶计算 nearest-rank 分位值，没有导入生产汇总器的分位函数。所有 31 个指标 × 16 场景 × 3 block 的原始 p0/c0/p1 与配对比值保存在 `all-paired-metrics.csv`，共 1488 行；包含零值、null、父本 A/A 波动和每一项不利结果。

## 热路径结果

每格为候选相对 p0 / p1 的三 block 配对比值中位数变化。QPS 越高越好，CPU 与 P99 越低越好。P99 是完整 P16 batch 的直方图桶上界，包含回复检查，不是逐命令 P99。TCP 的 CPU 只计服务进程；嵌入式计整个 driver 进程及其直方图工作。不能跨这两种 CPU 范围直接排名。

| 路径 / 操作 | QPS Δ% | CPU/op Δ% | P99 Δ% |
|---|---:|---:|---:|
| tcp EVAL | -2.40 / -0.96 | +1.20 / +0.67 | -1.52 / +6.90 |
| tcp EVALSHA | +0.76 / -0.42 | -0.60 / -0.04 | +3.03 / -13.32 |
| tcp FCALL | +9.23 / +8.93 | -7.73 / -5.18 | +0.98 / -23.24 |
| tcp4 EVAL | +1.34 / +1.87 | -0.53 / -1.22 | +3.91 / +6.61 |
| tcp4 EVALSHA | -1.49 / -1.63 | +1.64 / +1.79 | -3.77 / -2.16 |
| tcp4 FCALL | -5.22 / -9.26 | +5.41 / +12.50 | +9.55 / +2.35 |
| commands EVAL | +1.78 / +4.32 | -1.74 / -3.71 | -7.56 / -17.16 |
| commands EVALSHA | +3.45 / +1.15 | -3.38 / -0.96 | +8.41 / -1.98 |
| commands FCALL | +2.96 / -2.36 | -1.47 / +2.42 | -2.67 / +10.10 |
| request EVAL | +0.29 / -0.10 | -0.42 / -0.29 | -11.34 / -13.84 |
| request EVALSHA | -2.79 / +3.86 | +2.40 / -3.45 | +14.94 / +6.72 |
| request FCALL | -5.45 / -1.68 | +6.26 / +2.92 | +5.53 / +3.92 |
| tcp KV | -5.85 / -9.40 | +4.45 / +4.54 | +15.40 / +5.28 |
| tcp4 KV | +1.92 / -2.01 | -1.07 / +0.38 | +2.31 / +7.69 |
| commands KV | +3.56 / +0.20 | -3.53 / -0.77 | +14.66 / +9.76 |
| request KV | -1.16 / -7.73 | +0.00 / +8.52 | +35.62 / +2.11 |

TCP4 FCALL 的 QPS -5.22% / -9.26%、CPU +5.41% / +12.50%，以及 Commands KV 的 P99 +14.66% / +9.76%，都在三个 block 中同时劣于两个父本观测。没有一个热路径指标在三个 block 中同时优于两个父本。三 block 描述性方向不等于显著性检验，也不能单凭此断言变化一定由改动本身造成；但现有证据不足以支持采用，不能把这些不利结果忽略为噪声。

## 绝对 CPU 量级与后续方向

下表是每个臂三窗口的 CPU/op 中位数，单位 µs。它说明下一步应验证的开销量级，不是成本阶段剖析，也不能直接把 EVAL/FCALL 差值当成纯 VM 初始化成本。

| 路径 / 操作 | p0 µs/op | c0 µs/op | p1 µs/op |
|---|---:|---:|---:|
| tcp EVAL | 446.320 | 479.043 | 471.606 |
| tcp EVALSHA | 460.941 | 462.454 | 466.147 |
| tcp FCALL | 71.458 | 65.931 | 68.021 |
| tcp4 EVAL | 595.260 | 592.076 | 599.382 |
| tcp4 EVALSHA | 596.053 | 605.846 | 602.693 |
| tcp4 FCALL | 138.962 | 146.478 | 134.092 |
| commands EVAL | 360.412 | 354.450 | 367.769 |
| commands EVALSHA | 374.730 | 362.068 | 370.864 |
| commands FCALL | 27.520 | 27.115 | 28.718 |
| request EVAL | 362.191 | 360.209 | 363.540 |
| request EVALSHA | 343.021 | 351.238 | 358.090 |
| request FCALL | 26.677 | 27.803 | 28.447 |
| tcp KV | 1.079 | 1.153 | 1.103 |
| tcp4 KV | 1.413 | 1.353 | 1.348 |
| commands KV | 0.768 | 0.741 | 0.739 |
| request KV | 0.586 | 0.602 | 0.581 |

本轮之后的 Lua 研究优先检查 fresh VM、标准库、保护性 bootstrap、编译和回调注册的真实阶段开销，并独立验证工作线程按需启动。任何缓存或复用方案仍须保留 VM 所有权、预算、错误语义与回收合同；这份对照没有证明任何尚未实现的方案有效。

## 内存、线程与首次使用

五个原始阶段的 RSS/PSS/peak RSS/线程数、constructor CPU、preparation、首次调用以及 constructor-through-first 累计 CPU 均保留在 CSV 与原分析中。每一场景各臂各 block 的线程数相同，没有观察到线程资源节省。TCP 候选的 RSS/PSS 多数更低，嵌入式多数更高；实际 ELF 的 inode、文件页状态及 A/A 波动不同，因此不将这些数字解释成堆分配减少。没有测量分配次数。

首次使用数据是各个全新 runtime 的一次调用或并发首波观测，不是 cold P99。构造、准备和首次使用累计成本没有被移出进程计量。本轮不覆盖 Write/Sync 持久化性能、compute/set-value/write-read、warm P1，亦未验证最新组合 head。

## 原始证据与可用性

下列散列对应实际读取的输入。完整原始窗口、直方图、协议、资源快照、owner、审计与分析继续保留。空间回收 R32 在整个测量退出并审计完成后，对四个原始 server/Commands ELF 与各自保留的 gzip 全量解压 body 逐字节散列核验，再删除原始 ELF；gzip 仍在。历史 inode/驻留页只表示测量当时状态，重新运行需先恢复完整 ELF 并核验，不可只重写路径。

| 输入 | 字节 | SHA256 |
|---|---:|---|
| plan.json | 46400 | `810e984b67b63fef7189f2194f34a261b7f1c101594c3c437c108fdb76e0c3e8` |
| owned-execution.json | 3827 | `1b3d431df9cdbf905cd7ea6d32f2b1093e860b982ac7d76feced5cd196d6084a` |
| raw-integrity-audit.json | 68037 | `e5bb17f7556e6ae66fe5252b412ae924d0acdce58b0f39c909d4e2cfa7dfbcfa` |
| qualification-aware-analysis.json | 910522 | `230e8ea6337c925a7470780747debc4abc96b3a40527f148093507f18e8d3f6b` |
| all-paired-metrics.csv | 240828 | `0e0bfd824653c0dfb63afcde1a2e711f59ced8fd6b86542aa0c72c36221c87e6` |
| audit_panel_raw.py | 7701 | `7840c83d41ae6cb242becc739ac803a584bc30c561e1e46d6d8396de0111f786` |
| analyze_results.py | 8855 | `2e4085528ac0919c281a0974f0d9ef6649e203cae70d872daaa794c37ca1c5e5` |
| runs.jsonl | 592520 | `e2a5fe0418699efd537774051f75512d70a46479b34e14385e073e02f23c7faf` |
| artifact-space-recovery-r32.json | 3693 | `ea48cf66321c5c8d20f5a334550eef9c086382b9d1876ae3018126dd44232183` |
