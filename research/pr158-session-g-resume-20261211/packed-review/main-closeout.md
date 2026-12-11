# Session G — Native packed 实际独立复核结果

复核时间：2026-12-11T15:59:50.275837+00:00。首次完整运行 exit 0；**347,170 项检查、0 错误**。没有修正 verifier、删样、补跑或更改合同。原始首轮结果为 `independent-review.first.json`，stdout 为 `.first.log`。同一 heavy.lock 已在复核进程退出后释放。

## 证据通过与性能结论分开

4 套构建的实际 ELF、原 source/Cargo manifests 与完整文件哈希、干净 relocated Git source、features/profile 通过。30 个控制器命令全串行，全部构建结束后才进入兼容性和计时。DB7 的 28 个兼容用例含 54 条实际连接，4 个预期错误保留（legacy 两个大 LATEST 不可表示错误、TS-off 两个终止错误）。408 条答复 trace 全可解析；观察到 v1 marker 313、v2 marker 48、dxr1 容器 48。

## 固定 AA 门与未决格

| 面板 | workload | AA | 失败指标 |
|---|---|---|---|
| full | kv-get | 未通过，未运行 AB | client_cpu_ns_per_op |
| full | mget | 未通过，未运行 AB | requests_per_second, service_cpu_ns_per_op, client_cpu_ns_per_op, p99_us |
| full | mrange-aggregate | 未通过，未运行 AB | p99_us |
| full | mrange-large-irregular | 通过 | — |
| full | mrange-large-regular | 未通过，未运行 AB | client_cpu_ns_per_op, p99_us |
| full | mrange-latest | 未通过，未运行 AB | p99_us |
| full | mrange-regular | 未通过，未运行 AB | client_cpu_ns_per_op, p99_us |
| full | mrange-short-raw | 通过 | — |
| full | queryindex | 未通过，未运行 AB | requests_per_second |
| full | ts-range-local | 未通过，未运行 AB | service_cpu_ns_per_op, client_cpu_ns_per_op, p99_us |
| mixed-v1 | mrange-large-irregular | 未通过，未运行 AB | requests_per_second, service_cpu_ns_per_op, client_cpu_ns_per_op |
| mixed-v1 | mrange-large-regular | 未通过，未运行 AB | client_cpu_ns_per_op |

full 保留 96 条原始计时 row，mixed-v1 保留 16 条。12 格中仅 2 格进入 AB；10 格仍未决。没有把有利方向的 AA 越界当通过，也没有将客户端 CPU 从 AA 门去掉。

## 两个有效 AB 的四对中位比（candidate / baseline）

| workload | 吞吐 | service CPU/op | client CPU/op | P99 | service RSS | service PSS | shard response bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| mrange-large-irregular | 0.95404579 | 1.04119889 | 1.05118429 | 1.34599250 | 0.85160908 | 0.84136990 | 0.80736664 |
| mrange-short-raw | 0.88367458 | 1.10836801 | 1.05773443 | 1.01208159 | 0.84965042 | 0.83595406 | 1.00000000 |

short-raw 无 shard 字节收益，吞吐下降约 11.63%、service CPU/op 上升约 10.84%；large-irregular shard response bytes 下降约 19.26%，但 P99 上升约 34.60%。两格 client CPU/op 分别上升约 5.77% / 5.12%。这些是固定四对观察，不是置信区间；存在明确不利方向，**不能整体性能采纳**。PSS/RSS 降低只有总量证据，不能归因到 heap、映射代码或共享页。

## 独立的应用层字节事实（不作计时结论）

下表来自每臂 preflight 三次真实 transport 观测，全部文件已由独立 verifier 重哈希/解析。即使该格 AA 未通过，确定性字节事实可保留；不能将其转成吞吐/P99 改善。完整三次计数保存在 `untimed-transport-closeout.json`。

| panel / workload | baseline request / response B | candidate request / response B | response ratio | connections B→C |
|---|---:|---:|---:|---:|
| full / mget | 165 / 418 | 165 / 418 | 1.00000000 | 1→1 |
| full / mrange-aggregate | 203 / 804 | 203 / 378 | 0.47014925 | 1→1 |
| full / mrange-large-irregular | 166 / 33068 | 166 / 26698 | 0.80736664 | 1→1 |
| full / mrange-large-regular | 162 / 33058 | 162 / 374 | 0.01131345 | 1→1 |
| full / mrange-latest | 175 / 320 | 175 / 320 | 1.00000000 | 1→1 |
| full / mrange-regular | 164 / 33064 | 164 / 378 | 0.01143237 | 1→1 |
| full / mrange-short-raw | 162 / 348 | 162 / 348 | 1.00000000 | 1→1 |
| full / queryindex | 75 / 95 | 75 / 95 | 1.00000000 | 1→1 |
| mixed-v1 / mrange-large-irregular | 166 / 33068 | 332 / 33317 | 1.00752994 | 1→2 |
| mixed-v1 / mrange-large-regular | 162 / 33058 | 324 / 33307 | 1.00753222 | 1→2 |

mixed-v1 候选真实执行 v2 拒绝后新连接 v1 fallback；额外连接/应用层字节保留，两格 AA 失败，未据此编造 AB 性能。IP/TCP header、重传和总主机网络成本未计入。

## 未覆盖与后续状态

主面板 KV 是 TS 数据已预置控制，不是 idle TS。新增纯 KV TCP 六格合同先于读取本次性能结果冻结，SHA `91b239c43b2cda3a0d1f48edb1949067a4c3d3bf2d418c41334e6214ff28847a`，尚待 root 审阅发布并实际执行；不能在这里提前计作通过。原 18 格 Native/Commands 结果也必须独立验收。

其他边界保持 README：Memory TCP、一个 closed-loop client；无 Write/Sync 性能或掉电保证推断；实际 copied ELF 已重哈希，未保留 rlib/DUMP body 不冒称重哈希；定时答复依赖固定 driver 逐字节检查，artifact 没有每次网络回复副本。
