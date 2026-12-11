# Session B — read / selected-Cow ownership study

This package preserves completed run 48767677134 at exact research commit
`1f4cc7b26a138999d81264f87765f16b6cbdd92b`. It contains all 3,289 original
text-artifact files under `raw/`, the complete independently recomputed tables
under `analysis/`, the original analyzer, interpretation rules and a per-member
`SHA256-MANIFEST.json`. That manifest covers every other archive member; its own
SHA-256 and the full archive SHA-256 are bound by `evidence-index.json`.

The original 1,800 performance cells, 22 allocation diagnostics, six correctness
observations, all A/A qualifications and every unfavorable observation remain.
No binary, dependency cache or raw store body was included in the original
text-artifact policy. Existing text receipts matched; absent binary bodies are
not represented as locally reverified.

**The exact d11 read and 67 owned heads remain deferred.** Structural allocation
savings and selected-wrapped-value gains do not erase ordinary Native SET,
mixed50 and contiguous-read regressions. Owned TCP cases exercise the unchanged
visitor and are controls. Multiplying the two stages' median ratios cannot
establish performance of a final combined candidate. Later results must retain
this original record and its limitations.

To reproduce the offline analysis after extracting:

```sh
python3 analyze_session_b_artifact.py raw --output new-analysis-directory
```

That command runs no product executable or benchmark. Report references below
such as `runs/...` are relative to `raw/`; recomputed CSV/JSON files are under
`analysis/`. The full original study-specific findings follow unchanged.

# Session B 第二轮 read / owned：真实 artifact 独立复算

原 run：48767677134；job：149923459800。
原 ZIP SHA-256：`95dd5dba74429d6c07572c0b3b5336bee7c90f0b206d34421625fc9f9702d93a`。
本报告仅分析实际 artifact；未评论、提交、改写原始记录或运行新的性能测量。

## 集成判断

**两个改动的结构性收益均真实，但按当前冻结 head 都不建议直接作为已满足无实质回退条件的结果集成。**

- `ab91 → d11` 单元素读取减少了外层结果 Vec / 右侧 scratch，很多普通 LINDEX 的吞吐与分配改善明确；但一般 Native SET 约−6.34%、mixed50约−4.98%，对应AA合格。深处的TCP LINDEX middle k128在Memory/Write/Sync三模式均退化，不能忽略。
- `d11 → 67` 选中 wrapped 值的 Cow 所有权转移确实少一次分配和一次payload复制，四个大值目标全部6/6对提高39%–48%；但普通front/back LINDEX四个案例全部6/6对吞吐下降约3.1%–4.1%，CPU增加3.2%–4.2%。这是需要处理的具体代价。
- owned 阶段TCP visitor未改，所有TCP案例只作控制。不能把它们的细小变化称为所有权转移带来的TCP收益。

建议保留这两条候选与原始证据，针对上述退化定位后复验；最终还需直接比较基准与最终组合候选，不能把两阶段的中位比值相乘当成组合版本的实测结果。

## 来源与独立复算

| 角色 | Commit | Git tree |
| --- | --- | --- |
| baseline | ab91cbfbacecb87ceab32cf4c63e83002dab3a88 | 8e5f00e44b3cb30480d318313fb14091c094c679 |
| read | d11f69d67cd58b57f84c9b48436798dd5819edcd | 2d694574fe584e9390115d3e4d1b3899d1cf0494 |
| owned | 67e1bdf69e9a1fad63817f24af2746038a004d20 | 5647a01f68150fb76bb2bfd9e8e4a7963f494222 |

完整默认服务构建、Rust1.100.0、O3/LTOoff/debug0/CGU128与完整core/service feature union在三臂一致。此轮是独立runner，不与第一轮绝对数值混用。

原analyzer首次运行即成功，无兼容性修复、失败后重跑或summary改写：

- 22/22完整panel：10AA、10AB、2分配诊断。
- 1,822/1,822 cell：1,800性能、22分配。
- 22/22原summary与原冻结summarize逐值复算一致。
- 每性能case AA4、AB6以及AB/BA各2/2、3/3均核对。
- 完整性错误0，warnings0。
- 184个现存receipt匹配；426个二进制/依赖引用未上传，2个外部工具链引用不在artifact中，均未冒称重新验过ELF。
- 6个correctness observation均passed，两个候选各Memory/Write/Sync，覆盖RESP2/3；4个durable observation均通过ACK后SIGKILL/reopen精确状态核对。
- **全部1,800性能cell均无cap、时长不足或低于100样本标记。** 本轮Write/Sync案例计时区间仅执行读，不是Sync写入性能。

所有比值为candidate / parent的相邻配对中位数；无AA扣除、无异常值剔除。逐对数据在同目录 `pairs.csv`，完整逐case指标在 `case-metrics.csv` 与 `analysis.json`。

## 第一阶段：ab91 → d11

### Native LINDEX目标

