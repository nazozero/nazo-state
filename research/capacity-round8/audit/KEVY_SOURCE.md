# Kevy Embedded 7.0.0：Q8 存储路径独立源码审查

## 来源与审查范围

只审查实际 registry 7.0.0，没有替换为工作树的更新版本。六个 crate 的 `.crate` SHA-256 与现有 `benchmarks/Cargo.lock` 一致，36 个关键源文件与锁定的压缩包逐字节一致。六个 `.cargo_vcs_info.json` 均指向上游 `goliajp/kevy` 的 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。另从 GitHub 在这个 exact ref 读取七个关键文件，Git blob ID 与本地文件一致。详见 `kevy-storage-source-hashes.json`。

本审查没有运行 benchmark。下文的源码机制不是吞吐、CPU、缓存 miss 或尾延迟结论；上游注释中的性能数字也没有采为本轮证据。

既有参考构建为 `kevy-embedded = { version = "=7.0.0", default-features = false, features = ["core", "persist"] }`。新测量必须单独冻结自己的 lockfile、features 和实际 ELF，不把“相同版本”当作字节相同构建。

## 1. 实际布局与完整访问路径

| 机制 | 锁定源码与位置 | 对 Q8 比较的意义 |
|---|---|---|
| 顶层 keyspace 是 `KevyMap<SmallBytes, Entry>`，由 `Keyspace` 包装；mutable access 有可选 row-journal 分支 | `kevy-store/src/keyspace_map.rs:20–40,71–95` | 不是 hashbrown 的直接使用，不能据 README 的旧概述认定采用同一表 |
| `SmallBytes` 是 24B，自有字节串最长 **23B** inline，更长使用堆 buffer；`from_vec` 可接管已有 buffer | `kevy-bytes/src/heap.rs:12–24`、`src/lib.rs:148–199` | 某些旧注释仍写 22B；以常量和实现为准。Key 16/64/256B 跨越了真实表示边界 |
| `Entry` 固定48B：Value32B、optional deadline8B、weight/LRU共8B | `kevy-store/src/entry.rs:33–38,116–121` | 顶层 `(SmallBytes, Entry)` 72B/slot；这不是72B live payload，也不能据此推断每次必然发生两次cache miss |
| 普通字符串 SET 先识别 canonical i64；否则 ≤64B 用 SmallBytes，>64B 用 `Arc<Box<[u8]>>` | `kevy-store/src/string_set.rs:22–42`、`value_enum.rs:75–112,374` | 使用非数字确定性字节payload避免无意触发整数压缩；大值在 table growth 时移动owner而不是整个payload |
| Query 先算 shard hash（n=1 免此步），再由 keyspace map 计算 query hash；grow 重算每个 resident key | `kevy-embedded/src/shard.rs:36–44`、`kevy-map/src/map_keyed.rs:305–333,344–359`、`grow.rs:45–60` | resident cached hash 的比较要包含普通查询、完整增长、内存步幅；不要把源码中的两个hash调用直接变成固定时间损失 |
| Map 是16B control group SIMD、7-bit tag、精确Key比较、16步线性探测 | `kevy-map/src/group.rs:44–61`、`map_keyed.rs:309–333` | metadata加载可跨cache line；无PMU时只描述依赖，不能声称具体miss/RFO数 |

不可把 Nazo 原生 `[u8;4096]` 与 Kevy 的 byte-store owner representation 当成单因素对照。Q8 的大native inline/Box实验应在 Nazo 内部单列；双方外部对照使用同样字节输入、同样读取需求和同样实际释放完成条件。

## 2. 容量演化、删除与保留

`KevyMap::grows_on_insert` 判定 `occupied + deleted >= capacity * 7/8`，首次分配16slots，之后容量翻倍；`grow` 不做同容量去墓碑重建。**普通 `remove` 会按 hashbrown 式 `erase_mark` 选择EMPTY或DELETED，只有后者才加deleted**；新插入可以复用墓碑并减deleted。`RawOccupiedEntryMut::remove` 则仍无条件写DELETED。表不原地缩容，`clear()` 只清live和metadata而保留allocation。

源码：`kevy-map/src/alloc.rs:181–205`、`map_keyed.rs:66–108,245–303`、`raw_entry.rs:187–196`、`grow.rs:20–28`、`scan.rs:33–34`、`map.rs:277–287`。`map_keyed.rs`顶部“删除永远写DELETED”的旧注释已落后于实现；审查采用具体代码而不是该注释。公共DEL调用普通remove，expired SET的raw occupied删除走另一条路径，不能混为一谈。

