# Session B — TTL read observation reuse study

This package preserves completed run 48772363928 (job 149939479318, artifact
16517758487), frozen at workflow commit
`118c7e49ac61036031d343ad82dd30360bcb3b1a` and publication tree
`f335c161afb817a3906de84a550c922ab00f4727`.

It contains all 1,326 original text-artifact files under `raw/`, all eight final
TTL analysis files under `analysis/`, the frozen analyzer adaptation review under
`analyzer-v2-review/`, analyzer v2, the original measurement interpretation,
and the independent TTL review. `SHA256-MANIFEST.json` covers every other
archive member; its own hash and the archive hash are bound by
`evidence-index.json`. All 1,340 payload members and the manifest were verified
from the finished XZ archive. The original raw files also match the complete
analyzed input inventory before and after packaging.

The original ZIP SHA-256 is
`262611e2c8782aa74b9846c3037f2e0c5560fe11445709705a3c26bdba85bcb9`.
The archive retains all 600 performance cells, 16 separate allocation diagnostics,
three correctness observations, every A/A qualification and every unfavorable
pair. It contains no earlier studies' regression-analysis output. Missing binary,
dependency and production-source bodies remain unavailable; recorded hashes are
not presented as independently rehashed bodies.

**TTL candidate `6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf` remains a candidate;
whole-study adoption is deferred.** Native miss and borrowed two-key improvements
do not erase sub-1% ordinary-control negatives, inconsistent TCP single-key
results, A/A drift or extreme individual pairs. All 72 Native AB pairs (144 cells)
have higher candidate RSS before and after timing. The global paired differences
have medians of 222 KiB before and 218 KiB after; these are medians of within-pair
differences, not differences between arm medians. No root cause is established.

There is no dedicated single-key purely borrowed control. Private expiry hint
bits were not observed directly (`hint_coverage_verified=false`). Timed TCP
commands perform zero writes; durable-mode reads and setup ACK/SIGKILL/reopen
checks do not measure durable-write throughput or power-loss recovery. Native
P99 is a batch1 API-cycle histogram upper bound; TCP P99 is a whole pipeline
upper bound (16 cycles; mixed uses 32 GET commands). A/A bounds are drift screens,
not confidence intervals. No A/A subtraction, cell deletion, performance
acceptance or multiplication of stage-median ratios is performed.

To reproduce the offline summary analysis after extracting:

```sh
python3 analyze_session_b_artifact_v2.py raw --output new-analysis-directory
```

That command runs no product executable, server or benchmark. The v2 source pins
complete harness bundles and exact published run identities; its included
adaptation review explains the added contracts. Older studies' regression runs
are documented in that review but their analysis outputs are not included here.
References such as `runs/...` below are relative to `raw/`; the full per-case
CSV/JSON and findings-detail.json are under `analysis/`.

The full study findings and the independent review follow unchanged.

---

# 会话 B：TTL 首轮真实配对结果

## 判断

目标 Native 读路径出现小幅收益，但当前证据不构成整体帕累托改进。short/long TTL miss 与 borrowed two-key snapshot 吞吐约提高 3%–4%，永久命中和普通 SET/mixed 控制出现小幅反向差值；TCP 单键没有跨 Memory/Write/Sync 的一致收益。全部 Native AB 配对的 candidate 进程 RSS 更高，而且差额在正式计时前已经存在。保留独立候选供 A 接合判断，不自动接受。

本报告仅使用 run 48772363928；没有与前两次研究混池、扣除 AA、删除 cell 或补造结果。比值均为 candidate / parent；吞吐大于 1 较好，CPU/P99/RSS 小于 1 较好。表内数值四舍五入至六位，完整精度保存在 analysis.json 和 findings-detail.json。

## 来源与完整性

