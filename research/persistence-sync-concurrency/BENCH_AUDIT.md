# 独立基准审查

审查对象为 `bench/main.rs`、`bench/run.py`、`bench/build.py`，另审查已在运行的
`screen.py`。这是源码和测量语义审查，没有由审查者启动性能运行。Python 文件通过
AST 语法解析；Rust 编译和实际运行由独立构建收据证明，本文不代替这些收据。

**结论：修正后的新基准可以测量既定操作的闭环、固定工作量完成率、CPU、采样内存及
角色延迟。它没有把固定工作量尾段称为恒定并发吞吐，没有把 clean reopen 称为断电
恢复，也没有把 Nazo 的多键事务与 Kevy 的单键持久写混为一个合同。最终性能结论仍须
绑定实际运行、固定源码和故障恢复证据。**

## 已核对的测量合同

| 项目 | 实际边界与审查结论 |
| --- | --- |
| 成功单键写 | 两家收到相同的每线程可复用借用缓冲区；模板填充和版本写入计入 request，Nazo 的必需 `to_vec()` 与旧值 Drop 计入 API，Kevy 使用其原生借用 `set`。Kevy 7.0.0 源码 `ops.rs::set` 是无 NX/XX 的覆盖写，成功返回值固定为 true；`AppendFsync::Always` 经 AOF 提供同步写路径。这里只比较成功单键操作，不据此声称两家完整错误合同相同。 |
| 每次确有变化 | `changing_write` 每个键由一个 worker 写，版本在每次成功后增加；完整载荷在两个键专属模板间交替。键的所有权互不重叠不代表物理分片互不重叠。`mixed50` 保留同样的写所有权，读可访问全部键。 |
| 混合事务 oracle | `mixed_tx` 使用共享键池，单键和双键更新均在受保护回调内读取旧版本再递增。每个 worker 独立记账，最后逐键求和；live 和 clean reopen 都校验完整载荷与准确版本，总变更数须等于单写数加两倍事务数。这个 oracle 能检查最终漏写或丢失更新，不能单独证明中间观察的原子性或断电恢复。 |
| 事务覆盖范围 | 两键保证不同，采用默认分片；没有强制每次跨分片。显式跨分片原子性、崩溃 ACK 与失败关闭须由独立正确性测试覆盖。Kevy 的 `mixed_tx` 被拒绝，避免不等价比较。 |
| 固定工作量 | 每个 worker 完成 N 个操作后退出。`ops_s` 分母到最后一个 worker 完成为止；每 worker 的 start/end、角色数、thread CPU，以及 first/last end、drain tail 和其占比均保留。尾段活跃线程减少，不能把这项指标称为恒定四调用者稳态容量。 |
| CPU | process CPU 从放行前紧邻时刻到 joins 与最后一次内存采样之后，包含调用者生成、读头部校验、直方图、记账、结果投递和采样器。worker CPU 单列。CPU 窗口与最后服务完成窗口分列，并保留差值。既不是纯引擎 CPU，也不通过减去空循环来估计引擎成本。 |
| 分离计时 pass | `throughput` 无逐请求计时器或 worker 直方图；`latency` 单独运行并记录 request/API 两个边界。request 含键选择和直写载荷填充，API 含所有权转换、回调与 Drop；两者都不含随后的直方图和 ledger 记账，process CPU 则包含。不同 pass 的吞吐、CPU、延迟不能拼成同一次运行。 |
| RSS/PSS | peak 只从 go 后、CPU end 前的样本形成；包含首次、定期及 joins 后最终样本。`memory_before` 单列且不进入 peak。保留每次采样 begin/end 和最大实际间隔。它是采样峰值，20 ms 为请求间隔，不保证捕获瞬时峰值。数据模板、ledger、直方图和运行时都包含在进程内存中，不等于引擎独占内存。 |
| 恢复与读校验 | 计时内读检查长度、键身份、版本解码和末字节；计时外检查所有载荷字节。结束后 drop/open 做完整 clean reopen。成功后才删除本次新建目录；失败保留。这个过程不替代 SIGKILL、撕裂写、损坏、I/O 错误或掉电试验。 |

上述审查中，原先缺少的 worker 完成时间和尾段并发披露已补齐；原先混入 peak 的
CPU 窗口外 before/after 样本也已修正。`README.md` 和 JSON metadata 描述与当前
源码一致。

## 延迟样本资格

`quantiles()` 只在**同一进程、同一角色**样本数达到 100,000 时输出 P99.9；不足保持
null。request 和 API 直方图都须与各角色成功次数相等。HDR 为 3 位有效数字，原始
非空桶计数保留。角色样本不能跨重复运行或跨引擎拼接来取得资格；P95/P99 也应连同
样本数报告。

若希望该 workload 的每个非空角色都取得 P99.9 资格，等量固定工作量的最低每 worker
操作数如下；运行前就应确定数量。

| workload | 1 worker | 4 workers | 8 workers |
| --- | ---: | ---: | ---: |
| changing_write | 100,000 | 25,000 | 12,500 |
| mixed50 | 200,000 | 50,000 | 25,000 |
| mixed_tx | 400,000 | 100,000 | 50,000 |

`mixed_tx` 每四次操作包含两读、一单写、一双键事务；只有每 worker 的操作数为 4 的
倍数时，此比例严格成立。`mixed50` 对应完整两操作周期。默认 4,096 是短筛选配置，
不能提供上述 P99.9 资格。表中的数量满足完整周期。最终仍以实际成功角色数为准。