这给出具体待测假说：高占用固定live量的新键churn可能因必要墓碑触发增长；grow→逐key删除→小量继续服务→再次填充有不同保留/维护代价。**普通DEL有EMPTY优化，因此既不证明所有churn都增长，也不证明空间无界。** 同键删除重插与真正换新键应区别；更不能把raw-entry删除行为当成普通DEL的行为。

一个容易误判的细节：裸 `KevyMap::insert` 在查找前检查增长，可能使满表覆盖也增长；但完整 Kevy SET 的默认 `maxmemory==0` 路径先 `raw_entry_mut`，occupied直接更新。完整 SET 普通覆盖不必经过裸map的pre-grow。因此不能把Q7裸Entry负例直接套给 Kevy Embedded SET。新key和expired重插才进入 `insert_entry`。源码：`kevy-store/src/string_set.rs:95–105,165–212,229–267`。

`remove_entry` 明确只减entry weight，保留table charge；所有key删除后仍保留表。普通 `flushall` 同样保留表。`detach_entries` 则另行取走整个表，可用作诊断，但不应悄悄替换逐key DEL 的工作负载。源码：`kevy-store/src/accounting.rs:58–80,100–109`、`keyspace.rs:325–335`、`store_admin.rs:18–49`。

## 3. 内存计数必须同时覆盖allocator与mmap

表layout≥1MiB时，Kevy尝试直接2MiB对齐匿名mmap，映射长度按2MiB取整；失败或非Linux回退到全局allocator。table growth每移动完一段旧slots会对完整2MiB段调用MADV_DONTNEED，然后释放旧mapping。源码：`kevy-map/src/alloc.rs:19,54–85,143–155`；`grow.rs:39–47,71–82`。

因此 **GlobalAlloc分配计数器看不到大表的直接mmap**。申请字节、映射字节、RSS/PSS必须分列，不能只据allocator live判定Kevy更省内存或对象泄漏。

无需vendor patch即可取得的公共观测：

```rust
store.for_each_shard(|s| {
    let physical_entries = s.dbsize();
    let estimated_live = s.used_memory();
    let estimated_peak = s.used_memory_peak();
    // 在测量区间外保存这些数值。
});
let mapped = kevy_madvise::mapped_bytes();
```

- `dbsize()` 是实际表项数，包含尚未物理清理的过期项；不是全表“逻辑有效key”计数。
- `used_memory()` / `used_memory_peak()` 是内部记账，不是RSS，也不等于allocator精确requested bytes；例如ArcBulk的weight按payload len计费，不能假装包含全部Arc头和分配舍入。
- `kevy_madvise::mapped_bytes()` 是进程级2MiB-rounded当前映射总长，不是resident pages；MADV_DONTNEED后该映射仍计数。可显式依赖 `kevy-madvise = "=7.0.0"`，与实际dependency统一。
- Embedded/底层Store没有公共精确capacity、tombstones或table footprint accessor；这些属于私有map。不要解码opaque walk cursor或把used_memory重命名为capacity。
- 在**无TTL、无侧表内容、无其它类型**的本轮字符串轨迹中，逐key DEL后每个shard `dbsize()==0` 时，`used_memory()` 保留的是empty-table charge；这可报告为“空表记账占用”，依据 `accounting.rs` 与 `tests_memory.rs:30`，不是伪造map capacity。
- 最终store析构需计入观测，但普通 `drop(store)` **不等待所有表释放**，见下一段；在确认释放完成后mapped bytes应回到本进程baseline。allocator请求释放完成也不保证RSS立即下降，RSS残差不能直接等同于引擎碎片。

Kevy embedded不会自行安装server的bio-drop sender或allocator defrag hook。默认/本轮配置中覆盖和DEL的payload析构同步进行。`bio_drop.rs:48–53` 的无sender分支直接drop；库中虽有 `defrag_step`，无hint时返回不移动，embedded也未调用此维护。不能把server逐操作后台回收能力自动记到embedded身上，也不应因此给Nazo额外异步释放优惠。