- Workflow commit `118c7e49ac61036031d343ad82dd30360bcb3b1a`，run `48772363928`，artifact `16517758487`。
- Baseline `9ee80777607ba48f176e9b6efa218a2a758fbed9` / tree `6b2a3b48ae625b79ca028c907ebabbf6a640fa4e`；candidate `6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf` / tree `e0bb422153085b7fe16f3daf103a7b6a64ab8051`。
- 11/11 panels complete，616/616 cells：600 performance + 16 独立 allocation diagnostics。11 summaries 与逐 cell 原始值重算完全相等，integrity_errors=0。
- 30 个 performance case，各 AA4 / AB6、两臂，单 cell 请求 400 ms。Native batch1；TCP P16，mixed 每周期2条 GET，其余每周期1条命令。
- 90/90 个 AA throughput/CPU/P99 预设边界检查合格。AA 合格是漂移筛查，不是显著性检验、置信区间或收益保证。
- TCP 360 cells 的 sample_count 为 4,974–19,838；无 cap、无 duration unmet、无少于100样本。Native 240 performance cells 的 latency_samples 为 1,017,713–4,787,144。

## Native 目标读场景

| Case | 吞吐 | CPU | P99 | RSS | 吞吐正向配对/6 | AA 吞吐 |
|---|---:|---:|---:|---:|---:|---:|
| expiry-miss-ttl-k64 | 1.040515 | 0.961056 | 0.833333 | 1.069710 | 5/6 | 0.999093 |
| expiry-miss-plain-k64 | 1.000441 | 0.999570 | 1.000000 | 1.042181 | 4/6 | 0.996567 |
| expiry-hit-permanent-k64 | 0.992419 | 1.007605 | 1.000000 | 1.045839 | 1/6 | 0.997018 |
| expiry-hit-ttl-k64 | 0.996964 | 1.003052 | 1.000000 | 1.040009 | 2/6 | 0.998262 |
| expiry-mixed50-k64 | 1.015296 | 0.984938 | 1.000000 | 1.040718 | 6/6 | 1.019121 |
| expiry-many-k64 | 1.035554 | 0.965711 | 0.900000 | 1.021316 | 6/6 | 0.992736 |
| expiry-miss-long-k64 | 1.032311 | 0.968707 | 0.833333 | 1.066070 | 6/6 | 1.002814 |
| expiry-hit-ttl-long-k64 | 1.006410 | 0.993580 | 1.063380 | 1.048419 | 4/6 | 1.006920 |

## Native 普通控制

| Case | 吞吐 | CPU | P99 | RSS | 吞吐正向配对/6 | AA 吞吐 |
|---|---:|---:|---:|---:|---:|---:|
| queue8-k8 | 1.006318 | 0.993724 | 1.000000 | 1.045308 | 4/6 | 1.005950 |
| get-k64 | 1.004476 | 0.995514 | 1.000000 | 1.045202 | 5/6 | 0.991114 |
| set-k64 | 0.991825 | 1.008237 | 1.000000 | 1.032465 | 2/6 | 1.004067 |
| mixed50-k64 | 0.995647 | 1.004421 | 1.034351 | 1.050154 | 2/6 | 1.006896 |

## TCP Memory

| Case | 吞吐 | CPU | P99 | RSS | 吞吐正向配对/6 | AA 吞吐 |
|---|---:|---:|---:|---:|---:|---:|
| expiry_miss_stale-k8 | 0.996534 | 1.002246 | 1.015774 | 1.013936 | 1/6 | 1.019405 |
| expiry_miss_plain-k8 | 0.996227 | 1.002986 | 1.010123 | 1.001151 | 2/6 | 0.998770 |
| expiry_hit_permanent-k8 | 1.002516 | 0.998635 | 1.000003 | 1.026630 | 6/6 | 0.988616 |
| expiry_hit_ttl-k8 | 0.999526 | 0.998906 | 1.004251 | 1.014983 | 3/6 | 1.012368 |
| expiry_mixed-k8 | 1.003885 | 0.996048 | 0.984323 | 1.003886 | 4/6 | 1.001087 |
| expiry_many-k8 | 1.018737 | 0.983455 | 0.989589 | 0.992632 | 6/6 | 0.992936 |

## TCP Write

