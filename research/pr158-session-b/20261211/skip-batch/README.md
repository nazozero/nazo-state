# 会话 B — 直接 9282 → 48e8305 组合研究证据

**结论：暂缓整体集成 48e8305。** 本轮直接比较已完成：大 wrapped 值跳过有明显收益，TCP 普通 range-k128 在 Memory、Write、Sync 均改善；Native SET、mixed50 与后端点保留了方向一致的负面，Native 普通 range-k128 的吞吐与 CPU AA 中位检查也未通过。完整 42 个 AB case、全部 AA、所有配对和反例均在下附原样报告及归档中。

打包前实际时钟观测：2026-12-11 13:12:22 UTC / 2026-12-11 21:12:22 Asia/Shanghai（clock 工具）。这是证据归档时间，不是性能运行时间。

## 身份与本轮范围

| 项目 | 身份或范围 |
|---|---|
| Run / job / artifact | [48782858201](https://github.com/nazozero/nazo-state/actions/runs/48782858201) / 149975553997 / 16523618828 |
| 冻结研究 commit / tree | `542bec419ba203ead1d05ee1b0a5f81ee7bce981` / `3bc8b7046e1f7584bed21e106b36e84138bd0c56` |
| 直接 baseline commit / tree | `9282c53e288455277cdcaee80ec9246690f9c3bf` / `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| 直接 candidate commit / tree | `48e830519de85b59f5e3f1c3fbb5b8ba4ba84441` / `73387b64dc93229beae9a8b949a0db06d509388b` |
| candidate sole parent | `3da253a6f352051182f43bd6b0ebd0c2ad52830b` |
| 本轮性能 | 42 case，AA4/AB6，共 840 cells（400 Native、440 TCP），800 ms/cell |
| 本轮分配诊断 | 6 case，各 1 对，共 12 cells，200 ms/cell |
| 本轮汇总及正确性 | 852 cells；17/17 summary 一致、0 integrity errors；3 correctness、2 durable correctness reopens |

实际比较是 **9282 → skip + inline + skip_many 最终组合**，不能单独归因 skip_many，不能用旧阶段的中位比相乘重建组合效果。本研究不覆盖独立 position 候选，不把旧轮普通 range/RSS 反例改写为已解决。

前五轮各自完成合计 5,322 cells = 5,260 performance + 62 allocation、84 summaries、27 correctness；这是工作量账目，未将不同研究、机器或基线的数据混为同一统计池。本包只归档本轮 852 cells，取消的 expiry-early 计划未计入，尚无实测的研究也未计入。

## 原样保留与验证

归档含 1,620 个原始 text-artifact 文件（44,535,895 B）、全部 8 个最终分析文件，以及冻结 v3、v2 复现基底、v3 白名单差分与独立审查、完整独立复核链、实际 plan、source patch 与发布收据。共 **1,656 个 payload 成员 + 1 个 SHA256-MANIFEST.json**。所有 payload 都有逐成员字节数与 SHA256；manifest 自身的 SHA256 及 archive SHA256/Git blob SHA 由 evidence-index.json 记录。

已从压缩完成后的 XZ 流逐成员重新验 hash，读取至 CRC64/footer，全部 1,657 成员匹配且没有重复或额外成员；打包前后原 raw 均逐字匹配 v3 首次 input-inventory，所有其他输入也未变化。压缩是单进程 XZ preset 4、CRC64、nice 19，直接流式生成和校验，没有复制另一棵 raw 树。

原 ZIP 为 7,864,909 B，SHA256 `f53576b88a28811922e12172c5d24e71b22e64fc77578b579840d05b8de4e379`。ZIP 正文、ELF、依赖及未随 artifact 导出的完整产品源码不在本包；本次重新核对现有 ZIP 摘要，但没有把缺席二进制正文的记录 hash 称为重新验算。原 receipt 中 128 个现有正文匹配、284 个 artifact 内目标正文不可用、2 个 artifact 外目标正文不可用，限制原样保留。独立源码 CI 包单独发布，未重复嵌入。

冻结 v3 首次复算已通过。本包另保留独立 checker v1 的 440 项状态字符串误报：它误将 Native 的 `ok` 要求施加给 TCP 的 `passed`。两版 checker、两版 recalc、仅修改此契约分流的 patch 与原因 JSON 全在包内。修正后 15,513 checks 为 0 mismatch；正式 v3、raw、计量和阈值未改变，也没有重测或删除不利 cell。报告作者进一步与独立复核逐值对齐 398 个 metric 记录、1,918 个 pair 记录和全部 120 个 Native RSS 配对。

## 结果解释边界

SET 与 mixed50 的吞吐中位比分别为 0.93490173 / 0.93557930，六对全部下降；CPU 为 1.06964400 / 1.06886091，六对全部上升，且各自 AA 合格。这些控制负面不能因非直接改动代码而删去。Native back-k8/k128 也下降；TCP Memory back 负向，Write/Sync back 接近中性，不能泛化到所有模式。

AA 126 个指标检查中 123 合格、3 失格；另有 39 个单 pair-metric 越界观察，定义不同，全部保留。没有扣除 AA、删点、自动采纳或将 AA 当成置信区间。全部 performance/alloc cell 达到 800/200 ms，没有 cap 命中或少于 100 样本；样本充足不等于尾延迟稳定。

Native AB RSS 共 120 对、240 cells；candidate before 119/120、after 118/120 更低，配对差中位为 −370/−372 KiB。两 arm 中位相减另为 −288/−292 KiB；这两种统计不能混称。两个 after 例外及全部 TCP RSS/PSS 仍保留，不据此声称 RSS 普遍下降或内存原因已定位。

构建固定为 Rust/Cargo 1.100.0、O3、LTO off、debug 0、CGU128、jobs2，完整 feature/profile 身份在 raw declaration/build receipts 中。Native P99 为 batch1 完整 API 周期的直方图上界，包含原检查与释放成本；TCP P99 为 P16 闭环整批交换和字节核验，不能称为单命令或开放负载 P99。440 个 TCP 真实 histogram 已独立核分位；Native 未导出全 bins，不能声称从 Native bins 重新生成 P99。TCP 验证公共内容及 DUMP/TTL/no-evict，未直接核物理 ring 编码。

三份 correctness（Memory 573、Write 658、Sync 658 个观察）通过；Write/Sync 是 ACK 后 SIGKILL/reopen。另有 120 个 durable 性能 cell 的 reopen=true，计时部分是读操作，恢复涉及 setup；不证明持续写吞吐或掉电耐久性。LTRIM 仅正确性覆盖。所有分配诊断仅一对 200 ms，零 realloc 分母 ratio 仍为 null。本包不宣称 #158 全部相对 main 回退已消除、竞品领先或默认 release profile 有同样收益。

## 文件映射和离线复算

| 归档位置 | 内容 |
|---|---|
| raw/ | remote-skip-batch-48782858201 原始 1,620 文件 |
| analysis/ | analysis-skip-batch-v3 全 8 文件；机器明细的实际文件名为 detail.json |
| analyze_session_b_artifact_v3.py / v2.py | v3 冻结分析器及未改 v2 复现基底 |
| analyzer-v3-review-v1/、analyzer-v3-independent-review-v1.md | 白名单增量和独立审查 |
| skip-batch-independent-*、check_skip_batch_independently_v1.py / v2.py | 两版独立检查器、完整输出、首误断、修正、integrity、ELF label 复核 |
| skip-batch-study-plan-v1/、skip-batch-source-v1/ | 真实 plan、静态独立审查、生产/完整 patch 和源码发布身份 |
| skip-batch-run-metadata/、skip-batch-acquisition.json、skip-batch-study-publish-packet.json | run/job/clock、下载 CRC/摘要、研究发布原始收据 |
| performance-interpretation.md | 原始计量口径说明 |

解压后可离线重算冻结 summarizer，不执行产品、构建、服务或基准：

```sh
python3 analyze_session_b_artifact_v3.py raw --output new-analysis-directory
```

原报告中 `remote-skip-batch-48782858201/` 对应本包 `raw/`，`analysis-skip-batch-v3/` 对应 `analysis/`；其余收录文件保留原 basename/子目录。历史绝对路径是原运行与审查记录，未重写。两份独立 checker 保留原脚本及当时路径，是复核出处，不冒称可在任意解压路径直接执行。

以下完整 findings 与独立审查按冻结正文原样附录；归档内也各有独立原文件。没有以本 README 取代原始数据或负面结果。

---

# 会话 B：直接 9282 → 48e8305 batch 研究结果

实际记录：2026-12-11 13:06:10 UTC / 21:06:10 Asia/Shanghai（clock 工具观测）。

**采用建议：暂缓整体集成 48e8305。** 大 wrapped 值跳过与 TCP 普通 range 存在明确收益，但 Native SET、mixed50 和后端点出现需要保留的回退；对应控制项的 AA 中位检查合格。Native 普通 range-k128 的吞吐/CPU AA 仍失格，不能据本轮 AB 的正向数字宣称该回退已可靠消除。

这是直接 baseline `9282c53e288455277cdcaee80ec9246690f9c3bf` → candidate `48e830519de85b59f5e3f1c3fbb5b8ba4ba84441` 的最终组合测量，包含 skip、inline 和 skip_many 链。它不单独归因 skip_many，不相乘前轮阶段比，也不覆盖旧反例或独立 position 研究。

## 1. 完整性、实验身份与计量边界

| 项目 | 核实结果 |
|---|---|
| Run / artifact | 48782858201 / 16523618828 |
| 研究 commit / tree | `542bec419ba203ead1d05ee1b0a5f81ee7bce981` / `3bc8b7046e1f7584bed21e106b36e84138bd0c56` |
| Baseline tree | `314b4dba5aea00605f5f5cb8b1f57aa0572b0999` |
| Candidate tree | `73387b64dc93229beae9a8b949a0db06d509388b` |
| 原 ZIP | 7,864,909 B；SHA256 `f53576b88a28811922e12172c5d24e71b22e64fc77578b579840d05b8de4e379` |
| 原 raw | 1,620 个文件，44,535,895 B；独立核对仍等于 v3 首次 inventory |
| 首次冻结 v3 复算 | 852/852 cells、17/17 complete panels、17/17 summary 全值一致、0 integrity errors |
| 独立复核 | 15,513 checks、0 mismatch；与本报告再核 398 项 metric summary、1,918 项 pair 原值全部一致 |
| 运行范围 | 400 Native 性能 + 440 TCP 性能 + 12 Native allocation；42 性能 case |

所有性能 cell 目标为 800 ms，allocation 为 200 ms；全部实际达标，没有 cap、少于 100 样本或 P99 resolution-limited。Native 性能样本范围 42,241–5,381,002/格，TCP 为 2,090–19,299 个 P16 批/格。样本数达标并不自动证明系统饱和、尾延迟稳定或可外推。

采用原 AA4/AB6、seed158；每 case 的 AA 顺序为 2AB/2BA、AB 为 3AB/3BA。所有表中比值为 candidate/parent 的逐对比值中位；吞吐 T 越高越好，CPU/P99 越低越好。Native P99 是 batch1 API 周期的直方图上界，TCP 是完整 P16 闭环交换及响应字节核验的上界，不是单命令或开放负载 P99。构建为 Rust1.100、O3/LTO off/CGU128；这是单次固定配置研究。

## 2. 目标收益与阻止整体采用的反例

wrapped Native 32 KiB 四格 T=3.7169–4.0446，512 KiB 四格 T=70.6595–78.2503；TCP Memory 对应 T=1.3253–1.3387 和 7.6961–7.7995。所有这些格的 T/CPU 均 6/6 同向改善。分配诊断中两格各少 1 次分配及 524,288 请求字节，与避免复制被跳过的大值相符；收益属于本次最终组合。

普通 TCP range-k128 在 Memory/Write/Sync 的 T 分别为 1.05442450 / 1.03902065 / 1.05149869；CPU 为 0.94983170 / 0.95138140 / 0.93611396；P99 为 0.95906860 / 0.96419001 / 0.93588277，三指标各自均 6/6 改善，AA 中位全部合格。

| 关键反例 | T | CPU | P99 | 配对及 AA |
|---|---:|---:|---:|---|
| lindex-back-k8-large32768 | 0.97238726 | 1.02838717 | 1.12541391 | T降/CPU升/P99升=6/6/5（各6对）；AA合格 |
| lindex-back-k128-large32768 | 0.98232546 | 1.01857092 | 1.13245033 | T降/CPU升/P99升=6/6/6（各6对）；AA合格 |
| set-k64-large32768 | 0.93490173 | 1.06964400 | 1.15493241 | T降/CPU升/P99升=6/6/5（各6对）；AA合格 |
| mixed50-k64-large32768 | 0.93557930 | 1.06886091 | 1.15397139 | T降/CPU升/P99升=6/6/6（各6对）；AA合格 |

SET 和 mixed50 的吞吐分别约下降 6.51% / 6.44%，CPU 约上升 6.96% / 6.89%，且全部六对同向；不能因字符串代码未直接改动而删除这些控制项。原因尚未定位，本证据不将其猜定为代码布局、噪声或算法本身。

TCP Memory back-k8 / k128 也有负向中位：T=0.98878626 / 0.98036744，CPU=1.01100807 / 1.01680101；吞吐分别 4/6、5/6 下降。Write/Sync 后端点接近中性，不能泛化为三种模式均回退。所有正面、近中性和负面条目都保留在第 6 节。

## 3. AA 资格与原样保留的波动

**126 个 AA 指标检查中 123 合格、3 失败**，没有对 AB 做扣除或校正。

| AA case | 指标 | 四对中位比 | 原界限 |
|---|---|---:|---|
| range-k128-large32768 | commands_per_second | 0.94407651 | [0.95, 1.05] |
| range-k128-large32768 | cpu_ns_per_command | 1.05929615 | [0.95, 1.05] |
| lindex-middle-k128-large32768 | batch_p99_upper_ns | 0.81869334 | [0.85, 1.15] |

Native range-k128 的 AB T=1.07311452 / CPU=0.93189355 虽均 6/6 正向，但其 T/CPU AA 已越界；middle-k128 的 P99=0.93700787 也受自身 P99 AA 限制。按原协议仅相应指标失格，不丢弃任何 cell，也不把全部 Native 结果一概删除。

另有 39 项单 pair-metric 落在同一区间之外，完整原值保存在 detail.json 的 aa.individual_ratios_outside_case_median_bounds；它们不是额外 39 个 AA 失败，因为冻结门槛按四对中位判定。包括 middle-k128 AA P99 单对 0.60080298–1.56890633、back-k8 为 0.62916667–1.52980132，以及 TCP right-k8/32KiB 某对 P99=1.77482378；没有剔除这些波动。

## 4. 进程内存：绝对 RSS、计时前后与增量

本节仅使用 120 个 Native AB 配对（240 cell），不混 AA 或 allocation。20 个 case 的计时后 RSS 比值中位全部低于 1，范围 0.88828035–0.96494225。before 119/120、after 118/120 对的 candidate 更低，配对差中位为 -370 / -372 KiB。差额大多在正式计时前已存在。两 arm 整体中位的差另为 before -288、after -292 KiB；它们不是配对差中位。

下表 P/C 分别为 parent/candidate 的每 cell 观测中位；增长先按每 cell 的 after−before 计算，再取中位。最后一列是每对 candidate−parent 的中位，不能用两 arm 中位相减替代。

| Native case | before P/C KiB | after P/C KiB | 每cell增长 P/C KiB | after配对差中位 KiB |
|---|---:|---:|---:|---:|
| range-k8-large32768 | 5012/4768 | 5040/4800 | 4/4 | -270 |
| range-k128-large32768 | 4998/4850 | 4998/4878 | 0/0 | -178 |
| lindex-front-k8-large32768 | 5074/4694 | 5102/4698 | 4/4 | -376 |
| lindex-front-k128-large32768 | 5084/4866 | 5084/4866 | 0/0 | -218 |
| lindex-back-k8-large32768 | 5064/4754 | 5088/4758 | 4/4 | -310 |
| lindex-back-k128-large32768 | 5098/4750 | 5098/4750 | 0/0 | -374 |
| lindex-middle-k8-large32768 | 5078/4682 | 5090/4686 | 28/4 | -362 |
| lindex-middle-k128-large32768 | 5128/4856 | 5128/4856 | 0/0 | -276 |
| range-skip-left-k8-large32768 | 5504/4990 | 5528/4990 | 0/0 | -566 |
| range-skip-left-k8-large524288 | 8364/7828 | 8388/7828 | 0/0 | -532 |
| range-skip-left-k128-large32768 | 5568/5068 | 5568/5096 | 0/0 | -464 |
| range-skip-left-k128-large524288 | 8148/7858 | 8148/7868 | 0/0 | -390 |
| range-skip-right-k8-large32768 | 5416/5044 | 5432/5044 | 0/0 | -326 |
| range-skip-right-k8-large524288 | 8454/7904 | 8454/7932 | 0/0 | -508 |
| range-skip-right-k128-large32768 | 5570/4982 | 5570/4982 | 0/0 | -620 |
| range-skip-right-k128-large524288 | 8462/7852 | 8466/7860 | 0/0 | -616 |
| queue8-k8-large32768 | 5318/4834 | 5340/4838 | 4/4 | -518 |
| get-k64-large32768 | 4806/4570 | 4810/4576 | 2/0 | -244 |
| set-k64-large32768 | 4794/4484 | 4798/4496 | 0/0 | -290 |
| mixed50-k64-large32768 | 4856/4558 | 4858/4560 | 0/0 | -306 |

两项 after 例外原样保留：range-k8 block4 的 before P/C=4808/4760 KiB、after=4812/4820，配对差从 -48 变为 +8 KiB；GET block5 before/after P/C 均为 4652/4672，配对差 +20 KiB。

TCP 的 22 格 after RSS 中位比有 12 格上升、10 格下降，范围 0.98309892–1.02011179；完整 RSS/PSS before、after、增量都在 detail.json。RSS 是整个进程的驻留内存，不能解释为每行数据内存，也不能凭不同基线/runner的结果宣布前轮 inline RSS 负面已经修复。缺少 ELF 段及 smaps 归因证据时，不将本轮较低 RSS 单独归因于 skip_many。

## 5. 独立分配、正确性及持久化

| Allocation case | alloc calls/周期 P→C | requested bytes/周期 P→C |
|---|---:|---:|
| range-k128-large32768 | 2→2 | 128→128 |
| lindex-middle-k128-large32768 | 3→3 | 152→152 |
| lindex-front-k8-large32768 | 2→2 | 128→128 |
| lindex-back-k8-large32768 | 3→3 | 152→152 |
| range-skip-left-k128-large524288 | 3→2 | 524416→128 |
| lindex-skip-right-k128-large524288 | 4→3 | 524440→152 |

realloc 双方都为 0，原 ratio 保持 null，不伪造为 1。每格仅一对 200 ms，此处是成本诊断，不能建立稳定性或吞吐/P99结论。普通 catalog 的 large32768 后缀不表示返回 32 KiB payload；其普通成员仍为原来的 32 B。

候选 correctness 三份都 passed，RESP2/RESP3及完整状态检查保留：Memory 573、Write 658、Sync 658，共 1,889 个协议观察；Write/Sync 各有一次 ACK 后 SIGKILL/reopen。另有 120 个 durable 性能 cell 的 reopen=true，但这些计时操作是读取，持久化检查覆盖 setup 恢复，不是写吞吐或掉电保证；LTRIM 只有正确性覆盖。

440 个 TCP 性能 cell 全部使用同一 Rust wire ELF 并逐响应核验字节，真实 histogram P50/P99 和 barrier CPU 经独立重算。TCP 的 native_raw_bytes_verified 与 physical_wrap_verified 仍全部为 false：它核验公共内容、DUMP、绝对 TTL 和 no-evict，并以同迹 Native fixture 为配对依据，不能称为直接读取物理 ring 编码。Native 未导出完整 histogram bins，因此独立复核只能核对原分位字段、bucket 次序和配对比，不能声称从 Native 全 bins 重新生成 P99。

## 6. 全部 42 个 AB case

T/CPU/P99/RSS 都是六对 candidate/parent 比值的中位；CPU、P99、RSS 越低越好。T方向为升/降/同的配对数量。RSS 不参加原 AA 三指标门槛。完整绝对原值、ratio范围、CPU/P99方向与每格 AA 检查见 detail.json、pairs.csv、case-metrics.csv。

### batch-native-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| range-k8-large32768 | 1.01026603 | 0.98982084 | 0.97619048 | 0.94684863 | 5/1/0 | 合格 |
| range-k128-large32768 | 1.07311452 | 0.93189355 | 0.90911815 | 0.96494225 | 6/0/0 | T/CPU 超界 |
| lindex-front-k8-large32768 | 0.99920493 | 1.00089383 | 1.00666667 | 0.92589434 | 3/3/0 | 合格 |
| lindex-front-k128-large32768 | 0.99525678 | 1.00479244 | 1.03524823 | 0.95738511 | 2/4/0 | 合格 |
| lindex-back-k8-large32768 | 0.97238726 | 1.02838717 | 1.12541391 | 0.93882874 | 0/6/0 | 合格 |
| lindex-back-k128-large32768 | 0.98232546 | 1.01857092 | 1.13245033 | 0.92699656 | 0/6/0 | 合格 |
| lindex-middle-k8-large32768 | 1.01223372 | 0.98794119 | 0.98007968 | 0.92851856 | 6/0/0 | 合格 |
| lindex-middle-k128-large32768 | 1.04017928 | 0.96137058 | 0.93700787 | 0.94541088 | 5/1/0 | P99 超界 |
| range-skip-left-k8-large32768 | 3.96468457 | 0.25222520 | 0.17829457 | 0.89799803 | 6/0/0 | 合格 |
| range-skip-left-k8-large524288 | 74.35412096 | 0.01344940 | 0.00612739 | 0.93661716 | 6/0/0 | 合格 |
| range-skip-left-k128-large32768 | 4.04457950 | 0.24724443 | 0.18235294 | 0.91627883 | 6/0/0 | 合格 |
| range-skip-left-k128-large524288 | 78.25031011 | 0.01277937 | 0.00584225 | 0.95205145 | 6/0/0 | 合格 |
| range-skip-right-k8-large32768 | 3.71692610 | 0.26882079 | 0.20104614 | 0.94013061 | 6/0/0 | 合格 |
| range-skip-right-k8-large524288 | 70.65946742 | 0.01415203 | 0.00682728 | 0.94004202 | 6/0/0 | 合格 |
| range-skip-right-k128-large32768 | 3.84096429 | 0.26034436 | 0.19513957 | 0.88828035 | 6/0/0 | 合格 |
| range-skip-right-k128-large524288 | 71.61966378 | 0.01396288 | 0.00681204 | 0.92733450 | 6/0/0 | 合格 |

### batch-native-control-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| queue8-k8-large32768 | 1.02898615 | 0.97185300 | 0.94812444 | 0.90339438 | 6/0/0 | 合格 |
| get-k64-large32768 | 1.01431177 | 0.98588980 | 1.00000000 | 0.94926708 | 5/1/0 | 合格 |
| set-k64-large32768 | 0.93490173 | 1.06964400 | 1.15493241 | 0.93984381 | 0/6/0 | 合格 |
| mixed50-k64-large32768 | 0.93557930 | 1.06886091 | 1.15397139 | 0.93708000 | 0/6/0 | 合格 |

### batch-tcp-memory-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| list_range-k8 | 1.00303761 | 0.99757339 | 0.99294056 | 1.01249275 | 3/3/0 | 合格 |
| list_range-k128 | 1.05442450 | 0.94983170 | 0.95906860 | 1.01268649 | 6/0/0 | 合格 |
| list_skip_left-k8-large32768 | 1.32529931 | 0.73913477 | 0.82441616 | 0.98309892 | 6/0/0 | 合格 |
| list_skip_left-k8-large524288 | 7.76061709 | 0.12161643 | 0.17518186 | 0.99459035 | 6/0/0 | 合格 |
| list_skip_left-k128-large32768 | 1.33873556 | 0.73363056 | 0.80188070 | 0.98755340 | 6/0/0 | 合格 |
| list_skip_left-k128-large524288 | 7.79953353 | 0.12063096 | 0.17592348 | 0.99772185 | 6/0/0 | 合格 |
| list_skip_right-k8-large32768 | 1.33456951 | 0.73841667 | 0.81416423 | 1.00402175 | 6/0/0 | 合格 |
| list_skip_right-k8-large524288 | 7.69612004 | 0.12279940 | 0.17606549 | 0.99479197 | 6/0/0 | 合格 |
| list_skip_right-k128-large32768 | 1.32975576 | 0.73715015 | 0.80954165 | 1.00854275 | 6/0/0 | 合格 |
| list_skip_right-k128-large524288 | 7.70294579 | 0.12281549 | 0.17229785 | 1.01038977 | 6/0/0 | 合格 |

### batch-tcp-memory-lindex-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| lindex_front-k8 | 0.99705447 | 1.00393313 | 0.98778565 | 0.99715689 | 2/4/0 | 合格 |
| lindex_front-k128 | 0.99997640 | 1.00068795 | 0.99270277 | 0.99872414 | 3/3/0 | 合格 |
| lindex_back-k8 | 0.98878626 | 1.01100807 | 1.00984651 | 1.00618808 | 2/4/0 | 合格 |
| lindex_back-k128 | 0.98036744 | 1.01680101 | 1.02293750 | 0.99807624 | 1/5/0 | 合格 |
| lindex_middle-k8 | 1.00227149 | 0.99450599 | 0.99567946 | 0.99378617 | 4/2/0 | 合格 |
| lindex_middle-k128 | 1.03822234 | 0.96225555 | 0.95508321 | 1.01634618 | 6/0/0 | 合格 |

### batch-tcp-write-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| list_range-k128 | 1.03902065 | 0.95138140 | 0.96419001 | 1.02011179 | 6/0/0 | 合格 |

### batch-tcp-write-lindex-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| lindex_front-k128 | 1.00146085 | 1.00171652 | 1.00372830 | 1.01327740 | 4/2/0 | 合格 |
| lindex_back-k128 | 1.00193846 | 0.99715702 | 0.99639258 | 1.00814714 | 4/2/0 | 合格 |

### batch-tcp-sync-list-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| list_range-k128 | 1.05149869 | 0.93611396 | 0.93588277 | 0.99735603 | 6/0/0 | 合格 |

### batch-tcp-sync-lindex-ab

| Case | T | CPU | P99 | RSS | T升/降/同 | AA |
|---|---:|---:|---:|---:|---|---|
| lindex_front-k128 | 1.00585556 | 0.99519056 | 0.99999381 | 1.00058868 | 4/2/0 | 合格 |
| lindex_back-k128 | 1.00295995 | 0.98720080 | 0.99674793 | 1.01651978 | 3/3/0 | 合格 |

## 7. 证据文件及未完成的证明

正式分析器 v3 SHA256 为 `81239dd68d417449b3ba6d87a4c5cd8b1dd15ade8a89062fbed43796315d4d24`。原六份分析文件和全部 raw 未改，本报告仅新增 findings.md 与 detail.json。128 个可用收据正文匹配，284 个 artifact 内正文及 2 个 artifact 外正文不可用；缺失的 ELF、依赖与产品源码正文未被假称重新验 hash。

正式 v3 首轮即完整 0 integrity errors。另一个独立检查器首版误将 Native 的 ok 要求施加给 TCP 的 passed，产生 440 个同类状态误报；首版脚本/输出和只改该状态分流的一处补丁、理由全部保留。更正后独立 15,513 checks 为 0 mismatch。该过程没有重跑任何测量，没有改 raw、v3 或阈值，也不是 440 个产品失败。

关键入口（相对 evidence/）：

- 原测量：remote-skip-batch-48782858201/result.json、declaration.json、runs/、correctness/。
- 正式复算：analysis-skip-batch-v3/analysis.json、pairs.csv、case-metrics.csv、receipt-integrity.json、input-inventory.json。
- 本报告精确衍生数据：analysis-skip-batch-v3/detail.json；含全部42case、6allocation、20Native RSS、22TCP RSS/PSS、全部AA checks及39单对波动。
- 独立复核：skip-batch-independent-review.md、skip-batch-independent-recalc-v2.json、skip-batch-independent-integrity-v1.json。
- 首误断和修正：skip-batch-independent-recalc-v1.json、check_skip_batch_independently_v1.py、check_skip_batch_independently_v2.py、skip-batch-independent-status-fix.patch/json。

本报告不建立 main 全回退清除证明、跨 runner 性能合并、默认 release profile 收益、持续写入吞吐或崩溃掉电外推；也不将已有 pop 成果一并否定。下一步若继续挽救该链，应以解释或消除 SET/mixed/back 回退以及普通 range AA 失格为约束，保留已存在的控制项。整体候选继续暂缓，目标收益和全部反例一并交 A 评估。


---

# 会话 B：direct batch 真实结果独立复核

实际记录时间：**2026-12-11 13:03:07 UTC / 2026-12-11 21:03:07 Asia/Shanghai**，来自实际 clock 工具返回。

审查者：read_study_review。结论：**保留已证明的目标收益，但暂缓向 A 推荐整体采用 48e8305 链。** Native SET/mixed 的吞吐与 CPU 负面均六对同向且对应 AA 合格，Native 后端点也有同向负面；不能用 wrapped 收益、普通 TCP range 改善或本次较低 RSS 抵销这些控制项。

## 1. 精确实验、数据与独立复核范围

这是已完成的**直接 9282→48e8305 最终组合对照**，不是 skip_many 单项实验。候选同时包含既有 skip、inline 和 skip_many 链；不通过相乘前轮阶段中位比推导，不跨机器合并旧结果。

| 项目 | 身份 |
|---|---|
| run / artifact | 48782858201 / 16523618828 |
| workflow commit / tree | 542bec419ba203ead1d05ee1b0a5f81ee7bce981 / 3bc8b7046e1f7584bed21e106b36e84138bd0c56 |
| baseline commit / tree | 9282c53e288455277cdcaee80ec9246690f9c3bf / 314b4dba5aea00605f5f5cb8b1f57aa0572b0999 |
| candidate commit / tree | 48e830519de85b59f5e3f1c3fbb5b8ba4ba84441 / 73387b64dc93229beae9a8b949a0db06d509388b |
| 原 ZIP | session-b-skip-batch-48782858201.zip；7864909 B |
| ZIP SHA256 | f53576b88a28811922e12172c5d24e71b22e64fc77578b579840d05b8de4e379 |
| 解压根目录 | remote-skip-batch-48782858201/ |
| 正式冻结 v3 结果 | analysis-skip-batch-v3/ |

下载/CRC记录见 skip-batch-acquisition.json。本次独立检查之后重新计算全部 **1620 个现存 raw 文件、44535895 B** 的 hash/大小，逐项等于正式 v3 原 input-inventory；八份 harness 正文与发布 commit 的 Git blob 逐字相同，v3 文件仍为冻结 SHA 81239dd68d417449b3ba6d87a4c5cd8b1dd15ade8a89062fbed43796315d4d24。见 skip-batch-independent-integrity-v1.json。缺失的 ELF、依赖及产品源码正文仍不能从 text artifact 重新验 hash。

使用独立算术检查器读取原 JSONL，不调用正式 v3、不执行冻结 summarizer、不重跑 driver/原始测量。**15513 项轻量检查通过，0 项不一致**：全部852 cells、17 summaries的每对原值/ratio、valid_ratios、方向计数、中位/最小/最大值与原summary逐值相同；400 Native性能、440 TCP性能、12独立分配。Native/TCP分别160/176 AA cells与240/264 AB cells。全部42性能case按原seed158的实际执行序列匹配，AA均2AB/2BA、AB均3AB/3BA。

另独立核对412份Native ELF记录、440份TCP server/common-wire记录与其build/header身份一致，168个实际AA配对均记录相同ELF；220个TCP配对的request/response hash与commands-per-batch相同，全程共用一个wire ELF记录。见 skip-batch-independent-elf-labels-v1.json。这是原记录及receipt身份核对，缺失的ELF正文仍不能重新验hash。

完整独立逐对数据：skip-batch-independent-recalc-v2.json；复现脚本：check_skip_batch_independently_v2.py。这些 v1/v2 名称属于本次独立检查器，不是正式分析器 v3 的版本。

### 保留独立检查器首个失败

独立检查器首版错误地将 Native 的成功标记 ok 也要求用于 TCP，而冻结 run_tcp.py 的外层与原始 TCP 观测都规定 passed。首版完成所有算术检查，但产生440项同类“cell success”误报；不是440个实验失败。保留 check_skip_batch_independently_v1.py 和 skip-batch-independent-recalc-v1.json，按已冻结原契约仅将状态判断分为 Native ok / TCP passed，其他代码逐字不变。修订 diff/理由分别为 skip-batch-independent-status-fix.patch/json。没有修改原raw、正式v3、摘要、指标阈值或任何测量结果。

## 2. 计时、CPU、真实直方图和正确性

所有840性能cell均满足原800ms目标，12分配cell满足200ms；没有cap命中、未达时长或不足100样本。Native性能每cell样本42241至5381002；TCP每cell2090至19299个P16批。样本足够不自动等于系统已饱和或尾延迟可泛化。

- Native：CPU原始纳秒均为正，按原commands/cycles完整核对归一化，计量仍包含driver/API周期及周期内返回值校验等原成本。没有另外进行外部CPU采样实验。
- TCP：440个cell的server_cpu_ns均精确等于真实wire barrier server_after.cpu_ns减server_before.cpu_ns；其每command归一化、16条读命令/批、响应字节计数均核对。
- TCP：440份原始 histogram_ns 的bin有序性、正计数、样本总和及P50/P99最近秩上界重新计算，精确等于原raw与wire finished记录，未用估算或平均值代替。
- Native原probe没有导出完整histogram bins。本次能核对样本、分位次序、最大bucket上界及原P99配对比，**不能声称独立从Native全hist重新生成P99**。
- Native P99是batch1的完整API周期直方图上界；TCP P99是完整P16闭环批交换及response byte检查的上界，不能当单命令或open-loop P99。

候选3份correctness原JSONL与result内观察及hash/大小逐字相符：Memory573个协议观察、Write658、Sync658，均passed、RESP2/3与final_state_verified=true；Write/Sync两份实际ACK后SIGKILL/reopen=true。120个durable性能cell也逐项验证reopen=true；它们是只读操作加setup恢复，不是计时写吞吐或掉电实验。LTRIM仅正确性覆盖。

## 3. 目标收益与决定保留的负面

wrapped Native 32KiB四格吞吐3.7169至4.0446倍、512KiB四格70.6595至78.2503倍，全部6/6上升；TCP Memory对应32KiB约1.3253至1.3387倍、512KiB约7.6961至7.7995倍，亦全部6/6上升。全部逐格CPU/P99值在后面的全表中保留。分配诊断也再次显示省去被跳过wrapped值的临时复制。

普通 TCP range128 三模式的吞吐/CPU/P99均6对同向改善且AA中位检查合格：Memory T1.05442450、Write1.03902065、Sync1.05149869。普通Native range128的AB T1.07311452虽然6/6上升，**它的AA T/CPU超界**，因此本轮不能把该格称为已可靠消除原普通range回退。Native middle128 P99也受自身AA失败限制。

最重要的控制负面：

| Native case | T比 | CPU比 | P99比 | 方向与AA |
|---|---:|---:|---:|---|
| SET | 0.93490173 | 1.06964400 | 1.15493241 | T下降/CPU上升均6/6，P99上升5/6；三项AA合格 |
| mixed50 | 0.93557930 | 1.06886091 | 1.15397139 | T下降/CPU上升/P99上升均6/6；三项AA合格 |
| back index k8 | 0.97238726 | 1.02838717 | 1.12541391 | T下降/CPU上升均6/6；P99上升5/6；AA中位合格 |
| back index k128 | 0.98232546 | 1.01857092 | 1.13245033 | 三项负向均6/6；AA中位合格 |

SET吞吐六对范围0.92066972至0.94777212，mixed50为0.92065226至0.96567243；不是单个离群点造成中位负面。它们对应AA吞吐中位约0.99315/0.99323，不能因目标列表改动未直接修改字符串源码而删除这些结果。

Native front k8/k128仍有-0.08%/-0.47%的吞吐中位负面；TCP Memory front/back也有小负面，其中back k128 T0.98036744、CPU1.01680101、P991.02293750，吞吐5/6下降。Write/Sync端点接近中性，仍保留如Write front的CPU/P99轻微反向值。所有case见全表，无按目标收益删控制项。

## 4. AA边界与异常对

126个预声明AA指标检查中123个合格，3个失败集中于2个Native case。AA不扣除、不校正AB，不自动采纳或删cell。

| AA case | 指标 | 四对ratio中位 | 单对最小—最大 | 结论 |
| range-k128-large32768 | commands_per_second | 0.94407651 | 0.93181144—0.97565053 | 超界 |
| range-k128-large32768 | cpu_ns_per_command | 1.05929615 | 1.02496857—1.07318576 | 超界 |
| lindex-middle-k128-large32768 | batch_p99_upper_ns | 0.81869334 | 0.60080298—1.56890633 | 超界 |

此外按相同区间描述逐对波动，共39项pair-metric越界，完整原值在独立JSON的aa_pair_outliers和本文附表中。它们不是39个新增AA失败判定；冻结协议仍按4对中位和sample门判断。Native back k8的AA P99单对范围0.6292至1.5298，middle128为0.6008至1.5689，TCP右跳过k8/32KiB某一AA P99为1.7748。保留这些尾部不稳定性，即使其中一些case的AA中位仍合格。

## 5. Native RSS：本次多数更低，不能跨轮归因

这里仅统计**120个Native AB配对、240个性能cell**，不混AA或allocation。before有119/120配对candidate更低，after有118/120更低。配对差（candidate-parent）中位分别为 **-370/-372KiB**。parent/candidate各自arm的中位分别before5156/4868、after5160/4868KiB，两个arm中位相减则是 **-288/-292KiB**；它们不是配对差中位。

20个Native case的before/after配对差中位都小于0。仍有两项例外：range-k8 block4 before -48KiB、after +8KiB；GET block5 before/after均+20KiB。RSS是整个进程的驻留量，不能解释成每行数据内存，也不能据不同基线/runner的数字宣称前轮inline RSS负面被修复；不单独归因skip_many。

| Native AB case | before配对差中位KiB | after配对差中位KiB | before/after更高对数（各6） |
| range-k8-large32768 | -270 | -270 | 0/1 |
| range-k128-large32768 | -188 | -178 | 0/0 |
| lindex-front-k8-large32768 | -368 | -376 | 0/0 |
| lindex-front-k128-large32768 | -202 | -218 | 0/0 |
| lindex-back-k8-large32768 | -310 | -310 | 0/0 |
| lindex-back-k128-large32768 | -374 | -374 | 0/0 |
| lindex-middle-k8-large32768 | -328 | -362 | 0/0 |
| lindex-middle-k128-large32768 | -276 | -276 | 0/0 |
| range-skip-left-k8-large32768 | -566 | -566 | 0/0 |
| range-skip-left-k8-large524288 | -508 | -532 | 0/0 |
| range-skip-left-k128-large32768 | -492 | -464 | 0/0 |
| range-skip-left-k128-large524288 | -390 | -390 | 0/0 |
| range-skip-right-k8-large32768 | -354 | -326 | 0/0 |
| range-skip-right-k8-large524288 | -508 | -508 | 0/0 |
| range-skip-right-k128-large32768 | -620 | -620 | 0/0 |
| range-skip-right-k128-large524288 | -616 | -616 | 0/0 |
| queue8-k8-large32768 | -518 | -518 | 0/0 |
| get-k64-large32768 | -242 | -244 | 1/1 |
| set-k64-large32768 | -316 | -290 | 0/0 |
| mixed50-k64-large32768 | -298 | -306 | 0/0 |

## 6. 独立分配诊断

每格只有一对，各200ms，是成本诊断，不提供重复稳定性或吞吐/P99证据。realloc双方都为0，ratio保持null，不伪造为1。

| case | alloc calls/周期 parent→candidate | requested B/周期 parent→candidate |
| range-k128-large32768 | 2→2 | 128→128 |
| lindex-middle-k128-large32768 | 3→3 | 152→152 |
| lindex-front-k8-large32768 | 2→2 | 128→128 |
| lindex-back-k8-large32768 | 3→3 | 152→152 |
| range-skip-left-k128-large524288 | 3→2 | 524416→128 |
| lindex-skip-right-k128-large524288 | 4→3 | 524440→152 |

两个wrapped诊断各减少1次分配和524288请求字节；普通range/index四格保持原计数。allocation中普通case的large32768后缀是原catalog参数，其fixture仍为普通32B成员，不能误读为返回32KiB值。

## 7. 全部42个AB case

T、CPU、P99均是candidate/parent的**逐对ratio六对中位**。T高为改善，CPU/P99低为改善；最后列记录三项AA资格，失败时逐指标注明。升/降/同仅统计吞吐六对方向。完整每对原值、ratio、最小/最大、CPU/P99方向均在独立recalc-v2.json中。

### batch-native-list-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| range-k8-large32768 | 1.01026603 | 0.98982084 | 0.97619048 | 5/1/0 | 合格 |
| range-k128-large32768 | 1.07311452 | 0.93189355 | 0.90911815 | 6/0/0 | T,CPU超界 |
| lindex-front-k8-large32768 | 0.99920493 | 1.00089383 | 1.00666667 | 3/3/0 | 合格 |
| lindex-front-k128-large32768 | 0.99525678 | 1.00479244 | 1.03524823 | 2/4/0 | 合格 |
| lindex-back-k8-large32768 | 0.97238726 | 1.02838717 | 1.12541391 | 0/6/0 | 合格 |
| lindex-back-k128-large32768 | 0.98232546 | 1.01857092 | 1.13245033 | 0/6/0 | 合格 |
| lindex-middle-k8-large32768 | 1.01223372 | 0.98794119 | 0.98007968 | 6/0/0 | 合格 |
| lindex-middle-k128-large32768 | 1.04017928 | 0.96137058 | 0.93700787 | 5/1/0 | P99超界 |
| range-skip-left-k8-large32768 | 3.96468457 | 0.25222520 | 0.17829457 | 6/0/0 | 合格 |
| range-skip-left-k8-large524288 | 74.35412096 | 0.01344940 | 0.00612739 | 6/0/0 | 合格 |
| range-skip-left-k128-large32768 | 4.04457950 | 0.24724443 | 0.18235294 | 6/0/0 | 合格 |
| range-skip-left-k128-large524288 | 78.25031011 | 0.01277937 | 0.00584225 | 6/0/0 | 合格 |
| range-skip-right-k8-large32768 | 3.71692610 | 0.26882079 | 0.20104614 | 6/0/0 | 合格 |
| range-skip-right-k8-large524288 | 70.65946742 | 0.01415203 | 0.00682728 | 6/0/0 | 合格 |
| range-skip-right-k128-large32768 | 3.84096429 | 0.26034436 | 0.19513957 | 6/0/0 | 合格 |
| range-skip-right-k128-large524288 | 71.61966378 | 0.01396288 | 0.00681204 | 6/0/0 | 合格 |

### batch-native-control-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| queue8-k8-large32768 | 1.02898615 | 0.97185300 | 0.94812444 | 6/0/0 | 合格 |
| get-k64-large32768 | 1.01431177 | 0.98588980 | 1.00000000 | 5/1/0 | 合格 |
| set-k64-large32768 | 0.93490173 | 1.06964400 | 1.15493241 | 0/6/0 | 合格 |
| mixed50-k64-large32768 | 0.93557930 | 1.06886091 | 1.15397139 | 0/6/0 | 合格 |

### batch-tcp-memory-list-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| list_range-k8 | 1.00303761 | 0.99757339 | 0.99294056 | 3/3/0 | 合格 |
| list_range-k128 | 1.05442450 | 0.94983170 | 0.95906860 | 6/0/0 | 合格 |
| list_skip_left-k8-large32768 | 1.32529931 | 0.73913477 | 0.82441616 | 6/0/0 | 合格 |
| list_skip_left-k8-large524288 | 7.76061709 | 0.12161643 | 0.17518186 | 6/0/0 | 合格 |
| list_skip_left-k128-large32768 | 1.33873556 | 0.73363056 | 0.80188070 | 6/0/0 | 合格 |
| list_skip_left-k128-large524288 | 7.79953353 | 0.12063096 | 0.17592348 | 6/0/0 | 合格 |
| list_skip_right-k8-large32768 | 1.33456951 | 0.73841667 | 0.81416423 | 6/0/0 | 合格 |
| list_skip_right-k8-large524288 | 7.69612004 | 0.12279940 | 0.17606549 | 6/0/0 | 合格 |
| list_skip_right-k128-large32768 | 1.32975576 | 0.73715015 | 0.80954165 | 6/0/0 | 合格 |
| list_skip_right-k128-large524288 | 7.70294579 | 0.12281549 | 0.17229785 | 6/0/0 | 合格 |

### batch-tcp-memory-lindex-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| lindex_front-k8 | 0.99705447 | 1.00393313 | 0.98778565 | 2/4/0 | 合格 |
| lindex_front-k128 | 0.99997640 | 1.00068795 | 0.99270277 | 3/3/0 | 合格 |
| lindex_back-k8 | 0.98878626 | 1.01100807 | 1.00984651 | 2/4/0 | 合格 |
| lindex_back-k128 | 0.98036744 | 1.01680101 | 1.02293750 | 1/5/0 | 合格 |
| lindex_middle-k8 | 1.00227149 | 0.99450599 | 0.99567946 | 4/2/0 | 合格 |
| lindex_middle-k128 | 1.03822234 | 0.96225555 | 0.95508321 | 6/0/0 | 合格 |

### batch-tcp-write-list-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| list_range-k128 | 1.03902065 | 0.95138140 | 0.96419001 | 6/0/0 | 合格 |

### batch-tcp-write-lindex-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| lindex_front-k128 | 1.00146085 | 1.00171652 | 1.00372830 | 4/2/0 | 合格 |
| lindex_back-k128 | 1.00193846 | 0.99715702 | 0.99639258 | 4/2/0 | 合格 |

### batch-tcp-sync-list-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| list_range-k128 | 1.05149869 | 0.93611396 | 0.93588277 | 6/0/0 | 合格 |

### batch-tcp-sync-lindex-ab

| case | T | CPU | P99 | T升/降/同 | AA |
|---|---:|---:|---:|---|---|
| lindex_front-k128 | 1.00585556 | 0.99519056 | 0.99999381 | 4/2/0 | 合格 |
| lindex_back-k128 | 1.00295995 | 0.98720080 | 0.99674793 | 3/3/0 | 合格 |

## 8. 保留全部39项AA逐对越界

仅描述原有波动，不改变AA汇总规则或AB数据。

| panel | case | block | metric | parent | candidate | ratio |
|---|---|---:|---|---:|---:|---:|
| batch-native-list-aa | range-k128-large32768 | 1 | commands_per_second | 477248.13 | 444705.26 | 0.93181144 |
| batch-native-list-aa | range-k128-large32768 | 2 | commands_per_second | 475528.39 | 445035.65 | 0.93587609 |
| batch-native-list-aa | range-k128-large32768 | 1 | cpu_ns_per_command | 2095.1829 | 2248.5204 | 1.07318576 |
| batch-native-list-aa | range-k128-large32768 | 2 | cpu_ns_per_command | 2102.8056 | 2246.851 | 1.06850151 |
| batch-native-list-aa | range-k128-large32768 | 3 | cpu_ns_per_command | 2113.7846 | 2219.6657 | 1.05009079 |
| batch-native-list-aa | lindex-front-k8-large32768 | 0 | commands_per_second | 4314601.3 | 4726864.9 | 1.09555080 |
| batch-native-list-aa | lindex-front-k8-large32768 | 0 | batch_p99_upper_ns | 251 | 190 | 0.75697211 |
| batch-native-list-aa | lindex-front-k8-large32768 | 0 | cpu_ns_per_command | 231.75553 | 211.53583 | 0.91275420 |
| batch-native-list-aa | lindex-back-k8-large32768 | 0 | batch_p99_upper_ns | 240 | 151 | 0.62916667 |
| batch-native-list-aa | lindex-back-k8-large32768 | 2 | batch_p99_upper_ns | 151 | 231 | 1.52980132 |
| batch-native-list-aa | lindex-back-k128-large32768 | 1 | batch_p99_upper_ns | 211 | 160 | 0.75829384 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 1 | commands_per_second | 482735.41 | 450443.25 | 0.93310588 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 2 | commands_per_second | 453908.57 | 483557.24 | 1.06531860 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 1 | batch_p99_upper_ns | 2039 | 3199 | 1.56890633 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 2 | batch_p99_upper_ns | 3199 | 2039 | 0.63738668 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 3 | batch_p99_upper_ns | 3487 | 2095 | 0.60080298 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 1 | cpu_ns_per_command | 2071.3697 | 2219.8736 | 1.07169357 |
| batch-native-list-aa | lindex-middle-k128-large32768 | 2 | cpu_ns_per_command | 2199.8048 | 2067.858 | 0.94001886 |
| batch-native-list-aa | range-skip-left-k8-large32768 | 2 | batch_p99_upper_ns | 903 | 1095 | 1.21262458 |
| batch-native-list-aa | range-skip-left-k128-large32768 | 2 | batch_p99_upper_ns | 943 | 1087 | 1.15270414 |
| batch-native-list-aa | range-skip-right-k8-large524288 | 3 | commands_per_second | 55958.872 | 58816.196 | 1.05106115 |
| batch-native-list-aa | range-skip-right-k128-large32768 | 0 | batch_p99_upper_ns | 1135 | 943 | 0.83083700 |
| batch-native-control-aa | queue8-k8-large32768 | 1 | batch_p99_upper_ns | 995 | 683 | 0.68643216 |
| batch-native-control-aa | set-k64-large32768 | 3 | batch_p99_upper_ns | 170 | 200 | 1.17647059 |
| batch-tcp-memory-list-aa | list_range-k8 | 1 | commands_per_second | 346285.55 | 298154.94 | 0.86100889 |
| batch-tcp-memory-list-aa | list_range-k8 | 1 | batch_p99_upper_us | 71.359 | 87.615 | 1.22780588 |
| batch-tcp-memory-list-aa | list_range-k8 | 1 | server_cpu_ns_per_command | 2667.7387 | 3125.0511 | 1.17142325 |
| batch-tcp-memory-list-aa | list_skip_left-k128-large32768 | 1 | commands_per_second | 228512.89 | 262814.28 | 1.15010703 |
| batch-tcp-memory-list-aa | list_skip_left-k128-large32768 | 1 | batch_p99_upper_us | 108.543 | 90.111 | 0.83018711 |
| batch-tcp-memory-list-aa | list_skip_left-k128-large32768 | 1 | server_cpu_ns_per_command | 4124.0293 | 3567.6746 | 0.86509440 |
| batch-tcp-memory-list-aa | list_skip_left-k128-large524288 | 1 | commands_per_second | 49276.233 | 45944.339 | 0.93238334 |
| batch-tcp-memory-list-aa | list_skip_left-k128-large524288 | 1 | server_cpu_ns_per_command | 19887.251 | 21382.999 | 1.07521141 |
| batch-tcp-memory-list-aa | list_skip_right-k8-large32768 | 3 | batch_p99_upper_us | 86.399 | 153.343 | 1.77482378 |
| batch-tcp-memory-lindex-aa | lindex_front-k8 | 1 | commands_per_second | 306770.09 | 352219.47 | 1.14815450 |
| batch-tcp-memory-lindex-aa | lindex_front-k8 | 1 | server_cpu_ns_per_command | 3202.6523 | 2623.9396 | 0.81930204 |
| batch-tcp-memory-lindex-aa | lindex_back-k8 | 2 | commands_per_second | 347590.91 | 371188.55 | 1.06788912 |
| batch-tcp-memory-lindex-aa | lindex_back-k8 | 3 | commands_per_second | 354368.66 | 372503.91 | 1.05117621 |
| batch-tcp-memory-lindex-aa | lindex_back-k8 | 2 | server_cpu_ns_per_command | 2665.8162 | 2520.2673 | 0.94540172 |
| batch-tcp-write-list-aa | list_range-k128 | 3 | batch_p99_upper_us | 108.863 | 129.791 | 1.19224162 |

## 9. 推荐边界

暂缓整链48进入A的合成推荐。可保留本次wrapped、分配和普通TCP range目标证据；Native SET/mixed以及back端点的反面应作为实际下一步约束。Native range128的AA失格需要单独解释，不能宣称全部普通range回退已经解决。若未来继续挽救此链，应在明确新假设/源码或有限定向复验下保留这些控制，不能只加有利大值case。

本研究以9282为基线，不推翻已独立交付的pop成果；它也不是main全回退清除证明或竞品比较。独立position研究采用自己的精确产品refs，结果尚不属于本文。所有旧实验/反例继续保留，不用本轮不同runner的比率覆写它们。

### 复核文件与原始证据入口

- 原raw：remote-skip-batch-48782858201/runs/；correctness/；result.json；declaration.json。
- 正式冻结分析：analysis-skip-batch-v3/analysis.json、case-metrics.csv、pairs.csv、receipt-integrity.json。
- 本次逐对独立复核：skip-batch-independent-recalc-v2.json，check_skip_batch_independently_v2.py。
- 首失败与修订：check_skip_batch_independently_v1.py、skip-batch-independent-recalc-v1.json、skip-batch-independent-status-fix.patch、skip-batch-independent-status-fix.json。
- 原raw全部文件未变核对：skip-batch-independent-integrity-v1.json。
- AA/server/wire原始ELF标签及配对wire形状：skip-batch-independent-elf-labels-v1.json。

以上路径均相对 /workspace/scratch/651d6a022ed6/evidence。归档时保留首失败及精确状态契约修订；本次未改任何原raw或正式v3文件。
