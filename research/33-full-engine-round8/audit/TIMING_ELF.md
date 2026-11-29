# 第八轮实际计时 ELF 独立静态审查

## 结论与身份

**未发现阻断正式计时的静态问题。** 实际 normal ELF 保留原生值构造、真实表访问、发布、锁释放以及堆载荷回收。候选的现存键事务覆盖路径消除了两个提前分配的退休容器，但仍有新载荷分配、guard 容器、值移动及同步协调；4 KiB 内联值尤其仍有完整交换循环。该结论是编译产物准入，不是性能胜出结论。

审查者为 `full_harness` agent：是本轮 harness 作者，**不是生产候选补丁或退休测试作者**。本审查只读取冻结源码、构建记录和正式 ELF，使用 `nm`、`objdump`、`readelf`、`addr2line` 及 ELF 数据解析；没有运行负载、重编译或修改源码。它补充[生产补丁独立审查](RETIREMENT_INDEPENDENT_REVIEW.md)，不替代另一 agent 的 harness 审查。

## 绑定与准入

| 项目 | 绑定 |
|---|---|
| 实际计时文件 | `/workspace/scratch/9a14c82de1a3/bin/bench-full-engine-normal` |
| ELF SHA-256 | `8c8cb5c1cc8a70685340c944b5b7c488a0cc4c192c8f7d0d7fc493ebecac1775` |
| 源码冻结提交 | `68c0777e523d7790cf0be2b379184b6be9d8baa6` |
| 候选 `src/store.rs` SHA-256 | `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b` |
| 完整 Baseline SHA-256 | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| 编译器 | Rust 1.100.0，LLVM 23.1.5 |
| 构建记录 | [BUILD_normal.json](BUILD_normal.json)，features 为 `[]` |
| 机器证据 | [TIMING_ELF_EVIDENCE.json](TIMING_ELF_EVIDENCE.json) |

已重新校验构建记录列出的全部 15 个源文件、实际 ELF 和构建日志哈希；全部匹配。ELF 为 x86-64 PIE，本文地址是链接时 VMA，运行时应加装载偏移，不能直接当进程绝对地址。

`nm -S -C` 未出现 `bench_full_engine::census` 或 `bench_full_engine::phases` 模块符号。单独的符号缺席不能排除内联，因此还核对了 `main.rs` 的模块、构造/Drop 计数和 worker 采样均受编译特征控制，以及 default features 为空的构建命令。[正式 release 准入记录](RELEASE_SMOKE.json)由主 agent 执行，绑定同一 ELF：7 个极小公共路径均成功，`correct=true`、`census=null`、`phases=null`，全部线程绑核成功。本审查只读取该记录。

正常 binary 仍有程序本身的进程/线程 CPU 计时、latency pass 计时及引擎原有时间语义；不能把“没有 phases hooks”写成“整个 binary 没有时钟调用”。JSON 输出中的 `census`/`phases` 字段名仍在也属正常。

## 原生 4 KiB 路径没有消失

| 实际位置 | 静态证据与边界 |
|---|---|
| 候选 inline `Native::pair` | `0xe8740`，4800 字节机器码；对应完整公共 transaction 路径，包含 pair 与 txchurn 的读写分支。 |
| 两个新内联值 | `0xe8ed2`、`0xe8ee3` 调用 `memset`，长度分别为 `0x1000`，填充值来自递增后的版本。 |
| staged 值搬运 | `0xe8f24`、`0xe8f50` 仍执行分别为 `0x1000`、`0x1004` 的 `memcpy`；候选没有变成仅交换两个指针。 |
| 现存键发布与退休 | `0xe9440–0xe949f` 是 SIMD 双向交换循环；每次处理每侧 64 字节，循环 64 次，交换整个 4096 字节区域；`0xe94a1–0xe94b0` 再交换 8 字节版本。DWARF 指向 `store.rs:491` 的 `mem::swap`。 |
| 缺失键真实插入 | `0xe96b5` 把完整 `0x1008` 字节值复制进表槽，前面的分支也保留必要的表扩容路径。 |
| 单键真实读取 | 候选 inline point 在 `0xcf445` 根据运行时 probe 读取表内 payload 字节；`0xcf44f` 读取版本，`0xcf45f` 比较内容，随后返回参与 worker checksum 的结果。 |
| 单键真实构造与发布 | `0xcf4eb` 直接在目标值位置完成 4096 字节 `memset`，`0xcf4f1` 存储新版本，然后 `0xcf4fd` 释放写锁。普通 point 优化后的原地构造在 Baseline 和 candidate 均存在。 |

