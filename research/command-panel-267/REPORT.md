# #118 阶段性合并与 16 条命令实测

生产提交 a996432383603a565f1a05646d6f68b3fa25ce88。两台 CNB 共 7,650 条执行收据，7,604 条通过，46 条记录了 Kevy Server 的语法拒绝。全部保留。完整表含 2,970 个引擎与条件组合、6,284 条同机同轮对照记录，含被拒绝的条目。性能与正确性复核来自同一个 Codex 工作流。

## 合并裁决

#118 作为 Linux 嵌入式泛型逐笔 Sync 的阶段性能力已合并。调用方对新目录显式使用 DurableStore::open_parallel_with_shards 时可并行确认。普通建库继续走原路径，服务使用生产默认入口。合并提交的第一父为 18a9161ee3bc104279f9ed3b6cdd809527bd4675，第二父为 b912edae583ab899081b78b3306b6261a7265d2d。合并树与冻结候选树均为 51759eb0f42c679249fa369a1f388fec5c207677。326 个归档文件的路径与 Git blob 完全对应，生产源码清单校验 325/325。生产 Cargo.lock SHA-256 为 e42caf5fa903ac9c49d4fa2d46445f8313c9d275be9557dd75208febcbc23e04。

冻结版两项 CI 成功。main CI 第一次在 crates/nazo-shard-persistence/tests/autonomy.rs:713 的 Checkpoint 测试报告 WouldBlock、checkpoint archive in use。该 crate 在本次合并的 diff 为空。相同 main SHA 重跑失败任务，第二次成功。首次失败原因仍未由复跑解释，原日志已保留。[PR #118](https://github.com/nazozero/nazo-state/pull/118) · [主线 CI](https://github.com/nazozero/nazo-state/actions/runs/47483088572)

上轮 16 KiB、四调用者、独立键逐笔 Sync 的原主线、候选、Kevy 吞吐中位数分别为 990、1,898、1,533 次/s，候选胜 Kevy 10/12 轮。本轮另用 256 次公开 API 覆盖及重开校验。两组工作量分列。上轮服务开放 SETEX 的计划时间 P99、P99.9 配对比 1.1312、1.1822 继续保留。[原验收及不利结果](https://github.com/nazozero/nazo-state/blob/aabd703fa8332d2693b025a7d9ed8d5c4337325b/research/parallel-ack-266/REPORT.md)

| 本轮 16 KiB、4 调用者、独立键逐笔 Sync | Nazo 次/s | Kevy Embedded 次/s |
|---|---:|---:|
| gb1 | 1,678 | 1,430 |
| bfk | 2,106 | 1,995 |

## 结果

[16 条命令及两种混合的直接对照](SUMMARY.md)给出九款服务和两款嵌入式引擎的绝对值。[完整绝对值](absolute.csv)含吞吐、分位数、CPU、内存、恢复与磁盘数据。[逐轮配对](pairs.csv)保留主机、种子、两臂绝对值和配对吞吐比。每列独立取轮次中位数。

- **4 核服务、16 连接、P1、64 B、131,072 键。** Nazo 的 16 项命令吞吐中位数均居九款实测服务首位。与 Kevy Server 有共同命令语义的 15 项共 60 对，Nazo 吞吐 60/60 胜。GET 的 Nazo/Kevy 吞吐为 853,231/547,230 次/s，P99 为 41.04/54.91 µs，P99.9 为 94.16/78.81 µs。GET 两臂服务 CPU 为 4.31/7.23 µs/op，客户端 CPU 为 4.50/4.49 µs/op，服务 PSS 为 36.64/43.83 MiB。
- **单核单连接与嵌入式。** 单核、单连接、64 B、4,096 键、P1 的服务 GET 为 174,230/195,131 次/s，Kevy 更高。4 调用者、8,192 键、64 B 的嵌入式 GETDEL 为 17,635,624/19,001,861 次/s，混合 80/20 为 33,700,973/34,189,748 次/s。DEL 的 16,369,603/16,332,948 次/s 很接近。
- **条件写。** 嵌入式 SET XX 使用 Nazo 单键 update、Kevy 的公开 atomic_all_shards 检查并条件写入。Kevy 7.0.0 的 atomic 内部锁住 shard 0，此处要覆盖实际分散到 64 分片的键。该适配成本不具备专用单键 SET XX 原语的速度归因资格。
- **数据规模。** 先逐字节回读全部 1,048,576 个键，再测访问序列。16 B 键、64 B 值的 GET 格服务 PSS 为 Nazo 165.11 MiB、Kevy Server 228.05 MiB、KiviDB 126.89 MiB、Redis 157.62 MiB、Valkey 125.38 MiB。512 KiB、4 调用者的每轮仅 128 条命令，适合吞吐及功能筛查。512 KiB 的 MSET 每命令携带四个值。
- **计划到达。** 4 KiB、16 连接、目标 400,000 次/s 的 SETEX，Nazo 完成 399,975 次/s，实发至回复 P99 为 73.95 µs，计划至回复 P99 为 16.74 ms；KiviDB 相应为 399,971 次/s、88.22 µs、5.10 ms。积压会跨请求传播，首次延期原因仍未确定。
- **语义边界。** Kevy Server 7.0.0 实际拒绝 SET 的 GET 选项及 GETEX PERSIST，GETEX EX 成功。46 条拒绝均留空吞吐。嵌入式 Kevy 的 getset 可以返回旧值。MGET/MSET 每四键按一条命令计数。成功回复与回读无法证明各产品的并发可见性、跨键故障原子性或持久化合同全面等价。

## 覆盖

| 面板 | 两机收据 | 负载与计量 |
|---|---:|---|
| core | 3,780 | 16 命令、80/20、50/50、15 个命中/失败/期限分支。1/4 服务 CPU、1/4/16 连接、P1/P16、64 B/4 KiB |
| tail | 648 | 4 CPU、16 连接、64 B、P1。每机反序两轮，每格 131,072 次，逐条验回复 |
| hot | 324 | 同键或同四键组。INCR 验证完整唯一序列。DEL、GETDEL、PERSIST、SET NX 验证恰有一个改变状态 |
| scale | 990 | 16 KiB、512 KiB、百万级起始键域。含 18 条全量预填及回读收据 |
| durable | 504 | 七款服务开启各自 Sync/Always/commit-wait 配置，4 连接，64 B/16 KiB |
| life | 180 | Nazo Write 含最终 NZSYNC、Nazo Sync、Kevy/Redis/Valkey Always。SIGKILL 后重开回读值、缺失及 TTL |
| native | 864 | 两个嵌入式引擎，1/4/8 调用者，均匀/Zipf，64 B/4 KiB/16 KiB，每格结束校验全键域 |
| np | 288 | 两个嵌入式引擎，逐笔 Sync 及写后最终刷盘。每格 256 次，64 B/单调用者或 16 KiB/四调用者，正常关闭再重开核对全状态 |
| offered | 72 | 九款服务的 GET/SETEX，每格 131,072 次，记录计划、实发及完成时间 |

- 两机均为 AMD EPYC 9K65，8 个逻辑 CPU，cgroup 配额 8 核、内存 16 GiB，glibc 2.41、overlayfs。服务和客户端绑在分开的逻辑 CPU 集合上。容器 CPU affinity 无法保证宿主物理核独占。两台分摊部分扩展条件；同格各臂在同机运行。
- 服务为主线同树 Nazo ELF、Kevy 7.0.0、KiviDB 1.2.2、Redis 8.12.0、Valkey 9.2.1、DragonflyDB v2.1、Garnet v2.2.14、KeyDB 6.3.4、DiceDB 1.0.0。DiceDB 发行件版本接口报告 Valkey 8.0.6。两机 ELF SHA 已逐一核对。嵌入式从本次 main 及 kevy-embedded 7.0.0 锁定依赖同驱动构建。Rust 1.100.0、Edition 2024、ThinLTO、1 codegen unit。
- 常规闭环服务测量包括 loopback、解析、执行、传输及客户端验回复。按种子生成随机二进制键和值，预编码请求和预期状态。客户端 PSS 含夹具。每轮使用 251 个可复现载荷，整数使用合法十进制；热键写使用相同内容以便核验任意交错。PSS 为整个进程。每组按固定命令顺序运行，每命令前重置触及的键，保留分配器页。百万键组每命令访问 4,096 个键，删除和插入可改变后续驻留键数。
- P1 测请求，P16 测整批。普通 TCP 表的 P99 要求每轮至少 1,000 个批次，P99.9 要求 100,000；不足留空。raw 中 sample 前缀是小样本描述值。嵌入式 Memory 每 8 次操作随机采一次；GET 返回完整自有值，混合负载的 GET 在借用期消费。嵌入式 TTL 读取毫秒剩余期限并核对范围，服务 TTL 直接核对整数秒。嵌入式 Memory 的 MGET 在借用期消费，np 面板则交付自有字节。
- 服务 Sync 使用普通路径，嵌入式 np 的 Nazo Sync 显式使用 #118 的并行目录。嵌入式 Write 和 Kevy AppendFsync::No 计入最终刷盘；逐笔延迟只覆盖调用，阶段吞吐、CPU 含最终屏障。life 的 Write 额外连接执行 NZSYNC，连接成本计入。进程崩溃在操作、屏障及在线核验完成后注入；截止时间核对有容差。磁盘统计按已分配字节，包含预留。未覆盖真实掉电、冷盘、长期运行、生产 RTO 及完整非回归。

[复现命令与身份](REPRODUCE.md) · [原始回执](raw)
