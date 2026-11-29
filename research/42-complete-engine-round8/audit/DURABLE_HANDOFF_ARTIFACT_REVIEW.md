# D/#49 完整持久化交接：原始 CI 工件独立离线审核

本审查完成于 2026-11-29T18:07:38.342535+00:00。仅在 CPU 8 上读取固定 Git 对象、原始 ZIP、源码和数值；未构建、未运行引擎、未重录 profile、未修改 F 或 D 的生产/benchmark 源码。

## 结论与适用范围

D 已有可核验的 **75 条完整主矩阵 + 8 条 lifecycle**，不是尚待完成的性能计划。固定分析器通过 **7,558 项检查、0 errors**；另写的独立算术检查核验 **58 个正式 source blob、22 个 profile source blob、166 个 HDR、7,762,144 次 timed public operations、83,000 次 warmup operations**。发布的三份汇总与本地固定分析器输出逐字节一致。两原始 ZIP 均通过 SHA-256 和 ZIP CRC 核验。[固定分析器](https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/analyze.py)；[发布汇总](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/summary.json)。

这组证据证明一次较小的源码删减有真实 syscall 工作量减少，也保留了明确的完整路径回退：**4 KiB、4 workers 的同步 write 三轮吞吐都下降；64 B、1 worker 的 P95/P99/P99.9 三轮都升高**。不能把 `writev` 计数或部分 CPU 收益提升为所有场景综合获胜。D 的 Baseline、工作负载、计时方法、机器和 F 均不同；任何数值都不赋予 F 已冻结 ELF `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4`。

## 固定身份、原始工件与保留位置

| 项目 | 固定身份 |
|---|---|
| D 主矩阵 tested source | `64edb1cb2b4b1203873b284272819c745368bd77` |
| D Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903`；不是 F7/F8 |
| D 最终交付 | `fea801e0e62a8936300f9520768d37836c7986ab`；该截止点 PR #55 为 open / draft / unmerged |
| 正式 CI | [run 46287709266](https://github.com/nazozero/nazo-state/actions/runs/46287709266)，job `141424032617`，completed/success |
| profile-only source | `e8676080c37230c159f8a04925826ec27417c676`；相对 tested source 只改 profile 脚本/工作流，生产与 benchmark 不变 |
| 后续 profile CI | [run 46289607711](https://github.com/nazozero/nazo-state/actions/runs/46289607711)，job `141429965548` |
| 两份收据报告的 D ELF | `e65e1ac7360da122f5df0dd6cf90ec7e626e407728db7c7f861ded52d157f523` |
| 工具链与对照 | Rust 1.100.0；Kevy Embedded `=7.0.0`（core + persist）；Redis 8.12.0 / Valkey 9.2.1 |

上述 ELF 身份仅做 build receipt / manifest / COMPLETE / profile receipt 一致性核验：**原始 artifact 未包含实际 ELF 字节，本审查不能独立重哈希该可执行文件**。Redis/Valkey 的版本及二进制 SHA 见 machine receipt。最终交付只增加诊断/文档/汇总；不把 profile 脚本变化冒称为 benchmark 引擎变化。[正式构建收据](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/build-receipt.json)；[profile 构建收据](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/profile-followup/receipt.json)。

| 工件 | Actions artifact ID | ZIP 字节 | ZIP SHA-256 |
|---|---:|---:|---|
| `durable-evidence-46287709266` | 15320674588 | 1,144,094 | `cbbeb3d53d4b910f3598951789bc35bbae71fde4a64731bd483535ecdb90e64c` |
| `durable-cpu-46289607711` | 15320554121 | 17,124 | `d5a8c981f43cfe996f2dd1006a93386eb990fa74a99d1b1fd39f41083a0c7532` |

两 ZIP 分别有 39 / 24 个成员，路径无绝对路径或 `..` 跳转，全部 CRC 正确；SHA 与 GitHub artifact digest 相等。原始文件未重打包，保留在：

- `/workspace/scratch/15124f6f5496/p-audit/d49/formal-46287709266.zip`
- `/workspace/scratch/15124f6f5496/p-audit/d49/profile-46289607711.zip`

由 root 统一归档，本审查未上传。解压副本分别在同目录 `formal/` 与 `profile-followup/`。后者只有有界文本报告和 JSON，D 已删除临时 `perf.data` 与原始 sample stream，因此**保留 ZIP 能保留现有原始工件，不能恢复没有上传的 raw perf stream**。[主工件记录](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/artifact-download.json)；[后续记录](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/profile-followup/download.json)。

## 离线验证范围与保留的异常

主矩阵是 5 个场景 × 5 引擎 × 3 repeats；每条 100,000 次计时操作、1,000 次 warmup，共 75 条。lifecycle 仅 Nazo Baseline/candidate，2 个 payload × 2 repeats × 2 引擎，共 8 条；每条 32,768 次计时写、1,000 次 warmup。重新核验了计划/实际索引与顺序、exit code、完整数、每 worker 完成数、读写数、tx2 的两个 logical writes、吞吐/CPU 分母、两进程 CPU delta 和 RSS/PSS 加和、全部直方图桶总数及单调性。HDR 用整数 `ceil(n*p)` 重算 P50/P95/P99/P99.9，检查 3 位有效数字桶上界和最大值；不使用浮点 rank 捷径。数据库 full-payload/cardinality/reopen 是**原始执行收据和对应源码所提供的验证**，本次没有再次执行数据库恢复。

主矩阵有约 100 个 P99.9 上尾样本/条；lifecycle 每条只约 32.768 个，不能将其扩写为稳定的尾部 SLO。只保留逐行结果和配对描述，不给三轮观察伪造置信区间。固定分析器的 `summary.json`、`main_runs.csv`、`lifecycle_runs.csv` 与最终 Git 交付完全相等。[固定主计划](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/main-manifest.json)；[lifecycle 计划](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/lifecycle-manifest.json)。

原始正式数据保留 **main rows 24、25、26、28、53、55 的 server VmHWM 减少**告警；这不影响吞吐/HDR 算术，但不能把该高水位字段作为可靠峰值内存重新解释。RSS/PSS 是端点采样，包含 dataset、client runtime 和所管理 server，不等于引擎纯索引占用或峰值。原始 100 Hz `/proc` CPU 对短 lifecycle 有 10 ms 量化；零 tick 不代表零 CPU。较早失败的 Valkey LOADING CI 与已完成前缀另有固定 aborted-ci 证据，不属于这 75 条正式成功结果。[完整检查告警](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/summary.json)。

独立检查脚本为 `audit/verify_durable_handoff.py`，仅执行 read-only `git show` 与 stdlib 算术，输出指定的新 JSON。复现命令：

```sh
taskset -c 8 python3 research/42-complete-engine-round8/audit/verify_durable_handoff.py \
  --artifact-root /workspace/scratch/15124f6f5496/p-audit/d49 \
  --source-repo /workspace/scratch/26968289c7f1/nazo-state \
  --output /tmp/durable-handoff-check.json