| Case | 吞吐 | CPU | P99 | RSS | 吞吐正向配对/6 | AA 吞吐 |
|---|---:|---:|---:|---:|---:|---:|
| expiry_miss_stale-k8 | 1.000869 | 0.996522 | 1.002607 | 1.003195 | 4/6 | 1.000128 |
| expiry_miss_plain-k8 | 1.000981 | 1.003802 | 0.993615 | 0.996390 | 3/6 | 1.001253 |
| expiry_hit_permanent-k8 | 0.998024 | 1.003452 | 0.993846 | 1.002160 | 2/6 | 1.000071 |
| expiry_hit_ttl-k8 | 0.994412 | 1.003345 | 1.005304 | 1.008340 | 0/6 | 1.006241 |
| expiry_mixed-k8 | 1.003607 | 0.997778 | 0.982785 | 1.006900 | 4/6 | 1.002722 |
| expiry_many-k8 | 0.995767 | 0.986902 | 1.007569 | 0.985894 | 3/6 | 0.999818 |

## TCP Sync

| Case | 吞吐 | CPU | P99 | RSS | 吞吐正向配对/6 | AA 吞吐 |
|---|---:|---:|---:|---:|---:|---:|
| expiry_miss_stale-k8 | 1.007953 | 0.996838 | 0.980204 | 1.011238 | 4/6 | 0.997895 |
| expiry_miss_plain-k8 | 1.002327 | 1.000210 | 1.007720 | 0.998819 | 3/6 | 0.995797 |
| expiry_hit_permanent-k8 | 1.014865 | 0.985055 | 0.982293 | 1.009129 | 4/6 | 1.013331 |
| expiry_hit_ttl-k8 | 1.018732 | 0.977768 | 0.980742 | 1.005984 | 5/6 | 1.004573 |
| expiry_mixed-k8 | 1.026637 | 0.968963 | 0.983414 | 1.012695 | 5/6 | 1.009904 |
| expiry_many-k8 | 1.011705 | 0.976011 | 0.981968 | 1.016856 | 4/6 | 0.999697 |

## Native RSS：绝对值与计时内增量

下表分别对每臂的 before/after 和每个实际 cell 的 after−before 取中位数；“计时内增量”没有用两个总体中位数相减替代。最后两列是每个 AB 配对 candidate−parent 差额的中位数。全部 72/72 个 AB 配对（共144个 Native AB cells）candidate after RSS 更高；before 是否更高见完整逐配对记录。

| Case | Parent before→after KiB | Candidate before→after KiB | Parent 增量 KiB | Candidate 增量 KiB | 配对 before 差额 KiB | 配对 after 差额 KiB |
|---|---:|---:|---:|---:|---:|---:|
| expiry-miss-ttl-k64 | 4648→4648 | 4970→4970 | 8 | 0 | 324 | 324 |
| expiry-miss-plain-k64 | 4574→4582 | 4780→4780 | 8 | 0 | 206 | 192 |
| expiry-hit-permanent-k64 | 4720→4728 | 4932→4932 | 0 | 0 | 224 | 218 |
| expiry-hit-ttl-k64 | 4740→4748 | 4916→4916 | 0 | 0 | 198 | 190 |
| expiry-mixed50-k64 | 4742→4742 | 4922→4922 | 0 | 0 | 194 | 194 |
| expiry-many-k64 | 4736→4736 | 4884→4884 | 8 | 0 | 126 | 102 |
| expiry-miss-long-k64 | 4542→4556 | 4844→4844 | 0 | 0 | 306 | 302 |
| expiry-hit-ttl-long-k64 | 4602→4602 | 4788→4788 | 0 | 0 | 222 | 222 |
| queue8-k8 | 4938→4968 | 5196→5200 | 12 | 4 | 232 | 224 |
| get-k64 | 4734→4734 | 4948→4948 | 0 | 2 | 214 | 214 |
| set-k64 | 4626→4636 | 4788→4792 | 26 | 2 | 172 | 150 |
| mixed50-k64 | 4670→4682 | 4900→4900 | 10 | 0 | 236 | 236 |

candidate 在正式计时前 RSS 更高的配对为 72/72；计时后为 72/72。after 比值中位数范围为 1.021316–1.069710。

原始探针 histogram 固定为 7424 个 u64；这里没有按 bin 动态分配的证据。源码候选没有修改 resident row 布局，也不能据此否认实际观测到的整个进程 RSS 增加。缺少 ELF 文本/节布局及 smaps 分项，不能给出代码布局、allocator 或驻留页来源的根因。该差额主要已在正式计时前存在，不能将它当作每次读新增分配；同样不能把它排除出内存代价。

