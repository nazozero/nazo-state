# Session D — completion-count full-feature performance audit

## 结论与交付范围

原 frozen completion-count 研究已经完整运行结束，原协议的所有 A/A median 门均通过，随后执行了完整 A/B。独立指标审计通过 **11,849,651 项断言，0 错误**。这证明数据满足原冻结协议与所列数学/生命周期约束，**不能直接证明 completion-count 是全链路性能改进**。当前交付判断为 **HOLD，不以性能理由建议整体采用**。

最显著的 TCP Memory GET 表面提升为 +9.767%，但只在 3/6 对中更快；同一 ELF 的 A/A 六对均是后运行者更快，足以否定把该汇总提升直接归因于代码的解释。其余 TCP 主格大多接近零，部分吞吐或 CPU 退化；混合连接结果也没有一致的吞吐、尾延迟与 CPU 优势。嵌入式 FCALL 的约 1%–2% 差异来自完整冻结构建的比较，嵌入式执行不走 TCP reactor，因此不能解释为 reactor pending counter 的直接热路径收益。

产品正确性、实际 batch=2 owner 事件与性能结论分开交付。`completion-owner-audit/` 中真实 owner 补充确实验证了 2→1→0 排空；它不消除性能噪声，也不是任意交错/崩溃证明。没有重跑、挑选配对、丢弃不利格，亦没有从 A/B 中扣减 A/A 数值。

## 固定对象与实际规模

- common parent: `e87a0011000a51d958f6ed5e1c817c24e2a9faba`
- candidate: `d5d228eece661e71526b4154a62ac390d3458260`
- actual study: `9a43a86c39b691f3a05aa5b045ea42990ca7da20`
- run: <https://github.com/nazozero/nazo-state/actions/runs/48813408572>
- artifact: `16546492237`, `completion-count-full-feature-lifecycle`
- raw ZIP: 145,248,349 bytes; SHA256 `c787f2c6f8242def7c989f707ffb0065a8bcb6cc46b0a98612cc95a8d285c59c`
- 4,603 archive members; 685,257,659 uncompressed bytes. 原包保存于外部 evidence 目录；不将大型原包或 ELF 复制到源码树。
- 30 主格 × 6 对 × 2 arms × AA/AB = **720 主窗口**；6 并发格同样配对 = **144 并发窗口**；另 **144 冷启动观测**。共 864 个性能窗口及 144 个启动观测。
- 主窗 min 5s AND 1,000 samples；并发使用共同至少 5s deadline，各 lane 至少 1,000 samples。单 lane 因开始稍晚，active time 可略小于 5s，但结束必须越过共同 5s 边界。此点按原 runner 协议审计，并非运行后放宽门。
- 原研究为旧完整 features 与实际 O3 / LTO off / debug=0 / CGU=128 配置；不是最新 A 的 10 features / 默认 ThinLTO 配置。新按需研究单独冻结新配置。
- 所有 AA main/extra 分析完成后才开始任意 AB。AA 主窗：15:44:10–16:14:24 UTC；AB extra 16:14:35 开始，AB 主窗 16:20:43–16:50:57；整体 manifest 16:51:24 UTC 完成。

## 30 主格结果

表中均为六个逐对 candidate/parent 比值的 median 后转换百分比，而非两个总体 median 相除。吞吐正值更快；CPU、P99 正值更高。`CPU/op` 在 TCP 是服务进程，在嵌入式是该唯一进程；`family CPU/op` TCP 包含服务与驱动，嵌入式不重复计入自身。绝对 parent/peer median、样本数和内存比例见 `main-30-cases.csv`，六对完整原值见 `receipt.json`。

`†` 表示至少一个相关窗口不足 10,000 个样本，P99 仅如实描述，不能作为充分尾部改进证据。每个面板 360 主窗中 **156 个不足 10,000 样本**。

