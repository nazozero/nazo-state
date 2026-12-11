# Session B — bounded follow-up study

This package preserves completed run 48772362987 (job 149939478286, artifact
16519129277), frozen at workflow commit
`20c84cc2d37a79ba98bc3c1a597b71eb709da833` and publication tree
`026a2fbe8fc1906ec1500c05c6d45fb8bf980e3c`.

It contains all 1,244 original text-artifact files under `raw/`, all eight final
follow-up analysis files under `analysis/`, the frozen analyzer adaptation review
under `analyzer-v2-review/`, analyzer v2, the original measurement interpretation,
and the independent follow-up review. `SHA256-MANIFEST.json` covers every other
archive member; its own hash and the archive hash are bound by
`evidence-index.json`. All 1,258 payload members and the manifest were verified
from the finished XZ archive. Raw files exactly match the analyzed input inventory
before and after packaging. No earlier studies' regression-analysis outputs are
included; their original counterexamples are retained in their existing archives.

The original ZIP SHA-256 is
`b86ea7aab34f3fc952e9a7719ff6caebebe5884535adfff4ee2c45374c2a934d`.
This run adds 640 performance cells, zero allocation diagnostics, nine correctness
exercises and six durable correctness reopens. All twelve performance summaries
match the frozen summarizer. Every unfavorable pair, A/A failure, sample count,
actual duration and cap remains. Missing binary, dependency and product-source
bodies are unavailable; recorded hashes are not presented as rehashed ELF bodies.

**Whole-chain adoption of inline candidate `3da253a` is deferred.** Native ordinary
range k128 improves by about 20.34% relative to `ab91`, while TCP Memory ordinary
k128 falls about 2.82%, CPU rises about 3.81%, and all six pairs have the unfavorable
direction with qualified A/A. Native inline RSS is higher in 79 of 84 AB pairs
(168 cells) before and after timing; the global within-pair differences have
medians of 198 KiB before and 196 KiB after. These are medians of paired differences,
not differences between arm medians, and their root cause is not established.

The `9282 -> ab91` ordinary Native range k128 regression repeats. Longer Sync cells
now all exceed 100 batch samples without a WAL cap, but throughput changes remain
small and mixed, with one P99 A/A failure and large individual A/A pairs. Pop's
prior Native/Memory evidence remains useful without a strong strict-Sync claim.
There is no direct `9282 -> 3da` performance pair: multiplying stage medians or
mixing absolute rates across stages cannot establish final combined performance.

Native P99 is a complete batch1 API-cycle histogram upper bound; TCP P99 is the
whole closed-loop P16 cycle batch, including 32 commands for pop restoration
cycles. A/A is a drift screen, not a confidence interval. No A/A subtraction,
cell deletion, automatic adoption or new allocation-saving claim is made.

To reproduce the offline summary analysis after extracting:

```sh
python3 analyze_session_b_artifact_v2.py raw --output new-analysis-directory
```

That command runs no product executable, server or benchmark. The included
adaptation review binds the exact frozen harness bundle and per-panel durations.
References such as `runs/...` below are relative to `raw/`; full CSV/JSON and
findings-detail.json are under `analysis/`. The complete findings and independent
review follow unchanged.

---

# 会话 B：follow-up 真实配对结果

## 建议：暂缓 inline 的全链路采纳

本轮新增单行 inline 候选 `3da253a` 相对 `ab91cbf` 在 Native ordinary range 上有明确的方向一致收益，但 TCP Memory ordinary k128 的六组配对全部吞吐下降、CPU上升，且对应AA合格；Native进程RSS也在14个case的比值中位数上全部增加。建议保留独立候选与真实证据，暂缓把它作为全链路性能修复采纳。

`9282→ab91` 的 ordinary range k128 负面在2秒复验中再次出现。`3da→9282` 没有直接配对；不能将两个阶段的中位比相乘、跨阶段使用绝对吞吐，或凭Native单阶段收益宣称原回退已经消除。

比值均为candidate / parent。吞吐大于1较好，CPU/P99/内存小于1较好；表内六位小数仅为显示，完整精度及所有配对保存在analysis.json / findings-detail.json。没有AA扣除、删cell、混池或自动接受。

## 来源、矩阵与完整性

