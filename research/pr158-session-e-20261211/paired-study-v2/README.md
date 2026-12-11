# 会话 E：首轮正式配对研究的可复算证据包

这是对**已经执行的首轮研究**的归档与独立复算，没有重跑性能实验。
原研究总体结果是 **failed**：KNN 面板完成，随后 JSON A/A 的普通 TCP KV
CPU/op 有效性门失败；JSON A/B、Vector 和 refresh 均未执行。
本包的离线校验成功不改变这个原始状态。

- 研究源码：`860f8998eb295bb94462a4354b333acdac435b23`。
- [完整 Actions run 48764031798 / attempt 1](https://github.com/nazozero/nazo-state/actions/runs/48764031798/attempts/1)。
- [完整原始 artifact 16511959409](https://github.com/nazozero/nazo-state/actions/runs/48764031798/artifacts/16511959409)。
- 原始 ZIP：3,050,998 bytes，SHA256
  `14527815d7a30ec5d2e4f1701bbea9d90cd71a6e92a461b33943af765b7a2c99`。
- 本包普通 DEFLATE ZIP：2,680,456 bytes，SHA256
  `c68c94bcf7f97debb68d4711c92888ec828bffd3efdc7ee6050fd7579972bf73`。
  保留全部原始样本及前后 source manifest，因而超过 1 MB 的体积偏好；没有以删样本换取体积。

## 离线复算

只需要 Python 3.11+ 标准库。不启动 Cargo、rustc、服务、负载或原 harness；
不能用 `python -O` 跳过断言。输出目录必须尚不存在。

```bash
cd research/pr158-session-e-20261211/paired-study-v2
python3 review/verify.py --output /tmp/nazo-e-first-study-review
```

入口先校验 ZIP SHA 与 ZIP 内逐文件清单，再解压到新目录，核对全部 308 次
原始运行的 stdout/stderr、屏障、histogram、CPU tick、内存及 schedule，
复算 A/A、A/B 和 cluster。若还持有完整原 ZIP，可附加
`--source-zip /path/to/original-artifact.zip` 再次校验其 SHA。

生成的 `analysis/recomputed.json` 保留每对原始指标、比值、绝对值、范围和身份，
`analysis/cluster-recomputed.json` 保留独立命令重放结果，
`analysis/summary.json` 必须等于 [review/expected-summary.json](review/expected-summary.json)。
退出 0 表示**离线证据一致**，不表示原性能研究通过。

[review/recompute.py](review/recompute.py) 和
[review/recompute_cluster.py](review/recompute_cluster.py) 复用先前独立审查的算法；
这里只增加可移植路径、JSON/early A/A 范围和完整包入口，没有改用原统计 summary
作为 oracle。原 `paired-summary.json` 仍按原字节保存。
[review/pack_bundle.py](review/pack_bundle.py) 可从完整原 ZIP 及其解压目录重建同一普通 ZIP；
打包时逐一确认所有原文件与原 ZIP 字节相同。

## 保存范围与省略项

ZIP 内 `FILE-SHA256.json` 列出每个 payload 文件的路径、字节数和 SHA256。
清单自身由外部 ZIP SHA 覆盖；`PROVENANCE.json` 记录来源和每个省略文件的原 SHA。
**954 个原文件保持原字节**，原路径置于 `evidence/`：

- 全部七个 `runs/` 目录：308 次运行、所有 JSONL、完整 histogram、stdout/stderr、
  identity、schedule 和原 paired-summary。
- 全部 cluster manifests、comparisons、每次运行 result、query observations
  及三个节点各自的原 stdout/stderr。
- 全部 configs、plans、declaration、result、resolved cases 和各清单。
- baseline/KNN/JSON 三套 build/driver identities、Cargo JSON、原始编译命令记录、
  前后 source manifests、完整 tracked-file SHA，以及**原 artifact 的 frozen harness**。
  没有替换成后来添加 hooks 的研究源码。

仅省略 9 个编译流文件，精确路径/大小/SHA 见 ZIP 的 `PROVENANCE.json`：

1. `builds/{baseline,knn,json}/cargo.stderr`：三份 verbose 编译诊断流。
2. 对应 `commands/{010-cargo-baseline,026-cargo-knn,043-cargo-json}/stderr`：上述三份流的重复副本。
3. 同三个命令目录的 `stdout`：其字节已原样保留在各自 `builds/<role>/cargo.jsonl`。

Cargo/rustc 版本输出、所有 driver 日志和 JSON AA 失败命令的 stderr 均保留。
大型 ELF、target、依赖 CAS/rlib 字节**原 artifact 就未收录**；这里只能核对其记录哈希，
不能声称重新哈希缺席的二进制。Cluster 额外保存了各实际进程 `/proc/PID/exe` 哈希记录。

| 原执行阶段 | 原始运行数 | 原状态 |
|---|---:|---|
| baseline preflight | 26 | 通过，仅功能性预检 |
| baseline early A/A | 36 | 通过 |
| KNN preflight | 26 | 通过，仅功能性预检 |
| KNN A/A | 60 | 10 格 × 3 对，全部原门通过 |
| KNN A/B | 80 | 10 格 × 4 对，完整正确的配对数据 |
| JSON preflight | 26 | 通过，仅功能性预检 |
| JSON A/A | 54 | 9 格 × 3 对；1 个 metric gate 失败 |
| **合计** | **308** | **保留原 failed 状态** |

另有 32 格 parent-alias 和 80 格 parent/candidate cluster 比较，分别对应 64 和
288 条实际验证查询回复，不混入性能运行数。Plans 存在不表示对应阶段已经执行。

## 冻结身份与统计规则

| 角色 | 完整 commit | 完整 tree |
|---|---|---|
| Baseline | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| KNN | `1395340ae7d4c9235f27a489a42c68c9feec4766` | `1560c8fd012ad41a0f1f6000dc2d154400af66f4` |
| JSON（仅构建/预检，未进入 A/B） | `7f65b24ea6a9fffc1456b3972470570995577a36` | `3d40300bdb2129abf56a0670b90286d96bae8337` |

实际 Cargo JSON 校验为共同 Rust 1.100.0、O3、LTO off、debug 0、CGU 128、jobs 2；
两方均在同一绝对 source worktree 构建后冻结。Core features 为
`fixed-clock json key-watch persistence probabilistic search timeseries vector`；
旧 server default 闭包为 `default probabilistic sentinel timeseries vector`，
该旧版本的 JSON/Search 服务能力尚未按 server feature 拆出。

A/A 每次 1 秒、3 对；A/B 每次 1.5 秒、4 对。统计是**每格成对比值的中位数**，
保留所有配对，不删点、不截尾、不扣 A/A 偏差。A/A 原门为吞吐和 CPU/op
`[0.95,1.05]`、P99 `[0.85,1.15]`，均含端点。A/B 没有预声明性能接受门；
其 `passed` 只表示完整且逐回复验证的配对数据。

## 全部十格 KNN A/B

下表均为 candidate/baseline 成对比值中位数。吞吐越大越好，其他指标越小越好。
RSS/PSS 是 measured 屏障后的进程快照；TCP CPU/内存主列仅为 server。

| 场景 | 吞吐 | CPU/op | P99† | RSS | PSS |
|---|---:|---:|---:|---:|---:|
| Hash 4096×16, k10, Native | 4.25097 | 0.23450 | 0.21207 | 0.99706 | 0.99518 |
| Hash 2048×128, k10, Native | 2.17519 | 0.45733 | 0.45288 | 0.98564 | 0.98348 |
| JSON 2048×16, k10, Native | 2.98917 | 0.33604 | 0.34322 | 0.96879 | 0.96673 |
| Hash 1024×16, k1023, Native | 1.32801 | 0.75387 | 0.74216 | 0.97129 | 0.96320 |
| Hash 4096×16, k10, Embedded | 3.35375 | 0.29802 | 0.28806 | 0.99674 | 0.99603 |
| Hash 4096×16, k10, TCP | 3.16097 | 0.31217 | 0.29719 | 1.00889 | 1.00871 |
| JSON 2048×16, k10, TCP | 2.18533 | 0.44733 | 0.46779 | 1.00109 | 1.00125 |
| **普通 KV Native** | **0.98818** | **1.01196** | **1.14444** | 1.00001 | 1.00309 |
| 普通 KV Embedded | 1.00377 | 0.99625 | 0.95876 | 0.99433 | 0.99265 |
| 普通 KV TCP | 1.01840 | 0.96470 | 0.97318 | 0.93284 | 0.92080 |

七格 KNN 的全部 28 对都提高吞吐。TCP 加入独立客户端 CPU 后，Hash/JSON 总 CPU/op
比值分别为 0.31857/0.45664；没有把客户端成本从证据中隐藏。近 N 的有效范围仅是
这一个 `k=n-1` Native/Hash 格，不代表已测 `k=n`、`k>n` 或其他近 N 组合。

† **全部 KNN 单次 AB 运行少于 10,000 次操作**，约 1,000–6,736 次。
表内 KNN P99 只是原始经验分位数诊断，不能宣称稳定尾延迟改善；10,000 也不是
置信度保证。Histogram 给出桶上下界，不是精确延迟或置信区间。

普通 Native KV 每次约 942 万–970 万次操作，其反面控制不能用上述样本不足解释。
四对吞吐比均低于 1；P99 分别为 **170→161、180→220、150→160、161→210 ns**。
候选后执行的两对升幅较大，A/A 也显示顺序敏感迹象，但现有记录不能证明是噪声，
也不能确定归因于算法。因此接受有限 KNN 吞吐/CPU 收益证据，继续保留分支用于集成验证；
**普通路径不退化、全指标帕累托、稳定 P99 的最终采用结论仍保留**。

## 全部九格 JSON A/A：保留原失败

这些都是 **baseline_b/baseline_a**，不是 JSON candidate/baseline。
JSON 候选的功能预检通过，但该 A/A 失败后从未进入 A/B。

| 场景 | 吞吐 | CPU/op | P99 | 原三指标门 |
|---|---:|---:|---:|---|
| json-select-native | 1.001298 | 0.998806 | 0.998765 | 通过 |
| json-read-native | 1.000492 | 1.000000 | 1.006554 | 通过 |
| json-write-native | 1.000178 | 1.000000 | 0.997378 | 通过 |
| json-read-embedded | 0.999738 | 1.000000 | 0.996655 | 通过 |
| json-read-tcp | 0.992176 | 1.007163 | 0.991899 | 通过 |
| json-write-tcp | 0.987990 | 1.011758 | 1.011541 | 通过 |
| plain-kv-native | 0.975055 | 1.025582 | 1.055901 | 通过 |
| plain-kv-embedded | 0.997269 | 1.002740 | 1.013680 | 通过 |
| **plain-kv-tcp** | 1.048773 | **0.922750** | 0.967692 | **CPU/op 失败** |

唯一失败值为 `0.9227498813282976`，低于原下限 0.95。值下降仍然违反同二进制
有效性门，不能转述成候选收益。JSON AB、Vector/refresh 构建和各自 AA/AB
**没有执行**；不能用配置、生成的 plans 或后续独立研究补成首轮结果。

## Cluster 的已验证范围

独立复算从实际 HSET/JSON.SET/DEL 重建模型与 sequence，解析 wire 查询和 typed RESP，
未导入原 harness oracle。FLAT 按各节点 `(distance,sequence,key)` 局部截断，
再按 coordinator `(distance,key)` 合并截断，保留局部 tie 反例。

- parent-alias：RESP2、Hash/JSON、16 个 FLAT case，共 32 格、64 条查询回复。
- parent/candidate：RESP2/3、Hash/JSON，64 格 FLAT exact 和 16 格 HNSW observed-equivalence，
  共 288 条查询回复；三种 coordinator 都有实际请求。
- 覆盖同文档多向量最小距离、K=0/1/3/9/12、过滤、radius 边界/分页、第二个 query、
  同距离更新、delete/reinsert 的 sequence 变化。K=0 在此 wire parser 中返回成功空结果。

范围是三台 Memory primary、每 source 九个文档、DIM2/FLOAT32/L2。
小整数坐标的整数平方和与这里的逐步 binary32 计算精确相同。
HNSW 的 EF/window64 小数据结果只有字段有效性和观测等价：每 protocol 两次父版建图、
一次候选建图，每图每 case 两次查询，**不保证全局召回或任意随机图的精确结果**。
没有 Vamana、非有限值、其他 metric/precision、大数据、并发写、重启或持久化恢复证据。
RESP map/set 经原 helper 规范化，hit 数组顺序保留；距离是 wire 数值，不是内部位模式。

## 解释限制

性能场景是同 host 的有限 FP32/L2/FLAT 八条固定 query，无计时内 KNN 更新。
Native 的期待全排序结果预生成于计时外，计时内包含完整结果比较、digest 与结果释放；
其 sequence 期待值来自 committed index metadata，因此不独立证明 sequence 分配。
服务 `NOCONTENT + SORTBY distance ASC` 验证计数和有序 key，不返回距离值；
Native 验证距离位模式。TCP 是单 client、P1、closed-loop，不能作为并发容量或开放负载结论。

Native/Embedded CPU 包含驱动及验证；TCP 保留 server 与 client 两套计数。
CPU 取 100 Hz process ticks，含有限屏障/报告成本。内存包含驱动、存储、索引和分配器保留页，
不是峰值或纯容器内存。Hash TCP 的约 0.9% RSS/PSS 增长必须保留。
一台 4-vCPU EPYC 9V74 VM，没有每核固定或其他租户隔离证明；四对 AB 不是置信区间。
本包不合并后续 continuation、Box field、capability handoff 或其他会话的实验。