| path | mode | workload | T | CPU/op | family CPU/op | P99 | faster pairs |
|---|---|---|---:|---:|---:|---:|---:|
| embedded | memory | eval_const | -0.086% | +0.087% | +0.087% | +0.373% † | 1/6 |
| embedded | memory | evalsha_loop | +0.856% | -0.848% | -0.848% | -0.669% † | 6/6 |
| embedded | memory | fcall_calls | +2.031% | -1.991% | -1.991% | +1.514% | 6/6 |
| embedded | memory | fcall_const | +2.029% | -1.989% | -1.989% | -2.346% | 6/6 |
| embedded | memory | get | -0.821% | +0.827% | +0.827% | +0.903% | 1/6 |
| embedded | sync | eval_const | +0.143% | -0.142% | -0.142% | -0.184% † | 4/6 |
| embedded | sync | evalsha_loop | +1.176% | -1.162% | -1.162% | -1.254% † | 6/6 |
| embedded | sync | fcall_calls | +0.985% | -1.335% | -1.335% | +0.378% | 5/6 |
| embedded | sync | fcall_const | +1.990% | -1.950% | -1.950% | -2.106% | 6/6 |
| embedded | sync | get | +0.683% | -0.676% | -0.676% | -1.518% | 5/6 |
| embedded | write | eval_const | -0.121% | +0.121% | +0.121% | -0.185% † | 3/6 |
| embedded | write | evalsha_loop | +1.170% | -1.158% | -1.158% | -0.784% † | 6/6 |
| embedded | write | fcall_calls | +1.845% | -1.812% | -1.812% | -2.612% | 6/6 |
| embedded | write | fcall_const | +1.759% | -1.739% | -1.739% | -0.863% | 6/6 |
| embedded | write | get | -0.472% | +0.473% | +0.473% | +0.101% | 2/6 |
| tcp | memory | eval_const | +0.542% | -0.574% | -0.560% | +1.560% † | 4/6 |
| tcp | memory | evalsha_loop | +0.513% | -0.502% | -0.478% | -0.634% † | 6/6 |
| tcp | memory | fcall_calls | -0.201% | +0.192% | +0.159% | +0.219% | 1/6 |
| tcp | memory | fcall_const | +0.207% | -0.206% | -0.153% | -0.164% | 4/6 |
| tcp | memory | get | +9.767% | -8.421% | -6.355% | +6.814% | 3/6 |
| tcp | sync | eval_const | +0.627% | -0.511% | -0.510% | -1.198% † | 6/6 |
| tcp | sync | evalsha_loop | +0.281% | -0.305% | -0.296% | +0.090% † | 4/6 |
| tcp | sync | fcall_calls | +0.760% | -0.783% | -0.780% | -0.816% † | 5/6 |
| tcp | sync | fcall_const | -0.127% | +0.244% | +0.289% | +0.071% | 2/6 |
| tcp | sync | get | -0.010% | +0.380% | +0.455% | +2.276% | 3/6 |
| tcp | write | eval_const | +0.075% | +0.090% | -0.034% | -1.750% † | 4/6 |
| tcp | write | evalsha_loop | +0.179% | -0.182% | -0.171% | -0.888% † | 4/6 |
| tcp | write | fcall_calls | -0.048% | +0.500% | +0.447% | +0.177% | 2/6 |
| tcp | write | fcall_const | -0.630% | +1.027% | +0.708% | -0.117% | 2/6 |
| tcp | write | get | +0.116% | +1.277% | +1.224% | +1.978% | 3/6 |

## 原协议通过仍不能排除的执行顺序反例

下表是 TCP Memory GET 原始六对吞吐比例。AA 两臂是同一 ELF，比例不是代码效果。顺序平衡没有自动消除本次强烈的先后效应：AA 每对都是后运行者更快，而总体 median 仍落在原 ±5% 门内。

