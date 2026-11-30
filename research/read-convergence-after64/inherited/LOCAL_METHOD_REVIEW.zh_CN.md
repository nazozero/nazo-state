# 追加方法审查：本地普通读取确认与 prepared 生命周期

本审查仅阅读源码与实验计划，没有编译或运行性能任务。审查对象为主控的新主机计划，以及 `research/read-convergence-after64/prepared/{src/main.rs,README.md}`。

**后续修正已核对：** 实测前 harness 已改为固定 N 项打乱 permutation，并在每 lifecycle 内重复 reuse 次，`trace_capacity_bytes=N×8`。因此下文第2节最初审查提出的“trace随reuse增长”问题已被消除，不适用于最终实测源码 `690fe7281523ef8686094148f1c17ab1092a3828ee40fa865317c6fbcd8c34ab`。最终模型边界是同一固定访问顺序重访，没有模拟每轮重新打乱或真实请求 trace。实际全部resident payload也已加入前后oracle，Vec/slice hash等价由独立RandomState核验。

## 1. 普通读取的最小必要矩阵

原拟 3 分片数 × 2 调用者数 × 2 引擎 × 2 pass × 5 轮 = 120 进程，建议缩为仅 throughput 的 **60 进程**：64/256/1024 分片、1/4 caller、Nazo/官方 Kevy、五次完整重复。

这一矩阵回答一个有限问题：#64 的相对差距、两家绝对性能随分片数的变化，以及单/多调用者的方向，能否在另一主机和相同冻结实现上出现。它不测缓存一致性周期、锁内部等待比例或读路径的物理耗时拆分。源代码未改，没有新候选需要完整尾延迟晋级门；#64 的独立 sampled pass 已提供尾部数据，因此无须为本次跨主机确认默认重跑 sampled。

五轮须按相同场景与 rep 配对，保留所有逆向轮，报告逐轮范围与有利轮数。按事前规则打乱顺序，保存完整 argv、启动顺序、操作数、wall/CPU 原值、环境及结果身份。请求流 seed 固定不代表 RandomState 的内部随机种子固定；默认 RandomState 的进程间分布属于该普通接口实测的一部分，不应悄悄用固定弱哈希消除。

主控已采纳：单 caller 固定 CPU0；四 caller 进程限制在逻辑 CPU0–3；取消本地默认 sampled 扩展。单计时锁串行执行，编译、剖析、归档传输和其他测量不与计时任务并行。

### 计时资格与边界

- `/proc` 可见 AMD EPYC 7763，但 `/sys` 拓扑/cgroup 不可见。只能声称四个逻辑 CPU allowlist，不能称四个独立物理核心、独占核或无配额节流。单 caller 也要固定单CPU，避免迁移变化混入单/多调用者比较。
- PMU 返回 ENOENT、task-clock 能打开，只能说明该接口可用；不能据此推断硬件计数器可用、设备不存在缓存代价或主机没有调度干扰。进程 CPU 时间已经给出 guest 执行成本，task-clock 不应被当作硬件 instructions/cycles 替代。
- 新矩阵若采用 2 s 测量、0.25 s 预热，应保留这一身份。#64 是 5 s 主面板、1 s 预热，两者数值不能无条件合并或把差异全归因于 CPU 型号。新结果仅为该环境/该协议的补充。
- 正式测量边界内的总 CPU、完成操作数和 wall 要可复算；报告单/四 caller 实际等效核数。明显的 CPU 份额不足、失败/中断、错误 oracle 需要记录，并按事前资格规则解释，不能仅补跑到有利结果。
- 无 cgroup 观测不妨碍报告这个 guest 实际完成的吞吐/CPU，但妨碍声明“已排除配额”“已隔离硬件独占”。缺乏 PMU 不妨碍跨主机复现，但不能完成物理因果份额证明。

在上述边界下，60 进程足以完成新增问题；没有发现需要扩展为完整四引擎面板或再次跑全部尾延迟矩阵的理由。

## 2. prepared harness 二审结论