| 案例 | 吞吐比 | CPU/命令比 | 周期P99比 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| front k8 | 1.08461 | 0.92201 | 0.86711 | 6/6 |
| front k128 | 1.07907 | 0.92679 | 0.86574 | 6/6 |
| back k8 | 1.14569 | 0.87283 | 0.90992 | 6/6 |
| back k128 | 1.14927 | 0.87011 | 0.80691 | 6/6 |
| middle k8 | 1.11117 | 0.90005 | 0.87552 | 6/6 |
| middle k128 | **0.98514** | **1.01523** | 0.96827 | 2/6 |

front k128两臂吞吐中位数约4.733M→5.114M命令/s，CPU约211.27→195.53ns/命令。back k8的A/A吞吐0.93644、CPU1.06788、P991.15740越界，不能把该case约14.6%的AB提升当完全消除了环境不确定性。back k128及front两个case的对应AA合格。middle k128的AA P99为0.81864，尾部比值不确定；吞吐/CPU AA合格。

Native LINDEX skip-left的四个case吞吐为1.06065–1.07693，skip-right为1.13576–1.15637，全部6/6对提高，相应AA合格。它们返回32B普通成员，大payload在被跳过的端；不是读取大payload本身。

### LRANGE控制与一般控制的负面

| 案例 | 吞吐比 | CPU比 | 周期P99比 | 负面方向 |
| --- | ---: | ---: | ---: | --- |
| 普通range k8 | 0.98404 | 1.01619 | 0.89691 | 吞吐6/6对下降 |
| 普通range k128 | 0.99781 | 1.00222 | 1.01870 | 吞吐3/6对下降 |
| range skip-left k8/32KiB | 0.97799 | 1.02253 | 0.90535 | 5/6对下降 |
| range skip-left k8/512KiB | 0.98761 | 1.01165 | 1.03106 | 5/6对下降 |
| range skip-left k128/32KiB | 0.97181 | 1.02910 | 1.01661 | 6/6对下降 |
| range skip-left k128/512KiB | 0.97640 | 1.02421 | 0.99708 | 6/6对下降 |
| queue8 | 0.98405 | 1.01623 | 0.99727 | 5/6对下降 |
| GET | 0.99920 | 1.00077 | 1.04455 | 3/6对下降 |
| **SET** | **0.93659** | **1.06766** | **1.12059** | **5/6对下降** |
| **mixed50** | **0.95021** | **1.05244** | **1.08677** | **6/6对下降** |

这些控制的吞吐/CPU AA全部合格。一般control panel的P99 AA也全部合格。SET两臂吞吐中位数约4.653M→4.343M命令/s，CPU214.88→230.27ns/命令。mixed50配对吞吐比范围0.93789–0.95608，六对同方向，不能只用“测量噪声”略去。

相反，range skip-right四case吞吐提高约5.04%–5.41%，全部6/6对提高；这是右侧单元素visitor路径的收益。right k128/512KiB的AA P99为0.78677，尾部归因仍不确定。这一方向收益不能抵消左侧与一般控制的代价。

原始文件：`runs/read-native-list-ab.jsonl`、`runs/read-native-control-ab.jsonl`，各有对应`-aa.jsonl`。

### TCP：右侧小幅收益与middle k128重复负面

TCP直接走visitor，Native外层Vec移除不由该路径执行。read阶段可能作用的是右侧单元素scratch移除。

Memory back k8/k128吞吐为1.01260/1.02164；skip-right四case为1.01721–1.02324。left/front主要在1附近。全部TCP AA合格，全部无tail limitation。

| TCP middle k128 | 吞吐比 | 服务CPU比 | P16 P99比 | 吞吐下降对数 |
| --- | ---: | ---: | ---: | ---: |
| Memory | **0.98085** | **1.02348** | **1.02623** | 5/6 |
| Write | **0.98676** | **1.01719** | 0.98791 | 5/6 |
| Sync | **0.97092** | **1.03725** | **1.03340** | 6/6 |

Write/Sync在计时期间仍然只读。这里没有首轮Sync正pop的11–67样本问题，每cell为数千个P16批次；三模式的middle负面应作为独立待解释结果。

原始目录：`runs/read-tcp-memory-ab/`、`runs/read-tcp-write-ab/`、`runs/read-tcp-sync-ab/`。

## 第二阶段：d11 → 67

### 选中wrapped值：明确收益

这里读取的就是实际wrapped大payload。合法公开操作建立fixture，Native原始布局检查确认wrap；测量中仍比较完整返回内容。

| 目标 | 吞吐比 | CPU比 | 周期P99比 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| wrapped k8/32KiB | 1.42707 | 0.70076 | 0.69149 | 6/6 |
| wrapped k8/512KiB | 1.39703 | 0.71580 | 0.73350 | 6/6 |
| wrapped k128/32KiB | 1.47993 | 0.67573 | 0.66472 | 6/6 |
| wrapped k128/512KiB | 1.39310 | 0.71785 | 0.75309 | 6/6 |

这四个目标对应的AA三指标全部合格，且没有样本限制。k128/32KiB两臂吞吐中位数约457,084→676,201命令/s，周期 P99 为2,407→1,547ns；512KiB为19,930→27,667命令/s，P99 为63,359→47,615ns。