**但整店关闭另有异步路径。** 最后一个Store所有者的 `DropGuard::drop` 在非WASM上调用 `free_entries_off_thread`；它取走所有shards的table并spawn `kevy-embedded-free`，不join。即使手动reaper且memory-only，这条路径仍然存在。`kevy-embedded/src/store_inner.rs:266–283`。因此关闭handle的耗时不能与Nazo同步完整销毁直接比较，关闭后即时RSS/mapped快照也不代表已释放完成。

一个无vendor patch的明确终端诊断是先在计费范围内执行 `store.for_each_shard(|s| drop(s.detach_entries()))`，同步释放全部表，再drop Store。必须标注这是 **explicit terminal drain**，不是普通关闭速度；`detach_entries`针对即将销毁的store，部分memory accounting保持原状，不适合当作可继续服务的普通clear/shrink。也可分别报告handle关闭与确认后台回收完成，但等待条件及线程开销须公开。逐key DEL的主工作负载本身仍为同步。

## 4. 公平的完整API对照

| 工作 | 使用的公共路径 | 必须保持的口径 |
|---|---|---|
| 不复制payload的借用读取 | `Store::get_with(key, closure)` | 与Nazo借用API比较；closure执行相同消费/校验逻辑。普通`get()`会into_owned复制，不能冒充borrow强对照 |
| 字节slice写入 | `Store::set(key, value)` | 公共facade在锁内value.to_vec；Nazo adapter也应接收slice并在被计费路径取得自有字节。该不可避免的API/表示差异写明 |
| 同步删除 | `Store::del(&[key])` | 两边在操作返回前完成对应资源释放；DEL计数及最终内容验证。Kevy DEL即使无TTL也读clock，且经过reap再remove，属于真实公共路径成本 |
| TTL读取/续期 | `set_with_ttl/get_with/expire` | embedded fresh_keyspace关闭cached_clock；TTL命中读fresh clock，no-TTL不读。手动reaper关闭背景线程但不放宽lazy TTL正确性 |
| 单shard事务 | `atomic`，仅shards=1 | 该实现实际锁shard0，不能在多shard配置下对任意键直接使用 |
| 多shard事务 | `atomic_all_shards` | 锁所有shards，提供顺序可见的read-own-writes与Err回滚；不能与只锁affected-shards或panic合同不同的事务作无条件等价结论 |

源码：`kevy-embedded/src/ops.rs:31–36,54–60,105–122`、`store.rs:288–310,329–342`、`shard.rs:64–70`、`ops_atomic.rs:370–418`、`ops_atomic_all.rs:373–410`。默认shards=1；必须显式给双方相同shard计数，再分别保留其不同路由及分配实现。

`with_key` 是写锁下裸store逃生口，**不自动AOF记录或执行公共commit hooks**。可以作为明确隔离的内存源码消融，不能替代主比较中的公共SET路径。持久化比较还须单独核验append/fsync/失败可见性及恢复；本轮存储内存工作负载不构成durability胜出。

## 5. 最小且可解释的测量顺序

预先固定同一确定性key序列、非数字payload、相同live目标及相同读写次数，分别执行：空→自然增长；固定live新键churn；删至低live并读存活key；删空；重新增长；最终销毁。对默认和候选每阶段同时保留CPU/wall、完整吞吐、计数、内存以及独立延迟样本。表容量演化只能在有公共观测的Nazo侧报告精确值，Kevy侧如不插桩则保留“未暴露”并报告实际memory ledger和mappings。

增长/删除带来的慢请求可能不足0.1%，不能仅看P99.9；同时保留max、整个增长阶段总成本、生命周期peak。固定live时比较完成的整条轨迹，不能让某实现延迟回收或把下一次重建移出计时。无需为这项研究重写Kevy容器、添加Nazo默认缩容策略或引入allocator选择层。

## 固定上游入口

- [Embedded public operations](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs)
- [Map allocation and footprint](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/alloc.rs)
- [Map growth and resident rehash](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/grow.rs)
- [SmallBytes inline boundary](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-bytes/src/heap.rs)
- [Direct mapping accounting](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-madvise/src/mapped.rs)
- [Ordinary removal and EMPTY optimization](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/map_keyed.rs)
- [Asynchronous whole-store teardown](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_inner.rs)

上述七个链接均由GitHub exact-ref读取核实，36个本地源hash见伴随JSON。审查者未参与被比较实现编写，未运行计时或修改第三方源码。