没有发现阻塞性的构建、销毁、query alias 公平性或 checksum 问题，适合在验证可运行性后作为**合成稳定键生命周期诊断**。它不是记录到的真实业务 trace，也不能替代普通读取的 Kevy 对照。

确认的正确做法：

- 四种 mode 使用同一个 resident `Store<Vec<u8>, Vec<u8>>`、默认 RandomState、查询集合及访问序列。应首先比较 ordinary_vec/prepared_vec、ordinary_slice/prepared_slice，同一查询类型的成对结果；Vec 和 slice 的交叉比较同时改变指针元数据与表示，不应写成仅 preparation 效应。
- 每个 reuse round 是查询身份的一个 permutation，所有身份恰好访问 reuse 次；cycles 每次重新分配/构建/销毁句柄，因此放大测量不暗中增加单个句柄的复用次数。
- 总 pass 的计时包住完整 allocation/build/read/drop。阶段分解的 components pass 单独列出，且不混入总 pass 的吞吐或 CPU。
- ordinary 与 prepared 都消费完整值字节；计时结果和已知 expected checksum 比较，前后 oracle 比较返回的完整值或缺失状态。未发现只读指针而不实际消费值的捷径。
- 正向再逆向的 mode 排列平衡了线性时间漂移；块间旋转起始 mode。一个 PID 的多个 block/phase 不能冒充独立进程重复。主控已采用五个 PID、按 PID 聚合后再判方向。
- 句柄结构中既没有缓存值，也没有缓存桶指针；源码使用每次 read 的公开锁/探测/相等比较路径。core 实现保持冻结。

### 必须保留的限定

1. **短 phase。** 256 keys × reuse1 的默认 cycles1 很短，两个 CPU 时钟的固定开销会影响比率。主控已决定用 cycles 放大，每 phase 目标至少约50ms，且每cycle仍重付创建与销毁。资格应从实际输出检查，不能仅按预计操作量宣布达标。

2. **trace 的额外驻留。** 当前 trace 预生成 `keys × reuse` 个 usize。65,536 keys、reuse128 时 trace 本身为64MiB；各 reuse 之间的工作集随之变化。因此同一个 reuse 的 mode 比较仍公平，但不能把跨 reuse 曲线解释成固定缓存条件的纯摊销公式。报告应列 trace capacity，并把 threshold 只用于测得的具体工作量。

3. **内存端点。** memory_probe 在所有 timing 后运行，分配器已受前序 prepared allocations 影响。alive−before 的 RSS/PSS 增量可能为0，仅表示已保留页被复用，不能称句柄零驻留。必须同时列真实 handle size × capacity、共同 query/trace capacity，并保留“非峰值、非完整分配器统计”标签。

4. **暖分配器与同trace重访。** 多cycle持续复用同一访问trace和分配器可能复用已驻留页。这是该合成模型的条件，不能声称覆盖首次构建、冷启动或更换大量查询身份的路径。

5. **业务身份定位。** 模型假设应用已经直接持有稳定查询身份，不含从任意外部请求键寻找缓存句柄的另一层哈希表。真实业务若需要该路径，必须把索引、cache eviction和owner生命周期成本计入。

6. **范围。** 单线程合成只读结果不能自动外推到并发写/删除/TTL/扩缩容或尾延迟。现有句柄语义可由既有测试保证，但这些应用成本尚未在本诊断测量，不需要为了静态只读范围默认扩大全部矩阵。

7. **源码身份。** JSON里硬编码的 candidate SHA是声明，runner仍须以 source-manifest/实际Git身份核实生产输入，并保存 harness源码、Cargo.lock和实测ELF摘要。这样才能区分冻结生产实现与新增诊断本身。

## 3. 采用门槛

把 observed whole-lifecycle wall/CPU作为主判据，构建/销毁阶段数据仅解释代价来源；驻留明确写出句柄载荷和观测端点。若低复用没有收益，就如实给出边界。只有实际稳定业务对象已经拥有可直接使用的查询身份时，该模型结果才接近可采用建议。

本二审没有提出生产代码改动，也没有要求额外重跑已由 #64 提供的普通读取尾延迟。剩余目标是将有限新测量的身份、资格和解释边界保持完整。
