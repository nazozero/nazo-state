# 有序 WAL 合批与状态发布

生产对照为 #144 合并后的 `784d6335`。同一字节表支持两项独立选择。第一项允许调用者一次提交多条有顺序的命令，每个变更命令保留一个可独立恢复的帧。第二项允许其他读者在写入者等待 I/O 时观察已发布状态。后者仍在 OS 写入或同步完成后确认写入。默认的 Memory、Write、Sync 保留原合同。

## 附件里的差距

输入 `current-paired.csv` 的 SHA-256 为 `72b754f116d10beb7cafab580358aa9dd0e2d86267d6694775a0010f5ba7694d`。文件的 2,454 行均为 TCP 结果。下表使用 fh8、tcp-persist、16384-4-P16 每项四轮的配对吞吐比中位数。这里的 C、K 指附件中的 Nazo 和 KiviDB。该文件未记录运行二进制哈希、命令命中数、日志帧或系统调用。后面的因果实验重新构造可逐笔验证的负载。

| C/K | INCR | GETEX | EXPIRE | PERSIST | DEL | GETDEL | SET NX | MSET |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Write / AOF everysec | .717 | .350 | .165 | .166 | .910 | .737 | .974 | .848 |
| Sync / AOF always | .063 | .039 | .046 | .061 | .059 | .059 | .864 | .931 |

前六项在 P1 的 Sync 比值为 0.776–1.150。在附件自身的负载下，KiviDB 从 P1 到 P16 提高 12.96–21.71 倍，Nazo 为 0.91–1.16 倍。Sync 的大幅分化与每一条前台返回是否都必须先完成独立的持久化决定有关。

## 状态变更与出错规则

使用 KiviDB 官方 1.2.2 Linux x86-64，ELF SHA-256 为 `38fc2cea40c131e0414914527a98719e5d34dffdfe2abdc1f07ecb86aa6723e`。运行时查询 appendfsync 和 aof-ack-after-write。定向测试在一个新连接上一次发 16 个命令，逐个核对整数、Nil 或完整 16 KiB 值，并在预置和计量之间划界。

* 在 AOF always 下，INCR、GETEX、EXPIRE、PERSIST、DEL 和 GETDEL 每项实际变更 16 次，各产生 16 个变更记录，均可合成一次 write 和一次 fdatasync。首次 INCR 还会写一条 SELECT。everysec 这六项各发生一次 write，短窗口内没有 fdatasync。
* KiviDB 现有 Tokio 路径一次最多读取 4 KiB。相同的 P16 对携带 16 KiB 输入的成功 SET NX、SET XX、双键 MSET，各观察到 16 次写入和 16 次同步。16 次失败的大 SET NX 没有 AOF 变更，仍发生了 16 次同步。缺失 DEL 的 16 个请求没有 AOF 变更，always 仍有一次同步。
* Nazo 的单键 DEL 缺失仍留下删除帧。GETDEL 缺失、失败 NX 以及已永久行的 PERSIST 可以没有 WAL 帧。多键 DEL 为每个不同键保留墓碑，一条 MSET 或多键 DEL 保留同一个命令帧，重复 MSET 键的最后一个值生效。输入数据和返回值相同并不能单独证明磁盘工作量相同。
* 在 KiviDB always 的 fdatasync 前停住调用，独立连接能读到新值，原写连接没有收到确认。注入 EIO 后，写连接没有收到成功，进程退出。另一组在 everysec 模式向 AOF 写入注入 ENOSPC，写连接收到成功，进程继续运行，重开恢复旧值。Nazo 的两个 Write 模式族均在此类终端 I/O 失败后封停。Nazo Write 的日常保证是 OS 写入完成，另有显式屏障；KiviDB everysec 另有后台同步。两者可以对照健康运行的代价，故障承诺需分别判断。

在最终 Nazo 服务程序上，以完全相同的请求生成器重跑同一组 12 种命令、六种持久化路由，共检查 1,152 个回复，并读回每个键和相关 TTL。逐条分割 WAL 增量、核对长度及其补码、CRC 和操作数，然后校验实际成功写入字节之和。下表为一个连接发送 16 个命令的结果。两个显式 Sync 路由本轮的同步数相同。带时限的完整后像会随时间戳的变长编码变化十余字节。[Nazo 全部 72 组](results/nazo-counts.csv) · [KiviDB 全部 24 组](results/peer-counts.txt)

