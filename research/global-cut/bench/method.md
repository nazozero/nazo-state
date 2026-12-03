# 实验合同与复现

同一公开驱动比较冻结 #103 原引擎、组合研究引擎及官方 kevy-embedded 7.0.0。前身的原始数据和独立汇总保存在根目录，final 下保存最终构建和最终同时段四臂原始数据。结论采用 final。

## 保存与恢复

| 臂 | 普通覆盖 | 调用保存时执行的操作 | 验证的恢复路径 |
|---|---|---|---|
| combined | #103 AsyncWalAndSnapshot，OsManaged，以 try_put_shared 准入。Full 时对同一共享值 yield 后重试，整个重试计入延迟 | save_checkpoint，8 个分片一起取序列切点并独立发布可复用归档；在本地 WAL 真实轮换下运行 | 活库关闭后正常重开；另从归档恢复到新工作目录，再核对全部值 |
| local | 冻结 #103，同上 | 按顺序对 8 个分片调用 flush_shard，不同分片可以采用不同业务时点。OsManaged 先前异步生成的镜像并不因这次调用全部重新同步 | 活库关闭后正常重开 |
| aof_fence | Kevy 官方 set + AOF AppendFsync::No；关闭自动重写，设置手动 TTL reaper | 官方 fsync_aof，按分片刷新和同步 AOF | 活库关闭后正常重开 |
| aof_snapshot | 和 aof_fence 完全相同 | 官方 save_snapshot，逐分片将 RDB 与后续 AOF 更新一起提交，无外置全库切点归档 | 活库关闭后正常重开 |

昂贵的全库归档覆盖更强的业务承诺。局部屏障的比较给出启用归档的成本，不用于证明可以用局部 flush 替代跨分片恢复。两种 Kevy 臂均编译自同一官方锁定发行包，仅启用 core 和 persist。Kevy 无阈值自动重写，快照臂会按其原生合同完成独立的逐分片 RDB/AOF 发布。Nazo 的物理轮换是独立后台行为，64/512 KiB 阈值针对该机制，不表示各引擎做了同种或同数量的磁盘工作。

## 负载

基于 #102 原作者 bench.rs 的键、值、确定性修订和屏障负载。每个进程使用新的空目录，预填 4,096 个 4 KiB 二进制值，用实际臂保存一次、关闭并重新打开，再计分。四名写者各自只覆盖其键子集；所有写者到达每轮一半后保存线程与剩余写入竞争，下一轮等前一轮结束。八次并发保存后再停写保存一次。主格每写者每轮 1,024 笔，共 32,768 笔，Nazo 阈值 512 KiB/分片；稀疏格每写者每轮八笔，共 256 笔，阈值 64 KiB/分片。两臂使用 #103 默认队列条数和字节上限。

三台 AMD EPYC 9K65、Linux 5.4.241、overlayfs，各臂共享同一固定的五个逻辑 CPU（对应四写者及保存线程；后台 I/O 线程也在其中）。提供的容器各有八个 CPU 的配额。分散格每台四个相同固定种子，四臂按种子、主机和计时开关轮换顺序，保证主格每个位置各出现一次；稀疏格每机一个共同种子，跨机旋转顺序。每轮每臂使用两个全新的进程，分别关闭及开启逐写时钟。所有值由共同驱动生成。Nazo 两臂使用相同的共享值准入；Kevy 公开 set 接受字节切片，内部分配归其实现承担。

## 测量

吞吐是成功完成的写数除以从预填重开以后至最后一次停写保存成功的 wall。drained_ops_s 另含 Nazo 顺序 drain_shard 完成；这一步跟在最终保存之后，使待写队列在计数时为空。窗口 CPU 包含全部线程。保存时间是一个进程八次并发调用的中位。P99/P99.9 只在另一个逐写计时进程中统计直接与并发保存重叠的逻辑写操作，覆盖准入失败后的重试；至少 10,000 个观测才报告 P99.9。稀疏格不具备 P99.9 样本量。与各臂保存时长不同，相交样本组成会变化。全窗口分位数也保留在 CSV 和 JSONL 中。

Linux write_bytes 是内核记账写量；wchar 是逻辑系统调用字节，均没有设备内部写放大含义。保留空间是所有常规文件实际逻辑长度的总和，窗口后先对活库校验、关闭，再分别统计 live 与 archive。8 个实际 shard manifest 的 generation 在预填关闭与最终关闭之间的差之和给出已发布的物理轮换数，以 worker 内部统计互证。后台工作可能在 drain 后、关闭前完成最后一次轮换。成功数、WAL 记录数、Full、pending、文件代及每轮保存耗时逐进程记录。

