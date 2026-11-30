# U9 恢复入口

本轮固定有限计划 **84/84已完成**；没有待补跑的正式行。不要重跑旧U8，也不要把新记录补填为旧missing。结论：当前默认不采用U9 checkpoint候选；详见 [F交接](HANDOFF_TO_F.md) 与 [中文报告](REPORT.zh_CN.md)。

## 身份

- F8：`cb6b816923bd6f074599e7eda7afed3dea2df7d5`。
- U9冻结测量源：`03d81b36cfb2a50a06f1203fb84f7b0faf3116e4`；本地准备`b5d51f72e94a8eac814edb564441b734d215f22f`有相同tree。
- parent ELF：`84da695368d0fc3d4ace097d1eb0bebb10c0f11850ac7c071326e996ff49aa1c`。
- candidate ELF：`268493467668f7fc47e4cf33827cae1a79477a83e00f270732f8a736ec4f93d3`。
- Rust1.100.0；全部输入/命令在 [build receipt](results/build/receipt.json)。
- P9在审查切面为`ac4e5e838676e87426e218af969b6d25886b5979`；S9固定交付`3c2654717879c3f3565288e85cf4969f7d517790`，未安装其候选。

## 只复算已有证据

从仓库根目录执行（不启动引擎）：

```bash
python3 research/tail-stability-round9/summarize.py
python3 research/tail-stability-round9/analyze_trace.py --verify-tail research/tail-stability-round9/results/trace-analysis/u9-trace-control-nazo-r1
python3 research/tail-stability-round9/review_trace_modes.py
python3 research/tail-stability-round9/finalize_evidence.py --verify-only
```

summary读取无损gzip原收据，核验计划/ELF/配置/计数；输出84行、15个parent/candidate对和12个read/mixed20 CP/noCP对。split没有noCP控制。review_trace_modes用已保留全部P99-tail及直接前序重建联合尾部，不依赖完整CSV。它写出派生报告；若手工增补其生成的TRACE_JOINT_REVIEW，复算将恢复生成文本。

finalize的verify-only只核验已列文件和6份无损ledger，不需要测量ELF仍在磁盘。默认finalize模式用于本轮封存，要求原ELF及git对象可用，会重新核验源码/字节/计划并生成manifest。manifest不对自身做递归hash。GitHub发布提交和本地提交可能author不同、SHA不同，必须比对tree，不用新的报告提交冒称测量源。

## 证据边界

15份完整trace已经审查2,475,000行，紧凑包保留全部精确P99-tail及直接前序33,841行；其余完整CSV与大perf/ELF在临时工作目录，不作为永久交付承诺。P95及其他全体component分布不能单凭tail子集再证明。所有CSV原SHA和完整审查结果保留。

两次本地固定ELF profile实际执行，均未记录任何事件/样本；保留空perf容器和stderr，不能算成功profile。已有CI的同tree profile如有样本，是独立closed-loop memory负载，不是本地mixed20/CP归因。无需重跑以掩盖空结果。

源码正确性门、真实I/O门控与性能门独立。checkpoint release只去掉拥有bytes/journal后的I/O持锁，编码、排队写者和CP2仍可能阻塞。普通memory旧44ms唯一首因未恢复；没有在当前共享guest上证明物理独占、硬件PMU、持久化掉电或长期稳定SLO。

若未来有具体的新目标或新证据，另立新身份/有限计划；继续用既有`/tmp/nazo-state-round5-timing.lock`逐个完整setup→measurement→teardown合作，不能删除锁文件或终止其他任务。main未合并。
