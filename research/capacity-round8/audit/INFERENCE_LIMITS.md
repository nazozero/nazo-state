# Q8 覆盖核对与推断边界

> 历史测量身份说明：本文关于候选实现/最终被测ELF的结论绑定`77c844da8009131f89fba02628f563c28c0d0503`及原BUILD。最终交付源已撤回一行退休候选，保留24行API；新源没有另行计时。原342项计划中断于253份归档，正式census为0/38。后续范围与采用决定见[主报告](../REPORT.zh_CN.md)和[第二次中断审查](SECOND_INTERRUPTION_REVIEW.md)。


**用户提出的七个维度已覆盖到源码机制；其中退休成本另有最终 ELF 证据。物理缓存事件、精确碎片和独占硬件因果归因仍未完成。** 本文在 campaign 尚未结束时整理，不读取部分样本作采用结论，也没有运行引擎、编译或性能工作。作者同时参与 sweep 候选实现；本文不替代非作者实现审查。

固定输入见 [BUILD.json](BUILD.json)；最终 normal ELF 为 `ceff10c87b6421b7b7e8558bdf0961302b60c74ee22d6e9965681d355faec043`。以下 S 表示固定源码/正确性证据，E 表示该 ELF 的实际机器码，G 表示冻结二进制的语义 smoke/尺寸观测；完整计时和 census 应另行审读全部计划结果。

## 1. 覆盖及可以作出的判断