- Run `48772362987`，workflow commit `20c84cc2d37a79ba98bc3c1a597b71eb709da833`，artifact `16519129277`，job `149939478286`。
- 原ZIP 5,663,968 B，SHA256 `b86ea7aab34f3fc952e9a7719ff6caebebe5884535adfff4ee2c45374c2a934d`。
- 冻结v2 SHA256 `90f346e60339d4f23710838baad63e2da0821c156174e4e17ca37e9236fb8708`；首次真实分析通过，未改v2或raw。
- 12/12 panels complete：6个基础面板各AA4/AB6、两臂，共640/640 performance cells；12 summaries精确重算一致，integrity_errors=0。本轮没有重新做allocation diagnostics。
- Rust1.100、O3、LTOoff、debug0、CGU128、jobs2；完整默认core/server feature合同保持。

| 阶段 | 精确比较 | 基础case数 | 每cell目标 |
|---|---|---:|---:|
| pop_sync | `3207c15→9282c53` TCP Sync | 4 | 5 s |
| skip_repeat | `9282c53→ab91cbf` Native ordinary range + GET/mixed | 2 + 2 | 2 s |
| skip_inline | `ab91cbf→3da253a` Native list + control；TCP Memory | 10 + 4 + 10 | 800 ms |

请求计时间隔总和944 s，不等同整个job耗时。Native batch1；TCP P16。所有raw source/tree/profile/feature/receipt/snapshot和完整矩阵汇总检查保留。

## AA边界与波动

96个case-metric AA筛查中92个合格；四个越界如下。预设筛查使用四组配对比值的中位数，不能称为显著性检验或置信区间。

| AA面板 | Case | Metric | 中位比 | 预设边界 |
|---|---|---|---:|---|
| pop_sync-tcp-sync-aa | pop_max-k8 | batch_p99_upper_us | 0.833491 | [0.85, 1.15] |
| skip_inline-tcp-memory-aa | list_range-k8 | commands_per_second | 1.167647 | [0.95, 1.05] |
| skip_inline-tcp-memory-aa | list_range-k8 | server_cpu_ns_per_command | 0.919877 | [0.95, 1.05] |
| skip_inline-tcp-memory-aa | list_skip_left-k128-large32768 | commands_per_second | 0.878910 | [0.95, 1.05] |

所有TCP cells都没有cap、未达目标时长或不足100样本。样本充分没有消除时序波动：pop_min-k8 的AA block0 parent耗时6.241088673 s，配对吞吐比1.836612612、P99比0.299655556。该case的AA中位数仍在边界内，不能将其描述为所有配对稳定。

额外保留逐配对描述：将上述同一数值边界用于逐pair观察时，384个AA metric ratios中有74个在边界外；这是描述性异常清单，未改动预注册的中位数筛查规则，也未据此删除任何cell。完整清单见findings-detail.json。所有640cells的已记录steal delta均为0，不据此推断没有其他主机或I/O噪声。

## Sync长时复验：样本限制改善，性能结论仍有限

| 研究/phase | 同四case的cells | 目标 | samples范围 | <100 | cap | duration unmet |
|---|---:|---:|---:|---:|---:|---:|
| 首轮 aa | 32 | 400 ms | 22–64 | 32 | 0 | 0 |
| 首轮 ab | 48 | 400 ms | 11–67 | 48 | 0 | 0 |
| 本轮 aa | 32 | 5 s | 270–418 | 0 | 0 | 0 |
| 本轮 ab | 48 | 5 s | 348–422 | 0 | 0 | 0 |

首轮80/80同case cells不足100样本，仍原样保留。本轮80/80均达到5秒，最大实际时长6.241088673秒；没有WAL cap触发（WAL预算本轮256MiB）。所有80个Sync cells都完成ACK后SIGKILL/reopen。

### 同四case的样本与cap细节

| Case | 首轮AA samples | 首轮AB samples | 本轮AA samples | 本轮AB samples | 首轮→本轮 batch cap |
|---|---:|---:|---:|---:|---:|
| pop_min-k8 | 41–55 | 30–67 | 270–418 | 397–418 | 4818→9639 |
| pop_min-k128 | 22–49 | 12–55 | 279–366 | 348–362 | 679→1361 |
| pop_max-k8 | 34–64 | 14–65 | 394–417 | 399–422 | 4818→9639 |
| pop_max-k128 | 37–54 | 11–48 | 341–365 | 352–368 | 679→1361 |

旧新两轮baseline/pop的head、tree、server ELF摘要和common wire ELF摘要完全一致，结论为receipt链一致，未重哈希缺席的ELF本体。P16、warmup2和max_batches100000不变；WAL预算128→256MiB提高了实际cap，但两轮都没有触发cap，stop_reason均为duration。

另一项保留的AA观察：`pop_sync-tcp-sync-aa/cells/00-03-candidate-pop_min-k128/raw.jsonl` 的elapsed=5.019895652s、sample_count=279、P99=133234.687us。它仍计入全部配对和汇总，没有因样本足够或观察异常而删除。