## 分配诊断

16 cells 使用单独 allocation ELF、每臂一轮200 ms；不混入正式吞吐/P99统计。所有场景 realloc/cycle 都为0。

| Case | Parent→candidate alloc/cycle | Parent→candidate requested bytes/cycle |
|---|---:|---:|
| expiry-miss-ttl-k64 | 0.000000000→0.000000000 | 0.000000000→0.000000000 |
| expiry-miss-plain-k64 | 0.000000000→0.000000000 | 0.000000000→0.000000000 |
| expiry-hit-permanent-k64 | 1.000000000→1.000000000 | 32.000000000→32.000000000 |
| expiry-hit-ttl-k64 | 1.000000000→1.000000000 | 32.000000000→32.000000000 |
| expiry-mixed50-k64 | 0.499999721→0.499999727 | 15.999991069→15.999991266 |
| expiry-many-k64 | 0.000000000→0.000000000 | 0.000000000→0.000000000 |
| expiry-miss-long-k64 | 0.000000000→0.000000000 | 0.000000000→0.000000000 |
| expiry-hit-ttl-long-k64 | 1.000000000→1.000000000 | 32.000000000→32.000000000 |

miss 与 borrowed snapshot 两臂均零分配；owned 命中均1次/32B。交替 mixed 约0.5次/16B，尾周期奇偶使两个总周期均值有极小差别，没有结构性分配变化。零基准保持 null ratio，没有替换成1或删除。

## 正确性与持久化

候选三模式各一份独立 correctness observation：RESP2/RESP3、完整状态 oracle、重复 missing GET、MGET(live TTL, missing, permanent) 和原 pop/list/WATCH/metadata 覆盖均实际执行。

| 模式 | 状态 | RESP | 完整状态 | ACK后SIGKILL/reopen | 实际观察请求数 |
|---|---|---|---|---|---:|
| memory | passed | 2, 3 | true | false | 662 |
| sync | passed | 2, 3 | true | true | 799 |
| write | passed | 2, 3 | true | true | 799 |

此外，performance 中全部240个 Write/Sync cells（两臂、AA/AB均包含）完成 setup ACK 后 SIGKILL/reopen，检查完整值/DUMP、绝对TTL、NO-EVICT、missing 和 DBSIZE。正式计时写次数为0，因此这些结果是持久化配置下的读性能与 setup 的进程崩溃恢复检查，不能外推为 durable write 吞吐或断电恢复实验。

## 证据边界与后续判断

- Native 单键是 owned GET；many 是 ByteStore public borrowed two-key read_many_all，不是 Native owned MGET。Native mixed 是交替读，ordinary mixed50 控制是读写混合。
- Native TTL target 使用1 shard；普通控制256 shards。TCP实际CLI保持原默认，使用长键目标自身 SET PXAT→DEL 建立future stale hint；private hint bits未直接观测，raw明确保留 hint_coverage_verified=false。
- Native fixture 测同 shard 保有 live TTL 时的 miss，不是实际到期回收；TTL语义oracle另由产品CI验证。TCP保留过期机制，没有用关闭功能换取结果。
- Native P99是单API batch的闭环 histogram上界；TCP P99是整个P16 batch的闭环上界，不能称每命令P99，也不能跨两种计数口径混池。
- 一次host/run的小幅目标收益应与对照、AA漂移及上述内存负面共同解释。特别是Native expiry-mixed吞吐1.015296，而其AA吞吐1.019121；不能从AA合格推出该小幅收益成立。
- 最稳妥分档：目标Native miss/borrowed读为有方向一致性的初步收益；TCP单键为未证明一致收益；普通控制为小幅正反波动并保留反例；Native RSS为一致负面、归因未明。独立候选保持待接合判断，不自动采纳。
- 上传文本中110个receipt匹配；284个artifact内目标与2个artifact外目标不可用，主要是未上传binary/dependency/product-source bodies。不可用状态保留，不宣称这些内容已重哈希。

## 本地证据