| 维度 | 已核实的具体机制 | 证据与尚不能推出的结论 |
|---|---|---|
| 容量演化 | 每分片取整；7/8 容量规则；EMPTY/DELETED 与 `growth_left`；增长或原地清墓碑的条件；显式 shrink 与随后 regrow。`capacity()` 是可插入下界，物理请求量看 `allocation_size()`。 | S：[NAZO_SOURCE](NAZO_SOURCE.md) §一、四；[容量正确性](CAPACITY_CORRECTNESS.md)。固定 live churn **可能**增长，不能说每种轨迹都增长或容量无界。维护的净收益须计入再次增长。 |
| 大对象移动 | resize/必要 rehash 移动 Record；已有 key 更新只替换 Value；owned Box/Vec 移动 header，inline 值位于 Record 内。sweep 已删除不需析构的退休集合，有析构时仅退休 `(K,V)`。 | S/E：[源码](NAZO_SOURCE.md) §二、三、[ELF](ELF_REVIEW.md) §二、三。实际 Scalar/Inline 退休 allocator/copy 工作消失；不能把所有权语义中的移动量直接当作 DRAM 流量。 |
| 删除后保留 | 普通删除不搬动幸存 Record，也不释放 table backing；逻辑到期可以先于物理清除；owner 析构、table dealloc、allocator 还页是不同事件。shrink 保留过期 resident，不能兼称过期清理。 | S：[源码](NAZO_SOURCE.md) §一、四、[容量正确性](CAPACITY_CORRECTNESS.md)。不是所有保留都属于泄漏或非必要成本；复用高水位容量有避免下一轮分配的作用。 |
| 分配与碎片 | table 请求、payload 请求、临时退休 Vec、增长时新旧表共存可分开记账。Kevy 大表直接 mmap 绕过 GlobalAlloc，映射长度还含 2MiB 取整。 | S：[Kevy 审查](KEVY_SOURCE.md) §三；[实验口径](EXPERIMENT_DESIGN.md) §五。census requested bytes、mapping reservation、RSS/PSS 不同。没有 usable-size/arena/页级证据，不能把 RSS−requested 叫碎片量，也不能给精确碎片率。 |
| Cache Line | 已记录宿主报告的 64B cache line；16B control group 与真实 Record/owner 步幅已查。G/E 中 Scalar/Boxed/Owned/Inline 的 resident stride 分别为 40/40/56/4128B；Q8 Boxed/Owned 退休 stride 为 16/32B。 | [SMOKE](SMOKE.json)、[ELF](ELF_REVIEW.md)。尺寸和寻址不决定一次查询的 cache-line fill 数；跨线不等于 miss。不得据 stride 推断 cache miss、RFO、TLB miss、DRAM 字节数或 false-sharing 收益。 |
| 哈希计算 | Nazo 普通操作的 query hash 用于分片与表探测；扩容/shrink 直接读取 resident hash。PreparedRead 可复用 query hash，但每次仍加锁并重新定位。Kevy 的 routing/map hashing、增长时 resident rehash 已分别追踪。 | S：[Store](https://github.com/nazozero/nazo-state/blob/77c844da8009131f89fba02628f563c28c0d0503/src/store.rs) 的 `prepare_read`、`mutate`、`transact`、`shrink_to_fit`；[Kevy 审查](KEVY_SOURCE.md) §一。相同 FxHasher 家族不等于相同调用次数或固定 CPU 差；也不代表可替换生产 RandomState 的安全合同。 |
| 内存访问依赖 | query→hash→shard/锁与 table header→control match→候选 Key/Eq→deadline/Value；堆值在 owner 指针后还有 payload 访问。Inline 免去该 payload 指针跳转，但增大 table stride、空桶空间及搬移量。 | S 与实际 read ELF 支持该依赖结构；它不是完全串行的 CPU 时间公式。乱序执行、prefetch、缓存命中与独立访问重叠不能由源码量化。依赖链缩短不自动等于完整生命周期更快。 |

## 2. 普通路径和完整引擎的边界

上述访问链只表达真实地址/数据依赖，不假设所有分支和字段每次都会执行。例如无期限项的 `live()` 不调用 clock；control tag 只筛候选，身份仍由精确 Eq 决定。Resident Hash 的用途是复用重建所需 hash，并没有在普通 probe 中重新加入 Q7 已否决的额外全 hash 过滤。PreparedRead 不缓存 bucket 地址，因此 shrink 后仍正确。[Store](https://github.com/nazozero/nazo-state/blob/77c844da8009131f89fba02628f563c28c0d0503/src/store.rs)、[NAZO_SOURCE](NAZO_SOURCE.md)、[容量正确性](CAPACITY_CORRECTNESS.md)

最终 E 比较的是真实 native `read/set` 和被调用方专门化为 `budget=1` 的 sweep，Key 为 u64，借用 callback 读取共同 checksum。它不是所有用户类型、完整 4KiB payload 消费或任意 callback 的机器码证明。F7/Q8 普通 `read/set` 的业务指令结构相同，仅 panic 位置数据不同；符号未合并、完整程序布局亦不同，故不能据此免除普通路径回退观察。Owned sweep 还增大了 379B，不能隐去。[ELF_REVIEW](ELF_REVIEW.md)

本轮计时走完整内存 Store 的公开路径，包含真实 hash、锁、表维护、payload 构造/删除和已声明的生命周期阶段；它没有覆盖产品所有服务模式。事务、借用、精确 TTL、WAL 不变及 reopen 有另外的正确性门，不能把这些测试称为跨产品 durable 吞吐或断电耐久性对照。Kevy 的逐 key DEL 与 detached whole-store close 必须分开；把 handle 返回当作完整释放，会破坏比较边界。[README](../README.md)、[容量正确性](CAPACITY_CORRECTNESS.md)、[Kevy 审查](KEVY_SOURCE.md)

## 3. 本轮无需再改的机制

- **继续采用 hashbrown 现成增长、删除、清墓碑和 shrink 算法。** 已核实其所处理的 tombstone、对齐、所有权与迁移边界；没有证据表明新表或自写阈值能降低整条生命周期成本。显式调用现成 shrink 已能把维护成本限定在调用者选择的时刻。
- **保留 Inline SwissTable、原生所有权、Resident Hash、精确 Eq 和 absent-only 插入。** 不自动装箱所有 Value，不改生产 hasher，不增加普通路径计数、自动缩容或容量维护分支。Box 与 `Box<[u8]>` 是调用侧类型选择，F7/Q8 同样采用的选择不能算作 engine patch 收益。
- **只删除已证明无后续用途的退休状态。** 无 Drop 时没有 owner 需保存；有 Drop 时保留 `(K,V)` 的锁外同步 Key→Value 析构。正常删除的所有权返回、必要锁、精确 deadline 和持久化确认不是可随意省掉的成本。不将本轮 sweep 结论扩张为事务退休集合改造。

这些选择来自 [NAZO_SOURCE](NAZO_SOURCE.md) §五、已固定的 Q7 否定结果及本轮正确性/ELF 核验；不是因为成熟算法永远无需优化，而是当前没有支持更复杂替换的证据。

报告阶段采用补充：上面的退休工作删除是候选机制，不是默认采用指令。完整周期与普通阶段已有反向观测，故24行显式容量API与1行退休候选分开交付，后者保留F7默认。相同crate来源也不等于相同哈希算法：Nazo用std Hash/FxHasher，Kevy byte路径用KevyHash/hash_bytes_pipelined；原“同FxHasher家族”概括的勘误见 [HASH_CONTRACT_CORRECTION](HASH_CONTRACT_CORRECTION.md)。这些边界不改变冻结输入或原始证据。

## 4. 尚待确认与停止条件

全部计划结果完成后，应按预先声明的完整周期、配对重复和全部负结果判断净 CPU/wall、申请峰值、保留量及尾部权衡。显式 shrink 即使有内存收益，也不能隐去维护阻塞与再增长代价；同样，退休分配消失不自动保证每个有 Drop 类型更快。[EXPERIMENT_DESIGN](EXPERIMENT_DESIGN.md)、[PLAN](../PLAN.json)

Cache/带宽/一致性归因仍需已验证 PMU 权限与事件语义，通常还需控制核/NUMA、工作集和物理干扰；精确碎片需 allocator/页级观测，单靠 PMU 也不能补足。当前 #35 的独占硬件、NUMA/PMU 边界未解除，因此可报告这个 guest 上的真实执行结果，不能宣布一般硬件瓶颈已经定位。没有具体反例或剩余采用风险时，停止更换数据结构、追加自动策略和扩大矩阵。[README](../README.md)、[EXPERIMENT_DESIGN](EXPERIMENT_DESIGN.md) §五至八