| pair | execution order | AA peer/parent T | AB candidate/parent T |
|---|---|---:|---:|
| 1 | peer-first | 0.887033 | 0.935784 |
| 2 | parent-first | 1.124190 | 1.359141 |
| 3 | peer-first | 0.719063 | 0.943359 |
| 4 | parent-first | 1.246040 | 1.279375 |
| 5 | peer-first | 0.847882 | 0.811402 |
| 6 | parent-first | 1.320190 | 1.251991 |

AA 总 median = 1.005611，peer-first 层 = 0.847882，parent-first 层 = 1.246040。原数据、原门和原 complete 状态保持不变。`order-counterexample.json` 还保留两面板的 server/family CPU 与 P99 六对值。尚未证明具体物理原因，不能把 CPU 拓扑、缓存或频率猜测当成结论。

从该反例继承到**尚未开始采样**的 on-demand 研究：所有 AA 主指标须同时通过总 median 与 parent-first、peer-first 两层 median，沿用原阈值和样本量；S 每层 3 对，C/I 每层 12 对。该变更已经加入反证控制，在真实新数据出现之前冻结；不追溯改写旧研究。

## 普通连接与 Lua 并发

以下为两连接共同窗口。普通连接执行 GET，Lua 连接执行 256-iteration EVAL 并产生一次 INCR。family CPU 以两个连接总完成量为分母。全部 72 个 Lua lane / 面板不足 10,000 样本，因此这里不突出 Lua P99；普通连接另 24 个 Sync lane / 面板不足 10,000。

| mode | RESP | ordinary T | ordinary P99 | Lua T | family CPU / total op |
|---|---|---:|---:|---:|---:|
| memory | RESP2 | -0.194% | -0.316% | +0.315% | -0.013% |
| memory | RESP3 | -0.097% | +0.585% | +0.362% | -0.152% |
| sync | RESP2 | -0.225% | -0.000% † | -0.163% | +0.185% |
| sync | RESP3 | -1.830% | +1.248% † | -1.109% | +0.035% |
| write | RESP2 | +0.148% | -0.342% | +1.234% | -0.781% |
| write | RESP3 | -0.275% | -0.433% | +0.411% | -0.115% |

Memory/Write 普通连接 P99 有升有降；Sync RESP3 普通吞吐 −1.830%、Lua 吞吐 −1.109%，不能只展示 Write RESP2 Lua +1.234%。本轮是已经激活 Lua 后的暖并发，不能回答首次启用 Lua 时的普通连接排队代价。

## 冷启动、内存与资源

每格六个冷启动配对，只报告实际原值及 median/min/max，不推算冷启动 P99。下表 embedded wall/CPU 仅为 runtime construction；TCP wall 为 spawn→public ready，CPU 为子进程全生命周期，二者范围不同，不能互相合并或视作同一首个业务 ACK 指标。

| path | mode | wall scope | wall Δ | CPU scope | CPU Δ | phase PSS Δ | thread ratio |
|---|---|---|---:|---|---:|---:|---:|
| embedded | memory | runtime_construction.wall_ns | -3.488% | runtime_construction.cpu_ns | -4.718% | -0.801% | 1.0 |
| embedded | sync | runtime_construction.wall_ns | -12.507% | runtime_construction.cpu_ns | -12.408% | -1.727% | 1.0 |
| embedded | write | runtime_construction.wall_ns | +1.571% | runtime_construction.cpu_ns | +1.603% | -0.651% | 1.0 |
| tcp | memory | spawn_to_public_ready_ns | +2.331% | lifetime_children_cpu_seconds | +0.031% | -0.305% | 1.0 |
| tcp | sync | spawn_to_public_ready_ns | -1.943% | lifetime_children_cpu_seconds | -1.457% | -0.897% | 1.0 |
| tcp | write | spawn_to_public_ready_ns | -1.571% | lifetime_children_cpu_seconds | -2.141% | -0.702% | 1.0 |