### 普通contiguous读取：稳定方向的代价

| 案例 | 吞吐比 | CPU比 | 周期P99比 | 吞吐下降对数 |
| --- | ---: | ---: | ---: | ---: |
| front k8 | **0.96634** | **1.03490** | 1.00385 | **6/6** |
| front k128 | **0.96901** | **1.03196** | 1.08264 | **6/6** |
| back k8 | **0.96486** | **1.03642** | 1.00000 | **6/6** |
| back k128 | **0.95946** | **1.04222** | **1.04517** | **6/6** |
| middle k8 | 0.99162 | 1.00985 | 1.00000 | 6/6 |
| middle k128 | 1.02230 | 0.97827 | 0.98512 | 2/6 |

这四个front/back case的吞吐/CPU AA合格。front k128的AA P99为1.20633，不能对它的AB P99作稳定结论；其他三case的P99 AA合格。back k128六对吞吐比范围0.95264–0.96194，两臂CPU中位数约196.10→204.64ns/命令，代价不能从wrapped收益中隐去。

owned一般控制：queue8吞吐0.99733、GET0.99779，SET 1.02651、mixed50 1.05360；AA合格。SET/mixed50的反向恢复也不能用两阶段中位比值乘法替代基准→最终组合的直接对照。

原始文件：`runs/owned-native-list-owned-ab.jsonl`、`runs/owned-native-control-ab.jsonl`。

### TCP全部是控制

owned只修改Native::lindex选中值的所有权处理；TCP仍调用未变化的visitor。24个TCP case的吞吐比约0.99539–1.02131，所有对应AA合格，无cap/低样本标记。这里不主张任何TCP所有权收益，也不将小幅控制变化自动标成算法改进。

原始目录：`runs/owned-tcp-memory-ab/`、`runs/owned-tcp-write-ab/`、`runs/owned-tcp-sync-ab/`。

## 分配证据：究竟少了什么

独立计数ELF，每case一对；不是六次分配重复，也未将计数ELF耗时作为正常性能。

| 阶段与案例 | alloc/cycle | requested B/cycle | 解释 |
| --- | --- | --- | --- |
| read front k8 | 2→1 | 128→32 | 少外层结果Vec |
| read back k8 | 3→1 | 152→32 | 少外层Vec和右侧单元素scratch |
| read middle k128 | 3→1 | 152→32 | 分配减少但深处遍历总体未变快 |
| read skip-right k128/512KiB | 3→1 | 152→32 | 返回的是32B普通值 |
| read wrapped k128/32KiB | 3→2 | 65632→65536 | 仅少96B容器请求，仍两份payload |
| read wrapped k128/512KiB | 3→2 | 1048672→1048576 | 同上 |
| owned front/back/middle | 1→1 | 32→32 | 普通borrowed值仍只需一次32B拷贝；没有分配改善 |
| owned wrapped k128/32KiB | **2→1** | **65536→32768** | 少一次32KiB分配与二次payload拷贝 |
| owned wrapped k128/512KiB | **2→1** | **1048576→524288** | 少一次512KiB分配与二次payload拷贝 |

所有这些分配case的realloc均为0。Owned收益是把已经materialize的Cow::Owned移动给调用者；不是让不连续原始存储突然无拷贝地成为Vec。普通contiguous返回仍在guard结束前复制，因而请求量不变。

原始文件：`runs/read-native-allocation.jsonl`、`runs/owned-native-allocation.jsonl`。

read阶段Native RSS多数上升约1%–5%；owned阶段多下降约1%–3%，个别例外。TCP PSS变化没有一致方向。此次分配证据不等于已证明全进程常驻占用改善。

## AA边界与后续最小范围

总共10个性能AA panel，其中read-native-list有5/72指标检查不合格，owned-native-list-owned有1/30不合格；其余8个panel全部合格。具体不合格case已在上述段落保留，不能以整个panel标签抹去其余case，也不能把它们当作全部通过。

建议下一步限定为：

1. 定位read候选导致的一般SET/mixed50与left-range代价，并对middle k128的Native/TCP共同退化检查遍历路径。这里不能从数据直接认定是源码分支、内联、代码布局或某个平台状态，需要具体实现或产物证据。
2. Owned保留移走Cow::Owned的思路，先消除普通front/back增加的固定开销；回归检查同时带一个32KiB与一个512KiB选中wrapped值，避免修复普通读时丢掉已证实的大值收益。
3. 最终对ab91与最终候选做直接相邻对照，最少覆盖front/back、middle128、left/right跳过、SET/mixed50和真实选中wrapped值。已完成的大矩阵不需要原样重做，已有不利记录永久保留。
4. 若A先纳入实验集，应明确其仍为候选；现有两head不能以“端到端无实质回退/Pareto已达成”结论直接批准。CI与语义验证通过不替代上述性能阻断点。

本报告没有自动接受/拒绝机器规则；上述暂缓建议针对实测的具体负面，而不是未观测的假设风险。
