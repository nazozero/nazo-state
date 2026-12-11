# 会话 G：TopK Cow 原轮交付

**决定：HOLD，不集成，不运行剩余 28 格，也不重跑筛选。**

原始 run 48827945290 / artifact 16550206027 的首次独立复算通过 201,557 项断言。10 格 A/A 与 10 格 A/B 均完整可判，所有样本/时间/P99 门通过，没有越门退化、未知指标、功能失败或审计错误。停止原因是 wide borrowed 主机制未跨预注册收益门。

## 主收益门

| 指标 | 实际候选/基线 | 实际改善 | 原门 | 距原门差额 |
|---|---:|---:|---:|---:|
| 吞吐 | 1.047573870805 | 4.757387% | > +5% | 0.242613 个百分点 |
| CPU / 命令 | 0.954596503667 | 4.540350% | > 5% 降低 | 0.459650 个百分点 |
| P99 | 0.886961469791 | 11.303853% | > 15% 降低 | 3.696147 个百分点 |

门使用严格不等式；这次数据不作四舍五入改判。PSS 等其他有利变化完整保留，但不会替换已冻结的吞吐、CPU、P99 主收益条件。

## 完整 10 格 A/A 与 A/B

下表均为候选 / 基线六对中位数。每格 A/A 通过、A/B 有效，各阶段 12 条原始观测。

| 格 | AA 吞吐 / CPU / P99 / RSS / PSS | AB 吞吐 / CPU / P99 / RSS / PSS |
|---|---|---|
| native / memory / topk-collision-small | 1.020562 / 0.979974 / 0.977790 / 0.995843 / 0.994966 | 1.025915 / 0.974746 / 0.993764 / 0.955192 / 0.939898 |
| native / memory / topk-matched | 0.998489 / 1.001500 / 1.019080 / 0.994477 / 0.992003 | 0.990365 / 1.009756 / 1.028654 / 0.962455 / 0.937132 |
| commands / memory / topk-collision-small | 0.997909 / 1.002130 / 1.012731 / 1.003433 / 1.002102 | 1.011963 / 0.988240 / 1.006370 / 1.017989 / 1.018383 |
| commands / memory / topk-matched | 1.004231 / 0.995721 / 0.992772 / 0.970126 / 0.964777 | 0.990180 / 1.009913 / 1.035549 / 1.019580 / 1.024179 |
| native / sync / topk-decay-one | 1.002084 / 0.987900 / 1.012105 / 1.000628 / 1.000359 | 0.995462 / 0.992982 / 0.995282 / 0.984971 / 0.976962 |
| tcp / sync / topk-collision-high | 0.994034 / 0.985630 / 1.001607 / 1.004311 / 1.005941 | 1.011209 / 0.989644 / 0.988973 / 1.000000 / 1.002829 |
| native / memory / kv-get | 0.994790 / 1.005257 / 1.085586 / 1.004829 / 1.010226 | 1.000983 / 0.999023 / 0.962500 / 0.957527 / 0.933780 |
| native / memory / kv-set | 0.999216 / 1.000778 / 1.019157 / 0.996223 / 0.992238 | 0.998106 / 1.001097 / 1.001923 / 0.954871 / 0.935727 |
| mechanism-native / memory / topk-cow-wide-borrowed | 1.001567 / 0.998460 / 0.999941 / 0.986321 / 0.980655 | 1.047574 / 0.954597 / 0.886961 / 0.958619 / 0.928830 |
| mechanism-owned / memory / topk-cow-direct-owned | 1.023113 / 0.977506 / 1.000000 / 1.004793 / 1.000558 | 0.990554 / 1.009539 / 1.051853 / 0.975064 / 0.946849 |

## 所有方向不利、尚未越门的项