此 completion-count 候选没有删除 worker 线程；实际配对 thread ratio 均为 1。PSS/RSS 单格小幅变化及冷构建差异并不等于结构性的零 Lua 资源成本；全部阶段内存、六对值保存在完整收据。下一项按需初始化候选另外改变资源生命周期，必须独立验证首调用与关闭成本。

## 正确性、恢复及证据边界

此文件为独立指标审计；另附 source/build/oracle 审计已由隔离原件审计 run 48837758987 闭合：7,282 检查、0 failures，原 ZIP 及六个性能 ELF（每 arm server/driver/startup）均在隔离 runner 逐字节重算。四个公共 oracle 的实际输出与源码均核验，但其 ELF 与 runtime rlib 本体不在原包，不能将 runner 记载的 hash 宣称为独立字节证明。本机仅取 9,595 字节独审小包，未在共享实验机器读这六个大 ELF。原独立收据 SHA256 为 548587e369c2f48ef28bdf951efd34523d20dd44d94fbe191b2b84ad0d4e3fa1，详见相邻 source/REPORT.md。

主性能 Embedded Write/Sync 包含正常 native-store close/reopen；**主 TCP durable 格由外部 owner 管理服务，没有逐格重开，两个 reopen 字段均为 null**。额外 concurrent Write/Sync 包含 owned server 的正常 shutdown/reopen 与原始回复核验。公共 oracle 含 RESP2/3×Memory/Write/Sync 正常脚本/函数回复及正常关闭/重开；不覆盖物理断电/崩溃持久化，也不能以这些测试推断所有错误、read-only 或任意 completion 交错均已验证。

FCALL calls 主格每脚本 32 次 INCR，最终值按 `(samples+33)*32`；EVALSHA loop 为 10,000 iterations 的纯计算循环。并发格每 EVAL 一次 INCR。审计逐格核公式、原始直方图质量、nearest-rank P99、PID/CPU 去重、时间顺序、完整面板与冻结 AA 门，不替换它们的实际工作量。

## 审计实现与保留反例

`audit_measurements.py` 独立重算原包中的记录，不调用 producer analyzer。最终 `receipt.json` 为 11,849,651 检查、0 错误；ZIP 所有成员 CRC 检查通过。为便于复查，保留第一版审计器和失败收据：它误要求每个 lane 的 active time 均至少 5s，在 3,975,613 检查后拒收真实 shared-deadline 数据。修正为原协议的 shared elapsed / lane finish 边界后重审；22 个 AA、19 个 AB lane 的 active time 略低于 5s，但全部 finish 越过共同 5s 边界。原数据、runner、门与产品未更改。详见 `AUDITOR-CORRECTION.md`。

`render_report.py` 仅从最终独立收据渲染 CSV、完整表及顺序反例，不重复采样。原始失败的 ordinary study Clippy 8-argument 证据及纯工具维护分支保留；实际性能 run 仍归属原 study SHA，不伪装为维护 SHA 的重跑。

## 补充：完整主格顺序敏感性与观测 CPU 分区

为避免只挑一个反例，对原 AA 的全部 30 主格、吞吐/服务 CPU/P99 共 90 个指标做同一后验描述检查。只有 TCP GET 的 Memory/Write/Sync 三格、共九项出现至少一个轮次奇偶分组 median 超出原 pooled gate 的数值界限；它们的原 pooled gate 仍通过。分组仅解释稳健性，不改写原验收、不删数据。完整值在 `all-main-order-sensitivity.json`。

原 manifest 的 guest cpuinfo 显示 CPUs 0/1 属于 package 0 / core 0，CPUs 2/3 属于 package 0 / core 1；原 server 使用 0/1/2、driver 使用 3，跨角色共享后一个观测核心组。`observed-cpu-partition.json` 和可复现提取器记录原字段摘要及逐 CPU 映射。这不证明它是执行顺序现象的原因，也不证明云宿主的实际物理布局。尚未采样的 on-demand 协议事前改为按实际 sysfs 整核心组分区，并保留独立 AA 顺序层门。旧 completion/cache 数据及协议保持原样。
