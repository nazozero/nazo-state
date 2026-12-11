# Session B — first pop / ring-skip study

This preserves the completed run 48764764701 at exact research commit `842b5bf`. The archive contains all 2,809 original text-artifact members under `raw/`, the independently recomputed tables under `analysis/`, the analyzer, interpretation rules and an individual SHA-256 manifest. No binary, dependency cache or raw store was part of the original artifact policy. Every current text receipt matched; omitted ELF bodies are not represented as locally reverified.

The following report describes this first experiment only. The ordinary Native range-k128 regression and the Sync sampling limitations remain open and are being investigated in an independent follow-up; later results must not rewrite this original record. `evidence-index.json` binds this archive to the original GitHub artifact ZIP.

To reproduce the analysis after extracting, run `python3 analyze_session_b_artifact.py raw --output new-analysis-directory`. No product executable or benchmark is run by that command.

# Session B 首轮 pop / ring-skip：真实 artifact 独立复算

原始 run：48764764701；job：149913526972。此报告使用实际下载的 artifact，没有新跑性能，也没有改写原始记录。

原 ZIP SHA-256：`0cde5a7b117900dc3f583f10f2dcc16dd8b16a77cbb9bd3d65d62dbefdd792ea`。

## 可确认的结论

Pop 改动在 Native 与 TCP Memory 的目标案例上有一致真实收益，普通 Native 控制未出现同级实质退化。Ring-skip 消除了跳过 wrapped 大值时的浪费，在两条链路收益很大；同时，普通 Native 中间 LRANGE 的 128 元素案例出现约 4.75% 吞吐下降、4.98% CPU 增加，应定向复验和处理，不能称全面无退化。

严格 Sync 正 pop 的吞吐及 P99 在此轮仍不确定。样本少、A/A 波动大，不能采用其中的有利数字或把不利数字丢弃。Write 的 128 元素正 pop 所有 cell 都因 WAL cap 在约 193–226ms 提前结束，需单独解释。

本轮只比较冻结 PR parent→pop→skip，不含 main 的直接性能对照，不能据此宣布 PR #158 的全部回退已经消除。

## 身份与复算完整性

| 角色 | Commit | Git tree |
| --- | --- | --- |
| baseline | 3207c15d75d926846fde6d3e368d4de81a4dca3d | c91a238e945668baa3a291efc6ee47609bcacc4b |
| pop | 9282c53e288455277cdcaee80ec9246690f9c3bf | 314b4dba5aea00605f5f5cb8b1f57aa0572b0999 |
| skip | ab91cbfbacecb87ceab32cf4c63e83002dab3a88 | 8e5f00e44b3cb30480d318313fb14091c094c679 |

实际三个构建同为 Rust 1.100.0、O3、LTO off、debug 0、CGU 128，完整默认服务的实际 core / service feature union 一致。不是默认 ThinLTO，也不与别的 runner 的绝对值混用。

独立脚本首次运行成功，无 schema 修复或失败后重跑：

- 22/22 panel 完整：10 A/A、10 A/B、2 分配诊断。
- 1,392/1,392 cell 齐全：1,380 性能、12 分配。
- 22/22 原 summary 与原冻结 summarize 函数逐值重算完全一致。
- 每个性能案例 AA 4 对、AB 6 对；AB/BA 分别 2/2 与 3/3。
- 184 个现存 receipt hash 匹配，完整性错误 0；426 个二进制/依赖等引用未随 artifact 提供，2 个外部工具链引用不在 artifact 内，均未冒称离线重新验证。
- 所有性能 CPU 对均没有 null 或零值；本轮 CPU 比值未触发零分母缺省。

完整结果见同目录 `analysis.json`、`case-metrics.csv`、`pairs.csv`、`receipt-integrity.json`。各数字都是 candidate / parent 的相邻配对中位比值，没有减 A/A、没有剔除 cell。

## Pop：Native 目标

正 pop 包含真实 ZADD 恢复与响应核对，每周期两命令。Zero 只调用 ZPOP 0，每周期一命令。

| 案例 | 吞吐比 | CPU/命令比 | 周期 P99 比 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| MIN k1 | 1.02990 | 0.97109 | 1.01160 | 5/6 |
| MIN k8 | 1.41664 | 0.70590 | 0.70929 | 6/6 |
| MIN k128 | 1.73556 | 0.57618 | 0.55892 | 6/6 |
| MIN k4096 | 3.34354 | 0.29907 | 0.30819 | 6/6 |
| MAX k1 | 1.05900 | 0.94428 | 0.95465 | 6/6 |
| MAX k8 | 1.47710 | 0.67705 | 0.70918 | 6/6 |
| MAX k128 | 1.67522 | 0.59707 | 0.58011 | 6/6 |
| MAX k4096 | 2.96984 | 0.33669 | 0.35502 | 6/6 |
| ZERO k1 | 1.33331 | 0.74999 | 0.62753 | 6/6 |
| ZERO k128 | 3.45459 | 0.28947 | 0.26958 | 6/6 |
| ZERO k4096 | 5.47860 | 0.18253 | 0.21342 | 6/6 |