在这个 **normal** binary 中，`NativeInline` 没有用户 `Drop`，因为计数用的 `Drop` 实现只在 census 特征下编译。内联旧值的元素析构是平凡操作，可以被优化掉；Store 的表及容器回收仍保留。此前独立 allocation census ELF 中观察到的末尾 8240 字节数组搬运，不能照搬到此处：本 ELF 的成功清理段在 guard release 后只保留按需的退休记录容器释放，没有那个 census 专属搬运。完整 4 KiB swap 循环在本 ELF 中则确实存在。

`NativeVec` 也没有 `Clone` 要求。其正常析构依赖内部 `Vec` 的真实 `free`，所以原生生命周期不能仅由内联类型的平凡析构代替。

## 消除的工作与保留的工作

Baseline inline pair 在 guard 的 32 字节分配之外，于 `0xe39d8`、`0xe3a17` 提前分配 8208 与 8272 字节，分别对应两个值的退休 `Vec<V>` 和两个完整记录的退休 `Vec<Record>`。Baseline Vec pair 对应的额外分配是 `0xe6e8e` 的 64 字节和 `0xe6ec1` 的 128 字节；这些是所有权描述结构的容器，64 B/4 KiB payload 的堆分配另计。

候选 inline pair 仍在 `0xe883f` 分配 32 字节的 guard 容器，但 callback 之后把 `retired_records` 初始化为空，没有 Baseline 的两个提前分配。`0xe927b` 对 `RawVecInner::grow_exact` 的调用位于**确有记录可删除且退休容器尚空**的分支，DWARF 对应 `store.rs:480` 的 `reserve_exact(N)`。因此正确表述是：现存键覆盖消除两个退休容器分配；实际删除保留一个按需退休记录容器。它不是“事务零分配”。精确动态次数仍以[独立 allocation census](../census/README.md)为证。

Vec pair 的新载荷在候选 `0xec12b`、`0xec157` 执行真实 `malloc`，长度来自运行时 bytes 参数；`0xec14e`、`0xec220` 的 `memset` 填满对应载荷。它们覆盖 64 B 与 4 KiB 两种运行配置。

成功覆盖的旧载荷清理顺序在实际机器码中也成立：

1. 候选 pair 的 `0xec9b7` 调用 `0xb8120` 的 guard-drop helper。
2. helper 在 `0xb815c` 逐个释放写锁，必要时调用 unlock 慢路径，然后释放 guard 容器。
3. 返回后，`0xec9ec`、`0xec9fa` 才 `free` changes 数组持有的旧 payload；后续分支再回收真实删除的记录及其容器。

普通单键 Vec 的 `malloc → memset → publish → unlock → free old payload` 也保留：可见 `0xd073e`、`0xd0770`、`0xd07cb`、`0xd07e4`。最终 Store 析构的共享 helper `0xb84e0` 中，`0xb85d1` 释放各 resident payload，`0xb8523` 释放表，`0xb85e7` 释放 shard 数组。以上只断言成功路径的旧 resident 所有权释放顺序，不把异常路径扩展成新保证；错误、panic、N=0、索引失效及 Drop 测试范围见生产补丁独立审查。

## 未改的单键路径：计算序列相同，完整函数没有合并

对 `Case::perform::<0>` 的完整指令序列进行地址归一化：内部跳转改为函数相对地址，保留所有外部调用目标和 RIP 数据目标，然后逐项检查差异。没有仅凭函数大小判定相同。

| 对照 | Baseline | Candidate | 各自机器码大小 | 归一化后剩余差异 |
|---|---|---|---:|---|
| native inline point | `0xcd3b0` | `0xcf070` | 1467 B | 2 处等价模式跳表引用，6 处 panic 位置记录引用 |
| native scalar point | `0xcdd70` | `0xcfa30` | 1267 B | 同上 |
| native Vec point | `0xce650` | `0xd0310` | 1553 B | 同上 |
| bytes point | `0xd0d30` | `0xd1230` | 1273 B | 2 处等价跳表、1 处下列 put 调用、1 处 panic 位置 |
| bytes `Bytes::put` | `0xed5f0` | `0xedaa0` | 1189 B | 3 处 panic 位置记录引用 |

