# 有前驱见证的单库多 WAL

**四调用者 4 KiB 已有真实突破，八调用者及跨历史恢复仍限制采用。** 生产参照 726dd6b3，完整 Memory 引擎 63c27c6d；完整实测 V2 为 f950cc7c。V1 从 726dd6b3 应用 ../worker-binding/worker-wal-minimal.patch。V1 和 V2 在同一主机以同一驱动编译。V2、单 WAL 与官方 Kevy 在同一 ELF 内选择，公开 API 正常写入不同内容并重开验证。所有进程仍用 256 个业务分片。四路 V2 在每帧 CRC 保护内添加 32 B 前驱见证，沿用全局序号，独立 ACK；无新增同步步骤。四文件之前的状态无法用该模型抵御任意跨历史旧文件拼接。[源与合同](https://github.com/nazozero/nazo-state/tree/f950cc7) · [18 个独立故障场景](../../engine-kevy/witness-qa/README.md)

## V2 / 官方 Kevy Embedded 7.0.0 Always

EPYC 的 326 个短进程全部正常结束，共 2,238,400 次计量操作。每次关闭重开核对 512 个完整值。八轮顺序平衡；CPU、RSS、PSS、吞吐来自不逐笔计时的进程。混合操作的尾部分读写，两者分别观察。下表的 P95/P99 属于写角色。短窗样本不足的 P99.9 留空。吞吐比越大越好，其余越小越好。

| 工作 | 吞吐 | CPU/op | RSS | PSS | 写 P95 | 写 P99 | 写 P99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 调用者，4 KiB 覆盖 | 1.163 | 0.681 | 0.774 | 0.745 | 0.802 | 0.881 | — |
| 4 调用者，4 KiB 覆盖 | 1.105 | 0.812 | 0.784 | 0.755 | 0.979 | 1.005 | — |
| 8 调用者，4 KiB 覆盖 | 0.634 | 0.948 | 0.793 | 0.761 | 1.654 | 1.564 | — |
| 4 调用者，64 B 80/20 | 1.011 | 0.957 | 0.598 | 0.415 | 1.017 | 1.011 | — |
| 4 调用者，4 KiB 80/20 | 1.074 | 0.747 | 0.784 | 0.754 | 0.936 | 0.913 | — |

四调用者 4 KiB 的吞吐、CPU/op、RSS、PSS 都 8/8 有利；写 P99 为 1.005 倍，只有 4/8 有利。八调用者的吞吐和写 P95/P99 全部 8/8 不利。六个独立深样本进程另行各执行 100,000 次写。两轮的 V2 P99.9 分别为 **10.281 ms、11.010 ms**，官方为 **10.797 ms、12.780 ms**，单 WAL 为 **14.270 ms、15.770 ms**。V2 / 官方逐轮比的中位数为 **0.907**，单 WAL 为 **1.278**。每轮通过最低样本门，两个轮次尚不足以给出跨部署稳定性。前次 V1 在另一环境的独立深样本仍比官方慢。[成功路径全部七项、绝对值与范围](epyc/paired.csv)

原 RTE 同一计划中途关闭，未取回完整逐轮文件。其已观察进度不计入这些结果。这里使用新工作区从冻结源码重新构建，独立跑满 326 项。三台新容器为相同 CPU 型号；虚拟 overlay 没有物理掉电验证。Kevy 在成功写入时使用 Always 与 Strict 重放。Nazo 的 sync-before-publish 和 Kevy 错误路径的可见性仍有区别，成功覆盖与故障合同分列。[环境](epyc/host.json) · [PMU 和挂载](epyc/qualification.txt) · [实际 ELF](epyc/executed.txt) · [完整计划](epyc/plan.json.gz)

## 重放

在 ../../engine-kevy/epyc/run-sync.sh 的 staging 中放置 v1.tgz（726dd6b3，前缀 v1/）、v2.tgz（f950cc7，前缀 v2/）、panel.py 和 ../worker-binding/worker-wal-minimal.patch，v2 归档另含 research/parallel-batched。运行 `bash run-sync.sh STAGE`。使用 Rust 1.100.0、Edition 2024、原 Cargo.lock。取可用 CPU 列表，将 2×4 种平衡顺序及完整命令固定在计划后才开测。归档使用 `python3 reduce.py epyc/rounds.jsonl.gz epyc/paired.csv` 重算。已知 CRC、原子性及恢复错误反例均在相应源目录按单独计划执行。
