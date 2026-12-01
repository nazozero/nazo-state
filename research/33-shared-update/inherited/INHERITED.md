# #33 恢复记录与 U13 原始数据复算

生产对照为 af3f425c13d345e168eddb91dec60ee53baee237。以下只读接收历史源、检查点与原始记录。新增数字均来自原始记录的重新配对，历史实验未重跑。

## 并发研究的有效边界

| 历轮 | 已确认的成果与本轮边界 |
|---|---|
| R4–R5 | 固定 footprint、单写者、无 packed-word ABA 时有 release-prefix 证明。实际地址行数和写入次数不能互代。C1–C4 保留原生所有权、析构、快照及支持集边界；整视图条件提交中不同写者仍可能有共同前提。公开单键计数不采用整视图条件提交。[R4](https://github.com/nazozero/nazo-state/commit/f0c662d9da699985c03b158c7d0ae39c21e8d9f7) · [R5](https://github.com/nazozero/nazo-state/commit/94f52885509d9a7ae08798ee3c8f7d790ca2bac7) |
| R6–R7 | 444 个 R6 进程保留 Scoped、Projected、Inline 的纯读收益与混合反例。R7 的 390 个进程支持保留 Baseline，条件插入的两个拒绝对象移出锁后同步析构。减少 guard 分配的先前方案未通过热点 pair。[R6](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7256432317) · [R7](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7257887725) |
| R8–R9 | R8 的逆序释放改善多个热点多键条件，独立键尾部有反例。R9 的一次释放已持前缀通过 futex 进展对照，fallback 仍可能再次持前缀。330 项正式进程不足以接受该默认。单键 update 不获取第二把 guard。[R8](https://github.com/nazozero/nazo-state/commit/59527a8b240287a2d679ae6d805c5463b75e9806) · [R9](https://github.com/nazozero/nazo-state/commit/4be945cf1aa7582beda3d85eb3cf57524eda709a) |
| R10 | 192 个进程、24.96 亿次调用；显式 read_many 的 67 行未过普通混合 gate。FnOnce 条件回调在可升级读下观察到期前值，若在升级期间允许其他操作读到过期、再发布旧前提的更新，会失去线性化点。普通读没有全局事务准入。[P10 最终报告](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7268299911) |
| P11 / P2 | #66 共享分片始终第一个获取，不能用私有前缀解释这一组。P2 仅在成功 durable 修改完成发布后公平交接，共同分片两键事务的 P99.9 降低，但 CPU/op 为基线 1.204 倍，吞吐为 0.905 倍。普通内存对照的公平释放编译期关闭。[#66](https://github.com/nazozero/nazo-state/issues/66) · [P2 交接](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7298667540) · [F 独立源码审阅](https://github.com/nazozero/nazo-state/blob/72ad24732422f5c180f4133f5d61220ea9541e38/research/42-cost-isolation/P2_AUDIT.md) |

**P2 原件在本次工作区可以读取。** 本次重新确认原 Git 仓库中存在提交 `97645a6f66e83ff96dd7a80f7abf6a69e40583ad`、树 `cb92884caffb70bc92e522e51a55a7738e65b23b`，本地分支 `research/33-durable-admission-after66`。包为 48,263,576 B，SHA-256 `661325ee11e527452223a0dca194a99652763afec49caf110cd8f0e6acaff5f6`，与原提交中的清单一致。原解包目录的 964 项 SHA-256 全部通过。初次恢复查询时，GitHub 对该 SHA 返回 422，该原分支查询无结果。原件位置与独立复核命令如下。

```sh
git -C /workspace/scratch/f544ad601d78/nazo-state show -s --format='%H %T' 97645a6f
(cd /workspace/scratch/f544ad601d78/nazo-state/deliverables && sha256sum -c 33-durable-admission-evidence.tar.gz.sha256)
(cd /workspace/scratch/f544ad601d78/nazo-33-evidence-final && sha256sum --quiet -c SHA256SUMS)
```

#66 的原始独立实验记录的是 S1/S2 和基线。PR #68 归档 S3/S4，PR #69 交付 A2。F 的 P2 审计独立核对了四个本地源码文件并明确标记引用的历史实验数值。P2 的独立确认、先持久化再发布、已观察依赖及精确 TTL 边界继续有效。[S3/S4](https://github.com/nazozero/nazo-state/pull/68) · [A2](https://github.com/nazozero/nazo-state/pull/69)

F 的 21e93bc9 将普通操作的工作量、此前访问的具体表及端到端成本分开。相同独立预读流以目标表或另一张表为目标，可以改变随后短程的 CPU/op；加上预热的全程成本可能上升。第二环境单键短读 Nazo/Kevy 线程 CPU 比 1.108，长 80/20 则为吞吐 1.098、CPU 0.867。保留默认安全哈希、原生借用、多键合同、热身和析构的完整执行成本核算。[F 检查点](https://github.com/nazozero/nazo-state/blob/21e93bc92a475225f3ee62fd912637cc0e1ce19c/research/42-application-boundary/CHECKPOINT.md)

## U13 四轮复算

运行 `python3 reanalyze_u13.py`。输入 `u13-results.csv` 逐字节复制 U13 固定源，SHA-256 为 `289b622ded13447e660aaf60a278fb316762e8b8e709585b499524c54744edeb`，与上游清单独立比对。程序验证 54 条行数、48 条性能记录组成的完整面板、种子、工作量及抽样数。输出 `u13-contrasts.csv` 的 45 行保留各轮原始比值、方向、分子分母各自中位数及其比值、逐轮比值中位数。以下的“配对”按原轮号，两个引擎各起进程；同一 engine 的归属切换在同进程同表内。[原 CSV](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/results.csv) · [原命令和次序](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/run.py) · [原校验和](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/SHA256SUMS)

| 访问安排 | Nazo / Kevy 各自吞吐中位 M/s | 同轮 Nazo/Kevy 四个吞吐比 | 同轮比值中位 | Nazo 吞吐较高 | 同轮 CPU/op 比中位 | 同轮抽样 API P99.9 比中位（Nazo 较低轮数） |
|---|---|---|---:|---:|---:|---:|
| 各占一键 | 130.60 / 40.38 | 2.856, 2.597, 2.508, 5.603 | 2.726 | 4/4 | 0.345 | 0.819（3/4） |
| 轮转同起点 | 11.57 / 18.03 | 1.117, 0.436, 0.907, 1.033 | 0.970 | 2/4 | 1.149 | 0.552（3/4） |
| 轮转错起点 | 15.30 / 17.81 | 1.410, 0.413, 1.239, 1.103 | 1.171 | 3/4 | 0.858 | 0.614（4/4） |

同轮先在各引擎内计算“共享 / 独占”，再计算两引擎该比值之比。同起点的吞吐相对变化为 0.391、0.168、0.362、0.184，中位 0.273；CPU/op 相对变化中位 3.819，四轮均大于 1。错起点的吞吐相对变化中位 0.345，四轮均小于 1；CPU/op 相对变化中位 3.220，四轮均大于 1。两端均因轮转丢失吞吐，Nazo 在四个已测配对中对归属变化更敏感。该比较保留实际差幅，只有四个 guest 重复，不能估计总体胜率或持续吞吐保证。

U 的独立抽样（每个 16 操作块随机一笔）在同起点给出 API P95/P99/P99.9 中位分别为 Nazo 0.526/1.091/8.593 µs、Kevy 0.521/0.957/13.540 µs。P95、P99 的方向各为两升两降。吞吐来自无逐笔计时的固定工作量。U 未记录每次共享 shard、持有者交接、缓存一致性事件或四键运行的 RSS/PSS。该组不能分解等待、核心间所有权传递或各自字节成本；也没有外部到达时间与排队样本。另一种起点已由 U 测过，不能视作新的机制干预。[U13 设计及源码](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/README.md)
