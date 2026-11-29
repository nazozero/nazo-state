# 最终数据独立审查：86 / 93，durability 未完成

审查者：`tail_source_audit`。本次只在 CPU 8 读取源码、Git 对象和已完成收据，执行标准库数据审查；未编译、运行 benchmark/perf、重启控制器或删除计时锁。

**已完成的 86 条记录通过本次来源、正确性标记、计数和派生算术复核。完整 93 条计划未通过完成门槛：durability 仍缺 7 条原始收据。** 这两项判断必须同时保留。机读回执为 [final-independent-audit.json](final-independent-audit.json)；完整矩阵的 `summarize.py` 退出码为 **1**，7 项审查问题全部是 `missing receipt`，没有额外数据差异。退出码不能改为 0 来表示完整研究成功。

## 1. 实际完成范围

| Campaign | 计划 | 有完整收据 | 缺失 | 已测且完成请求 | Scheduled-second windows | Process CPU qualified |
|---|---:|---:|---:|---:|---:|---:|
| Checkpoint | 30 | 30 | 0 | 6,120,000 | 342 | 0 |
| Comparators | 51 | 51 | 0 | 8,370,000 | 462 | 0 |
| Durability | 12 | 5 | 7 | 600,000 | 100 | 1 |
| **合计** | **93** | **86** | **7** | **15,090,000** | **904** | **1** |

上述总数包含 comparator 的 9 条 noop 对照（1,890,000 次调度请求、66 个窗口）；扣除 noop 后为 13,200,000 次 engine 请求。不能把 noop 调用称为实际存储操作。

86 条均为 `status=ok`、`exit_code=0`、`semantic_checks_pass=true`；测量期错误、暖机错误、最终 payload 校验错误及显式后台错误均为零。所有预计请求均执行并排空，没有删除迟到请求。这里的正确性通过指现有 harness 的计数／payload oracle，不能代替线性化、失败后可见性或跨 shard 崩溃原子性的独立证据，参见 [SEMANTIC_REVIEW.md](SEMANTIC_REVIEW.md) 与 [FINAL_CLAIM_GATES.md](FINAL_CLAIM_GATES.md)。

未添加任何人工失败原始行，也未重试以填补矩阵。汇总中另有 7 个明确标为 `missing` 且不可聚合的计划占位行：

- `sync-redis-r1`
- `sync-valkey-r1`
- `sync-nazo-durable-r1`
- `sync-redis-r2`
- `sync-valkey-r2`
- `sync-nazo-durable-r2`
- `sync-kevy-durable-r2`

Durability 仅有 Nazo r0、Kevy r0/r1、Redis r0、Valkey r0。四个 durability 条件均不具备三个有效重复；其部分分组的 `n`、缺失数和 `complete_three=false` 必须随数值保留，不能从部分中位数推广出稳定优劣。

## 2. 来源与冻结输入

86 条收据中，前五个 checkpoint 运行记录 local `45b2c475...`，其余 81 条记录 published `224a684d...`。原始 runner 与恢复后 blocking-lock runner 的映射、对应树、冻结 harness、计划 SHA、每次 ELF before/after、完整持锁收据均通过。前五行原文 SHA 保持 `16831b1ebd07a2866d9bda31241aacc426b99acac1ffb6d79ee6cf870d26ed05`。未接受未列出的新 head 或混配 runner。

实际 build manifest 每个 variant **12 项**输入，共 **24 / 24** 项与精确 Git 字节一致。Candidate 的全部输入取自 `224a684d4eb7e19c7e1a13038c6eb4f74d943d16`；parent 的七个生产／顶层 Cargo 文件取自 F7 `ac8f72426d1563c524b933df5c50b9980f461033`，五个共用 harness／adapter／manifest 输入取自冻结 candidate。逐路径、字节数和 SHA 见机读回执及 [CHECKPOINT_DATA_REVIEW.md](CHECKPOINT_DATA_REVIEW.md)。这不是第二次独立编译证明。

六条 uncoordinated-prefix 和八条 smoke 均未计入。已审计的数据原文与发布压缩件身份如下：