## Sync：全部四case

| Case | 吞吐 | CPU | P99 | RSS | PSS | 吞吐正向/6 | AA不合格metric |
|---|---:|---:|---:|---:|---:|---:|---|
| pop_min-k8 | 1.013620 | 0.956761 | 0.968502 | 1.005009 | 1.006201 | 4/6 | 无 |
| pop_min-k128 | 1.006084 | 0.976257 | 1.013951 | 1.009215 | 1.010055 | 5/6 | 无 |
| pop_max-k8 | 0.994645 | 1.011715 | 0.973108 | 1.000127 | 0.999938 | 2/6 | batch_p99_upper_us |
| pop_max-k128 | 1.000518 | 0.975267 | 0.993462 | 0.999899 | 0.999072 | 3/6 | 无 |

## skip_repeat：ordinary range

| Case | 吞吐 | CPU | P99 | RSS | PSS | 吞吐正向/6 | AA不合格metric |
|---|---:|---:|---:|---:|---:|---:|---|
| range-k8-large32768 | 1.010724 | 0.989603 | 0.979712 | 0.996101 | — | 3/6 | 无 |
| range-k128-large32768 | 0.968358 | 1.032671 | 1.043896 | 1.017073 | — | 1/6 | 无 |

## skip_repeat：普通控制

| Case | 吞吐 | CPU | P99 | RSS | PSS | 吞吐正向/6 | AA不合格metric |
|---|---:|---:|---:|---:|---:|---:|---|
| get-k64-large32768 | 0.989419 | 1.010804 | 1.035254 | 1.000014 | — | 2/6 | 无 |
| mixed50-k64-large32768 | 0.999372 | 1.000633 | 0.990022 | 0.990253 | — | 2/6 | 无 |

## inline：Native ordinary与wrapped

| Case | 吞吐 | CPU | P99 | RSS | PSS | 吞吐正向/6 | AA不合格metric |
|---|---:|---:|---:|---:|---:|---:|---|
| range-k8-large32768 | 1.124506 | 0.889273 | 0.874370 | 1.058597 | — | 6/6 | 无 |
| range-k128-large32768 | 1.203412 | 0.830980 | 0.779496 | 1.029866 | — | 6/6 | 无 |
| range-skip-left-k8-large32768 | 1.040710 | 0.960882 | 0.963526 | 1.060979 | — | 5/6 | 无 |
| range-skip-left-k8-large524288 | 1.017790 | 0.982524 | 0.985915 | 1.023782 | — | 6/6 | 无 |
| range-skip-left-k128-large32768 | 1.028689 | 0.972141 | 0.972571 | 1.047480 | — | 4/6 | 无 |
| range-skip-left-k128-large524288 | 1.026609 | 0.974119 | 0.971530 | 1.021792 | — | 6/6 | 无 |
| range-skip-right-k8-large32768 | 1.024774 | 0.975828 | 0.977564 | 1.025208 | — | 6/6 | 无 |
| range-skip-right-k8-large524288 | 1.024177 | 0.976417 | 0.974276 | 1.026840 | — | 5/6 | 无 |
| range-skip-right-k128-large32768 | 1.016778 | 0.981003 | 0.973259 | 1.040062 | — | 6/6 | 无 |
| range-skip-right-k128-large524288 | 1.023971 | 0.976633 | 0.970968 | 1.023316 | — | 6/6 | 无 |

## inline：Native普通控制

| Case | 吞吐 | CPU | P99 | RSS | PSS | 吞吐正向/6 | AA不合格metric |
|---|---:|---:|---:|---:|---:|---:|---|
| queue8-k8-large32768 | 1.022915 | 0.977656 | 0.985719 | 1.059338 | — | 4/6 | 无 |
| get-k64-large32768 | 0.999807 | 1.000191 | 1.079386 | 1.040881 | — | 3/6 | 无 |
| set-k64-large32768 | 0.998671 | 1.001362 | 1.024932 | 1.062206 | — | 2/6 | 无 |
| mixed50-k64-large32768 | 1.006456 | 0.993618 | 1.000000 | 1.040779 | — | 3/6 | 无 |

## inline：TCP Memory全部case

