# 整合版本与 Kevy Embedded 的同进程构建交叉对照

同一 release 消费者链接本轮实际交付的 Rust 核心和官方 `kevy-embedded 7.0.0`，各引擎在独立子进程内运行。[生产子树及清单](product-trees.txt) · [逐进程数据](rounds.jsonl) · [完整 18 格](summary.csv)

沿用主线 [#133 的嵌入式测试驱动、操作和持久化合同](../../encoded-engine/continuation/evidence/adoption/embedded/README.md)。运行时 `src` 子树为 `b30516140f5ea09f507f3a4af5fdaff94d23ea8d`，消费者 ELF SHA-256 为 `7e8100dbe7217d8c58ed03a1dd5244c263b84cfa7cc01ecdc0502d2b31161064`。官方 Kevy Embedded crate SHA-256 为 `577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4`。同一 Cargo.lock 与 driver，唯一构建配置变动是 Nazo 路径指向本轮 candidate。Rust 1.100.0、ThinLTO、1 个 codegen unit；AMD EPYC 9V74，单/双调用者 CPU 5 或 5,6，64 个分片，持久文件位于 /dev/vdb ext4。轮换先后顺序，四轮 18 格共 144 次新进程，54,804,480 次计时操作、2,705,920 个最终键位全部核对；32 个持久进程都正常关闭并重开。第一次完整面板的部分双调用者时间与另一个正确性检查在 CPU 6 的执行重叠，保留[第一次的全部记录](initial.jsonl)。正式复跑在该正确性检查结束后进行。

| Memory，操作/秒为各引擎四轮中位数 | 单调用者 Nazo / Kevy（百万/秒） | 双调用者 Nazo / Kevy（百万/秒） |
|---|---:|---:|
| 64 B 借读 | 16.62 / 13.23 | 19.95 / 20.06 |
| 64 B 独立副本读 | 11.15 / 9.34 | 15.09 / 11.25 |
| 64 B 覆盖 | 10.37 / 3.11 | 27.50 / 5.91 |
| 64 B，80% 读 | 11.97 / 5.58 | 17.12 / 12.99 |
| 64 B 取走再写入新值 | 5.87 / 2.25 | 11.07 / 5.59 |
| 原子十进制递增 | 11.04 / 15.83 | 13.27 / 22.19 |

双调用者 64 B 借读配对吞吐比中位数 0.91，四轮范围 0.44–1.46。十进制计数器两种调用人数都四轮落后。4 KiB 双调用者 80% 读混合为 6.82 / 3.51 百万次每秒，P99 0.811 / 2.274 µs。64 B 普通混合的 PSS 约 6.7 / 10.0 MiB。此消费者使用 16 B 键；长键归还缓冲的局部收益由相邻 owned 试验单列。

| 持久化 64 B SET | 单调用者 Nazo / Kevy | 双调用者 Nazo / Kevy |
|---|---:|---:|
| Write，含批末同步，百万次/秒 | 1.232 / 0.257 | 0.543 / 0.290 |
| Write，仅调用返回，百万次/秒 | 1.495 / 2.529 | 0.591 / 4.633 |
| Write，调用 P99 µs | 2.228 / 0.641 | 21.762 / 0.661 |
| Sync，逐次同步，次/秒 | 2,164 / 1,878 | 4,208 / 2,526 |
| Sync，调用 P99 µs | 2,063 / 1,978 | 1,468 / 3,429 |

Nazo Write 返回前将事务帧写给操作系统，Kevy 这项配置先经过分片暂存。含批末同步与单次返回描述不同的工作区间。两条 Sync 路径均要求单次同步，设备和并发影响尾部。此处重开为正常关闭；强杀故障报告单独解释。绝对吞吐和配对比值分别取中位数，表格舍入可能造成差别。

复现时将既有 `driver/Cargo.toml` 中的 Nazo 路径指向候选树，使用其锁文件构建 `embedded-adoption`；调用同目录的 `run.py --binary <absolute-binary> --root <disk-directory> --out rounds.jsonl --rounds 4`，最后在数据旁执行该目录的 [summarize.py](summarize.py)。[独立 TTL 源码复核和模型验证](TTL-REVIEW.md)

从仓库根目录复现整组示例：`bash research/path-decoupling/embedded/reproduce.sh "$PWD" /tmp/embedded-recheck /path/on/ext4/nazo-recheck`。脚本完整处理路径替换与两种后端的四轮交叉测量。