| 数据 | 原始 SHA-256 | `.gz` SHA-256 | 原始 / 压缩字节 |
|---|---|---|---:|
| `checkpoint.jsonl` | `fcbd68961f6da8f0ab48f2e4ff2b964ef97ea6810b37c2bf79d0ffe37806481e` | `5b58f6b7a4e792812277594cb7af5d213ef817742fd0664cfea10a262438a200` | 1,457,188 / 220,791 |
| `comparators.jsonl` | `342848aec72a813c267a318203f0500bc8861b4cce22610bff1ef3fe525a91b6` | `c5a417ac1c8a63a1d90ce9b3cd9e3a37317a7397da18b3e359037c5e8538962a` | 1,647,863 / 217,745 |
| `durability.jsonl` | `47efa4f967ba8887431c80fba3d618656136afc45031b7322d01fc8b7b2371de` | `8410527281fad633a023608de4bcc98873cc4c14dc4858eab69a3a67123079d9` | 333,995 / 52,731 |

## 3. 独立数值核对

第二套计算未调用汇总器的 `flatten`、分组或 ratio 函数，而从固定收据字段重算相应量，再与汇总输出核对。未发现差异：

- 86 条计划与运行顺序、预计／执行／完成计数及 CPU affinity；904 个分窗边界、样本与计数闭合。
- 8,064 个非空 whole-run/window HDR 汇总的分位顺序与 P99.9 资格，4,644 个展开的分布字段；不存在将未达标或不存在的 P99.9 填为 0 的情况。
- CPU worker/background 求和、process/server 合计、不同 cohort 的适用范围、per-completed 成本、context switches/op、344 组采样括号以及含前台／后台排空的吞吐。
- 2,322 个 checkpoint event 的调度、时长及错误；所有 per-run checkpoint median/max/lag 派生量。
- 31 个计划条件的 4,155 项分组 spreads，15 对 checkpoint 重复中的 285 项 candidate/parent 比值和 95 项比值 spreads。比值先在同一次 repeat 内计算，再取中位数／范围，不使用“两个中位数相除”。

**保存的是完整 harness stdout 中的 HDR 汇总与分窗，不是逐操作时间戳或完整 HDR bucket counts。** 本审查能核对字段、顺序、计数和派生值，不能从不存在的原始样本独立重建 P99／P99.9，也没有把逐运行分位数平均或池化。

P99.9 资格按实际分布样本单独计算：全部请求 86 个分布均达到 100,000；read 有 69 个达标、17 个仅 observed；write 有 56 个仅 observed，另有 30 个运行没有 write。所有 904 个一秒分窗均不足该门槛。该门槛是报告规则，不构成显著性或长期稳定性证明。

## 4. CPU 与外部服务范围

**85 条 process CPU qualification=false；唯一 true 为 `sync-nazo-durable-r0`。** 该运行 warmup backlog=0、CPU snapshot lateness=83,951 ns，raw process/total CPU=30.648633 µs/completed，native cohort CPU=30.625917 µs/completed。不能把这一条资格推广到其余运行或完整 durability 条件。

共 60 条 native cohort 记录和 26 条 external client cohort 记录。Native cohort 包含显式 worker 与后台 calling-thread 区间；RESP 的同名 client cohort 只覆盖客户端。26 个外部运行均记录非空 server CPU，raw total CPU 正确等于 process CPU + server CPU；没有把客户端 CPU 单独当作部署总成本。所有原始值及 qualification=false 的记录仍保留，未因不利或未达 CPU 门槛而删除。

Cohort 与 process/server 采样的时间边界不同，跨暖机边界的 group commit 也无法逐请求精确归属。服务器 CPU 的 `/proc` tick 计数与采样括号必须保留其量化和边界限制。低负载 noop 的分位数不能从 engine 分位数中相减。

26 个 Redis／Valkey 运行的完整 13 项 `CONFIG GET`、before/after ELF、server CPU 4–7、server PID 对应和测量前后 RSS/PSS 均通过。实际版本字符串与 ELF SHA 保存在机读回执；Valkey 字符串带本地构建标记，不能替换成未经核验的“干净官方发行二进制”。