| Case | 吞吐 | CPU | P99 | RSS | PSS | 吞吐正向/6 | AA不合格metric |
|---|---:|---:|---:|---:|---:|---:|---|
| list_range-k8 | 0.988414 | 1.010011 | 0.993871 | 1.004122 | 1.005256 | 1/6 | commands_per_second, server_cpu_ns_per_command |
| list_range-k128 | 0.971780 | 1.038111 | 1.008396 | 1.019918 | 1.022607 | 0/6 | 无 |
| list_skip_left-k8-large32768 | 1.006105 | 1.001441 | 1.009306 | 1.013452 | 1.015386 | 3/6 | 无 |
| list_skip_left-k8-large524288 | 0.996377 | 1.007420 | 1.012930 | 0.998147 | 0.999756 | 0/6 | 无 |
| list_skip_left-k128-large32768 | 0.876046 | 1.034995 | 1.106237 | 1.000268 | 0.999994 | 2/6 | commands_per_second |
| list_skip_left-k128-large524288 | 0.984468 | 1.001620 | 1.003159 | 0.996598 | 0.997327 | 2/6 | 无 |
| list_skip_right-k8-large32768 | 1.178569 | 0.941441 | 0.898292 | 0.990022 | 0.989920 | 5/6 | 无 |
| list_skip_right-k8-large524288 | 1.019899 | 0.960071 | 0.926415 | 0.986411 | 0.985291 | 5/6 | 无 |
| list_skip_right-k128-large32768 | 1.133847 | 0.944744 | 0.945003 | 0.993049 | 0.990127 | 4/6 | 无 |
| list_skip_right-k128-large524288 | 1.007027 | 0.989749 | 0.990928 | 1.001963 | 1.001583 | 4/6 | 无 |

## ordinary range k128负面是否重复

同一 `9282→ab91` 比较、同一case定义，两次研究分开列示，不合并配对或置信度：

| 研究 | 目标时长 | 吞吐 | CPU | P99 | 吞吐负向配对 | P99高于parent配对 |
|---|---:|---:|---:|---:|---:|---:|
| 首轮48764764701 | 400 ms | 0.952512 | 1.049849 | 1.079128 | 5/6 | 5/6 |
| 本轮48772362987 | 2 s | 0.968358 | 1.032671 | 1.043896 | 5/6 | 6/6 |

两次对应AA均合格。它支持“该负面并非只在首个400ms矩阵出现”，不证明根因。k8未见同方向回退；普通GET/mixed控制及所有反向观察继续保留。Native ordinary case ID中的large32768是原catalog字段，ordinary fixture值仍是32B，不应将它描述为大payload场景。

## Native RSS：计时前后绝对值与每cell增量

两个阶段分别展示。before/after是各臂绝对值中位数；增量先对每个实际cell计算after−before再取中位数，不能拿两个总体中位数相减替代。配对after差额也先逐AB配对计算candidate−parent。

| 阶段/Case | Parent before→after KiB | Candidate before→after KiB | Parent增长KiB | Candidate增长KiB | 配对after差额KiB | candidate更高before/after 配对数 |
|---|---:|---:|---:|---:|---:|---:|
| skip_repeat/range-k8-large32768 | 4668→4672 | 4638→4642 | 4 | 4 | -18 | 2/6, 2/6 |
| skip_repeat/range-k128-large32768 | 4662→4662 | 4722→4734 | 0 | 10 | 80 | 5/6, 5/6 |
| skip_repeat/get-k64-large32768 | 4534→4534 | 4522→4526 | 0 | 2 | 0 | 3/6, 3/6 |
| skip_repeat/mixed50-k64-large32768 | 4526→4526 | 4468→4468 | 0 | 0 | -44 | 0/6, 0/6 |
| skip_inline/range-k8-large32768 | 4628→4632 | 4898→4908 | 4 | 4 | 274 | 6/6, 6/6 |
| skip_inline/range-k128-large32768 | 4670→4670 | 4876→4880 | 0 | 0 | 142 | 6/6, 6/6 |
| skip_inline/range-skip-left-k8-large32768 | 4888→4888 | 5202→5202 | 0 | 0 | 298 | 6/6, 6/6 |
| skip_inline/range-skip-left-k8-large524288 | 7762→7762 | 7922→7922 | 0 | 0 | 184 | 6/6, 6/6 |
| skip_inline/range-skip-left-k128-large32768 | 4938→4940 | 5182→5192 | 0 | 8 | 236 | 6/6, 6/6 |
| skip_inline/range-skip-left-k128-large524288 | 7742→7742 | 7960→7960 | 0 | 0 | 170 | 5/6, 5/6 |
| skip_inline/range-skip-right-k8-large32768 | 4954→4964 | 5052→5052 | 8 | 0 | 124 | 5/6, 5/6 |
| skip_inline/range-skip-right-k8-large524288 | 7756→7756 | 7950→7954 | 0 | 0 | 208 | 5/6, 5/6 |
| skip_inline/range-skip-right-k128-large32768 | 4958→4962 | 5170→5180 | 4 | 0 | 200 | 6/6, 6/6 |
| skip_inline/range-skip-right-k128-large524288 | 7746→7746 | 7900→7900 | 0 | 0 | 180 | 4/6, 4/6 |
| skip_inline/queue8-k8-large32768 | 4666→4670 | 4892→4940 | 4 | 36 | 276 | 6/6, 6/6 |
| skip_inline/get-k64-large32768 | 4488→4490 | 4688→4716 | 4 | 8 | 182 | 6/6, 6/6 |
| skip_inline/set-k64-large32768 | 4474→4498 | 4780→4816 | 6 | 24 | 282 | 6/6, 6/6 |
| skip_inline/mixed50-k64-large32768 | 4470→4472 | 4658→4660 | 2 | 0 | 186 | 6/6, 6/6 |