| 格 | 指标 | 候选 / 基线 | 变化 | 不利方向配对数 |
|---|---|---:|---:|---:|
| native / memory / topk-matched | commands_per_second | 0.990364860 | -0.963514% | 4/6 |
| native / memory / topk-matched | cpu_ns_per_command | 1.009755888 | +0.975589% | 4/6 |
| native / memory / topk-matched | p99_us | 1.028653949 | +2.865395% | 6/6 |
| commands / memory / topk-collision-small | p99_us | 1.006370262 | +0.637026% | 3/6 |
| commands / memory / topk-collision-small | rss_kib | 1.017988982 | +1.798898% | 4/6 |
| commands / memory / topk-collision-small | pss_kib | 1.018383182 | +1.838318% | 4/6 |
| commands / memory / topk-matched | commands_per_second | 0.990180497 | -0.981950% | 5/6 |
| commands / memory / topk-matched | cpu_ns_per_command | 1.009912814 | +0.991281% | 5/6 |
| commands / memory / topk-matched | p99_us | 1.035548592 | +3.554859% | 4/6 |
| commands / memory / topk-matched | rss_kib | 1.019580469 | +1.958047% | 4/6 |
| commands / memory / topk-matched | pss_kib | 1.024179165 | +2.417917% | 5/6 |
| native / sync / topk-decay-one | commands_per_second | 0.995462244 | -0.453776% | 4/6 |
| tcp / sync / topk-collision-high | pss_kib | 1.002829180 | +0.282918% | 4/6 |
| native / memory / kv-set | commands_per_second | 0.998105668 | -0.189433% | 4/6 |
| native / memory / kv-set | cpu_ns_per_command | 1.001096943 | +0.109694% | 4/6 |
| native / memory / kv-set | p99_us | 1.001923077 | +0.192308% | 3/6 |
| mechanism-owned / memory / topk-cow-direct-owned | commands_per_second | 0.990553729 | -0.944627% | 6/6 |
| mechanism-owned / memory / topk-cow-direct-owned | cpu_ns_per_command | 1.009539078 | +0.953908% | 5/6 |
| mechanism-owned / memory / topk-cow-direct-owned | p99_us | 1.051853188 | +5.185319% | 6/6 |

所有原始配对、绝对值及直方图仍在首次完整报告和原 artifact 中；本表不删除幅度较小的不利项。

## 证据与范围

- 2 臂各 264 项实际补充完整状态自检，共 528 项。48 个补充测量窗逐一核初始/最终编码、冻结父重放、独立字节构造、完整 64 位 RNG、操作计数和全部直方图。
- 48 个持久化测量重开；另外 12 个通用持久化控制严格区分两臂、6 种 surface/mode、setup→verify、完整快照及实际命令。
- 10 个逻辑 ELF 身份映射到 9 个实际 ELF body，每个唯一 body 独立完整散列一次；1,814 个原 ZIP 成员 CRC 全覆盖。
- 普通 TopK 计时格验证每次 eviction 回复和最终计数；完整编码/RNG 父重放属于两补充格，通用重开另列。Owned 格仅测保留对象的 add。
- 本轮 profile 四参数为 O3 / LTO off / debug 0 / CGU128，Rust 1.100.0、完整 features、2 jobs；没有默认服务 CGU1 性能结论。TCP CPU 为服务进程；没有全线程分配归因、客户端 CPU、网络字节成本或断电恢复证明。

## 精确身份与复算

- baseline：`6f3e7a0807aafeb78c6c3f14b57a4218d0695649`；candidate：`7529fb48c9a787aeac1809adf4234bb0f0e5631d`。
- study：`7bebb3cc3c2371602341802437f131cb05daaa2a`；公开 verifier 冻结 results commit：`6fb158451777ca12d64cd41826b0f0ccaad0984d`。
- 原包：`/workspace/scratch/024e410a9d99/g-results/session-g-topk-cow-48827945290-1.zip`，75,935,623 B，SHA256 `699bf1d4d50ec534b4a2dc0a0e0662ebc41ecad8108af1db447076f597820243`。
- 首审 report：`/workspace/scratch/024e410a9d99/g-results/topk-cow-preparation/offline-review-first.json`，SHA256 `657a0eb226e1b3ec9390878eea924eccaea7b34114bf034047821f9b62de087b`。
- 首审 log：`/workspace/scratch/024e410a9d99/g-results/topk-cow-preparation/offline-review-first.log`，SHA256 `e4b66bd462d578a18f3542c68a93060b34fe0c47fb0f5803d69c882aabb5400d`。
- verifier：SHA256 `33d63d825b9d5eae3598ae2cdf57f7de939fa173b5ffd0a05ad772fe331023df`；1200 synthetic self-check 已在真实读取前完成，独立二审收据 `caf0d6f1619654e7a592ad479b977029854f938967f69ed89881d80b5be56202`。

复算命令使用新的输出路径；原数据和首次报告不会被覆盖：

```bash
taskset -c 6-8 python3 /workspace/scratch/024e410a9d99/g-results/topk-cow-preparation/cow_verify.py --artifact /workspace/scratch/024e410a9d99/g-results/session-g-topk-cow-48827945290-1.zip --artifact-sha256 699bf1d4d50ec534b4a2dc0a0e0662ebc41ecad8108af1db447076f597820243 --artifact-bytes 75935623 --artifact-id 16550206027 --run-id 48827945290 --study-sha 7bebb3cc3c2371602341802437f131cb05daaa2a --repo /workspace/scratch/024e410a9d99/nazo-state-g --output /workspace/scratch/024e410a9d99/g-results/topk-cow-preparation/offline-review-independent-new-path.json
```

本轮已经按冻结合同结束。源码正确性候选、结构性 Cow 结果和本次完整负面决策均可追溯；没有新增 TopK 研究或性能扩展任务。