- `analysis.json`：全部cell配对、case精确汇总、AA qualification、完整性问题。
- `case-metrics.csv` / `pairs.csv`：保留每个case/metric/配对及tail限制，包含完整原始case ID。
- `findings-detail.json`：本报告完整精度数值、全部72个Native RSS配对、correctness来源SHA。
- `receipt-integrity.json` / `input-inventory.json`：receipt匹配状态与每个输入文件SHA。


---

# 会话 B：TTL artifact 与离线分析器 v2 的独立复核

复核者：会话 B 的独立审查代理 `read_study_review`。完成时间：2026-12-11 19:51:28（Asia/Shanghai；clock 工具实际返回 `2026-12-11 11:51:28 UTC`；可查时钟起点为 `11:48:21 UTC`）。

## 独立结论

**`6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf` 暂保留为独立研究候选，允许 A 在隔离合成分支上继续验证；本轮不建议把它作为已满足整体帕累托改进或无回退条件的成果采纳。** Native TTL miss 和两键借读确有方向明确的初步收益，但普通控制的小幅负面、TCP 单键收益不一致，以及全部 Native AB 配对的进程 RSS 增加必须同时保留。尤其还缺少单键纯借读的专门控制，当前 owned GET 的分配/复制成本可能掩盖热路径上的额外成本。

独立代码差分检查没有发现 v2 根据结果放宽 AA、样本、时长或汇总门槛。它新增的是已发布 TTL/followup 配置的精确白名单和逐 cell 一致性校验。这个判断针对可见的冻结代码和 artifact；不声称从事后文件证明人员的先验动机。通过一致性检查也不等于自动性能采纳。

本次只读检查没有运行原分析器、v2 全分析流程、产品构建或性能测量；仅对原始 JSONL 做计数、配对、CPU 算术、TCP histogram 分位和已有 summary 的针对性独立计算。未改写任何原始 artifact、冻结 harness 或 v2 分析文件。

## 1. 冻结身份与 v2 差分

| 项目 | 冻结值 |
| --- | --- |
| TTL workflow / run | `118c7e49ac61036031d343ad82dd30360bcb3b1a` / `48772363928` |
| TTL publication tree | `f335c161afb817a3906de84a550c922ab00f4727` |
| Baseline | `9ee80777607ba48f176e9b6efa218a2a758fbed9` / tree `6b2a3b48ae625b79ca028c907ebabbf6a640fa4e` |
| Candidate | `6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf` / tree `e0bb422153085b7fe16f3daf103a7b6a64ab8051` |
| 原 ZIP SHA-256 | `262611e2c8782aa74b9846c3037f2e0c5560fe11445709705a3c26bdba85bcb9` |
| 原分析器 SHA-256，保持不变 | `8c8d0610d383f957be82c3445dff0c03a262dbfc48bc8450b0cb56fa75b21b7c` |
| v2 SHA-256 | `90f346e60339d4f23710838baad63e2da0821c156174e4e17ca37e9236fb8708` |
| TTL ci_study.py SHA-256 | `def1c473943effd387beade4893223254f3e3d90ce31119782f85dad6ccfe8c5` |
| Followup ci_study.py SHA-256 | `54a9b8cd3f7832b9c509e5ed97894b19eac361e4c12a7450fb9383b4c910334d` |

TTL artifact 中八个 harness 文件的实际 SHA-256、harness-manifest 和本地已冻结研究目录逐一相同；本地研究 tree 也与上表 publication tree 相同。Followup 的 ci_study.py 哈希与 v2 新增白名单相同。原始 v1 文件 SHA 未变。

差分核查结果：

