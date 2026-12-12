# A · c721 → R4 ordinary15 既有汇总独立判读

结论：**继续 HOLD，不采用。** 原实验完成且15格均通过AA与数据有效性门；速度/CPU没有原阈值告警，但12个service路径出现一致的RSS/PSS告警。此结论没有改原门，也没有将细小单次噪声设为新拒绝规则。

- P：`c7218b734c300c207c6f69959338aad2eb4e9fb3`；N：`53d5476e0b152e5581ef0699f5bdbab9110ea0a7`。只覆盖该组合，不能外推main或3737。
- 原producer：run48990330050/artifact16625766046；小记录：run48997094229/artifact16626950406。只读原summary，没有raw统计复算。
- 120 AA + 120 AB = 240窗口；15/15 AA合格，15/15 AB valid，全部tail充分。最少客户端batches：AA104625，AB69886；原tail目标10000。所有time/minimum/WAL目标满足，无cap/WAL/低样本异常。
- 原owned退出0、complete/quiescent/outer_group_absent均true；无timeout/interruption。
- 表中百分比仅将原`paired_median`比值格式化，**不是两臂median相除**。吞吐正值好；P99/CPU正值不利。CPU列对TCP用原`total_cpu_ns`（server+clients），其它面用`cpu_ns`；控制器另计。RSS/PSS是原报告两臂median，TCP为server、Embedded为被测进程。P99保留pipeline16批次口径。

| 路径 / 负载 | 吞吐配对变化 | P99配对变化 | CPU配对变化 | RSS KiB P→N | PSS KiB P→N | 原告警 |
|---|---:|---:|---:|---|---|---|
| native / get | +0.44% | -1.10% | -0.43% | 5018→5398 | 3103→3488.5 | 无（仍4/4增内存） |
| native / set | -0.12% | +6.56% | +0.12% | 5084→5416 | 3172.5→3502.5 | 无（仍4/4增内存） |
| native / mixed20 | -0.69% | -1.90% | +0.69% | 5134→5488 | 3239.5→3588 | 无（仍4/4增内存） |
| tcp / get | +0.23% | +0.74% | +0.05% | 11026→13140 | 9133→11244.5 | RSS/PSS及total |
| tcp / set | -0.45% | +0.46% | +0.44% | 11180→13384 | 9273→11462 | RSS/PSS及total |
| tcp / mixed20 | -0.83% | +1.85% | +0.87% | 11024→13052 | 9113→11156.5 | RSS/PSS及total |
| tcp4 / get | -0.68% | +0.61% | +0.51% | 11934→14340 | 10007.5→12434.5 | RSS/PSS及total |
| tcp4 / set | -0.29% | +0.26% | -0.08% | 12070→14384 | 10186→12464 | RSS/PSS及total |
| tcp4 / mixed20 | +0.05% | -0.12% | -0.33% | 11948→14314 | 10029→12408.5 | RSS/PSS及total |
| commands / get | +2.96% | -1.72% | -2.88% | 9468→11050 | 7566→9142 | RSS/PSS |
| commands / set | +1.13% | -1.35% | -1.07% | 9484→11204 | 7593→9315 | RSS/PSS |
| commands / mixed20 | +3.12% | -2.96% | -3.03% | 9704→11246 | 7825→9335.5 | RSS/PSS |
| request / get | +4.12% | -2.48% | -3.94% | 9346→11252 | 7428.5→9378 | RSS/PSS |
| request / set | +5.16% | -3.05% | -4.91% | 9414→11328 | 7534.5→9435 | RSS/PSS |
| request / mixed20 | +3.89% | -2.27% | -3.75% | 9772→11374 | 7862→9479 | RSS/PSS |

## 不利项与有限收益

1. **内存是明确未闭合成本。** 15格RSS/PSS均为4/4 pairs上升；12个service格触发原`median(paired_deltas)>max(1024KiB,5% baseline_median)`告警。Native的增幅未达绝对1MiB门，所以无告警不代表没有增加。
2. TCP1吞吐配对变化为+0.23%、−0.45%、−0.83%；TCP4为−0.68%、−0.29%、+0.05%。没有建立普通TCP收益。TCP server RSS上升约17.70%–20.59%、PSS约21.72%–24.63%，全部4/4不利；总RSS/PSS同样告警。
3. Embedded Commands吞吐约+1.13%至+3.12%；Request约+3.89%至+5.16%，对应CPU与P99改善。Commands SET有1/4不利吞吐pair，其余5个Embedded格的吞吐/CPU/P99均4/4向好；这些是组合级信号，未分解到typed/Task/affinity/F单一组件。
4. Native SET P99+6.56%，4/4不利，未越原15%告警；Native mixed20吞吐−0.69%、CPU+0.69%，各3/4不利。TCP1 mixed20 P99+1.85%、clients CPU+1.12%均4/4不利，仍在原门内。没有据此发明单次噪声拒绝门。
5. 现有summary只有rss_kib/pss_kib/peak_rss_kib、clients_rss_kib/clients_pss_kib、total_rss_kib/total_pss_kib；没有PSS_File/PSS_Anon、RssFile/RssAnon或clean/dirty细分。**不能把增长归因于file映射、代码体积、匿名分配或生命周期状态。**
6. D12继续HOLD，先解释普通路径的实际内存成本；本记录不启用面板、不重建、不修改候选。宿主记录仅证明观察到的CPU分区，physical_host_exclusivity_proven=false。

## 来源与构建核验

- [原 typed 运行](https://github.com/nazozero/nazo-state/actions/runs/48990330050)：artifact16625766046，631185664 bytes，SHA256 f827be81a69008e4fc0d85c33bcbef0e323a1f652a48ff55a2fd88922416856c。
- [只读小记录运行](https://github.com/nazozero/nazo-state/actions/runs/48997094229)：artifact16626950406，363012 bytes，SHA256 323b44e973b09c05cb0a165e109668fba3ae94b1090655c709913a42b4f0c329，完整小包字节已核。原大包只范围读取848662 bytes/87成员，whole_archive_body_sha256_verified=false。
- 原source/ELF receipt SHA b38222f6acb2c2e7aff01a3f9648d3bed2009a5a809a90ed6a26fc42421bac5e，与machine及ordinary计划关联。P产品未重建；旧producer失败/未完整toolchain闭包事实保留。N的13个运行时第一方artifact均fresh=false、O3/debug1；另一个O0/debug0条目是host build-script，不是产品profile替换。四个实际O3 cache输出逐项与manifest SHA一致并通过。
- 这份判读继承独立复核稿SHA a02244294b268610f73ab40c61b731efe426e53ed4e5d2a9b8d06649e0a06821；没有重算已有性能统计。完整smaps_rollup已在原每窗measurement.json中保存，后继只读b62030f0定向取现有120窗+15元数据用于分类，不重跑实验。
