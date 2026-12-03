# 单实例字节状态的显式保存对照

本试验测量相同的成功条件：内存写入返回后读者可见。显式保存成功后应能恢复该切点的完整状态。每轮保存允许与后半轮写入并发，最后一次保存覆盖所有成功返回的写入。每个新进程用独立目录，按种子重算期望值并逐键比对运行中和重开后的全部字节。故障下的中间代和跨键一致性由独立测试覆盖。

三臂共用 bench.rs。clean-full 调用 #101 已发布的 compact_bytes_cutrelease；clean-delta 调用同一份源码的 save_bytes_cutrelease，保留每分片 128 个脏键的上限；image 调用候选的 save。编译器、优化选项及数据发生器一致。原生表的哈希种子使用各实现默认值。写入只需覆盖，无需取回旧值；clean 返回的旧值在同一调用时段内丢弃，image 的公开写入 API 返回 ()。这些数据只适用于这种业务调用。

- 热点：1 MiB 活数据（256 × 4 KiB），65,536 次覆盖，八次并发保存。
- 分散：16 MiB 活数据（4,096 × 4 KiB），65,536 次覆盖，八次并发保存。
- 稀疏：16 MiB 活数据，每 32 次写保存一次，十六次共 512 次写入。
- 各负载使用八分片、四写者。写入键的分配按写者互斥，保证期望值可独立计算。每轮写入中点由五方 barrier 同时放行保存与剩余写入。吞吐统计自预填保存后至最后一次停写保存完成，含线程启动/同步；全周期另记建库、预填、重开、核对及析构。
- 每组六个种子、每臂独立进程，轮转执行顺序。吞吐/CPU/内存/写量和逐操作延迟在不同进程测量。延迟从传入已构造键值开始，包括返回旧值的析构。按操作区间与保存区间是否重叠提取真实保存窗口，P99.9 每个进程至少需要 10,000 笔相应观测。稀疏组同时报告样本数、P99 及最大值。分位数采用 nearest rank。保存时间变化会改变相交样本数量和构成，解读保存期分位数需同时查看全体写入分位数。
- 写量分别取 Linux /proc/self/io 的 wchar 与 write_bytes 差值。前者是写系统调用字节，后者是内核记账的存储写入字节。记录初始及最终留存的文件逻辑长度，并取运行期及重开后两次 VmHWM 中较高值。PSS 是运行期结束时的单点值。各指标均不估算设备内部写放大。
- 事先确定的判据：任何字节核对、跨分片恢复、故障切换不正确即否决。候选应相对 full 及已有 delta 对照保留同合同优势；若有稀疏写量或吞吐的稳定反例，不能替换两者。无法观察到足够保存期样本时，该项不能作为采用证据。通用 WAL 的 Write、Sync、通用原生对象与服务层须分别验证。

## 运行

在本次 #101 的固定基线应用 research/cpr-stage/snapshot.patch，并用 snapshot.sha256 核对测量源码。以下命令以 CLEAN 指该目录，IMAGE 指本候选研究 crate 所在目录，PRODUCTION 指 f02191bd 未应用补丁的生产源码。工具链为 Rust 1.100.0、Python 3.11+、Linux。

```sh
python3 build.py "$CLEAN" adapters/clean.rs bin/clean-full --target-dir build/clean
python3 build.py "$CLEAN" adapters/clean.rs bin/clean-delta --target-dir build/clean --incremental-save
python3 build.py "$IMAGE" adapters/image.rs bin/image --target-dir build/image --package nazo-epoch-image --features ''
taskset -c 0-4 python3 run.py --arm clean-full=bin/clean-full --arm clean-delta=bin/clean-delta --arm image=bin/image --rounds 6 --output results.jsonl --tmpdir tmp
python3 summarize.py results.jsonl > summary.tsv
python3 build.py "$PRODUCTION" adapters/wal.rs bin/production-write --target-dir build/wal
taskset -c 0-4 python3 run.py --arm production-write=bin/production-write --arm image=bin/image --rounds 6 --output wal.jsonl --tmpdir tmp
python3 summarize.py wal.jsonl > wal.tsv
```

build.py 记录编译命令、源码、锁文件、rlib 及最终执行文件的 SHA-256。run.py 为避免覆盖旧收据要求输出文件尚不存在，记录每次执行的参数、顺序、退出状态和实际二进制散列。