- v2 以整套八文件 bundle 加 workflow SHA / run ID 绑定研究身份，不能把独立允许的旧版/TTL 文件混搭通过。
- v2 只提取哈希锁定的纯 `blueprint`、`cases_for`、`summarize`、TCP `validate_cell` AST，按冻结 blueprint 重建整个 declaration。Followup 的 workload 选择器、5 s / 2 s / 800 ms 时长及 256 MiB Sync WAL 限额来自该冻结代码，不是从实际结果推定的容忍值。
- TTL 精确计划为 600 performance + 16 allocation cells，请求计时总和 243.2 s。Followup 精确计划为 640 performance cells、0 allocation，400 s pop_sync + 160 s skip_repeat + 384 s skip_inline = 944 s。新白名单保留原 AA4/AB6，未缩减原测量次数。
- AA throughput / CPU 仍为 `[0.95, 1.05]`，P99 仍为 `[0.85, 1.15]`；没有扣 AA、删异常值、池化不同研究、改变 ratio 方向或自动采纳。原始与 TTL 两个 runner 的 `summarize` 函数 AST 逐字结构相同。零 parent 的 ratio 仍为 null，不替换为 1。
- 新校验确认每 cell 的角色/source label、时长、batch/shards、allocation 隔离、成功状态、嵌入 JSON 与现存 raw 文件一致；TCP 还验证 ready/finished receipt、由实际 elapsed/sample 推导的 cap/时长/P99 限制、两臂相同请求和响应哈希、TTL `timed_writes=0` 与 `hint_coverage_verified=false`。
- v2 的现存 source/tree/profile/features、完整矩阵、receipt、summary 检查保留。原 artifact 没有上传的二进制、依赖或产品源码正文仍不能本地重哈希；不能把其记录哈希称为已验证正文。

本复核读到的 v2 diff 本身不新增从 CPU 原始时钟重新计算的硬性 gate，因此下节另外直接核对了 CPU 算术。不存在零 CPU 分母的真实 performance cell。该补充是独立复核，不修改 v2 的规则。

## 2. 逐 cell 独立核对

直接遍历原始十个 performance JSONL 和一个 allocation JSONL，核对 case/block/arm 唯一键、完整性和相邻配对：

| 类别 | Case 数 | AA cells | AB cells | 独立 allocation cells |
| --- | ---: | ---: | ---: | ---: |
| Native TTL | 8 | 64 | 96 | 16 |
| Native 普通控制 | 4 | 32 | 48 | 0 |
| TCP Memory | 6 | 48 | 72 | 0 |
| TCP Write | 6 | 48 | 72 | 0 |
| TCP Sync | 6 | 48 | 72 | 0 |
| 合计 | 30 performance cases | 240 | 360 | 16 |

所有 performance case 均 AA4、AB6，两臂齐全；每个 case 的 AA 顺序为 AB/BA 各 2 对，AB 阶段各 3 对。同 ELF AA 的源码身份及二进制记录哈希相同。没有缺失或重复 cell。

所有 600 performance cells 的 throughput、CPU/command、P99 的逐对 ratio 及 per-case median 与原始十份 summary 精确一致。另对 16 个 allocation cells 只做计数、时长、周期/CPU 算术检查并读取独立 allocation summary；未混入性能统计。v2 已有输出报告 11/11 原 summary 完全匹配、完整性错误 0，本次没有重跑它来重复该结论。

Native performance 的实际 elapsed 范围为 400.000043–400.021274 ms；每 cell 有 1,017,713–4,787,144 个 batch1 latency samples。240 个 Native performance cells 的 CPU 均为正，按原 Rust 九位小数格式重算 `cpu_ns / commands` 与 `cpu_ns / cycles` 完全相同，commands 等于 cycles × commands_per_cycle。

360 个 TCP performance cells 实际 elapsed 为 400.000205–400.356927 ms；samples 为 4,974–19,838。每 cell 均达到 400 ms、未到 100,000 batches cap、没有 `<100` P99 样本限制。直接从 receipt 的 `server_after.cpu_ns - server_before.cpu_ns` 核对全部 server CPU，再除以 commands，结果完全相同；client CPU 及其归一化与 Rust finished receipt 相同。所有 CPU 分母为正。保留的 TCP histogram 计数等于 samples，以 nearest-rank 的 `ceil(0.99 × samples)` 取 upper bin，与 raw 和 finished 的 P99 完全相同。

Native CPU 包含完整被测 API 周期、断言、循环及计时/histogram 工作；准备与 warmup 在正式区间外。TCP server CPU 是高分辨率进程 CPU clock 在 ready/finished 边界的差，包括边界开销；Rust client CPU 单列，Python adapter CPU 另列。它们不是 `/proc/stat` tick 差，也不是把 client CPU 扣除之后的估算。

## 3. 应保留的收益、负面和异常对