后续独立复核了 `bench/tail_plan.py` 与已登记的
`evidence/qualified-tail-1rep/tail-plan.json`。六组、24 个进程的操作数按上述公式向上
取完整四操作周期；从真实角色选择代码逐 worker 重算，全部与登记的样本数相符。
每个源、工作负载、线程和载荷组合仅一个 latency 进程；没有跨进程合并，明确不声称
重复确认。执行后逐非空角色、逐 request/API 边界检查实际样本数及非 null 的 P99.9，
不足则保留结果并停止。父生成器不持计时锁，子 `run.py` 继续持完整配对 block 的锁，
避免双层锁死。已有计划只允许相同 manifest，子运行目录仍必须新建。

`run.py` 后续仅在每个 latency 进程结束后增加 `ROLE_QUALIFICATION` 打印，测量与
配对逻辑未改变；当前 runner 和生成器的哈希均与 tail manifest 相符。此补审仅做
静态解析和角色计数运算，没有执行 tail 性能计划。

## 配对、身份与失败保留

`run.py` 预先写出整个计划，随机化相同 workload/threads/payload/pass/repetition 的
block；同一 block 内 baseline/candidate/Kevy 相邻运行，按 repetition 轮换先后，
整个 block 持有同一计时锁。mixed_tx 仅有两个 Nazo 版本。比值先按同 repetition
计算，再取 median/min/max，不用“两个中位数之比”。缺失内存或未合格分位数保留
有效重复数，不补值。这些描述统计不等于置信区间或普遍性证明。

`build.py` 记录当前生产源码、三个 Rust harness 输入、编译器、选定构建环境变量、
命令、构建脚本及 ELF 的 SHA-256，并检查构建期间源码未变。`run.py` 要求两份构建
的 harness、编译器和构建环境相同，每个进程启动前在锁内重新验证 ELF。
本地本次检查未发现所查项目祖先与 `/home/agent/.cargo` 中的 Cargo 配置覆盖文件；
复现实验仍须保留有效的构建环境，不能仅凭 Git HEAD 宣称脏工作树的二进制身份。

正常非零退出会先保留 stdout/stderr/命令与时间，再停止；timeout 已显式捕获并
保留 partial output、`incomplete` 及错误信息。输出目录必须新建，不自动重试失败
ID。新的失败若需修正后重跑，应使用新版本、新目录并保留原始失败。

工作负载种子固定的是键、模板与选择序列；它不固定 `RandomState` 的运行时种子，
也不强制两家或两个进程具有同样分片碰撞拓扑。可见 CPU affinity 和文件系统被
记录，物理独占、隐藏配额及设备缓存掉电保证没有从这些信息推导出来。此基准没有
开放到达率队列，因此没有开放环端到端延迟或饱和容量结论。

## 已运行 screen.py 的历史边界

此脚本使用未改动的 PR #63 `acceptance/closed` harness，预注册 36 个进程：三次
重复、1 caller/64 B 与 4 callers/4 KiB、throughput/latency、三种引擎版本。
全计划打乱，而非新 runner 的相邻 block；结果仅用于筛选。脚本正确逐重复计算
比值，分开 throughput/latency，读取有资格门槛的 `p999_ns`，没有采用
`p999_raw_ns` 替代。

继承的 harness 是约 3 秒定时闭环，deadline 每 64 次循环才检查；完整 stdout
保留每 worker 实际 elapsed，不能把标称 3 秒当精确分母。它的内存峰值包含 CPU
窗口外端点，资源采样约 100 ms，与新基准的窗口合同不同；不合并两套结果。

**未修改的已知缺口：screen.py 的 `TimeoutExpired` 未捕获，可能来不及写该进程
receipt 与 partial output。** 普通非零退出会保留 receipt。该缺口已通报主代理；
不能修改正在执行的脚本后把旧运行重新标记为完整保留策略。若发生 timeout，应
保留原目录、父进程错误和已完成输出，明确记录缺失；后续修订使用新的证据目录。

审查过程中的只读快照有 24/36 份已完成 receipt，均为 exit 0，
`pairs.json` 尚未生成；这只是当时的进度，不是最终矩阵判定。审查者没有修改或
覆盖这些原始数据。screen 的脚本 SHA-256 与 `identity.json` 的登记值相符。

## 本次审查源码快照

初次快照取于 2026-11-30 19:03 UTC；run.py 和 tail_plan.py 行更新为后续资格计划
补审版本。之后任何计量相关修改都应保留新的构建与运行身份。初版 run.py 哈希为
`3196e4ea68e66f9bb9015e7a763f52c80a5ca2883b6ac69831d0cd92d8023e93`。

| 文件 | SHA-256 |
| --- | --- |
| bench/main.rs | `4ac817d29ffda743c9cfae4134f486ed74dd1b50f8faf821238c32bb9e6232de` |
| bench/run.py | `6e275abf834d8ae358cbc5c6931b08ec263018e489a0975fb4160c29af50ae1d` |
| bench/build.py | `8c08b6266472b58d490c33888abc008433232c458103d992a33383b00329f693` |
| bench/tail_plan.py | `0a605407e8265a6c4d73d7264437974e58e275e64910896299b8460c8462728d` |
| bench/Cargo.toml | `0e578f638b292939667d8558dc72368a00ef241cd6ad481c946f5b090636da6b` |
| bench/Cargo.lock | `3d047c619eb0bd6ca1b3cc60f81a43076b580198a6129e8a694860a0b5af456f` |
| screen.py | `0f1954c1253d5adc63e547c80d321d87d314ece91c228bb01871bb0a8d215733` |
