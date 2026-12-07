# 普通 WAL 回收、条件取走与多键快照

基线为 #141 合并后的 `f572ebd2`。Linux x86-64，AMD EPYC 9V74，Rust 1.100.0，ext4。采用三项互相独立的改动。每窗的汇总、反例及同一二进制的重复基线在 `windows.zip`。配对比先按轮计算再取中位数；A/X/B 面板用同轮 A 与 X 的几何均值作分母。

| 实验 | 本轮结果与边界 |
|---|---|
| 普通 WAL Checkpoint | 16 个 64 KiB 活值，128 MiB 历史，双基线六序。Write 写者等待 A/X/B 为 11.301 / 11.554 / 2.115 ms，Sync 为 13.628 / 13.586 / 2.747 ms。切点全程配对为 1.031、0.962 倍。1 MiB 历史的首轮八对 Sync 等待比 0.973。 |
| 关闭旧文件 | 48 个无延时注入窗口均捕获链接数为零的旧 inode。候选在 1 / 16 / 128 MiB 历史上实际 close 中位耗时 0.078 / 1.283 / 9.702 ms。回收仍在调用线程完成，第二切点在拿任何分片锁之前排队。132 个性能窗口均跨版本重开；另有六个暂停关闭/屏障/第二切点/强杀窗口。双工作线程的真实 TCP Sync 也在关闭暂停时确认了 MSET 和 DEL，强杀后由基线逐值重开。单线程 TCP Write 的其他连接仍与切点共用一个 reactor。 |
| 嵌入式校验后取走 | 同一二进制与同一普通 WAL 内交错 `update + to_vec` 和 `try_take`。512 KiB 下，Write / Sync 完整循环配对吞吐 1.895 / 1.233，线程 CPU 0.576 / 0.756。各模式各臂 1,728 个返回值，后者全部移交原缓冲。取走调用的 P99 比为 0.014 / 0.367。64 B Sync 吞吐比 0.998，取走 P99 比 1.208。独立新进程初筛中 512 KiB Sync 配对吞吐为 0.770，同库交错改善了对照。原先无条件 remove 已支持所有权移交。 |
| 多键读取 | 默认 256 分片、1,048,576 个键。八键和十六键的墙钟/CPU/P99 配对为 0.728/0.716/0.809 和 0.741/0.744/0.847。百万键三键 CPU 为 1.071，512 分片热集八键为 1.056。最多 256 个分片用临时位图升序取锁；更多分片按路由排序。两路共享物理查表循环，无常驻目录。 |
| TCP MGET | 16 键、两服务核、P32，主线/完整候选/Valkey 9.2.1 为 508,653 / 570,644 / 192,307 命令/s，流水 P99 为 152 / 139 / 523 µs。单核八键含竞品面板的配对吞吐 0.858，同机双基线长窗为 1.236，窗口方向不稳定；最终长窗末轮与另一个观测短暂共用 CPU，剔除该轮后比值为 1.266。 |
| 大值 Memory DEL | 512 KiB、八键回填及删除，主线与 Valkey 的 SET CPU 为 194.10 / 54.51 µs/键，DEL 为 18.73 / 3.34。SET 轻微缺页为 124 / 0.08 次/键。只改变主线进程的 glibc 保留策略，SET CPU 为 61.58 µs，但 DEL 后 RSS 从 3,250 升至 7,700 KiB；Valkey 为 12,556 KiB。三个提前压缩接收缓存的原型收益不稳，均撤回。 |

公平解锁试验只在 `try_write` 遇竞争后使用 `unlock_fair`。两个写者单热键六轮吞吐/P99 为 0.928/1.117。把竞争 Sync 的 CRC 提前到各调用者，四调用者、同热键、16 和 256 KiB 的 P99 分别为 1.163 和 1.541 倍，60 窗恢复与前驱校验通过。两个原型均撤回。持久化 TCP GETDEL 的直接发送与 #140 的否决路径重叠；初筛和双基线复核方向不一，沿用 #141 的服务实现。

开放到达的排队尾部随 CPU 配置改变。目标 20 万条/s、GET、三服务核 2–4 和四客户核 5–8，六个 A/X/B 次序里，候选实发 P99 相对两基线为 1.129，计划至收全 P99 为 4.564，绝对中位数为 11.53/18.71/57.88 ms。10 万条/s 吞吐与目标持平，两个 P99 配对分别为 1.023、1.265。将服务固定到 0–2、客户固定到 4–7，20 万条/s 重做十二轮，吞吐/实发 P99/计划 P99 为 1.001/0.965/0.666。三服务核、三客户核的 GET/SETEX 初测也在压缩包内。单键 GET 没有使用新批读分支；本轮没有证据把差异归于调度算法，也没有证据认为高负载排队问题已解决。

## 最小复现

- 在基线、候选各自的临时检出把 `wal_retire.rs` 复制到 `examples/`，分别运行 `cargo build --release --locked --features persistence --example wal_retire`。运行 `taskset -c 4,5 python3 wal_retire.py BASE_EXAMPLE CAND_EXAMPLE EXT4_DIRECTORY`。用同一参数运行 `close_cost.py` 得到关闭旧文件的真实时间。A/X 是同一构建。
- 将 `take.rs` 复制到候选的 `crates/nazo-state-server/examples/`，运行 `cargo build --release --locked -p nazo-state-server --example take`。每窗使用新目录，调用 `taskset -c 6 target/release/examples/take DIR write A 524288 48`。模式取 write/sync，六轮交替 A/B 开始；64 B 每块 512 笔。每窗在同一打开实例交错十二块，完整循环含覆盖写入、校验取走、全值比对和最终释放。取走 P99 只计原子调用，每种方法每轮 288 或 3,072 笔。
- 对两个临时检出运行 `python3 read_consumer.py CHECKOUT`，构建 `--release --locked --example shared_reads`。按 reads.csv 的 WIDTH、SHARDS、ROWS、calls 运行，例如 `taskset -c 0 env WIDTH=8 SHARDS=256 ROWS=1048576 target/release/examples/shared_reads batch 180000`。每 16 批采一次延迟并校验读值。TCP 复用 `../full-path-after-139/mget_peer.py` 的 run/workload，客户端 CPU 8，服务 CPU 0 或 0,1，WINDOW=8192、A/X/B 六序；含 Valkey 面板为 WINDOW=4096、A/B/V 六序。
- 大值分阶段复用 `taskset -c 3 python3 refill.py BASE_SERVER VALKEY_SERVER 2`；A/H 用同一 ELF，H 只在子进程改变 mmap/trim 阈值。逐笔 Sync 复用 `../encoded-engine/persistence/embedded.rs`，16 KiB 每人 256 笔、256 KiB 每人 64 笔。公平性用 `../type-aware-costs/receipts/counter-fairness.tar.gz` 的 fair.rs。定速面板复用 `../full-path-after-137/offered.py` 的 window，16 连接、4 KiB、每窗核验 131,072 个回复和 1,024 个键的值与 TTL。
