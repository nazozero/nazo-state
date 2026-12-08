# 全链路研究

基线 `124daaf3`（#142）。承接 [#142 及其研究谱系](../full-path-after-141/README.md)。本 PR 持续迭代。

## TCP Write 与 Checkpoint

单线程 Write 服务复用 Memory/Sync 的已有连接分发器，作为独立反事实。Linux、ext4、Rust 1.100.0 release，服务 CPU 2,5，客户端 CPU 8。A/X 为同一基线 ELF，B 只把 Write 启动的 reactor::serve 改成 admission::serve。六个平衡次序，逐窗新目录。每窗在 NZSYNC 确认、SIGKILL 后用另一版跨读最终值。批次 P99 取每个窗口的第 99 百分位。配对比是 B/√(A×X) 的六轮中位数。

| 条件 | 吞吐比 | 服务 CPU/op 比 | 延迟比 |
|---|---:|---:|---:|
| 64 MiB 历史、1 MiB 活数据，发现 state.wal 换 inode 后在另一连接执行 MSET+DEL | — | — | 写者等待 0.108 |
| 32 B，单连接 P1 SET | 0.960 | 1.048 | P99 0.929 |
| 32 B，双连接 P16 SET | 0.783 | 1.241 | P99 1.143 |
| 4 KiB，双连接 P16 SET | 0.864 | 1.418 | P99 0.994 |
| 32 B，双连接 P16 GET | 0.778 | 1.286 | P99 1.015 |
| 4 KiB，双连接 P16 GET | 0.746 | 1.329 | P99 1.070 |

换根后写者等待的 A/X/B 绝对中位数为 3.934/4.845/0.475 ms。客户端先读写者回复，再收 Checkpoint 回复；该时刻仅代表两者都已收全。基准验证正常流量的四格 P16 吞吐下降 14%–25%，撤回这一默认调度策略。一次换根测一个写者，六窗不能估算其 P99。用 `taskset -c 8 python3 write_panel.py BASE WORKERS EXT4_SCRATCH 2,5 6` 复现，见 [108 窗](write.csv)。

在测路径包括大值冷页与热页、共享数值与类型化读取、逐笔 Sync、批量删除与 WAL 编码。