所有上述 Native A/A 吞吐、CPU、P99 检查在事前界限内。MIN k4096 两臂吞吐中位数约 12,065→40,305 命令/s，周期 P99 中位数 191,487→59,391ns；两臂中位数仅作量级参考，表中比值仍按相邻对计算。

原始案例文件：`runs/pop-native-pop-ab.jsonl`、`runs/pop-native-pop-aa.jsonl`。

## Pop：TCP Memory 与持久化模式

TCP 正/零 pop 都是 P16 的 ZPOP + ZADD 周期，32 命令/批次。P99 为整批闭环上界，不能除以 32 得到逐命令 P99。

| Memory 案例 | 吞吐比 | 服务 CPU/命令比 | P16 P99 比 | 吞吐提高对数 |
| --- | ---: | ---: | ---: | ---: |
| MIN k8 | 1.07183 | 0.93325 | 0.95218 | 6/6 |
| MIN k128 | 1.33553 | 0.74571 | 0.78642 | 6/6 |
| MIN k4096 | 1.77235 | 0.56455 | 0.58573 | 6/6 |
| MAX k8 | 1.06963 | 0.93412 | 0.94563 | 6/6 |
| MAX k128 | 1.32465 | 0.75574 | 0.76741 | 6/6 |
| MAX k4096 | 1.67501 | 0.59771 | 0.61725 | 6/6 |
| ZERO k128 | 1.44810 | 0.68847 | 0.73192 | 6/6 |
| ZERO k4096 | 2.02423 | 0.49390 | 0.49415 | 6/6 |

Memory k1 MIN/MAX 吞吐仅 1.00619/1.00427，P99 为 1.00175/1.01531，保留为小效应结果。Memory A/A 全部通过且没有 tail limitation。最大 cardinality 的每 cell 仍有至少 200 个整批样本，未触发最低样本标记，但这不等于长期尾部稳定性验证。

Write k8 MIN/MAX 吞吐分别 1.03430/1.02853，CPU 0.96240/0.96674，P99 0.99559/0.95738；6/6 对吞吐更高且无 cap/sample 限制。Write k128 MIN/MAX 吞吐为 1.12539/1.10124，CPU 0.88674/0.89240，P99 0.92357/1.01084；所有 24 个 AB cell 均在 679 批次触发 cap，计时约 192.89–226.26ms，不能作完整 400ms 或可靠尾部证据。A/A 对应 P99 也因 cap 标不确定。

Sync 正 pop 四个案例的 AB 每 cell 仅 11–67 个 P16 样本：

| Sync 案例 | 吞吐比 | CPU比 | P99比 | 每 cell 样本范围 | 解释 |
| --- | ---: | ---: | ---: | ---: | --- |
| MIN k8 | 0.95932 | 0.95922 | 1.59366 | 30–67 | 保留负面；tail 样本不足 |
| MIN k128 | 1.01585 | 0.97948 | 1.22727 | 12–55 | AA 吞吐 1.1103、CPU 0.9362，超界 |
| MAX k8 | 1.02644 | 1.00689 | 0.72840 | 14–65 | AA 吞吐 1.1531，超界；tail 不足 |
| MAX k128 | 0.99185 | 0.99964 | 0.96666 | 11–48 | AA 吞吐 0.8578，超界；tail 不足 |

不能用 MAX k8 的有利 P99 或 MIN k8 的不利 P99 单独认定因果。Sync ZERO k128 为无变化周期，吞吐 1.41665，CPU 0.67228，P99 0.72923，不能用它替代真实 Sync 变更写入的证明。

原始目录：`runs/pop-tcp-memory-ab/`、`runs/pop-tcp-write-ab/`、`runs/pop-tcp-sync-ab/`，各自有邻近 `-aa` 目录。

## Ring-skip：目标收益与明确负面

八个 Native wrapped skip 目标全部 6/6 对吞吐更高、CPU更低，且 A/A 三指标全部合格：

- 32KiB：吞吐 4.017–4.272 倍，CPU 比 0.2341–0.2489，周期 P99 比 0.1864–0.2177。
- 512KiB：吞吐 54.301–57.273 倍，CPU 比 0.01746–0.01842，P99 比 0.00842–0.00947。

这来自避免为未返回的 wrapped 大值分配并复制 payload，不改变返回量。左侧 k128/512KiB 的两臂吞吐中位数为约 87,568→5,029,102 命令/s，周期 P99 中位数 19,263→161ns。

TCP Memory 的同类 32KiB 目标吞吐 1.406–1.424 倍，512KiB 为 7.601–7.745 倍，均 6/6 对提高。512KiB 的服务 CPU 比 0.1291–0.1318，P16 P99 比 0.1636–0.1691。Memory A/A 全部合格、没有 tail 限制。

