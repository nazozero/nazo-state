# 将对齐放到 shard 所有者：独立最小候选

**该方向值得进入实际布局与正确性门禁，但目前没有编译或性能结论。** 候选只移动三个类型上的对齐属性，不改数据字段、生产函数体、锁协议、观察者、TTL或记账机制。它以 `493ae079bae68d83fcee81c67a25ab261b977554` 为基，不叠加 usage、Native singleton、metadata shell、bridge 或其他研究候选。

## 第一性判断与三个修改点

独立并发访问的对象是被分片锁保护的所有者。将64B对齐放在内部数据Table，会令对齐要求逐层传播；它既影响Table尾部，也影响包含它的RwLock、带Arc<Totals>的TableLock及含两个deadline atomics的Shard。这里的内存成本不只来自8B Watches字段。

| 实际生产所有者 | 源证据 | 本候选 |
|---|---|---|
| ByteStore的`Box<[Shard]>` | mod.rs的Shard持有TableLock与两个AtomicU64；TableLock持有RwLock<Table>和Arc<Totals> | 从Table移除align64，在Shard上显式保留align64。数组中每个独立shard仍有完整的64B隔离边界。 |
| sharded-bytes的MemoryShard | snapshot.rs的positions为Table<SharedSlot>；sharded_bytes.rs把Engine别名设为EngineWith<MemoryShard> | 在MemoryShard上显式保留已有的64B对齐，防止Table降对齐时静默降低这条所有者链。 |
| journal的泛型所有者 | `Shard<S>`持有`Arc<Shared<S>>`，Shared持有`Mutex<Local<S>>`，Local含S | 不给所有Shared<S>新增align。MemoryShard仍为64对齐，使这一具体S的既有对齐要求继续传播；其他用户的ShardState表示不被扩大。 |

所有Rust源码中，存储Table的生产持有者检索仅发现以上两类；其他Table引用是读/写guard、事务借用或测试。Lua中的同名Table是不同类型。事务`write_table`只借用现有Shard的TableLock，没有另一份独立TableLock数组。snapshot中独立临时MemoryShard、rows目录和snapshot cut的逻辑未改变。

Table/MemoryShard不是磁盘格式。WAL和snapshot通过逻辑键值与共享Row所有权传递；候选没有更改编码、字段或操作顺序。没有新增Box、atomics、lock、指针标记、手工padding或unsafe。

## 多层padding的可反证模型

锁定依赖实际为parking_lot 0.13.0、lock_api 0.5.0。已读本地与Cargo checksum匹配的源：RawRwLock是一个AtomicUsize；RwLock持有raw和UnsafeCell<T>。不能从旧版依赖或字段声明顺序推断实际偏移，所以共同oracle会通过公开ReadGuard::rwlock和安全地址观察记录真实lock/data偏移。

以下candidate数值是x86_64/Rust1.100下的**声明模型，尚未实测**。旧值来自已审的9208 usage普通门禁；493ae对应core/snapshot/journal源码逐字相同，但本报告不把旧门禁改名为493ae运行。

| 类型 | full旧值 | full候选模型 | 去Search+Watch旧值 | 去Search+Watch候选模型 |
|---|---:|---:|---:|---:|
| Table | 320 | 264 | 256 | 256 |
| RwLock<Table> | 384（由声明模型计算） | 272 | 320（由声明模型计算） | 264 |
| TableLock | 448 | 280 | 384 | 272 |
| Shard | 512 | 320 | 448 | 320 |

这个切面并不把full Table变成256B；目标是去掉多层所有者padding，使full和去Watch的最终Shard都落在同一个320B档位。1024个Shard的声明模型分别减少192KiB和128KiB。真实布局可能推翻该模型，必须保留实际输出；更小的分配也不能直接推导热路径更快。

ByteStore::new已按实际`size_of::<Shard>()`计入base ownership，因此不需另改记账代码。Table的动态owned字节、Totals发布及historical peak顺序均未改。新store的绝对base/peak应反映真实较小分配，而不是保留旧表示的虚高数字；这个关系由普通empty-store差量oracle检查。

## 共同对照修正与新oracle

原`publication_accounting_records_and_bounds_owner_layout`的PreviousTableLock直接嵌入**当前**Table。若只移动对齐，所谓“PreviousShard”也跟着缩小，会把这个历史参考变成候选表示的函数。共同fixture加入独立align64的PreviousAlignedTable wrapper，再让PreviousTableLock使用它。对于本实验，Table字段完全未变，因此wrapper保持原Table64对齐语义与原门槛。

common和candidate的该fixture逐字相同。原两条`size_of<TableLock> <= size_of<PreviousTableLock>`、`size_of<Shard> <= size_of<PreviousShard>`断言完整保留，所有旧测试正文及名单保留。这是修正对照的依赖，不是降低断言门槛；实际两臂布局仍需额外配对比较。

新增一个普通测试`shard_owners_keep_cacheline_separation_and_exact_base_usage`，只检查如下可观测性质：

- Shard数组各元素64对齐、stride等于真实size、相邻完整owner不共享64B区间。
- 一个和四个空store的owned bytes差恰为三个实际Shard，初始peak等于实际base；不复制Table动态记账算法。
- 记录Table/RwLock/TableLock/Shard/ByteStore的size、align及安全可观察offset，供实际比较与后续锁/data同line分析。
- 编译sharded-bytes时，实际MemoryShard类型、数组与Arc分配仍为64对齐。这里没有读取journal私有Shared<S>的实际offset；其对齐继续传播是声明不变量，真正运行的snapshot/journal合同仍需既存测试与性能复核。

没有新故障场景或mutation control。所有异常复现停止项继续停止，既存完整CI不删减。

## 不能被内存改善掩盖的风险

RawRwLock原子与部分Table descriptor可能落到同一cache line。读锁的状态更新也会写锁字，因此多读者可以让原本只读的descriptor参与一致性争用。多写者、读写混合以及同时更新deadline hints也可能出现新的尾延迟。当前源码不能确定具体哪一字段同line，更不能断言已有回退是噪声。

将自然对齐恢复到Table也会改变字段偏移、栈临时值及编译器生成代码。snapshot所有者虽然保留64对齐，其内部positions偏移和总体size仍可能变化。必须保留真实O3 ELF、三block双common、共享读、混合读写、多写者、正常TTL和百万resident的实际证据；没有这些结果，不以size减少采纳。

## 冻结和下一门禁

`production.patch`只有三个生产路径的属性/注释差异；反向恢复后逐字等于493ae原文件。`common-fixture.patch`只改上述对照引用并新增一个普通布局/ownership测试。Rust1.100 rustfmt/check、私有index冻结、完整2732条manifest及Git whitespace检查均exit0；没有Rust编译、测试或产品执行。

下一步按`gate-plan.json`执行两配置、两源码臂的fresh O0普通门禁，先完成两臂实际布局和历史参考检查，再运行原有正常内存及snapshot合同。source、实际compiler/features/profile、全部raw test名字/计数、四ELF、wait/quiescence仍须独立核验。门禁通过后才能谈正常O3完整服务构建和性能；此候选与usage的实测结论不能叠加或复利。