inline阶段14个Native case的RSS中位比全部>1，范围1.021792–1.062206；before与after均有79/84配对candidate更高。配对after差额的case中位数为124–298 KiB。

差额多数在正式计时前已存在；queue8的candidate计时内增长中位数36KiB、GET8KiB、SET24KiB也单列保留。源码只加inline属性并不能否认整个进程RSS增加。缺少ELF文本/节布局和smaps分项，不能给代码生成、驻留页或allocator归因，也不能把这项代价排除。

## 正确性与持久化

三候选pop、skip、inline各Memory/Write/Sync，共9份correctness，全部RESP2/RESP3、完整状态通过；6个durable observation均ACK后SIGKILL/reopen。源码和server/driver身份由artifact receipt链核对，ELF本体未上传，因此没有声称重新哈希其实际二进制。

| 候选 | 模式 | 状态 | RESP | 完整状态 | reopen | 观察请求数 |
|---|---|---|---|---|---|---:|
| pop | memory | passed | 2, 3 | true | false | 573 |
| pop | write | passed | 2, 3 | true | true | 658 |
| pop | sync | passed | 2, 3 | true | true | 658 |
| skip | memory | passed | 2, 3 | true | false | 573 |
| skip | write | passed | 2, 3 | true | true | 658 |
| skip | sync | passed | 2, 3 | true | true | 658 |
| inline | memory | passed | 2, 3 | true | false | 573 |
| inline | write | passed | 2, 3 | true | true | 658 |
| inline | sync | passed | 2, 3 | true | true | 658 |

合计5,667次实际观察请求，覆盖pop/list的逻辑响应字节与顺序、WATCH、TTL/no-evict及事务语义；这不是本轮TTL新增oracle矩阵。九份correctness均明确记录driver_mode=python、wire_driver_used=false、native_raw_bytes_verified=false，不记作Rust wire性能测量或原生编码层物理字节验证。六份durable记录各有85条reopen连接观察。额外的80个Sync performance cells也均reopen；TCP Memory200cells无持久化reopen要求。断电保证没有在本轮实验。

## 采纳分档与限制

- **新inline候选：暂缓全链路采纳。** Native ordinary k8/k128吞吐+12.45%/+20.34%、CPU−11.07%/−16.90%，六组方向一致；但TCP ordinary k128吞吐−2.82%、CPU+3.81%同样六组方向一致且AA合格，NativeRSS更高。二者必须共同保留。
- **原skip候选：ordinary k128回退未闭环。** 复验再次为负；wrapped已确认成果仍独立存在，不能据此掩盖ordinary负面。最终3da对9282没有直接配对，禁止乘阶段中位比宣称修复。
- **Pop Sync：保留长时补充证据，不宣称强吞吐或普遍尾延迟改善。** 新四case吞吐比在0.994645–1.013620，CPU有三个case下降、pop_max-k8上升；样本问题改善，但pop_max-k8的P99 AA仍越界，pop_min-k8也有大配对波动。首轮所有观察不被本轮覆盖。
- **TCP wrapped：有收益也有负面/AA不合格。** right方向多项正向；left-k128-32K吞吐负面与自身AA越界共存，不能当作可靠收益或确定根因。所有10case均完整呈现。
- **测量口径：** Native P99是单API batch闭环histogram上界；TCP P99是整个P16 batch，pop为POP+restoration，每batch32命令。它们不是开放环或每命令尾延迟。
- **profile范围：** 这些数值属于冻结O3/LTOoff/CGU128测量profile，不因产品ThinLTO correctness通过就外推到其他codegen配置。
- **未重复的工作：** 本轮无新的allocation诊断，不能编造inline的分配收益；没有启动额外矩阵，也没有改产品源码或分析器。
- **artifact限制：** 195个receipt匹配，568个artifact内目标和2个artifact外目标不可用。缺失body状态明确保留，不视为验证成功。

