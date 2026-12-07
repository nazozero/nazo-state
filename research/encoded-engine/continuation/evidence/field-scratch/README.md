# 有界的字段回滚暂存

在 0c263b82 中，回滚使用 SmallVec<[u8; 32]> 保存被编辑的原字节。新版本把相同的 32 B 留在固定数组，以编译期已知的 N 选择数组片段或独立 Vec。只有超过 32 B 的字段会请求堆空间，try_reserve_exact 的错误在回调和修改前返回。原字段仍然在同一把写锁下编辑，失败和 panic 仍由同一 FieldEdit 析构恢复。大缓冲和未使用回调在锁释放后退出作用域。两个工作树用独立 Cargo target、同一 Rust 1.100.0、release、fixed-clock 和关闭 debuginfo 的库构建，变更见 implementation.patch。两个实验各自链接一个额外的独立消费端。全部 A、A、B 六种执行顺序都实测了。

第一组调用仓库 field-update/bench.rs 中的通用字段更新和完整写回。64 个 Memory 键与单个 durable 键在结束和重开时核对全部字节。每模式 108 进程，三个逻辑长度、两种 API、三个进程臂、六轮。Memory 32 B、4 KiB、512 KiB 的字段耗时比分别为 0.924×、0.881×、0.913×。512 KiB 的 A/A 已为 0.916×。4 KiB 整值对照线程 CPU 升到 1.109×，其代码也随整个消费端重新链接。这组的 CPU 使用 schedstat，计时很短时会有零值。普通 Write 的 32 B 字段耗时 1.070×，Sync 同格 0.932×，Write 的 4 KiB 与 512 KiB 分别 1.003×、1.019×。同一台共享主机另有生命周期与多种负载运行。不能从上述全部过程比较中归因磁盘的速度变化。

第二组专门测实际字段宽度，逻辑值均为 4096 B、字段从偏移 13 开始。每个进程执行 1,048,576 次，改字段首尾两个字节，计时后逐字节与自己的模型核对。accept 的修改均应成功；reject 在每个键上每十六次拒绝一次并检查原值。Linux x86-64 的线程 CLOCK_THREAD_CPUTIME_ID 计覆盖整循环，P99 从每 256 次抽样一次得到。以下均为六对中位数。144 个独立进程包含同一 ELF 的第二个控制臂，其逐轮数据也在 widths.csv。新机制在八格 CPU 中位数均下降。

| 字段宽度 | 成功 wall / CPU | 部分拒绝 wall / CPU |
|---|---:|---:|
| 8 B | 0.800 / 0.793 | 0.723 / 0.723 |
| 32 B | 0.815 / 0.805 | 0.704 / 0.704 |
| 33 B | 0.857 / 0.855 | 0.848 / 0.848 |
| 512 B | 0.890 / 0.890 | 0.807 / 0.805 |

32 B 和 33 B 跨越暂存边界，既有短栈大字段和持久化回滚测试另行覆盖。小字段 P99 有离散计时影响，如 8 B 成功的中位比为 1.000×、33 B 部分拒绝为 1.062×。这项局部改动不影响日志格式，也不意味着整体原生对照通过。独立 checkout 重建、最终公开运行时托管实测与前述本地 A/B 属于不同证据。

复现时在 0c263b82 和 4418cf26 为各库分别设置 CARGO_TARGET_DIR，执行 cargo build --release --locked --features fixed-clock --lib。用仓库 persistence/compile_bench.py 的 build 函数将 field-update/bench.rs 链接两次，执行 probe.py 的 before after output device 参数，并给出 --mode 与 --cpu。额外的 widths.py 期望工作目录的 build-before/release 和 build-after/release 中已经生成库，接收仓库、工作目录和 CPU 三个参数；若目录不同，先将归档中的 widths.rs 放入工作目录。四个消费端实物与 SHA256SUMS 均已保留。[消费端 ELF](field-consumers.tar.xz) · [额外宽度驱动](widths.rs) · [校验与回滚测试](correctness.log)

对最终公开源树的另一次独立验证使用线程局部的故障分配器。32 B 行内操作成功，33 B 恰在 reserve 时返回 OutOfMemory 且回调未执行。三个未使用回调的捕获对象析构时可以在同一分片重新读取；33 B 编辑回调 panic 也恢复了值、地址和期限。另以 4096 B 数据和偏移 2049 的 33 B 字段在原始 WAL 写入处注入错误，Write 和 Sync 均恢复完整原对象、精确期限和原 WAL。该故障点位于回调已写完字段之后。驱动、记录与 GNU/Linux 环境身份均有归档。[独立分配失败、析构与 WAL 拒绝验证](field-fault-review.tar.gz)
