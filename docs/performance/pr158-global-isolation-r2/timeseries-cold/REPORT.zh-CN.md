# R6 TimeSeries 未使用能力：Cold census 实际结果

**9 个固定 cell 与 27 个快照均完成，独立原始回放 exit 0。所有快照观察到相同的 5 个线程；候选的 Anonymous 比对应 parent 相同或多 4 KiB。此次证据不支持“零分配”或显著性能收益。**

执行与原始回放由根代理完成；本报告仅重新读取已完成的独立 audit、执行回执、原始清单和小型汇总，并重新计算全部配对字段，没有再次运行产品或重新扫描 822 个 raw 文件。来源：[独立 audit](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-independent/audit.json)、[实际回放回执](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-run/root-replay-invocation.json)、[外层执行回执](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-run/execution.json)。

## 合同与身份

固定 c776ac89d4a645539c3fa47358a83733aeb9d73c 对 ec86cb65ba8d9733c42106495a9ace0e43ab317e；正常 full 构建来自 helper 0030ed83d44f147963fa3fa2c663ad7f94fbe662、run 48944076503。它不是当前最新 PR head 的组合验证，也不是 main 对照。每个 fresh Memory 服务保留原默认 worker 设置，3 个 reactor 绑定 CPU 0–2；观察者为 CPU8。

每个 block 保留 p0/c0/p1，3 个固定观察点为原 readiness PING 后、64 SET + 64 GET 后、再 idle 1 秒后；最终 64 GET + PING。独立计数为 1,152 个普通命令和 585 个最终命令，共 1,737 个；原 readiness PING 不计入此数。没有 TS fixture、TS query、topology 或 Lua 执行。这里的 cold 表示从未使用 TS，未清理系统文件页缓存。

原始清单保留 822 个文件、2,515,441 B。外层 exit 0、waited/quiescent=true、无 timeout 或清理升级信号；独立 reader 确认 9 个服务均已回收。源包 SHA256 `3e54da11e51610e639f3781d9d41aefb9cd139f1359ec5c5ca1976da51d92452` 保持不变。[完整 raw 哈希清单](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-independent/raw-inventory.json)

## 线程与匿名驻留

27 个快照的 status 线程数、完整观察数均为 5，瞬时缺失数均为 0。实际名称均为 server、nazo-lua、nazo-io-0/1/2；没有观察到 TS-query 线程。该结论限于三个采样点，不证明两点之间没有瞬时线程、分配、同步或分支。c776/ec86 的默认 Lua 线程仍出现在这组从未执行 Lua 的观察中；本 TS 比较没有消除它。

| Block | ready Anonymous，p0 / c0 / p1（KiB） | ordinary / idle Anonymous，p0 / c0 / p1（KiB） | 观察线程数，所有角色与点 |
|---|---:|---:|---:|
| 0 | 1120 / 1120 / 1116 | 1152 / 1152 / 1148 | 5 |
| 1 | 1116 / 1120 / 1116 | 1148 / 1152 / 1148 | 5 |
| 2 | 1120 / 1120 / 1116 | 1152 / 1152 / 1148 | 5 |

每个 cell 的 ready→ordinary Anonymous 均增加 32 KiB，idle 后不变。Anonymous 是驻留页计量，不是累计分配次数或字节数。不能由 0–4 KiB 的双臂差额推出“未使用模块零开销”。

## RSS / PSS：保留全部相反方向

下表为 smaps_rollup 的三个 block 配对百分比中位数；正数代表候选或后一个 parent 更高。full smaps 的逐 mapping 数据另行保留，两个文件非原子读取，不能强行令其总量相等。

| 观察点 / 指标 | c0/p0 中位变化 | c0/p1 中位变化 | p1/p0 A/A 中位变化 |
|---|---:|---:|---:|
| ready / RSS | +1.94% | +6.26% | -4.06% |
| ready / PSS | +2.18% | +6.96% | -4.46% |
| ordinary / RSS | -2.20% | +2.94% | -5.56% |
| ordinary / PSS | -2.34% | +3.25% | -6.03% |
| idle / RSS | -2.19% | +3.57% | -5.56% |
| idle / PSS | -2.33% | +3.93% | -6.03% |

ready 时候选 RSS/PSS 在全部 6 个 parent 配对中均更高。ordinary 与 idle 相对 p0 的 block 0/1 较低、block 2 较高；相对 p1 的 3 个 block 均较高。不能仅挑 c0/p0 的中位下降作为总体内存改善。历史同 body、不同文件状态反例只能限定归因，未用于修正这里的任何 RSS/PSS 值。

## CPU 与观察成本

完整服务生命周期 CPU 来自单 owned child 的 RUSAGE_CHILDREN；census 观察进程 RUSAGE_SELF 单列，二者总和也列出。外层监督进程 CPU 未包含。下表单位为 ms，每格顺序 p0 / c0 / p1。

| Block | 服务 CPU | census 观察者 CPU | 已观察两者合计 CPU |
|---|---:|---:|---:|
| 0 | 10.320 / 15.615 / 12.847 | 27.706 / 28.227 / 18.284 | 38.026 / 43.842 / 31.131 |
| 1 | 11.274 / 9.538 / 11.937 | 28.705 / 16.925 / 23.150 | 39.979 / 26.463 / 35.087 |
| 2 | 15.509 / 10.064 / 10.788 | 20.484 / 18.401 / 21.388 | 35.993 / 28.465 / 32.176 |

服务 CPU 的 c0/p0 三块变化为 +51.31% / -15.40% / -35.11%；c0/p1 为 +21.55% / -20.10% / -6.71%。同一 parent 的 p1/p0 为 +24.49% / +5.88% / -30.44%。样本很小且 A/A 摆幅明显，不能据此判定 CPU 优势。

普通/idle 阶段的 proc CPU 差分只有 0 或 10 ms 的刻度，0 不能解释为没有 CPU 成本；零分母的百分比保持未定义。计时边界与观察本身也有成本。此 census 没有吞吐或 P99 合同，不能代替普通 378 cell 或主动 TS 27 窗口；此前主动 27 窗口的 6 个失败仍独立保留。

## 可复查文件与剩余工作

本报告重新核对了原 33 个指标的 297 条逐 block 配对，并补充 9 条服务+观察者合计 CPU 配对；没有跨 block 池化样本。所有正负方向及未定义比例见 [逐指标配对 CSV](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-report/paired-metrics.csv)。输入与报告 SHA256 见 [报告索引](sandbox:/workspace/scratch/9b095fa4a08b/ts-native-r6-cold-census-report/report-index.json)。

此结果补齐默认 full、从未使用 TS 的线程和驻留快照边界。嵌入式公开 API 的主动 TS 驱动仍处于新增源码与云端编译准备阶段；这些资源快照不能替代它的真实调用实验，也不构成原生 TS 候选的采用或本轮任务结案。