```

artifact root 的 `offline-recomputed/` 先由 `analyze.py@64edb1cb2b4b1203873b284272819c745368bd77` 读取 `formal/` 生成；固定 analyzer SHA 为 `ade6a955b97097f4775cdee12d12f8698932bdfe1de7fbaf3955608482e8173d`，参数/输出哈希均在配套 JSON。脚本没有引擎运行、编译、联网或数据库回放步骤。

## D 与 F 的合同：名称相近也不合并

下表依据 [D 固定 benchmark](https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/bench/src/main.rs) 和本仓库冻结的 `bench/src/{main,engines,config}.rs`；F 源码 SHA 与冻结资格见 `EXTERNAL_SEMANTIC_REVIEW.md`。

| 维度 | D 正式 75 条 | F 冻结外部对照 |
|---|---|---|
| 数据集与 owner | 256 keys；每 worker 一个连续、不重叠区间 | 主矩阵 65,536 keys；`changing_write` 按 worker 的模余类独占 keys；其他工作负载可同 key 竞争 |
| write 值变化 | 每次成功写用 `offset + step + 1` 新单调 sequence；16B 头含 key 与 sequence，其余固定伪随机 suffix | `changing_write` 按每 key 成功次数在完整 v0/v1 间交替；普通 `write` 重复 v1 |
| mixed50 | 固定交替 write/read；write 也用新 sequence；read 对 owner 的最新完整 payload 做等值检查 | 伪随机 50% read/write；write 固定 v1；读吞吐路径消费 length/key/version 指纹，终态另做全 bytes oracle |
| tx2 值依赖 | 两个相邻 key **盲写**同一次新 sequence；没有依赖旧值的计算 | 两 key 读取旧值后 `+1/-1`；内存事务含跨分片完整原子路径 |
| tx2 公共 API | Nazo `transaction`、Kevy `atomic`、RESP **MSET** | Nazo transaction、Kevy atomic、RESP **Lua**，不能用 MSET 替代其读改写语义 |
| tx2 持久化边界 | 为共同成功原子写合同，Kevy 仅 **1 shard**；其他 256。跨 WAL 故障原子性不作等价 | F durable 模式明确只接收 write/changing_write，**没有 durable tx2 行** |
| per-op latency | 每次操作都取 clock、记录 HDR；与吞吐/CPU 在同一次执行。key/sequence/payload header 准备在 per-op clock 外，仍计入 phase 吞吐/CPU | 独立 throughput 与 latency 两 pass；不能将 D 的计时吞吐直接等同 F throughput pass |
| phase 分母 | 固定总操作数 closed-loop；wall 截至最后 worker 完成；CPU before barrier 至全部 join 后，含调度/收集尾部；worker 完成后并发度下降 | 固定时长 closed-loop；批量时钟检查与维护尾部范围另有明确收据 |
| sync 与恢复 | Nazo sync-before-publication；Kevy Always；server appendfsync always + auto rewrite 0；建立 namespace 后再计时。embedded clean reopen，RESP ACK 后 kill/reopen | 配置 sync-success 的 write，完整 CONFIG 读回、clean reopen；独立 12-case SIGKILL ACK 见证另外绑定 helper，不扩写为主矩阵性能 |

D 的 key/sequence header 确保实际值改变，但它只改 payload 头，并不是全 4 KiB 每次重生；F 两个全 payload 模板的内容与选择也不同。D 4 KiB 的 public call 内，Nazo `value.to_vec()`，Kevy 公共 `set` 内部 copy，RESP 编码/发送与 ACK 都付费；因此它是完整公共 API 服务成本，不是 WAL 函数微基准。D 的 read 整体 byte compare 与 F 吞吐指纹不同，尤其不能把 D mixed50 改善移植为 F mixed50 的结论。

D 中 successful sync/atomic write 合同仍不涵盖任意 I/O 失败后的可见性等价、跨日志 crash 原子性、格式校验强度或物理断电。Kevy tx2 单 shard 的收窄是真实合同边界，不能隐藏其配置，也不能按这组 tx2 的较低尾延迟判定其普遍优于多分片原子路径。[D 最终交接](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/F_HANDOFF.zh_CN.md)。

## 完整路径性能：保留反例

以下均为同一 repeat 的 **candidate / baseline 比值中位数**；括号是 3 次配对中回退次数。吞吐低于 1 为回退，其余高于 1 为回退。没有先求组中位数再相除，也没有按百分位作跨 run 池化。

| 场景 | throughput | CPU/op | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|
| write / 1 workers / 64 B | 1.0046（1/3） | 0.9467（0/3） | 1.0125（3/3） | 1.1180（3/3） | 1.0698（3/3） |
| write / 4 workers / 64 B | 1.0243（0/3） | 0.9577（0/3） | 1.0225（2/3） | 0.9819（1/3） | 1.0229（2/3） |
| write / 4 workers / 4096 B | 0.9767（3/3） | 0.9940（1/3） | 0.9927（1/3） | 0.9984（1/3） | 0.9914（1/3） |
| tx2 / 4 workers / 64 B | 1.0103（0/3） | 0.9850（1/3） | 1.0025（2/3） | 0.9896（1/3） | 0.9943（0/3） |
| mixed50 / 4 workers / 64 B | 1.0379（0/3） | 0.9588（0/3） | 0.9774（0/3） | 0.9744（0/3） | 0.9172（0/3） |

64 B 单线程的吞吐配对中位 +0.46%、CPU/op −5.33%，同时 P95 +1.25%、P99 +11.80%、P99.9 +6.98%，三种尾部三轮全升。4 KiB 四线程吞吐配对中位 −2.33%，三轮全退，CPU/op 仅中位 −0.60%。mixed50 在本合同三轮吞吐/CPU/P95/P99/P99.9 都改善；这说明收益依路径而定，不能覆盖其他路径的退化。[全部逐行数据](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/main_runs.csv)；[配对原始比例](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/summary.json)。

同一个 D write / 4 workers / 4 KiB 场景的三轮**组中位数**如下；这是该 host 上的描述，并不与上一张配对统计混用：

| 引擎 | ops/s | CPU µs/op | P95 µs | P99 µs | P99.9 µs | end PSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| baseline | 11736.734 | 33.100 | 421.631 | 486.399 | 778.239 | 4.587 |
| candidate | 11536.318 | 32.100 | 411.647 | 475.647 | 747.519 | 4.571 |
| kevy | 7344.733 | 38.900 | 835.071 | 947.711 | 1198.079 | 7.704 |
| redis | 13779.577 | 34.900 | 342.271 | 445.183 | 576.511 | 10.602 |
| valkey | 12383.396 | 35.500 | 416.255 | 495.615 | 606.207 | 9.661 |

这里 Redis/Valkey 的 client+server CPU/op 高于 candidate，而吞吐更高、P99.9 更低；Kevy 的吞吐和该写路径 CPU/长尾也不同。没有一个单独 CPU、PSS 或 syscall 指标足以替代全路径比较。PSS 表含 benchmark 的各方 runtime，不是容量固定开销的单独测量。

lifecycle 只有 Nazo 两版本、每条 16,384 keys、4 workers、32,768 次写、两 repeats。4 KiB checkpoint 中位 Baseline/candidate 为 0.127824 / 0.118145 s，recovery 为 0.099874 / 0.101849 s；checkpoint 较快不意味着 reopen 也更快。64 B checkpoint 0.004273 / 0.004189 s，recovery 0.003343 / 0.003353 s。这些是单独的生命周期工作，不能与 append-only steady write 相加为吞吐，也不证明各引擎长期 compact/rewrite 成本等价。[lifecycle 明细](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/lifecycle_runs.csv)。

## syscall：删掉的工作具体是什么

4 个 syscall 诊断在主矩阵计时之后独立执行，不合并性能样本。它们各有 64 初始 keys、1,024 timed public writes、0 warmup；1 worker 即 1,088 次总写提交。下面保留整个被 trace 进程的次数，包括 setup/reopen 和管理性 writes。

| 引擎 / workers | write | writev | fdatasync | fsync | futex |
|---|---:|---:|---:|---:|---:|
| baseline / 1 | 2190 | 0 | 1088 | 13 | 11 |
| candidate / 1 | 14 | 1088 | 1088 | 13 | 11 |
| baseline / 4 | 2192 | 0 | 542 | 13 | 2571（2 syscall errors） |
| candidate / 4 | 16 | 530 | 530 | 13 | 2431 |

单线程 header/payload 两次 `write` 被一次 `writev` 替代，而 **1,088 次 fdatasync 完整保留**。四线程利用既有 group commit，把已就绪 frame 聚集到一次 vectored write；542 与 530 的 fdatasync 差额来自不同运行的调度/自然分组，不能宣称固定策略额外省下 12 次 sync。[Baseline1](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/strace-baseline-1.txt)、[candidate1](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/strace-candidate-1.txt)、[Baseline4](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/strace-baseline-4.txt)、[candidate4](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/strace-candidate-4.txt)。

`strace -c` 的 futex 时间占比包含运行时线程/同步且各线程可重叠，trace 自身也扰动执行；其约 88% 数字**不是**正式 run 中“88% wall time 在 WAL 锁等待”的因果测量。可以确认存在协调/同步成本，不能仅用此表划分 wall-time stall 百分比。

源码中仍保留 20B frame header、CRC、短写 byte offset、Interrupted 重试、WriteZero/其他失败 poison、每 frame 恢复边界、group-commit ticket、批量 `sync_data` 成功后发布。最多四个**已就绪** frame / 栈上八 iovec 没有新增等待策略，也不构成四事务原子承诺。无 TTL 的持久化编码可跳过两次 clock；有有限 TTL 时同事务捕获并复用 wall/monotonic 配对。 owned 编码 buffer、payload copy、序列化、CRC、写入、同步和失败状态检查都仍是实际工作。[journal](https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/src/journal.rs)；[durable](https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/src/durable.rs)。

22 个故障注入收据全部 passed，含 header/payload/跨 frame 短写、EINTR、零写、部分后 EIO、fdatasync、checkpoint/rename/directory sync 失败。`fdatasync_eio` 没有 ACK 但允许完整 transaction 恢复；batch error 保留完整前缀，而不是假设整批回滚。本次核验这些收据及 fixed source，没有重复执行故障注入，更不扩写为断电或所有 I/O 模型等价。[fault receipt](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/faults.json)。

## CPU 软件采样：能观察什么，不能归因什么

正式主矩阵 host 为 AWS Linux `ip-10-0-143-165`、Intel Xeon 6975P-C、4 vCPUs；后续 profile 是 Azure `runnervm3lb7s`、AMD EPYC 9V45、4 vCPUs。F 本地为另一 host / Xeon 8573C。硬件独占均不能从 CI 身份推出；后续 sample 百分比不能直接解释正式 AWS run 或 F 的绝对耗时。[正式环境](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/environment.json)；[profile 环境](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/profile-followup/receipt.json)。

首次正式 CI 的 optional profile 三项均 `record_or_workload_failed`、0 samples，stderr 明确权限限制。后续 profile-only CI 在自身已有 sudo 能力下记录 `cpu-clock:u` / 999 Hz，baseline/candidate/Kevy 分别 **181 / 202 / 88** samples；record/decode/report 全为 0 exit，完整 256 keys 和 reopen 256 keys 的收据成立。这里不把“optional step success”改写成最初已经采样成功。[初次状态](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/formal/profiles-initial/status.json)；[后续状态](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/profile-followup/profiles/status.json)。

| 观察 | Baseline | Candidate | 边界 |
|---|---:|---:|---|
| Postcard serialize_field | 66/181 = 36.46% | 63/202 = 31.19% | 用户态 on-CPU，非每 op 消耗的直接比例 |
| Postcard SeqAccess / Vec deserialize | 39/181 = 21.55% | 48/202 = 23.76% | profile 包含 reopen/recovery，不能赋予纯写热路径 |
| libc syscall symbol | 12/181 = 6.63% | 8/202 = 3.96% | `:u` 用户态采样，不能测得 syscall 阻塞时长 |
| 公开表样本覆盖 | 181/181，38 行 | **178/202，14 行** | candidate 另有 24 samples 未显示 |

Kevy 最多的可见组为 `crc32c_x86` 16/88 = 18.18%，其次 `Store::set_value` 9/88 = 10.23%；亦看到 public set、commit_write 和 HDR 记录。Nazo 可见 realloc/cfree/RawVec grow/CRC，支持源码中仍有序列化、copy、分配与完整性计算的判断。样本量小、无调用栈、无阶段标签、仅用户态；不能给 fsync/futex 等待、cache miss 或 mutex 争用分配精确百分比。[三份 flat 报告目录](https://github.com/nazozero/nazo-state/tree/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/evidence/profile-followup/profiles)。

profile 脚本明确 `--no-children --show-nr-samples --sort dso,symbol --percent-limit 0.5`，再最多保留 100 行。本次三份文本都不足 100 行；candidate 一次 sample / 202 = 0.49505%，低于显示阈值，因此可见表不能求和为全样本。已核验每一可见行的百分比使用完整 202 分母，未将 178 重新归一化，也未把 24 丢失显示项叫作 Lost Samples；报告头 Lost Samples 是 0。初稿离线检查曾错误要求 visible sum == total，在此断言失败后保存了检查脚本/失败说明，再修为显式记录 omitted count；这是**审核假设修正，不是引擎执行失败**。详见配套 JSON 的 `review_correction`。采样范围是 setup + warmup + 20,000 measured writes + verify/reopen 整个命令，且 retained ZIP 不含原始 perf.data。[固定采样脚本](https://github.com/nazozero/nazo-state/blob/e8676080c37230c159f8a04925826ec27417c676/research/persistence-minimum-cost/profile.sh)。

## 给 F 的采用边界

D 提供两个有源码与真实 syscall 支撑的候选删减：已有 ready frame 的 vectored write，以及无 TTL 编码的惰性 clock。必要的原子发布、失败停止、CRC、恢复边界和 sync 成本不能删除。已有源码兼容/测试交接可作为集成候选依据，但这次完整性能证据包含退化，不能作为 F 默认采用且全局更快的证明。

本审查没有集成 patch，也没有把 D 的 fork 测量或不同 host 的 profile 赋给 F 冻结 ELF。F 若最终保留其当前 engine，D 应以“可复核候选 + 有限源级瓶颈证据 + 完整不利场景”继承。仍未完成的因果归因保持未完成；不以此启动无明确瓶颈的新算法/结构研究。