下列均为 candidate / parent 的六对中位比；throughput 越大越好，CPU/P99 越小越好。完整 30 case 表见 `analysis/findings.md`、`analysis/case-metrics.csv`；这里保留决定候选地位的项目。

| Native case | Throughput | CPU/command | P99 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| TTL short miss | 1.040514930 | 0.961055904 | 0.833333333 | 5/6 |
| TTL long miss | 1.032311419 | 0.968707268 | 0.833333333 | 6/6 |
| borrowed two-key many | 1.035554275 | 0.965710556 | 0.900000000 | 6/6 |
| alternating TTL hit/miss | 1.015295702 | 0.984937660 | 1.000000000 | 6/6 |
| permanent hit | 0.992418942 | 1.007604988 | 1.000000000 | 1/6 |
| short TTL hit | 0.996963736 | 1.003051967 | 1.000000000 | 2/6 |
| long TTL hit | 1.006410002 | 0.993580047 | 1.063380282 | 4/6 |
| ordinary SET | 0.991824978 | 1.008237243 | 1.000000000 | 2/6 |
| ordinary mixed50 | 0.995646606 | 1.004421389 | 1.034351145 | 2/6 |

小于 1% 的控制项吞吐负面不能按幅度小而删除：普通 SET −0.8175%、ordinary mixed50 −0.4353%、永久命中 −0.7581%、short TTL hit −0.3036%。TCP Memory stale miss 为 0.996534110（5/6 对下降），Write TTL hit 为 0.994412075（6/6 对下降）。TCP Memory `many` 为 1.018736559（6/6 对提高），Write `many` 为 0.995767328；TCP 单键不存在跨三模式一致的收益证明。

90/90 AA throughput/CPU/P99 的**中位数边界**通过，仍存在漂移及异常对。Native alternating TTL hit/miss 的 AB throughput 1.015295702 小于其 AA 1.019121293；不能以 AA 合格保证该约 1.5% 收益。全部异常均原样保留，不扣减或剔除。例如：

| Panel / case / block（从 0 起） | Throughput ratio | CPU ratio | P99 ratio |
| --- | ---: | ---: | ---: |
| native-expiry-ab / expiry-miss-ttl / 3 | 0.903772369 | 1.106482321 | 0.833333333 |
| tcp-memory-aa / expiry_miss_stale / 2 | 1.215610760 | 0.850129318 | 0.149508592 |
| tcp-sync-aa / expiry_hit_permanent / 2 | 0.799987624 | 1.211246341 | 6.090132556 |
| tcp-sync-aa / expiry_mixed / 2 | 2.152505838 | 0.678778741 | 0.087861498 |
| tcp-write-ab / expiry_miss_stale / 3 | 0.429540768 | 2.044808595 | 10.768718068 |
| tcp-sync-ab / expiry_miss_plain / 4 | 0.861980087 | 1.125230885 | 5.670422057 |

对应路径为 `raw/runs/expiry-native-expiry-ab.jsonl` 与 `raw/runs/expiry-tcp-{memory,write,sync}-{aa,ab}/run.jsonl`；TCP 还保留各 `cells/<block>-<position>-<arm>-<case>/raw.jsonl`。例如最大负面 candidate 的完整相对路径是 `raw/runs/expiry-tcp-write-ab/cells/03-05-candidate-expiry_miss_stale-k8/raw.jsonl`。这些差异的根因没有由本 artifact 单独证明，不能任选“调度噪声”或“算法问题”作为确定归因。

独立检查也确认：全部 **72/72 个 Native AB 配对（144 cells）** candidate 的 before 和 after RSS 均高于 parent；全部配对的 `candidate−parent` before 差额中位数为 222 KiB，after 为 218 KiB。这是**配对差中位数**，不是两臂总体中位数之差。逐 case 的 after 配对比中位数约 1.021316–1.069710。差额在计时前已存在，不能解释为每次 GET 新分配，也不能从总体内存成本中排除；缺少 ELF 节/布局与完整 smaps 分项，归因仍未明。

分配诊断没有结构性变化：miss / borrowed many 均 0 alloc、0 B；owned hit 均 1 alloc、32 B；alternating mixed 约 0.5 alloc、16 B，尾周期奇偶造成极小均值差异。所有 realloc 为 0。零基准的 ratio 保持 null。

