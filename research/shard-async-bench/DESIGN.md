# 单分片异步持久化性能验证

每个计分进程新建独立目录。四个写线程使用不相交的键集合和可重演的修改序列，物理分片仍可竞争。每笔覆盖均传入已有的字节向量，强制检查最终活库和重开库的全部字节。纯内存模式只核对活库。生产 Write 在返回前已提交至操作系统，其余内存 ACK 的故障合同见实现说明。

日常热集为 256 × 64 B、四分片、131,072 次覆盖。分散覆盖为 4,096 × 4 KiB、八分片、32,768 次写。稀疏覆盖为等量预填后仅执行 512 次写，无中间显式屏障。压力对照为 256 × 4 KiB、四分片、32,768 次写，比较常规队列和四条目的队列。默认模式每分片积累 64 MiB WAL 后触发快照。低阈值对照将热集和压力组调到 256 KiB，分散和稀疏组调到 4 MiB。SnapshotOnly 单分片定时器为 5 ms，结束时显式保存。

测量单元为一个成功的逻辑覆盖。Full 返回将调用者让出调度，并重新构造完全相同的输入。计入所有重试和重建时间。额外报告最后一次成功尝试的计时。无计时进程统计窗口吞吐、全进程 CPU、内核记账写量和系统调用写字节。计时进程以每笔操作前后两次单分片快照代数探针区分相交和未相交的写。探针略宽于计时间隔，边界样本可能多算。输出最近秩 P95、P99、最大值，分组至少 10,000 个样本才报告 P99.9。吞吐窗口包含线程启动及所有重试。另报四个写者完成至所有分片顺序 drain 后的间隔和吞吐。依次 drain 是基准工具在写者全部退出后的检查操作。生产 Write 成功已经提交至 OS。其 OS drain 是空操作。随后单独计量候选逐分片 flush 和生产 Write 的 written_prefix().sync()，给出累计吞吐与附加同步耗时。SnapshotOnly 发布状态镜像。其额外同步调用的语义不能等同于强 WAL 的逐笔承诺。

源代码执行于 Linux，前台写者独立记录 /proc/thread-self/io 的 syscw 和 wchar。非生产 Write 的每个受测进程须证明这两个前台计数都为零。RSS 取全生命周期 VmHWM，只比较不采延迟的进程。操作系统记账写量包含元数据记账，并不测量设备内部写放大。主矩阵为闭环固定工作量。定到达率和长窗口诊断另行计量。长期运行或任意调度条件下的尾延迟上界需要独立证据。

额外记录直至显式关闭的墙钟、全进程 CPU 和内核写量，覆盖可能推迟到关闭前的末次阈值压缩。此端到端窗口包含活库逐键核验。候选 close 返回错误会令试验失败。

固定到达对照将 4 个写者错峰 25 µs，每写者每 100 µs 发一次，合计 40,000 笔/秒，4 KiB 值、512 键、八分片，16,384 笔工作。生产调度使用单调时钟、绝对计划和 sleep。迟到任务仍按原顺序执行，计划不重置、不跳单。分别记录 API 延迟、计划到达到完成、调用开始时已累积的延迟。该延迟包含操作系统唤醒误差、建参和调用者积压，由两种内存对照观测下界。

复现使用本目录的基准驱动，运行时采用 [bbb263f](https://github.com/nazozero/nazo-state/commit/bbb263f0323cf2110173fa6a64542d070aa6680f) 的源码，其完整 tree 为 `b9e3590a294d14fed22f1e39e942f305735a5bd7`。从包含本目录的仓库根运行，DATA 指向希望测量的 Linux 文件系统上的临时目录。将输出文件放到新位置。run.py 使用排他创建以保留已有收据。

```bash
cd research/shard-async-bench
cargo build --release --locked --target-dir work/build
python3 identity.py work/build/release/shard-async-bench > work/identity.json
python3 run.py work/build/release/shard-async-bench "$DATA" work/rows.jsonl
python3 summarize.py work/rows.jsonl > work/summary.tsv
python3 summarize.py work/rows.jsonl --paired > work/paired.tsv
python3 probe.py work/build/release/shard-async-bench "$DATA" > work/sync.jsonl
python3 overlap.py "$DATA" work/overlap.jsonl
```

默认队列容量和字节限额在普通分散写与低阈值轮换组均沿用配置原值。额外 libc 同步探针依线程名分别记录应用写线程、分片文件线程、其他线程中的 fsync/fdatasync 调用，并转发到内核。它与计分进程分开运行，生产 Write 提供写系统调用正对照。另对降低阈值的自动快照与 SnapshotOnly 运行 OS drain + close 的纯异步调用序列，单独检查后台文件线程的同步调用。长窗口试验只将分散覆盖的次数提升到 262,144，三组种子各比较一次阈值轮换与 SnapshotOnly。

压力组同时测共享字节 API。shared 与 pressure 均限制为四项队列。shared 在逻辑调用开始前构造一次 Arc，Full 后复用同一键值。两臂均将让出调度、重新争取容量的整个过程计入逻辑延迟。
