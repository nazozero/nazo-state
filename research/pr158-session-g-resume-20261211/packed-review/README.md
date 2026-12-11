# Session G — Native packed 独立离线复核器

## 当前状态

**准备完成；尚未对完整真实实验判定通过。** 初次调用时研究根 `result.json` 的 `complete=false`，复核器以退出码 `3` 写入 `preparation-status.json`，检查数为 0。该文件仅证明未完成保护生效，不是实验验收结果。

冻结研究脚本对应 Git 提交 `713a2bccf162bc90810b81d910f7ec45e80174b0`。已通过本地 `git show` 比较 13 个执行相关文件与冻结副本的逐字节一致性；关键脚本哈希和完整 `harness-manifest.json` 哈希写死在复核器中。输入实验合同哈希为 `b1a5db3abb21cdd05c26dc72c628263ab1d2ab5c2c408ee3c121dbb02cca0d4c`。

未修改研究目录、harness 或产品源码，未运行构建、产品进程或负载。完成的轻量检查包括 Python AST 解析、合成四对数据的独立 median-of-ratios、零值/非有限分母保留为 null，以及继承 RESP reader 对二进制、null 和错误类型的保持。禁止生成 Python bytecode，避免导入 reader 时写入冻结 harness。

## 执行

等待统一控制器结束后，保留完整本地证据、原始构建 manifests、已复制的 ELF 和迁移后的 Git worktrees，再运行：

```bash
python3 -B /workspace/scratch/024e410a9d99/g-results/packed-review/verify.py \
  --root /workspace/scratch/024e410a9d99/g-packed-study-results \
  --output /workspace/scratch/024e410a9d99/g-results/packed-review/independent-review.json
```

退出码：`3` 表示控制器未完成；`1` 表示完整数据的完整性检查未通过；`0` 仅表示证据一致性通过。**退出码 0 不代表性能验收通过或自动采纳候选。** AA 失败、跳过 AB、AB 样本/时间不足、每个不利方向和所有四对比率均保留在报告中。

这个脚本只读取输入，输出必须位于研究根以外。它只启动只读本地 Git 命令（禁止 lazy fetch），不执行产品二进制、任何构建命令或联网操作。源树、原 ELF 缺失时不会降级成完整验收。未等待完成的当前阶段不应提前运行完整源树/ELF校验，以免增加隔离实验的资源争用。

若最终报错，应先区分证据问题与复核器的 schema 假设错误。保持原始数据、合同和门槛不变；必要的复核器修正单独记录 SHA，再重算，不能把检查器报错直接写成产品缺陷。

## 复核范围

- 精确产品 `6d3a294a5842630c5371b8abed2e6cbaa12bdd24 → 8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6`，真实 legacy `fd4f648f7c6a4225071186e6448045717e7799e8` 和 candidate TS-off peer。原始 source manifest 必须等于 Git blob，manifest 中每个文件逐个重哈希，迁移后 source identity 必须仍干净；两因果臂 Cargo.lock 相同，Cargo 元数据原件保留。
- 原始 Cargo JSON 与 manifest artifacts 一致，实际 core/server feature union、first-party 非缓存构建、release opt3/debug0 和命令/env 中 LTO off/CGU128。native/commands/wire/full server 已复制 ELF 分别重哈希并验证 ELF64/x86_64 头；共同 TCP driver 是独立 CGU1 编译，严格使用同一个文件。
- 所有控制器命令原始 argv/开始结束时间、返回码和 stdout/stderr 哈希；控制器串行且所有 build 在兼容性/面板开始前结束。该证明限于控制器管理的进程，不推导物理 CPU 独占。
- 28 个真实兼容性用例：13 v1、13 legacy、2 TS-off；读取每个 public request/response、standalone oracle 和所有 connection 文件；独立解析 argv、SELECT 7 首命令与成功答复、事务框架、v2→v1 或 v2→Lua 的新 accept 事件；保留 legacy 大时间戳 LATEST 明确错误及 TS-off 终止错误。
- full 10 格和 mixed-v1 2 格；每格固定 AA4/AB4，独立生成原始 AB/BA 排序和随机 workload 顺序。mixed-v1 两臂必须指向完全相同的 baseline peer manifest、路径和 SHA；服务启动原始 argv 与 CPU affinity 必须一致。
- 每条原始 row 与其局部 `result.json` 对照；完整 histogram 数量、唯一 bin、独立 nearest-rank P50/P99；请求/答复长度、字节计数、FNV-1a checksum、样本/时间 flags、共同 driver 参数、ready/measured 前后 process samples。吞吐、每个服务和 client CPU、service 汇总 CPU/RSS/PSS、client RSS/PSS 及总 CPU 均从原始数据复算。
- 三次独立 transport 观测逐连接重哈希、解析真实 TS._LOCAL 版本、复算所有请求/答复字节与连接数 median。成功 native response 的真实 `nazo-ts:1/2` 标记及 `dxr1` 容器数量记录在输出中；保留被拒连接的实际截断状态，不把被拒连接计为成功业务回复。
- 确定性 fixture 的时间戳和有限 f64 bits、regular/large/short/irregular 各 cohort、QUERYINDEX/MGET/聚合/LATEST 等 standalone 结果；跨臂 standalone、sharded 与 timed oracle 等价。原始 DUMP 只保留 hash/长度，报告明确未重哈希不存在的 DUMP body。
- AA 六项门槛独立复算，未借用 producer summary 作为输入；AB 每项分别保存四对比率、paired median、两臂绝对 median。完成计算后再交叉检查原始 gates 与 paired-summary，所有未决和不利方向保留。共同 parser 仅复用已审核并固定哈希的 `wire.py`，没有复制旧的 35 KB artifact 复核器。

## 必须继承的解释边界

**新 packed 面板的 `kv-get` 会在测量前预置全部 TS cohorts。** 它不是“TimeSeries 完全闲置”的控制；它是 full feature 服务已有 TS 数据时执行普通 KV GET 的控制。此点与旧 G shared driver 的 KV-only plan 不同，不能混为同一个实验。

实验仅覆盖 Memory TCP，含一或两服务及一个 closed-loop client。Native API/EmbeddedCommands 性能、Write/Sync reopen 或掉电持久性、open-loop tail、峰值并发、长期稳定性和其他平台仍属独立验收。这里不把原始哈希关联说成独立验证了未保留的 rlib/DUMP body，也不把有限 public float cohort 说成所有 NaN/Inf 位模式。

每次定时操作的答复由固定 Rust driver 逐字节比较；artifact 保留完整 oracle、计数和最终 checksum，没有存每次回复的网络副本。最终 post-window 检查只留控制器完成证据；大 LATEST 对照保存解析后的结果及 raw hash，没有保存所有对照的 raw body。这些证据层级在输出中明确区分。

PSS/RSS 是进程聚合快照，VmHWM 为进程生命周期峰值，没有 smaps 归因或逐查询分配信息。协议字节是另行透明观测的应用层字节，不含 IP/TCP 开销、重传，也不能从这些计数推出主机级总网络成本。`all_unfavorable_median_directions` 是未做显著性推断的方向记录，不自动等同稳健回归。

原始数据留在现有研究根，不重复归档、下载或重传。此目录仅含复核器、schema 说明和复核输出。
