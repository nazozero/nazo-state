# Q8 公平 byte 合同复核

## 范围与参与披露

本次只读核对修订后的 `REPORT.zh_CN.md`、固定 Rust harness，以及实际 registry 的 Kevy 7.0.0 源码；第三方版本与来源见 [KEVY_SOURCE.md](KEVY_SOURCE.md) 和 [KEVY_SOURCES.json](KEVY_SOURCES.json)。未读取尚未完成的 campaign 样本，未编译或执行引擎，也未据源码作性能结论。

本审查者参与了 Kevy 源码审查及 `run.py` / `PLAN.json` 编写，未参与本轮生产补丁或 Rust harness 编写。因此这是**公平合同复核，不是 runner 独立审计，也不是实验数字验收**。

## 修订核实与结论

未发现修订后仍未解决的 byte 对照合同问题。报告已经准确落实五项澄清：

1. Nazo 公共 `remove` 返回 `Option<V>`，本身允许调用者继续拥有 V；本轮 adapter 立即丢弃返回 owner，删除资源释放计入操作。`sweep` 的退休对象在锁外同步析构。两者均保留表 allocation。依据：`src/store.rs:311`、`bench/src/main.rs:156`。
2. 全量逐 key、逐 byte oracle 在每个改变状态的**阶段完成后**执行，不是每次写操作后执行。依据：`bench/src/main.rs:241` 及各阶段边界调用。
3. Kevy 完整 SET 的 raw occupied 快路径限定为本轮默认 `maxmemory==0`、命中未过期键；eviction 路径及 expired 后重插不能泛化为同一行为。依据：`kevy-store/src/string_set.rs:95,165,229`。
4. 原生 Key 是 u64；四种 Value 未实现 Clone。无 Drop 的 Scalar、Inline 不因析构计数器而改变被测分支。
5. 双方计时 byte read 调用相同 checksum，消费首 8 B 身份、接着 8 B 版本、末 8 B，共 24 B；全 payload 校验位于计时外。此合同不表示扫描整个 payload 的读带宽。依据：`bench/src/main.rs:40,152,187`。

另已核实：Kevy 使用公共 `set` / `get_with` / `del`；写入复制计费，借用读取没有更换成复制型 `get`。普通 DEL 经 `erase_mark` 按周围 control 选择 EMPTY 或 DELETED，不是无条件留下墓碑；raw occupied 删除是另一条路径。依据：`kevy-embedded/src/ops.rs:31,105,115`、`kevy-map/src/map_keyed.rs:245`。

大表 combined layout 达到 1 MiB 时，Kevy 尝试直接 2 MiB 对齐 mmap，失败回退全局 allocator。Linux 末次 Store handle Drop 尝试派发 detached free 线程，成功后不 join，关闭 TTL reaper 不取消该路径。因此双方先同步逐 key 删空，handle close 单列 diagnostic、排除可比总额的处理正确；其返回时快照不能证明表已回收完毕。依据：`kevy-map/src/alloc.rs:54`、`kevy-embedded/src/store_inner.rs:266`。

## 结果数字必须保留的内存口径

- `charged_used_memory_bytes` 是 Kevy 内部记账，已包含表的 `footprint`；直接映射的表 charge 已按映射长度计入。**不能再加 `mapped_reservation_bytes`，否则重复计数。** 它也不是 GlobalAlloc 精确 requested bytes。依据：`kevy-store/src/accounting.rs:104`、`kevy-map/src/alloc.rs:145`。
- `mapped_reservation_bytes` 是进程级、按 2 MiB 取整的当前映射长度；MADV_DONTNEED 释放物理页后仍可能保留该计数。它不是 RSS。GlobalAlloc census 不覆盖成功的直接 mmap。
- RSS/PSS 是整个进程的绝对值，包含 fixtures；latency 进程的阶段快照还包含 samples buffer。census 的 `net_live_vs_fixtures` 扣除了 fixture baseline，不能与 RSS/PSS 当作同一口径，也不能由两者之差推导精确碎片率。依据：`bench/src/metrics.rs:110,178,198,222`。
- Nazo 的 `table_allocation_bytes` 与 Kevy 的内部 charge 必须保留名称和来源差异。Kevy 公共 Embedded API 未暴露精确表容量或墓碑数，本轮相应字段为 null；不得把 charge 反标为已测得的 capacity。依据：`bench/src/main.rs:212`。

这些要求约束后续数字呈现；本次复核未检查或背书尚未完成的结果。