## 4. 产品语义和测量边界

候选源码 diff 只改变 `src/byte_memory/read.rs` 的读取判断及源码 manifest：用每个 key 独立的 `requested` 标记记录 table lookup 是否真正调用了时间闭包，复用首次查找已经得到的“物理存在且有 deadline”信息，避免 missing row 的再次 deadline 查找。检查了 `Table::read_at` 与 compact/heap/long 的 lookup/entry：实际查询到有 deadline 的行才会调用该闭包；永久行和物理 miss 不调用。多键共用时间时每 key 重置标记，避免前一个 live TTL 行污染后一个 missing key 的状态。

源码仍保留共享 guard 下的 lookup、过期慢路径取得写 guard 后的重查、lazy expiry 开关、回调 once 及原移除/发布路径；没有移除 TTL 功能或更改 WAL 格式。这个源码推理不是新的并发测试结果。对应本地源码树与冻结 baseline/candidate tree 精确一致，测试文件对两臂共用；本次未执行这些测试。

有以下明确的覆盖限制：

- Native TTL target 固定 1 shard；普通 queue/get/set/mixed 控制为默认 256 shards。单键通过 `Native::get` 返回 owned 32 B，many 是 `ByteStore::read_many_all([live, missing])` 的借读快照。**尚无专门单键纯借读控制**，不能把 owned GET 控制当成该 API 的零回退证明。
- Native fixture 测同 shard 保有未来 TTL 时的 miss/live read，deadline 在一小时之后；它不测实际到期清理吞吐。Native TTL mixed 是交替一次 GET，ordinary mixed50 是每周期 SET+GET；many 每周期一个 API、两 key。不同 fixture 的绝对 commands/s 不应直接比大小。
- TCP 保持原 CLI 默认 shard 配置，长键的 stale miss 用目标自身 `SET PXAT → DEL` 建立公开可构造的状态；这是源码支持的 hint 条件，**private hint bits 未被直接测量**，所有 raw 保留 `hint_coverage_verified=false`、`native_target_shards=null`。不声称直接控制或证明每次内部 hint 命中。
- TCP P16 指 16 个 cycle。mixed 每 cycle 两条 GET，所以完整 batch 为 32 条命令；其余 case 每 batch 16 条命令。TCP P99 是完整闭环 batch 的 histogram 上界，不能除以命令数当单命令 P99。Native P99 是 batch1 API 周期的 histogram 上界；其原始细分 histogram 未上传，本次只独立复算了 summary 的配对 P99，不声称重建 Native 原始分位数。
- 三模式 correctness 通过 RESP2/3 与完整状态核对；Write/Sync performance 全部 240 cells 另有 setup ACK 后 SIGKILL/reopen。计时区间 `timed_writes=0`，只能解释为持久化配置下的读取及准备状态崩溃恢复检查，不能称 durable 写入吞吐或断电恢复实测。
- 当前仅一个 host/run、低并发固定小 fixture。AA 通过不提供置信区间；TCP 单对异常和一致 RSS 负面降低了整体采纳把握。

## 5. 给 A 的具体建议

候选代码有清楚的冗余查找消除机制，原生 miss 与借读快照收益值得保留。A 可在隔离合成候选中验证兼容性；在将其称为无回退的最终组合前，应直接测最终组合与其基准，补单键纯借读永久命中/live TTL/miss 控制，并针对普通 SET/mixed50、Write TTL hit 与 Native RSS 差额做窄范围归因和复验。不得用不同阶段的中位比相乘推导组合收益。

与 `analysis/findings.md` 的判断一致：**TTL 暂保留候选，不整体采纳。** 后续证据可以增加把握，但不能覆盖本轮小负面、异常对或内存观察。

### 证据位置

工作区输入是 `evidence/remote-expiry-48772363928/`，已完成分析是 `evidence/analysis-expiry-v2/`；本独立复核是 `evidence/ttl-independent-review.md`。归档后的对应目录分别为 `raw/`、`analysis/`，完整冻结适配审查为 `analyzer-v2-review/`，v2 分析器及通用解释文件位于归档根。路径约定只用于索引，归档保留文件原始字节。
