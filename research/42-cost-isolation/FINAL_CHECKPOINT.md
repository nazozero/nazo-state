# #42 最终阶段 Checkpoint：2026-12-01

## 先读与当前决定

先读 [REPORT.zh_CN.md](REPORT.zh_CN.md)，再按需读
[FIRST_PRINCIPLES.md](FIRST_PRINCIPLES.md)、[PUBLIC_API_REVIEW.md](PUBLIC_API_REVIEW.md)
与 [DELIVERY_REVIEW.md](DELIVERY_REVIEW.md)。原始计划 `CHECKPOINT.md`、第一阶段
`PROGRESS.md` 保留原样，它们描述各自冻结时点，不是最后采用结论。

**生产保持 `af3f425c13d345e168eddb91dec60ee53baee237`。三个新候选均未晋级。
本轮未合并生产分支，也未为未过门的候选创建新的生产采用 PR。**
现有 PR #68/#69 的研究和未采用边界继续有效。

## 固定源码

| 变体 | 本地被测 commit | 可恢复入口 |
|---|---|---|
| baseline | `af3f425c13d345e168eddb91dec60ee53baee237` | 原仓库固定基线 |
| lazy durable deadline | `feccef1ebca029e18aee2b2c4c70ad1b46bfc88f` | `candidates/lazy.patch`；独立基于 baseline |
| guarded reader reservation | `333cf679e4797ab92d63154ae1ae3319a92d9460` | `candidates/reader.patch`；精确恢复编译输入，非整个含历史报告的 commit tree |
| tiny transaction clock | `352140a095a9ea7e0bea85356b6a6bca3704480e` | `candidates/transaction-clock.patch`；公开等树 commit `2e2dd3d9e9b04fa280e543924f0751f81a061ef5` |

tiny 完整 source tree 为 `2302c306b4299c36b68807a6f461727f536f43d5`，
`src/store.rs` SHA-256 为
`08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e`。
公开源码分支：`research/42-lazy-transaction-clock-20261201`。
本研究与文本证据分支：`research/42-cost-isolation-20261201`。

源码变体相互独立，不是已合并组合。tiny 对 P2/S4/A2 的机械 clean apply 通过，
没有组合构建、故障和性能认证。reader 的正确性要求所有声明 TTL 依赖在观察前回退
到完整 exclusive，且所有 guards 升级结束之后才开始发布。

## 已完成，不要重新跑来恢复上下文

| 固定证据 | 完成规模与身份入口 | 结论 |
|---|---|---|
| `memory-control/results/fixed-v2` | 2 PID，288 measured + 288 warmup phases；1,509,949,440 measured API | 普通源码/静态路径相同不足以证明无回退，保留 A/A 和全部负面 |
| `execution/clock64.stdout` / `clock4096.stdout` | 120 runs、294,000,000 编码帧；source/ELF 见 plan | 无 TTL 真实取时可删，组件结果不代表完整 I/O |
| `full-path/results/fixed-001` | 90 fresh PID；522,356 writes、877,289,792 reads | reader 纯写与 writer P99 反向；writer P99.9 样本不足；lazy 无通用完整收益 |
| `transaction-clock-control/results/fixed-five-processes` | 10 PID，320 measured + 320 warmup phases；1,677,721,600 measured API | 原生 tx2 tiny 局部收益，其他普通负面保留 |
| `transaction-clock-count` | 80,000 API + 正控制，独立非性能计数 | baseline 无 TTL 每 API 一次 monotonic 函数调用，tiny 为零；两个 TTL 键仍一次 |
| `acceptance-control/results/fixed-80` | 80 fresh PID；1,549,856,192 measured API；5 round | tiny 未通过完整公开 API；官方三参考只在指定 counter 合同下可比较 |

全部正式运行退出和对应最终 oracle 通过。吞吐与延迟 pass 独立；warmup、qualification、
历史 v1 不混入正式数据。所有原始文本回执绑定命令、计划、源码、ELF 和 stdout 摘要。
没有上传二进制、WAL 数据或 Base64。ELF 保留本地身份，不声称远端保存了可执行原件。

三个数值复核分别检查首批控制、tiny 原生控制和 80 个公开 API 进程。
公开 API 的 aggregate/read/write HDR 桶可独立重建分位；worker 未输出原始桶，
只能独立核对计数、次序及资格。内部逐次 RSS/PSS 采样未输出，不能重建连续真实峰值。

## 采用门与实质负面

- reader 4KiB×4 纯写 TP 0.8969、CPU/write 1.1492；三轮方向一致。
  无 TTL mixed64 的 writer P99 比 1.737，三轮均不利。
- tiny 原生 tx2 CPU/op：1 caller 0.805、4 caller 0.832，均五轮有利；
  公开 API tx2 却为 TP 1.010、CPU 0.996，各仅 3/5 轮有利。
- tiny 公开 mixed50 TP 0.965、CPU 1.055，各仅 2/5 轮有利；独立 tx2 latency
  P95/P99/P99.9 配对中位 1.038/1.027/1.347，各仅 2/5 有利。
- 官方 counter 成功路径中 Nazo baseline 本来已具有明显完整接口优势；
  不能记作 tiny 的新收益，也不能外推全部原生/字节负载、强持久或失败合同。
- 物理 CPU 独占、quota/PMU/cache/TLB/NUMA 等证据未闭合；普通回退不能全部归因于噪声，
  也不能归因于普通路径并未执行的异步队列、双日志或公平交接。

## 第一性原则保留项

原生借用必须有生命周期保护；FnOnce 与 Keep 读依赖需要稳定观察；所有键在开始发布前
必须拥有完整所需发布权。队列、WAL、全局顺序和提交协调不是先验要求，但删除具体
实现时不能丢掉它承担的关系。

严格同步的 durable→publish→observe 与提前可见的 A/W/D 分离。A2+S4 缺先驱反例
仍未解决。OnBarrier 的额度只界定 A−W，不界定 A−D、RSS、脏页、磁盘或时间 RPO。
用户可显式选择不同保证，本轮没有隐式弱化保证来换结果。

## 有限的后续入口

两份实测公开 i64 tx2 ELF 均为两个 guard 槽请求 `malloc(32)`。下一项可在当前环境独立检验的假设，是在 af3f425 上仅替换小键集的 guard 存储；不与 tiny 叠加。另须补公开 API 与普通路径的可归因硬件/调度证据。该分配的存在不是普通回退的因果解释。
进一步并行持久化设计须先给出依赖与确认闭包、低在途深度行为及精确 TTL 历史，
再运行有限的新机制控制和完整验收。无需重跑本轮已固定矩阵，不需要恢复历史大归档
才能开始。复现编译输入和离线验证方法见交付审查及重建脚本说明。

## 本地工作区（便于继续，非远端可用性承诺）

- 主归档 checkout：`/workspace/scratch/47458dd4d978/nazo-state`
- 独立源码：同父目录 `lazy-deadline`、`reader-prototype`、`lazy-transaction-clock`
- 原 acceptance 构建：`acceptance-final-baseline`、`acceptance-final-tiny`
- Rust：`/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`
- Cargo cache：`/workspace/scratch/f24e11454917/toolchain/cargo`

以 GitHub 最终研究 commit、源码 tree、manifest 和文本证据为持久恢复依据；
本地路径只是加速后续工作的提示。
