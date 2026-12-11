# G：恢复公共 HLL decoder 后的完整有限实验合同

本相位为 `full-hll-restored`，在恢复候选产生任何新性能结果前固定。它只比较同一 runner 上的两个完整功能源码构建，不继承旧候选的性能结论，不与其他 runner 的绝对值或比例合并。

## 唯一源码对比

| 项目 | 固定身份 |
|---|---|
| Harness 父提交 | `9200740bb0ca24f23b8b12785895952c17dc5edb` |
| 对照 | `3207c15d75d926846fde6d3e368d4de81a4dca3d`，tree `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| 候选第一层 | `3207 → e87f0f643264cc73960f729c7283587175644a1e`，仅 `src/native/hyperloglog.rs`、`src/native/hyperloglog/tests.rs`、`src/native/hyperloglog/tests/parent_3207.rs` |
| 候选第二层 | `e87 → ba452da7de0f9959eac6b16e0ad019e5a9db978c`，仅 `src/native/hyperloglog.rs` |
| 完整候选 tree | `e399d60829eb279e599f36b8b8dfb005f31b82fc` |

第二层恢复公共 `HyperLogLog::dense` 和 `HyperLogLog::decode` 的父版本函数体，保留 e87 的 borrowed cached-count 路径及差分测试。每层检查唯一父提交、精确变更文件集合，并且只应用表内产品文件。源码 manifest 仅更新被触及的条目，保留其他所有条目。没有 TimeSeries、TopK、服务路由或其他候选混入。

上表 tree 是公开候选提交的身份。controller 重新序列化 manifest 后，实际派生 index tree 会另行记录；JSON 键的排列可能使它不同于公开 tree。静态 recipe 检查得到派生 tree `1b56f99e11fa1232dc2bcdb0181cb2469a976a7d`，与公开候选仅 manifest 文本不同，manifest 的完整解析内容相同，所有其他跟踪文件逐字相同。不能把两个 tree SHA 写成同一个。

`build.py`、`run.py`、`durability.py`、`driver.rs`、`wal-bound-proof.md` 以及传递依赖 `pr158_performance/run.py` 都与 920 的字节保持相同；`restored_preflight.py` 固定其 SHA256。没有修改现有五个 follow-up 相位的默认候选、窗口或执行方式。

构建继续使用 Rust 1.100.0、O3 / LTO off / debug 0 / CGU 128。实际 core feature 集合必须为 `fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`；实际 server 集合必须为 `default,probabilistic,sentinel,timeseries,vector`。检查 Cargo 记录与每个冻结 ELF 的 SHA256；TCP 两个产品臂共用同一客户端 ELF。此研究 profile 不等同于 release ThinLTO 正确性门。

## 33 格与统一顺序

每个 surface 都运行以下 11 格，surface 顺序为 Native、EmbeddedCommands、TCP，共 33 格：

| 模式 | 按顺序执行的 workload | 每个 surface 格数 |
|---|---|---:|
| Memory | `hll-cached-dense`、`hll-cached-sparse`、`hll-refresh`、`hll-pfadd-existing`、`hll-missing`、`kv-get`、`kv-set` | 7 |
| Write | `hll-refresh`、`kv-set` | 2 |
| Sync | `hll-refresh`、`kv-set` | 2 |

每格先运行 baseline/baseline 的 A/A，再由该格自己的有效性结果决定是否运行 baseline/restored 的 A/B。所有格都使用 **6 个 pair、AA 1000ms、AB 3000ms**，没有风险格与其余格的窗口区别。seed 为 `15807`，每格各 pair 的 role 顺序固定为：

1. candidate、control
2. control、candidate
3. control、candidate
4. candidate、control
5. candidate、control
6. control、candidate

A/A 中两个 role 指向同一 baseline ELF；role 名称不代表 A/A 包含候选。时间只统计驱动原有计时区间，继续按完整 batch 核验每次响应并做最终状态 oracle。`hll-refresh` 的计时包含 DEL、PFADD、PFCOUNT，P99 是三命令整个 batch；不能将其标为孤立 PFCOUNT 延迟。普通 KV、missing 与 PFADD 控制都保留。

## 有限资源预算与不完整结果

- 全部 A/A 通过时，有 66 个测量 stage、792 次测量 invocation，所请求的计时间隔总计 `33 × 6 × 2 × (1 + 3) = 1584s`，即 **26.4 分钟**。构建、准备、校验、重开及制品处理另计。
- 驱动保留 `MAX_MS=15000`，必要时延长测量以达到最少样本数。792 次 invocation 都延长到该值时，循环窗口之和为 **11880s / 198 分钟**；这不是完成时间预测，也不含当前 batch 的尾部。驱动在 batch 之间检查时间，不硬中断 batch。
- 原 `Commands` 总 deadline 仍为 **6600s / 110 分钟**，每次 build 仍上限 1200s、每个测量或 smoke stage 仍上限 240s，其他 timeout 原样保留。工作流上限 **120 分钟**，包括工具链准备和制品上传余量。没有为新相位增加特别的 smoke、metadata 或测量超时策略。
- 因此，总预算**不保证每个理论上最慢的合法窗口都完成**。若预算耗尽，保存原始失败、已有记录、当前未完成 stage 与声明中尚未执行的格；不重跑、不补写、不称完整通过。结果以实际 stage、原始行和终止状态为准。

继续使用 `source-v1` 的 512 MiB 逻辑 WAL 上限：固定 HLL refresh 和 KV SET fixture 均为 setup 1 MiB、每 batch 256B 的事前上界；4 个 warmup 后最多容纳 2,093,052 个测量 batch。该上界来自冻结源码与输入形状，不来自观测最大值；每次持久化运行都检查实际逻辑 WAL 长度。若高速 Write 的 A/A 达到 1s，而 A/B 的 3s 目标先触及批次 cap，该 A/B 仍标为样本/时间门不足，不能提高 cap、借用其他格或仅凭 throughput 比例归因。

## 有效性与证据边界

A/A 继续使用原有的 inclusive median bounds：吞吐、CPU/command、RSS、PSS 为 0.95–1.05，P99 为 0.85–1.15；同时要求每条原始行满足时间、样本、P99 和正有限指标条件。失败的 A/A 只跳过本格 A/B，其他预声明格继续。A/B 自己未满足样本/时间门时也不能归因。功能 oracle、源码身份、profile 或调度错误直接使研究失败。没有自动采用、失败格删除、偏差扣除、跨研究配对或全局帕累托声明。

两个源码臂各保留 12 个 smoke stage 和 Native/Commands/TCP × Write/Sync 的独立 durability 控制。后者检查其原有 TS、TopK 和 KV fixture，不应写成 12 个 HLL durability 测试。HLL 持久化测量自身的重开检查由原 `run.py` 执行，实际次数从原始 `reopen` 非空记录计数，不能预先把最大可能次数当成功次数。

`restored_preflight.py` 只进行源码哈希、声明、mock 调度、WAL 公式和 plan-only 检查，不编译、不启动服务、不提供性能证据。真正的产品构建、业务 oracle、窗口达标、持久化重开与所有有效/无效结果，都必须在 hosted run 的原始记录中核对。

旧 e87 完整 HLL 研究为 run `48764248662` / artifact `16512548275`，ZIP SHA256 `c349f7a1c2b6d92e1ebb96c0a957a52e0ac4e6373cf2755cf3bcb93b3db3a57c`。其负面和不确定结果保留为本轮动机，不用本轮替换历史记录。旧研究真实重开记录为 HLL 64、KV 80、总 144；此前人工整理的 72/72 已更正，不是原始行变化。

随后的风险研究 run `48772292795` / artifact `16518796766`，ZIP SHA256 `b6fa35614e9a61d5fdc73ed272c988945aa5ce9f20d361f215a51cbd4b9c8ce1`，又记录了 Commands Write refresh 的配对中位数吞吐 **0.8701855×**、CPU/command **1.1491636×**，以及 TCP Write refresh P99 **1.4302387×**。这些是 e87 原始负面记录；恢复公共 decoder 只是待检验的独立源码假设，不能在新实验完成前声称已消除风险。