## 证据文件

- analysis.json：全部panel/case/pair/AA/完整性核查。
- findings-detail.json：完整精度比值、独立旧新对照、9份correctness来源、所有Native RSS配对、全部AA逐pair偏离清单。
- case-metrics.csv、pairs.csv、input-inventory.json、receipt-integrity.json：原始计算与来源摘要。


---

# 会话 B：followup 真实 artifact 的独立复核

核查记录时间：2026-12-11 20:12:10，Asia/Shanghai；实际 clock 观测为 `2026-12-11 12:12:10 UTC`。复核者：`read_study_review`。

## 给 A 的结论

**Pop `9282` 仍可作为有明确 Native / TCP Memory 目标收益的改动交 A 组合验证；这次更长的 Sync 测量补足了首轮样本数，但没有证明真实 Sync 写入吞吐一致提升。原 skip 的普通 Native range128 回退被再次观察到。单独增加 inline 的 `3da` 虽改善 Native range，却新增明确的 TCP ordinary range128 负面和进程 RSS 代价，因此本次不建议把 `3da` 作为已满足全链路无回退的结果采纳。**

不能把 `9282→ab91` 与 `ab91→3da` 的中位比相乘，当成 `9282→3da` 或最终 PR 组合的实测结果。本 run 没有这样的直接对照。任何最终合成决定仍须保留精确来源和直接基准。

本复核只读现有 raw、summary 和已有 v2 分析结果；没有重跑完整分析器、构建、性能实验，也未改写任何原始记录。

## 1. 来源、范围与独立计算

| 项目 | 精确身份 |
| --- | --- |
| Run / job / artifact | `48772362987` / `149939478286` / `16519129277` |
| Workflow commit | `20c84cc2d37a79ba98bc3c1a597b71eb709da833` |
| Workflow tree | `026a2fbe8fc1906ec1500c05c6d45fb8bf980e3c` |
| 原 ZIP SHA-256 | `b86ea7aab34f3fc952e9a7719ff6caebebe5884535adfff4ee2c45374c2a934d` |
| pop_sync | `3207c15d75d926846fde6d3e368d4de81a4dca3d` → `9282c53e288455277cdcaee80ec9246690f9c3bf` |
| skip_repeat | `9282c53e288455277cdcaee80ec9246690f9c3bf` → `ab91cbfbacecb87ceab32cf4c63e83002dab3a88` |
| skip_inline | `ab91cbfbacecb87ceab32cf4c63e83002dab3a88` → `3da253a6f352051182f43bd6b0ebd0c2ad52830b` |

原始输入位于 `evidence/remote-followup-48772362987/`。归档中下文路径相对 `raw/`，已有完整分析位于 `analysis/`。

冻结计划为 32 个 performance cases、每 case AA4 / AB6、两臂，共 640 cells：pop_sync 80、skip_repeat 80、skip_inline 480；无 allocation，9 个 correctness exercises。请求计时总和 944 s，其中 Sync 5 s/cell、skip_repeat 2 s/cell、inline 800 ms/cell。

独立读取全部 12 份 phase JSONL 后确认：

- 640/640 cells 完整，AA256 / AB384；Native360 / TCP280，没有重复 case/block/arm。
- 每 case AA 的 AB/BA 顺序各 2 对，AB 阶段各 3 对；AA 的记录 ELF 哈希相同。
- 所有 throughput、CPU/command、P99 的逐对 ratio 及 per-case median 与原始 12 份 summary 相同。此处只独立计算这三个主要指标，不冒称复核了所有构建/receipt 哈希图。
- CPU 数值全部为正。Native 按原 Rust 九位小数格式重新归一化，TCP CPU 从原 receipt 的 server_after−server_before 计算，均与 raw 相同。
- 全部 280 个 TCP cells 的 histogram 计数等于 samples；以 nearest-rank `ceil(0.99×samples)` 取 upper bin，可重建原始 P99。
- 全部 640 cells 达到请求时长；所有 TCP cells 均无 cap、时长不足或少于100样本的标记。无异常值删除、AA 扣除或比值替换。

已有 `analysis/analysis.json` 报告 12/12 summary 匹配、完整性错误 0。本次没有再执行 v2 来重复生成这一报告。

## 2. Sync 四格：样本改善，收益仍很小且方向混合

比值均为 candidate / parent。吞吐越大越好，CPU/P99 越小越好。