Comparator 中 12 对 io1/io4 的有效 workload、harness 参数及除 `io-threads` 外全部已捕获服务配置一致，相邻运行，偶数 repeat 先 io4、奇数 repeat 先 io1。两种配置始终独立分组。首次直接比较 plan 字典时碰到 io1 的解释性 `note` 字段；改为排除非运行元数据并核对实际配置后，12 对全部一致，未修改任何计划或测量。TCP 与嵌入式借用 API 的路径差异仍须说明，不能把此对照单独写成底层算法的等价证明。

## 5. gzip 与复算检查

对三份固定原文创建了临时 `mtime=0` gzip 副本，仅对自建临时目录操作。分别验证无 plain 时读取 gzip、plain 存在时优先 plain、压缩与解压后 SHA、保留五行前缀校验。随后在 **gzip-only** 临时目录完整执行汇总器，逐运行行、分组 spreads、配对比值、库存与七个 missing 标记与 plain 结果完全一致；退出码同样为预期的 1。

还独立解压发布目录的三份正式 `.jsonl.gz` 和 `summary.json.gz`，验证全部 gzip mtime=0。三份 raw bytes 与固定审查快照逐字节相同，压缩 summary 的全部数值和状态与独立临时输出一致。机读回执同时记录实际发布压缩件的 SHA 和解压后 SHA。正式 plain 文件保留在工作区时汇总器仍按设计优先 plain；仅含 `.gz` 的 clone 可直接执行同一脚本复算。

## 6. 控制会话失联的证据与未知状态

主会话 61723 的后续工具访问失联，durability 最后一条完整记录为 `sync-kevy-durable-r1`。根代理保存了 [control-session-loss.json](../results/control-session-loss.json) 与本研究自有的 [interrupted-redis-r1-server.log](interrupted-redis-r1-server.log)。本审查没有覆盖或改写该控制收据。

独立观察在 2026-11-29 18:58:17 UTC：当前 PID namespace 为 `pid:[4026532470]`，只见 codex、本次 bash 和 Python 三个进程，没有可见的 campaign controller；当前 `/proc/locks` 没有目标 inode 的可见条目。durability 原文仍 5 行、mtime 18:50:41.176196 UTC；下一条 Redis-r1 自有 server.log 为 1,617 字节、mtime 18:51:20.690485 UTC，末条为 event-loop off-CPU 记录，未见退出记录。

18:58:47 UTC，使用只读 fd 的一次非阻塞独占锁探测返回 EAGAIN，未修改锁文件。**只能确认共享锁当时不可取得，而当前 namespace 不能识别持有者；不能证明原 controller 已死亡、仍在正常执行，或此时锁由原 controller 持有。** 未绕过锁、signal／重启进程、重跑缺项或追加人工失败行。详细独立观察收入机读回执；缺项的运行结果仍为未知。

## 7. 结果保留与结论限制

`cp-mixed20-0-candidate-r1` 的 12.641632255 s P99.9、60.49012 µs/op cohort CPU 和 11.758389106 s 总排空仍在所有相关分组中。Checkpoint 的读进展收益、写入／checkpoint 耗时／CPU 代价转移，以及全部逐次范围详见 [CHECKPOINT_DATA_REVIEW.md](CHECKPOINT_DATA_REVIEW.md)。这些不利记录不能被中位数或读分布单独覆盖。

Profiling 执行器仅完成静态／AST 审查；归属检查、中断库存及失败留存的修正已核对，**本轮没有运行 software perf profile**。现有材料不能增加未采集的调用栈、PMU、cache-coherence 事件或物理独占硬件证据。

因此，本审查认可 86 条已完成证据的可核对性；不认可完整 93 条 campaign 已完成，也不支持“在完整等价语义下显著且稳定优于三个竞品，且无吞吐或 CPU 代价”的总体目标已经实现。Durability 未完成、失败语义边界、样本门槛、调度噪声与硬件限制均保留，不以发布报告替代验收。