Write / Sync 模式下列表计时区间全读：32KiB 吞吐 1.328–1.345 倍，512KiB 6.269–6.462 倍，全部 6/6 对更高。它们不构成 Sync 写入收益。Write 的 right k128/32KiB A/A P99 比 0.8448，略越过 0.85 下界；该案例 P99 归因须保留不确定，其他目标 A/A 对应指标合格。

### 不得被大值收益覆盖的普通控制

| 阶段 / 控制 | 吞吐比 | CPU比 | P99比 | 备注 |
| --- | ---: | ---: | ---: | --- |
| pop queue8 | 1.00610 | 0.99396 | 1.00737 | 小幅变化 |
| pop GET | 0.99891 | 1.00103 | 1.00000 | 小幅负面 |
| pop SET | 0.99459 | 1.00547 | 1.00000 | 小幅负面 |
| pop mixed50 | 1.00313 | 0.99685 | 1.00000 | 小幅变化 |
| skip 普通 LRANGE k8 | 1.00806 | 0.99085 | 0.88688 | 返回1个中间32B成员 |
| skip 普通 LRANGE k128 | **0.95251** | **1.04985** | **1.07913** | 吞吐5/6对下降、CPU5/6对增加；AA全部合格 |
| skip queue8 | 1.03879 | 0.96263 | 0.96354 | 吞吐5/6对提高 |
| skip GET | 1.00146 | 0.99852 | 1.00000 | 小幅变化 |
| skip SET | 1.00209 | 0.99794 | 1.00000 | 小幅变化 |
| skip mixed50 | **0.99416** | **1.00591** | **1.02619** | 6/6对吞吐下降、CPU增加，绝对幅度小 |

普通 Native LRANGE k128 的两臂吞吐中位数约 550,364→522,758/s；P99 中位数 1,775→1,911ns。TCP 普通 LRANGE k128 并未同步下降：Memory / Write / Sync 吞吐比分别 1.01307 / 1.02630 / 1.03294。因此必须定位 Native 遍历成本或代码生成等具体来源，不能从 TCP 掩盖情况推断不存在退化。

原始文件：`runs/skip-native-list-current-ab.jsonl`、`runs/skip-native-control-ab.jsonl`、`runs/pop-native-control-ab.jsonl`。

## 分配诊断：完整周期的实际差值

这是独立计数 ELF、每案例一对，未把诊断耗时当正常性能。

| 案例 | alloc/cycle | realloc/cycle | requested B/cycle | 差值 |
| --- | --- | --- | --- | --- |
| Pop MIN k1 | 5→4 | 0→0 | 170→164 | 少1 alloc/free；少6请求B |
| Pop MIN k4096 | 4→4 | 16→0 | 819224→360480 | 消除16次realloc；少458744请求B，约−56.0% |
| Pop MAX k4096 | 4→4 | 16→0 | 819224→360480 | 同上 |
| Pop ZERO k4096 | 1→0 | 15→0 | 458744→0 | 该完整周期临时分配/释放归零，解析仍保留 |
| Skip 普通 LRANGE k128 | 2→2 | 0→0 | 128→128 | 没有分配改进；吻合该负面需调查遍历成本 |
| Skip left k128/512KiB | 3→2 | 0→0 | 524416→128 | 少1 alloc/free，恰好少524288请求B |

原始文件：`runs/pop-native-allocation.jsonl`、`runs/skip-native-allocation.jsonl`。

RSS/PSS 没有一致下降。部分 Native 进程 RSS 反而升约1–4.7%；它包含代码映射、fixture与模型，不能据分配减少就声称常驻内存下降。此轮支持“减少临时请求量/重分配成本”，不支持“全进程RSS普遍更低”。

## 建议的最小定向后续

1. 优先对 skip 普通 Native LRANGE k128 复验和定位，同时保留 k8、一个 wrapped 大值、mixed50 作为控制。当前4.75%退化幅度与5/6方向一致，不应直接归入噪声；无需重跑整个矩阵。
2. Sync 正 pop若要声明无回退或收益，应另跑定向、较充分样本的配对。可保留原 P16 延长固定时长，并增加明确标注的 P1 独立案例；它们不能混成同一P99。仍需AA，不通过时继续保留不确定。
3. Write k128若需要完整400ms尾部结论，应在声明新的WAL预算后单独复验，保留原679批次cap记录。当前128MiB使两臂都在约0.2s退出；256MiB仍可能让更快一臂提前到cap，预算应按实测速率预先规划且记录。
4. Pop 可先作为有明确目标收益、一般控制小幅变化的候选交 A 结合语义/持久化门禁评估；不要附带“Sync吞吐已改善”或“全局RSS更低”的承诺。Skip 大值收益已证实，但普通Native读取负面应在最终无回退判断前解决。

所有建议均是后续动作建议，本离线分析没有自动采纳或拒绝改动，也没有提交/评论/推送。