解码 ELF 相对重定位后的 `Location` 记录，确认差异来自 Baseline/Candidate 的源码文件路径，以及 `native!(baseline)` / `native!(nazo_state)` 两行宏调用位置。模式跳表四个目的地相对于各函数入口完全相同；bytes put 自身也已逐指令对照。仅对这些已经验证的引用做显式替换后，五组指令序列均相同。完整差异地址保存在证据 JSON。

这些 whole-function 入口和机器码区域仍不同，**没有被合并成同一地址**。另一方面，Baseline/candidate 的四个事务具体实现都调用 `0xb8120`，确实共享 guard-drop helper。ELF 只展示结果，不能准确指定是 ThinLTO 的哪个 pass 形成这种 helper 共享。

这使普通 point 成为有效的未改路径对照，但不保证独立运行耗时相同。代码布局、指令缓存、分支预测、调度及运行次序仍可能造成差异。不可把这些 point 控制项的噪声改善写成退休候选的算法收益，也不能由这五组函数推断所有 worker、cleanup 或事务机器码全都相同。

## 共享锁 RMW 与写者慢路径的实际位置

候选 native scalar point 足以给出普通读取的明确位置：`0xcfd03` 使用 `lock cmpxchg` 增加 reader 状态，`0xcfddd` 使用 `lock xadd` 减少 reader 状态；它们修改同一 shard 锁字。读 admission 失败会在 `0xcfba6` 调用 `lock_shared_slow` (`0xdf0b0`)，释放读锁也可能进入 `0xdf540`。因此共享读不是只有不可变 payload load。

写 fast path 在 `0xcfbfa` 尝试 `lock cmpxchg`，失败分支于 `0xcfe76` 调用 `lock_exclusive_slow` (`0xdf7b0`)。这个实际慢路径里存在 `pause`（例如 `0xdf840`、`0xdfb80`）、队列协调的 RMW、`sched_yield` 调用和 parking。`0xdfa97–0xdfaae` 设置 Linux futex wait 的 syscall 参数并调用 libc `syscall`；DWARF 回溯到本次链接的 `parking_lot_core` Linux parker 和 `parking_lot` 写锁慢路径。它们确实在正式 ELF 中，而不只是源码中的潜在实现。

pair/txchurn 的 read role 使用公共 `transaction` 返回 `Keep`，因此仍先取得事务需要的独占锁；不能把普通 point read 的共享锁路径当作事务 read role 的锁模式。

上述地址定位了可进一步观察的同步和调度位置，**没有测得**锁字缓存行转移次数、HITM、实际自旋/park 占比或任一 P99/P99.9 的归因比例。4 KiB swap 的逻辑读写规模、静态指令条数和代码字节数都不是 cache/coherence traffic 测量；`memcpy`/`memset` 的最终 libc 实现还由运行时解析。正式计时、角色分布、线程 CPU/上下文切换与单独 diagnostic pass 才能判断这些位置在本轮负载中的实际代价。

## 可复核方法

证据 JSON 记录了函数入口、长度、精确指令位置、完整 point 差异和数据重定位解释。复核命令均只读取文件，例如：

```sh
sha256sum /workspace/scratch/9a14c82de1a3/bin/bench-full-engine-normal
readelf -h /workspace/scratch/9a14c82de1a3/bin/bench-full-engine-normal
objdump -d --no-show-raw-insn --start-address=0xe8740 --stop-address=0xe9a00 /workspace/scratch/9a14c82de1a3/bin/bench-full-engine-normal
addr2line -a -i -e /workspace/scratch/9a14c82de1a3/bin/bench-full-engine-normal 0xe9440 0xe927b 0xec9b7 0xec9ec 0xdfaae
```

构建记录、静态证据和准入 smoke 共同支持继续正式矩阵。是否接受候选改进，仍由完整路径的性能收益、尾部与资源回归边界决定。