| 命令状态 | Nazo WAL 帧 / 操作数 | Nazo WAL 增量 | 默认 Sync 的 fdatasync | 显式分组 Sync 的 fdatasync | KiviDB always 的 AOF 增量 / fdatasync |
|---|---:|---:|---:|---:|---:|
| INCR，创建 16 个计数器 | 16 / 16 | 480 B | 16 | 1 | 407 B / 1 |
| DEL 或 GETDEL，命中 | 16 / 16 | 416 B | 16 | 1 | 352 或 400 B / 1 |
| EXPIRE 或 GETEX，设定期限 | 16 / 16 | 约 262.8 kB | 16 | 1 | 768 B / 1 |
| PERSIST，清除已有期限 | 16 / 16 | 262,624 B | 16 | 1 | 416 B / 1 |
| 单键 DEL，缺失 | 16 / 16 | 432 B | 16 | 1 | 0 B / 1 |
| GETEX 只读或 SET NX 失败 | 0 / 0 | 0 B | 0 | 0 | 0 B / 分别 1、16 |
| SET NX 或 XX，成功 | 16 / 16 | 262,640 或 262,624 B | 16 | 6 | 262,800 或 262,784 B / 16 |
| MSET，每条含两个键 | 16 / 32 | 524,944 B | 16 | 9 | 525,152 B / 16 |