| Case | AB 吞吐 | AB CPU/command | AB P16 P99 | 吞吐提高对数 | AB samples/cell |
| --- | ---: | ---: | ---: | ---: | ---: |
| MIN k8 | 1.01362023 | 0.95676050 | 0.96850165 | 4/6 | 397–418 |
| MIN k128 | 1.00608388 | 0.97625677 | 1.01395117 | 5/6 | 348–362 |
| MAX k8 | 0.99464490 | 1.01171485 | 0.97310779 | 2/6 | 399–422 |
| MAX k128 | 1.00051763 | 0.97526683 | 0.99346207 | 3/6 | 352–368 |

AB 每 cell 实际 elapsed 5000.768155–5013.649318 ms；AA 样本为 270–418，elapsed 5000.326774–6241.088673 ms。首轮 11–67 samples 的最低分位分辨率问题在本轮没有再次出现；不能由此推出长时间稳定尾延迟已经证明。

AA throughput / CPU 中位边界均通过，但 **MAX k8 的 AA P99=0.83349118** 低于预设 0.85 下界，应保留尾部不确定。AA 仍有异常对：MIN k8 block0 吞吐比 1.836613、P99比 0.299656；MIN k128 block0 吞吐比 0.800356、P99比 6.850885。它们没有因样本足够而被移除。

本轮可说“在声明的 5 s、256 MiB WAL 预算下，四格都完成且没有触及 cap；吞吐中位变化约 −0.54% 至 +1.36%”。不能说“pop 为真实 Sync 写入带来一致吞吐提升”或用 MIN 的有利 CPU 抵消 MAX k8 的负面。首轮 Write k128 的 679-batch cap 和所有旧 Sync 观察继续保留，本轮没有重测 Write。

原始路径：`runs/pop_sync-tcp-sync-aa/run.jsonl`、`runs/pop_sync-tcp-sync-ab/run.jsonl`，对应各目录的 `summary.json`。

## 3. 原 skip 的普通 range128 回退再次出现

| Case | AB 吞吐 | AB CPU/command | AB API周期 P99 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| ordinary range k8 | 1.01072365 | 0.98960341 | 0.97971175 | 3/6 |
| **ordinary range k128** | **0.96835846** | **1.03267078** | **1.04389574** | **1/6** |
| GET control | 0.98941886 | 1.01080436 | 1.03525383 | 2/6 |
| mixed50 control | 0.99937171 | 1.00063321 | 0.99002208 | 2/6 |

这些 case 的 AA 三指标全部通过。range128 的六个吞吐配对比为：

`0.921078960, 1.022138705, 0.962488091, 0.979384901, 0.969496037, 0.967220880`。

首轮同一个因果阶段得到 0.95251、5/6 对下降，本轮 2 s/cell 得到 0.96835846、仍为 5/6 对下降。可以认为存在需要处理的重复普通路径负面；不应把两次独立 runner 的结果混池计算一个新的“总体提升/退化率”。它也不是对所有 range 或 TCP 路径的普遍结论。

原始路径：`runs/skip_repeat-native-list-current-{aa,ab}.jsonl`、`runs/skip_repeat-native-control-{aa,ab}.jsonl` 及各自 `.summary.json`。

## 4. Inline：Native 明确改善，TCP ordinary range128 明确负面

### Native

| Case | 吞吐比 | CPU/command 比 | API周期 P99比 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| ordinary range k8 | 1.12450620 | 0.88927275 | 0.87436952 | 6/6 |
| ordinary range k128 | 1.20341202 | 0.83097953 | 0.77949639 | 6/6 |
| 八个 wrapped skip 目标 | 1.01677758–1.04070951 | 0.96088223–0.98252360 | 0.96352644–0.98591549 | 每 case 4–6/6 |
| queue8 | 1.02291488 | 0.97765626 | 0.98571862 | 4/6 |
| GET | 0.99980695 | 1.00019097 | 1.07938596 | 3/6 |
| SET | 0.99867124 | 1.00136194 | 1.02493229 | 2/6 |
| mixed50 | 1.00645611 | 0.99361809 | 1.00000000 | 3/6 |

所有 Native inline AA 中位边界通过。range128 六个吞吐比均大于1：

`1.199020955, 1.297223428, 1.198766471, 1.207042731, 1.199781313, 1.221367252`。

原先 wrapped skip 优势相对 ab91 没有在这些 Native 目标中丢失，普通 range 改善也有配对方向支持。但普通 GET/SET 的小幅吞吐负面及 GET P99约+7.94% 仍须保留。

### TCP Memory

**ordinary range k128** 的吞吐比 **0.97177982**、CPU比 **1.03811091**、P16 P99比 **1.00839586**；吞吐6/6 对下降，CPU6/6 对增加，且对应 AA throughput/CPU/P99 均合格。六个吞吐比为：