活库重开与归档恢复分别启动新进程。报告 CPU、计时、写入字节及方法返回时的该恢复进程 VmHWM，然后独立生成预期值并全量核对。归档恢复方法计入建立、同步、打开新工作目录的成本，落地产物的逻辑大小独立保留；此时原归档及原活库仍然存在。各恢复进程均使用热系统页缓存，未验证物理掉电；这些窗口也不包含应用自行把流量切换至新目录的时间。

## 收据

final/0js、final/78t、final/bad 下的 raw.jsonl 和 env.json 含全部新进程原始行和资源环境。final/rounds.csv 每行含同机同种子同臂的两个计时版本；final/absolute.csv 与 final/ratios.csv 列出各机与汇总的绝对中位、范围、实际可用轮数及组合/对照配对结果。百分位可用轮数依该分位门槛而异。可用 python reduce.py final 独立复算。

每个引擎 ELF 和驱动摘要见 final/SHA256SUMS。nazo-verify-103 的基线为 01c36528618a3817bb197fa0c01ea4b22ef64f55。final/combined-source-sha.json 列出参与最终组合构建的每一份 shard 源码与 Cargo 锁及 manifest；final/combined-src.tar 保存当时读取的源字节。Kevy 的锁和包装入口在 kevy/。Linux 上使用 Rust 1.100.0、Python 3.11+，运行 sh rebuild.sh <含原提交的仓库> <尚未存在的构建目录>。精简包的 final/build-identity.json 记录原始编译器、优化、驱动及产物身份；最终组只重新编译组合，三个对照沿用完全相同 ELF，在最终窗口重新执行全部轮次。

F3 加入窄对照。四臂结束后每台执行两种子（91111、91128），同一个 32,768 笔分散主格，由同一 ELF 的 F3 与 #102 原版 Epoch 各执行开时钟/关时钟两版。四写者、8 分片、保存频率、数据、CPU 亲和与其他窗口完全一致。#102 image.insert 接管同一驱动生成的 Vec，普通写在内存生效；image.save 发布全库切点，重开原目录得到该切点。F3 的准入、后台异步 WAL、本地轮换、独立归档均打开。#102 无外置归档，本地数据库本身保存完整切点。比较保存合同与实测 CPU/写、吞吐和在线延迟时，应保留这个普通写及常驻持久状态差异。运行 python reduce.py final --narrow 生成 narrow-*.csv；各机 narrow.jsonl 保留原始 8 进程。前身初版和 E2 的原始数据分别留在本目录和 e2/，不混入 F3 统计。

## 官方 Kevy 7.0.0 在本面板执行的磁盘操作

带 AOF 的 save_snapshot 与 Kevy 仅 RDB 的 without_aof 是两条不同代码路径。本面板的两种 Kevy 臂都打开 AOF。官方 kevy-embedded/src/store_persist.rs:229–239、253–278、289–305 依次对每个分片锁定并冻结 COW 视图、启动 AOF tee、在锁外写并同步临时 RDB，再在分片锁内 commit_snapshot。在 kevy-persist/src/snapshot_commit.rs:70–109，新 RDB 被重命名到位，新的 AOF 写入包含快照 ID 的基帧并 sync_all。kevy-persist/src/aof_rewrite.rs:253–284 把自冻结以来的 tee 后缀追加到临时 AOF、sync_all、rename 到活动 AOF 路径、重新打开活动句柄、递增 rewrites_total。八次并发保存及最后一次停写保存全部成功，据 API 调用和发行版源码推导，每个计分进程的窗口内应有 9 × 8 = 72 次分片级 RDB/AOF 重置；本驱动没有读取 Kevy 的内部重写计数器。Nazo 轮换数则直接由两次关闭后的 manifest 代数之差测量。显式 fsync_aof 的源在 kevy-embedded/src/store_persist.rs:74–83 和 kevy-persist/src/aof_queue.rs:126–137，逐分片 flush 并同步 dirty AOF，干净分片可直接返回；这条路径本身不创建 RDB 或轮换 AOF。

每个分散主格指标最多 12 对。相交 P99.9 单臂有效数为 F3 12、local 12、aof_fence 0、aof_snapshot 12；对应 F3 对三个对照的实际配对数为 12、0、12。所有稀疏臂均 0 对。独立的 F3/#102 窄面中，F3 有 5 个有效轮、#102 有 6 个，配对后 5；全时段写 P99.9 的四臂及窄面均有全部配对。具体样本量是各进程实际相交数，见 rounds.csv 和 narrow-rounds.csv。