KiviDB v1.2.2 源码可查 [TCP 执行与确认](https://github.com/kividbio/kividb/blob/32aa67e065f0cbfabc28ffe4b3edf2ac035ba6eb/src/server.rs#L943) 和 [AOF 批处理](https://github.com/kividbio/kividb/blob/32aa67e065f0cbfabc28ffe4b3edf2ac035ba6eb/src/aof.rs#L1721)。

## 合同与实现

普通 TCP Sync 的同一连接在头一条写失败时，尚未执行的后缀必须在重开后仍不存在。实验证明系统可以完成真实 fdatasync 并在调用返回时报告 EIO。一次实际同步覆盖 16 帧时，其磁盘结果和一次成功提交无法区分。因此同连接合批必须显式选择。默认仍允许独立调用者自然共享 I/O。完整 API 与新合同见 [可靠性文档](../../docs/RELIABILITY.md#explicit-ordered-groups)。

`PersistentStore::ordered_batch` 按统一顺序持有受影响的分片锁。后续命令看到本组前序结果，多个键可以共享一个命令帧。普通 WAL 的相邻帧用有界 writev 保持字节边界并共享一次 Sync。原有并发队列的写入方式继续使用原路径。Linux extent Sync 复用数据和证明分组，extent Write 保留逐帧协议。

`PublishFirstStore` 在相同的有序视图上分配普通 WAL 票号，发布状态、释放分片锁，再等待本次票号。另一调用者可以帮助推进 I/O。读者可能看见尚未确认的变更；受该状态影响的条件写入即使没有变更，也要等待前序票号。Checkpoint 在排除写者的快照切点排空既有票号。没有新后台写线程，已获准但尚未完成 I/O 的帧共用 256 个额度，按负载缓冲区容量每 108 字节一份，单帧最少一份、最多四份。小帧最多 256 个，容量超过 324 字节的帧最多 64 个。调用者自行持有的值、准备过程和一个大命令另计。默认强发布与显式分组合批仍持有受影响分片的锁直到 I/O 完成。

## 恢复、容量与反例

管线闸门覆盖 16 个不同键。正常 strict Sync 观察到 16 次 fdatasync，sync-group 用一次 writev 和一次 fdatasync，write-group 用一次 writev。真实 fdatasync 成功后注入 EIO，严格模式重开只见第一个变更，分组模式可见全部 16 个未确认变更。向组写入制造一条完整帧加下一条头部的短写，再返回 ENOSPC，重开只有第一条。提前发布期间的读、条件写、屏障和 checkpoint 也分别在阻塞与放行时核验。[Linux 门控测试](../../crates/nazo-state-server/tests/linux/ordered_pipeline.py)

期限变更保留 V1 的完整后像。KiviDB 在重放时暂缓清理过期值，允许后来出现的 PERSIST 或 PEXPIREAT 挽回旧值。512 KiB 数据在过期前 PERSIST 只增 30 B；延长只增 53 B。always 和 everysec 两边强杀重开，值均逐字节正确。独立测 64 × 512 KiB，全部过期或全被 PERSIST 保留时，启动 VmHWM 均约 108 MiB，空库约 10.6 MiB。Nazo 当前回放可立即丢弃已过期行。对 2,048 × 16 KiB、其中 128 行后来 PERSIST 的输入直接引入期限标签，错误重放会丢掉全部 128 行。多保留旧值和再扫一遍各有可量化代价。旧文件读取器也拒绝新标签。原型与实测见 [期限日志研究](ttl/TTL.md)。

普通单帧 Sync 将头和负载统一打包，首次短值实验有收益，扩大到八对后，单调用者吞吐比为 0.895、P99 比为 1.294，未采用。在默认并发队列一律使用 writev，四调用者 16 KiB 的吞吐、P99 和 CPU 比分别为 0.949、1.123 和 1.094，未采用。精确预留仅应用于新分组中暂存的单 Put 帧，原有带期限的默认写入保留原编码路径。比较两种预留策略的 76 对 TCP WAL 逐字节相等，P1 GETEX 和 P16 期限操作均有尾延迟反例。

另一个候选在给旧行的新期限编码后原地修改元数据。16 个 16 KiB 或 512 KiB 键里，达到值大小的分配从 32 个减少到 16 个，旧行的全部 16 个值指针得以保留。四连接、P16 热键 Write 续期的六对吞吐比 0.751、CPU 比 1.326；交替续期和 PERSIST 的吞吐比 0.670、P99 比 2.051。相同交替负载的 Sync 峰值 RSS 降至 0.782 倍，但尾延迟升至 1.706 倍。该候选保留为反例，含原生分配验证与重开检查。[暂存期限实验及其补丁](ttl/TTL.md#staging-only-a-deadline)

## 最终 TCP 同机对照

五个执行臂在同一块 ext4 卷上轮换。每轮每臂单独启动服务，四个连接各发 18 批 P16，即每个窗口有 1,152 条经核对的命令、72 个完整批次延迟。需要命中或清除期限的键均在计时之前预置。各命令使用独立键，字符串值为 16 KiB，INCR 使用独立的缺失键，SET NX 与 SET XX 均成功。MSET 每条设两个不同键；MIX 以八种指令为周期。一次有效的 MSET 算一条命令。批延迟从客户端发出到收到该批最后一条回复。72 个批时延使用最近秩 P99，等于该窗口中最慢的一批。表中绝对吞吐是四个窗口的中位数，各比值先在同一轮相除再取中位数。CPU 来自服务进程各线程 schedstat 的运行时间，按已确认命令均摊。[最终 400 个窗口](results/final.csv) · [配对计算脚本](ratios.py)

以下三联数依次为吞吐比、批 P99 比、CPU/指令比。第一组比较显式合批与同版默认逐条确认，第二组比较先发布与持锁完成同一组 I/O，第三组将先发布与 KiviDB everysec 或 always 比较。不同模式的可见性和出错合同见上表。

### Write，四连接 P16

| 命令 | 默认吞吐，千命令/s | 合批吞吐，千命令/s | group / strict | published / group | published / KiviDB |
|---|---:|---:|---:|---:|---:|
| INCR | 546.0 | 359.6 | 0.67 / 1.81 / 1.12 | 1.03 / 1.05 / 1.67 | 1.19 / 0.67 / 0.87 |
| GETEX | 33.5 | 44.3 | 1.23 / 1.15 / 1.71 | 1.40 / 0.76 / 0.92 | 1.05 / 0.79 / 1.67 |
| EXPIRE | 88.7 | 21.6 | 0.46 / 2.97 / 2.56 | 2.42 / 0.42 / 0.57 | 0.16 / 5.59 / 6.14 |
| PERSIST | 108.4 | 21.9 | 0.22 / 4.49 / 4.65 | 2.30 / 0.47 / 0.57 | 0.13 / 4.20 / 8.38 |
| DEL | 415.1 | 422.7 | 1.04 / 0.96 / 0.96 | 0.97 / 0.89 / 1.56 | 1.17 / 0.72 / 0.82 |
| GETDEL | 36.5 | 39.8 | 1.08 / 1.36 / 0.80 | 0.94 / 0.70 / 1.21 | 0.86 / 0.87 / 0.89 |
| SET NX | 20.1 | 31.3 | 1.10 / 1.04 / 1.01 | 1.22 / 0.80 / 1.47 | 0.81 / 1.15 / 0.99 |
| SET XX | 35.7 | 14.8 | 0.78 / 1.37 / 1.41 | 1.36 / 1.12 / 0.90 | 0.98 / 1.16 / 0.76 |
| MSET | 16.4 | 13.7 | 0.90 / 0.96 / 1.18 | 1.40 / 0.62 / 1.66 | 0.98 / 1.12 / 1.17 |
| MIX | 73.5 | 48.6 | 0.67 / 1.71 / 1.51 | 0.84 / 1.44 / 1.64 | 0.43 / 1.51 / 1.84 |

### Sync，四连接 P16

| 命令 | 默认吞吐，千命令/s | 合批吞吐，千命令/s | group / strict | published / group | published / KiviDB |
|---|---:|---:|---:|---:|---:|
| INCR | 3.6 | 29.5 | 8.79 / 0.15 / 0.11 | 1.90 / 0.34 / 0.64 | 0.82 / 1.15 / 0.99 |
| GETEX | 2.4 | 10.1 | 4.29 / 0.38 / 0.57 | 2.39 / 0.31 / 0.37 | 0.72 / 1.29 / 1.25 |
| EXPIRE | 2.2 | 9.2 | 4.30 / 0.53 / 0.41 | 2.58 / 0.25 / 0.33 | 0.45 / 2.08 / 3.67 |
| PERSIST | 2.4 | 11.2 | 5.15 / 0.29 / 0.40 | 2.13 / 0.31 / 0.61 | 0.63 / 1.33 / 1.53 |
| DEL | 4.2 | 30.9 | 7.23 / 0.24 / 0.18 | 1.67 / 0.43 / 0.66 | 0.91 / 1.10 / 0.89 |
| GETDEL | 4.2 | 25.4 | 5.90 / 0.33 / 0.24 | 1.28 / 0.75 / 0.82 | 1.59 / 0.37 / 0.41 |
| SET NX | 2.4 | 5.6 | 2.46 / 0.44 / 0.52 | 1.21 / 0.78 / 0.78 | 2.50 / 0.45 / 0.41 |
| SET XX | 2.7 | 5.1 | 1.89 / 0.55 / 1.07 | 1.39 / 0.70 / 0.47 | 2.89 / 0.31 / 0.26 |
| MSET | 1.7 | 3.2 | 1.74 / 0.62 / 0.76 | 1.21 / 0.86 / 0.75 | 2.17 / 0.44 / 0.23 |
| MIX | 2.5 | 9.2 | 3.61 / 0.32 / 0.42 | 1.69 / 0.48 / 0.48 | 1.93 / 0.51 / 0.33 |

### CPU 与内存边界

同一进程在预置结束后和计时完成后采样 PSS，另读取整个进程寿命的 VmHWM。VmHWM 涵盖预置、计时和服务启动，不能从这两个 PSS 时点定位瞬时内存峰值。下表在每个命令的四轮内先计算配对差或配对比，再给出十个命令之间的最小、最大值。PSS 与 VmHWM 的差为前臂减后臂，单位 KiB。默认对照的波动和增长较大的可选模式都保留在表内。

| 策略 | 前臂 / 后臂 | 吞吐比范围 | CPU/命令比范围 | 结束 PSS 差范围，KiB | VmHWM 差范围，KiB |
|---|---|---:|---:|---:|---:|
| Write | strict / base | 0.82 至 2.12 | 0.49 至 1.28 | 10 至 432 | 10 至 432 |
| Write | group / strict | 0.22 至 1.23 | 0.80 至 4.65 | -64 至 2,200 | -64 至 2,200 |
| Write | published / group | 0.84 至 2.42 | 0.57 至 1.67 | 90 至 2,876 | 134 至 2,920 |
| Write | published / kivi | 0.13 至 1.19 | 0.76 至 8.38 | -17,978 至 -4,823 | -18,142 至 -4,986 |
| Sync | strict / base | 0.85 至 1.22 | 0.66 至 1.96 | 190 至 408 | 190 至 408 |
| Sync | group / strict | 1.74 至 8.79 | 0.11 至 1.07 | 242 至 12,344 | 242 至 3,364 |
| Sync | published / group | 1.21 至 2.58 | 0.33 至 0.82 | -124 至 902 | -124 至 148 |
| Sync | published / kivi | 0.45 至 2.89 | 0.23 至 3.67 | -12,174 至 7,230 | -12,340 至 -2,590 |

同一 TCP 测试中，从默认 Sync 到提前发布 Sync，六条短输入指令 INCR、GETEX、EXPIRE、PERSIST、DEL、GETDEL 的配对吞吐提高 8.78–13.65 倍。相对 KiviDB always，提前发布后的六个吞吐比分别为 0.82、0.72、0.45、0.63、0.91、1.59。EXPIRE 仍需把更新后的 16 KiB 值写回日志，KiviDB 只追加截止时间。在 Write 下，这一差异尤其明显。PERSIST 的提前发布吞吐只有 KiviDB everysec 的 0.13 倍，CPU/命令为 8.38 倍。原有默认 Write 的 PERSIST 吞吐绝对中位数为 108.4 千命令/s，有序与提前发布分别为 21.9 千和 53.7 千。对没有逐条同步成本可摊的路径，借用已有值的默认编辑越过了分组途径所需的暂存与后像拷贝。

内存也取决于负载与采样位置。Sync GETDEL 的结束 PSS 绝对中位数分别为 Nazo published 24.8 MiB、KiviDB 17.6 MiB；Write EXPIRE 的对应值为 23.4、28.9 MiB。相对于同一进程的预置内存，删除行后保留给分配器复用的页、临时 WAL 帧、回复以及组内新旧值都可能反映在采样里。没有按内存归属做堆采样，不能将整个差额归到一种开销上。

### 十六连接的 Sync INCR

每连接 64 批，独立键，P1 和 P16 各四轮。P16 的默认、显式合批、提前发布和 KiviDB 吞吐绝对中位数依次为 7.48、31.09、100.28、167.05 千命令/s，整批 P99 分别为 109.66、20.96、3.99、3.10 ms。published / group 的吞吐、P99、CPU 比为 3.133、0.198、0.586，published / KiviDB 为 0.588、1.291、1.371。P1 时这四个吞吐中位数分别是 7.04、7.14、7.51、11.98 千命令/s，published / group 的吞吐比 1.018。在这一负载下，先发布和跨指令分组都有可测贡献，同行仍有吞吐余量。[32 个原始窗口](results/loaded-incr.csv)

## 嵌入式执行与发布

原生混合负载在八个键上每组执行 16 个有结果依赖的变更，涵盖覆盖写、读取后加一、双键事务和删除。分开调用与有序回调都验证中间值及重开后的最终状态。普通 WAL 两臂的完整文件 SHA-256 相同，extent 两臂按序号取出、逐帧验 CRC 后的负载摘要相同。吞吐按逻辑命令数计算，P99 记录整组 16 个操作，CPU 为子进程用户态加内核态时间除以指令数，包含重开验证。下面是同轮“有序执行 / 分开执行”的比值，再对普通 WAL 六对、extent 四对分别取中位数。[普通 WAL 原始窗口](results/native-ordinary.csv) · [extent 原始窗口](results/native-extents.csv)

| 物理路径 | 策略 | 吞吐比 | 整组 P99 比 | CPU/指令比 |
|---|---|---:|---:|---:|
| 普通 WAL | Write | 2.087 | 0.342 | 0.627 |
| 普通 WAL | Sync | 14.067 | 0.072 | 0.206 |
| extent | Write | 1.299 | 1.092 | 0.873 |
| extent | Sync | 13.965 | 0.235 | 0.255 |

独立计数窗口均执行 256 个命令。普通 Sync 的 256 次 fdatasync 降至 16 次，WAL 仍为 256 帧、11,144 B。extent Sync 从 513 次 fdatasync 降到 33 次，数据和持久性证明的代价均计入。extent Write 两臂各记录 256 次数据写，P99 比值 1.092 是保留的反例。以上测量使用公开提交 `c6e46d20143b79863aa99b72b35c9cb62d4fafbf` 对应的实现。

提前发布实验单独使用普通 WAL、固定时钟、一条热键和 8 B 的值。两臂使用同一二进制、同样的有序执行和逐命令帧。改变的是在持有分片锁时等待 I/O，还是先发布再等待。本组生产 API 实验使用加权额度引入前的 64 帧窗口。下表是四个同轮比值的中位数，P99 包括写入者等到自己获准回复的全部时间。[全部 64 个窗口](results/native-published.csv) · [写入、读和 checkpoint 注错](results/native-published-gates.txt)

| 策略 | 写线程 × 组宽 | 提前发布 / 强发布吞吐 | 写 P99 比 | CPU/指令比 |
|---|---|---:|---:|---:|
| Write | 1 × 16 | 1.052 | 0.924 | 0.797 |
| Write | 4 × 1 | 1.047 | 0.679 | 1.088 |
| Write | 4 × 16 | 1.382 | 0.316 | 1.091 |
| Sync | 1 × 16 | 1.049 | 0.814 | 0.905 |
| Sync | 4 × 1 | 2.016 | 1.035 | 1.020 |
| Sync | 4 × 16 | 2.235 | 0.042 | 0.684 |

另加一个闭环读者，每次读完休眠 30 µs。四个单指令 Sync 写者并发时，提前发布使读 P99 的四轮绝对中位数从 238,744 µs 降到 2.35 µs，读完成数中位从 75 增至 8,128。写吞吐比为 2.220，进程 CPU/写指令比为 1.180，包含增加的读操作。PSS 为写线程退出后的采样，不能据此推算写入中途的峰值。

### 窗口大小与 TCP 接收

对提前发布的普通 Sync TCP 单独比较固定 64 帧和按容量加权两种上限。16 个连接连续提交 P16 INCR，小帧有更多机会共用同步；六对吞吐全部提高，吞吐、批 P99、CPU/指令的配对中位比分别为 1.855、0.370、0.688。4 连接 P16 的相应比值为 0.947、0.989、1.156，16 连接 P1 为 0.975、0.977、1.027。工作量换成大帧时，两臂均只能容纳 64 个满额帧。EXPIRE 的三个比值为 1.349、0.485、0.573，MSET 为 0.889、1.056、1.469；这些差别没有隔离出扩大窗口的因果作用。[六轮交替原始窗口](results/window-weighted.csv)

16 KiB 的条件写和双键 MSET 经常横跨最初那次 socket 读取。对显式 group 和 published，当本 reactor 恰有一个活动连接且一次非阻塞读取填满请求空间时，内核报告仍有数据才追加一次读取，额外数据限 64 KiB。其他连接共享同一个 reactor 时沿原来的接收次序服务。单连接、四对 Sync 对照中，SET NX、SET XX 和 MSET 的吞吐比分别为 2.583、2.677、1.390，批 P99 比为 0.417、0.300、0.658。256 个成功 NX 的 fdatasync 由 256 次降到 95 次，MSET 由 256 次降到 160 次。256 个短 INCR 的 P16 保持 16 次同步，32 个 P1 SET NX 保持 32 次。

两种在共享 reactor 也读取额外数据的实现被排除。在一个核上让 MSET 连续写，同时按固定间隔发送 PING，额外上限 256 KiB 或 64 KiB 时，轻请求 P99 分别增至 2.041 或 3.357 倍。加入独占连接条件后，第一组四对观测里联合 CPU/指令比仍曾达到 2.397。六对复测中 PING P99 比为 0.968，写吞吐比 1.065，联合 CPU 比 0.815。复测中 P1 NX 的吞吐、P99 比为 1.204、0.878，短 INCR 为 1.030、0.972。调度开销和尾部波动均保留在原始窗口中。[228 个接收窗口](results/receive.csv.gz) · [接收和同步计数](results/receive-counts.csv) · [32 个排空连接的 PSS](results/receive-idle.csv)

## 源码复核与恢复核验

首轮独立复核沿命令解析、暂存状态、日志准入、返回回复和重开五个步骤核对语义。一个成功完成的 fdatasync 仍可能在返回处遭遇错误，因此同连接后缀提前写入只能由显式分组合同授权。提前发布模式下，因读到暂定值而失败的条件写也可能没有 WAL 帧，仍须等待前序票号。GETEX 对已经过去的绝对截止时间须返回原值、直接生成删除操作，避免留下已过期的大对象及完整后像。组内存储错误须保留强发布模式中首个变更帧之前已确定的只读或语法回复；发生错误后的后续组不会获准执行。

第二轮独立按锁与票号顺序重读提交队列、分片锁、短写补全、checkpoint 排空、普通 WAL 与 extent 适配。冻结前再次核对字节预算、磁盘 I/O 中仍未结算的队列额度、连接错误与大回复。加权额度只有在 I/O 完成后才能释放；等待额度的写者可在持有受影响分片锁时帮助推进先前票号，I/O 领导者不需要反向获取这些分片锁。12 种新旧版本往返组合（六种路由，各有和无 checkpoint）均验证旧程序可读回新文件、可继续写入，最终由新程序再读。[跨版本结果](results/cross-open.csv)

终版本地 Rust 测试有 239 项通过。对实际服务另有 72 组命令／系统调用对照、上述 12 种跨版本组合、9 个 TCP 同步或短写故障与发布时序案例，以及 2 个专门停住 Write 路径的用例。9 个案例涵盖正常返回和故障返回。SIGKILL 重开验证的是进程终止后的文件状态，验证设备断电后的持久性还需要相应硬件实验。[TCP 故障结果](results/tcp-gates.txt) · [Write 可见性和屏障结果](results/tcp-write-gate.txt)

## 复现

TCP 对照 ELF SHA-256 为 `df30d037621a9c582b3d0e16f387aa38012bc0df5d90e21c23ea8ed6e9a6677e`，最终候选为 `079e9b8bea76953287a80fa7dcfefbc2cab254f6a1ab8b06c3e11d01510b1387`。计时使用 Linux x86-64、内核 6.18.64、真实卷 `/dev/vdb`（ext4，relatime）、Rust 1.100.0 release 和 Python 3.12。客户端与服务端在同机，不同进程。磁盘数据和进程全部在每个窗口单独创建。压力数据写入数据卷，TTL 算法模型使用临时文件。下面从仓库根目录运行。先把 `BASE` 设为提交 `784d6335` 的 release 服务程序绝对路径，`NAZO_BIN` 为候选 release 服务程序，`KIVI_BIN` 为 KiviDB 1.2.2 release ELF，`DB_ROOT` 为有空余空间的磁盘目录，`OUT` 为实验输出目录。TCP 服务可用 `cargo build --release --locked -p nazo-state-server` 在两个独立 worktree 构建。

```sh
D="$PWD/research/ordered-persistence"
mkdir -p "$DB_ROOT" "$OUT"
export BASE NAZO_BIN KIVI_BIN DB_ROOT OUT CPU
export HOOK="$OUT/audit.so"
cc -O2 -shared -fPIC "$D/probes/audit.c" -o "$HOOK"
python "$D/bench.py" --root "$DB_ROOT" --output "$OUT/tcp.csv" --batches 18 \
  --arms base="$BASE" strict="$NAZO_BIN" group="$NAZO_BIN" published="$NAZO_BIN" kivi="$KIVI_BIN"
python "$D/ratios.py" "$OUT/tcp.csv" published kivi
python "$D/bench.py" --root "$DB_ROOT" --output "$OUT/loaded.csv" --ops INCR --modes sync \
  --clients 16 --depths 1 16 --batches 64 --arms strict="$NAZO_BIN" group="$NAZO_BIN" published="$NAZO_BIN" kivi="$KIVI_BIN"
python "$D/probes/nazo_counts.py" > "$OUT/nazo-counts.csv"
python "$D/probes/peer.py" > "$OUT/peer-counts.txt"
python "$D/probes/peer_gates.py" && python "$D/probes/peer_faults.py"
python "$D/probes/peer_expiry.py"
python "$D/probes/tcp_write_gate.py"
python "$D/probes/cross_open.py" "$BASE" "$NAZO_BIN" "$DB_ROOT"
python crates/nazo-state-server/tests/linux/ordered_pipeline.py "$NAZO_BIN" "$DB_ROOT"
python "$D/ttl/ttl_replay.py" --old-server "$BASE"
```

原生驱动使用独立锁文件。主调用者曾固定在 CPU 8，可把 `CPU` 改为当前进程可使用的处理器编号。默认子进程 CPU 总量含进程启动，单独的 syscall 探针窗口不参与配对性能汇总。

```sh
cargo build --release --locked --manifest-path "$D/native/Cargo.toml" \
  --target-dir "$OUT/build" --bin ordered --bin init_extent --bin encoding
for kind in ordinary extent; do
  python "$D/native/ordered.py" --binary-dir "$OUT/build/release" --kind "$kind" \
    --cpu "$CPU" --root "$DB_ROOT" --output "$OUT/$kind.csv"
done
"$OUT/build/release/encoding"
CARGO_PROFILE_RELEASE_DEBUG=1 cargo build --release --locked --features fixed-clock \
  --manifest-path "$D/native/Cargo.toml" --target-dir "$OUT/build" --bin published
export PROBE="$OUT/build/release/published"
CSV="$OUT/native-published.csv" python "$D/native/published.py"
python "$D/native/published_gates.py"
```

复现普通单帧的否决实验时，将 `native` 目录复制到 `784d6335` 的独立 worktree 中同样的相对路径；首先应用 `native/natural-collection.patch` 得到普通并发队列也收集相邻帧的实验基线，单独构建 `--bin single`。三个试验都使用 `native/factors.py PANEL BASE_BIN TRIAL_BIN DB_ROOT OUTPUT`。第一次试验 `pack-all` 给试验臂应用 `native/pack-all.patch`；扩大窗口的 `pack-small` 使用 `native/pack-small.patch`。并发收集试验 `natural` 的试验臂应用 `native/natural-collection.patch`，对照臂使用原来的 `784d6335`；两臂均调用同一逐笔写 API。两次单帧试验的线程启动方式和工作量不同，各自配对汇总。[第一次短帧对照](results/single-results.csv) · [扩大窗口后的单帧对照](results/single-repeat.csv) · [并发收集对照](results/group-repeat.csv)


接收因素使用相同的 `DB_ROOT`、`OUT`、`CPU`。将 `RX_BASE`、`RX_EXCLUSIVE` 分别指向追加读取前的基线、独占读的候选服务程序。要复核先前两种共享 reactor 的候选，在两个副本中删去 `Connection::step` 对独占连接的判断；`RX_LIMITED` 保留 64 KiB 上限，`RX_TRIAL` 再去掉 `read_group_tail` 中的 `.min(REPLY_BATCH)`，得到 256 KiB 上限。导出四个绝对路径后执行下面的命令。`fair_ping` 使用一个核、32 组连续 MSET 与每 0.4 ms 一个 PING，计入等待调度的延迟。归档的 gzip CSV 可用 `gzip -dc` 直接读取。

```sh
for arm in trial limited exclusive recheck; do python "$D/receive/panel.py" "$arm"; done
python "$D/receive/idle.py"
export RX_HOOK="$OUT/receive.so"
cc -shared -fPIC -O2 "$D/receive/count.c" -ldl -o "$RX_HOOK"
python "$D/receive/trace.py"
```

发布窗口单因素的两个 worktree 均取公开提交 `c6e46d20143b79863aa99b72b35c9cb62d4fafbf`，只在加权臂切入最终版 `src/commit.rs`。在独立目标目录构建 ELF，再运行 `python probes/window.py FIXED_BIN WEIGHTED_BIN DB_ROOT OUTPUT`。