`0.977358835, 0.912270875, 0.956209045, 0.969055683, 0.974503963, 0.975835975`。

因此不能把 Native +20.34% 当作已经满足 TCP 全链路目标。这个 case 的差值约 −2.82% / CPU+3.81%，是本次建议暂缓整体采纳 inline 的直接依据。

其他 TCP 结果有明显混合与漂移：

| Case | AB 吞吐 | AB CPU | AB P99 | 解释边界 |
| --- | ---: | ---: | ---: | --- |
| ordinary range k8 | 0.98841372 | 1.01001110 | 0.99387103 | 5/6 对吞吐下降；AA 吞吐1.16764697、CPU0.91987699越界 |
| skip-left k128 / 32 KiB | 0.87604624 | 1.03499525 | 1.10623653 | AA 吞吐0.87890981越界，强负面必须保留但因果幅度不确定 |
| skip-left k8 / 512 KiB | 0.99637738 | 1.00742004 | 1.01292958 | 6/6 对吞吐下降，幅度较小 |
| skip-left k128 / 512 KiB | 0.98446831 | 1.00162006 | 1.00315916 | 4/6 对吞吐下降 |
| skip-right k8 / 32 KiB | 1.17856906 | 0.94144074 | 0.89829228 | 5/6 对吞吐提高；不能抵消其他 case |
| skip-right k128 / 32 KiB | 1.13384654 | 0.94474404 | 0.94500281 | 4/6 对吞吐提高；保留各对较大波动 |

TCP Memory AA samples 为 10,938–20,630，AB 为 10,667–21,285；全部达到 800 ms、无 cap 或低样本标记。若干 throughput 单对在约 0.73–1.41 之间，显示本 run 的 TCP 配对波动；不能按有利方向删除数据，也不能把 AA 中位直接相减“修正”AB。

全研究共 96 个 AA metric checks，其中 92 合格、4 不合格：Sync MAX k8 P99，inline TCP range k8 的 throughput / CPU，以及 inline TCP skip-left k128/32 KiB throughput。

原始路径：`runs/skip_inline-native-list-current-{aa,ab}.jsonl`、`runs/skip_inline-native-control-{aa,ab}.jsonl`、`runs/skip_inline-tcp-memory-{aa,ab}/run.jsonl` 及对应 summary。

## 5. 内存与其他覆盖限制

独立按实际 case/block 配对计算 Native inline RSS：**84 个 AB 配对，168 cells；其中79/84个配对 candidate 的 before 与 after RSS分别更高**。全体配对 `candidate−parent` 差额中位数为 **before 198 KiB、after 196 KiB**。这是配对差中位数，不是两臂总体中位数之差。14 个 Native case 的 after RSS 配对比中位数均高于1，范围约1.02179–1.06221。

差额主要已在正式计时前出现。候选只有 inline 标注这一源码变化，但原 artifact 缺少可重哈希 ELF 正文、节布局和完整 smaps 分项；不能据此断定是代码体积、映射布局、allocator 或其他驻留页的哪一种原因，也不能把进程 RSS 代价排除出帕累托判断。

本轮 **没有 allocation diagnostic**；Native wrapped 速度改善不能被改写成新测得的分配节省。旧 pop/skip 的分配证据仍只属于各自冻结版本及 fixture。

Sync 是真实 pop+恢复写周期；inline TCP list 是 Memory 读，不包含新的 Write/Sync list 性能结果。Native P99为完整 batch1 API周期上界，TCP P99为完整P16 cycle批次上界；不能除以命令数推单命令P99。AA仅是预声明漂移筛查，不是置信区间。

## 6. 决策边界

1. **Pop 9282：**结合首轮 Native / Memory 证据继续推荐交 A 组合；新的 Sync 结果解除“少于100批”的特定限制，但不承诺真实 Sync 吞吐一致改善或尾延迟稳定。
2. **原 skip aae/ab91：**wrapped 收益仍保留；ordinary Native range128 再次负面，不能称无回退。
3. **Inline 3da：**确认 Native 普通 range 改善，保留 TCP ordinary range128 与 RSS 反面。本次不推荐作为全链路帕累托改进直接采纳。
4. **后续组合：**任何最终版本需直接比较最终 ref 与相应基准。当前无 `9282→3da` 的直接配对，不能用中位数相乘填补缺失对照，也不能用本轮结论代表最新 main→PR 的全局性能。

这些结论独立于完整 findings 的撰写；最终证据包应同时保留完整逐case表、上述复核和所有旧研究的原始反例引用。
