# #42 普通读取源码独立复核

审查基点：Nazo-State `af3f425c13d345e168eddb91dec60ee53baee237`；官方 Kevy `e756b61f68c90f889757914eed4ebe608e1ea0dd`、crate 7.0.0。本文是源码与结构性审查，不宣称执行了硬件性能实验。结构计数工具由本审查者编写，交主控编译和运行。

## 决策

没有找到支持修改冻结生产实现的、已证明冗余的普通读取步骤。建议保留核心、默认安全哈希、完整键相等性、生命周期和事务保证；在主控完成有限的结构计数与 `prepare_read` 总成本验证后，结束此次普通读取生产优化方向。这个结论表示现有证据未证明一个应采用的最小改进，不表示数学最优、硬件各项成本已经完全解释，或所有应用读取都已胜过官方 Kevy。

## 一次哈希、一次定位

`Store::read` 调用 `prepare_read(key).read(callback)`；`prepare_read` 只调用一次 `hash_builder.hash_one(key)`，用同一结果选分片，再将分片引用、查询引用与哈希保存在句柄中。`PreparedRead::read` 获取一个分片读锁，只调用一次 `HashTable::find(hash, Eq)`，过滤 TTL 后调用借用回调。生产源码没有普通读取的第二次 `hash_one`、第二次查表、事务准入或全分片锁。多次 Eq 调用是同一次查找内多个 SIMD 指纹候选，不能称为重复定位。

反汇编中的两次 `DefaultHasher::write` 对应当前标准 `Hash` 对数组/切片的长度与内容输入，是一次完整键哈希的两个输入步骤，不是把同一键完整哈希两遍。将这两个输入合并或删掉长度域可能改变泛型 Hash 合同，不能只看调用数量决定优化。`hash_one(&Q)` 的引用层不会造成第二次完整 Hash。

普通调用临时构造的句柄没有堆分配；是否被寄存器完全消除是编译产物问题，不由源码保证。`prepare_read` 的借用回调、读锁、查表、TTL 与普通路径相同，实际差异是跨调用缓存哈希和选定分片，以及应用保存句柄带来的驻留布局变化。

源码：

- [Nazo store.rs](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs)
- [现有碰撞和 prepared 生命周期测试](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/tests/state.rs)

## 完整 Eq 不能由 hash 或 tag 替代

HashTable 的 7-bit tag 只筛选候选；64-bit hash 也不是逻辑身份。对两个不同键，只要完整 hash 相同，`e.hash == query_hash` 仍无法区分。成功读取必须依据 K/Borrow<Q> 的 Eq 确认目标键。只比较 tag、hash、指针或一部分键，会改变普通泛型读取的正确性合同。

缓存的 resident hash 可用作一个额外的否定过滤器，理论上能少比较某些 tag 冲突候选，但成功命中仍要完整 Eq；它同时增加成功候选的字段加载/分支。现有证据未证明普通命中有足够的伪候选成本，也未证明增加这步有可重复通用收益，因此没有提交这个候选。对于特别长的共同前缀键，可能存在独立应用场景，但不能据此替换当前普通读取。

新增 counts 工具通过 32 个完整 hash 相同而 Eq 不同的键验证这一边界；普通与 prepared 都应返回全部正确值，并在查询第 33 个缺失键时正确拒绝全部 32 个居民。计数器和自定义 Key 会改变布局，不能用其耗时排名。

## 分片差异中已确定的机制

Nazo 用 `(hash >> 32) & (S - 1)` 选分片，避开表内起点的低位与指纹最高 7 位。官方 Kevy 的 `shard_idx` 和表内 `find_by_borrow` 都使用哈希低位，因此对已固定某分片的键，表内起点已损失部分独立性。

若分片数 S 与物理表容量 C 都是二次幂，每个分片最多只有 `max(C/S, 1)` 个不同起始槽。这是源码直接推出的条件限制，不需要更改上游路由。#64 的中位物理容量与起点数是：

| 分片 S | 典型容量 C | 起点数 C/S 下界取 1 | #64 命中平均 16 槽组 |
|---:|---:|---:|---:|
| 64 | 2048 | 32 | 约 1.57 |
| 256 | 512 | 2 | 约 4.64 |
| 1024 | 128 | 1 | 约 2.55 |

256 分片时每片键更少，但起点由 32 个降至 2 个，探测增加；到 1024 分片时起点降为 1 个，而每片键数又降至约 64，探测反而下降。这个机制解释了参考端探测工作量的非单调性。它也说明 256 分片接近持平不能解读为 Nazo 在该配置突然消除了安全哈希成本。

严格说，表格中的容量必须由 #64 布局表或新逐槽复现确认；公式本身不保证所有分片容量相同。新增 placement 工具用官方 `kevy-store::walk_page` 逐槽读取、复算真实探测、验证全部 payload，并输出容量/起点/候选 Eq 的完整直方图；没有改变上游路由，也不把无 facade 锁的结构诊断作为正式性能对照。

源码：

- [官方 Kevy 分片路由](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs)
- [官方表内探测](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/map_keyed.rs)
- [官方物理槽遍历](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/scan.rs)
- [#64 独立验收](https://github.com/nazozero/nazo-state/issues/64)

## 不能把剩余 CPU 差额全算给哈希

官方 Kevy 源码的 `get_with → rshard → shard_idx` 计算一次 KevyHash，而 `get_shared_with → map.get → find_by_borrow` 再计算一次。编译器能否重用其表达式必须看实际 ELF。即使两次保留，其短键 hash 也有专门的低成本字节路径；它没有随机种子，上游明确限定单一信任域，不具备与 Nazo 默认 RandomState 相同的哈希防护。不能通过把 Nazo 改成相同弱哈希来声称同安全语义胜出。

Nazo 用 parking_lot RwLock，Kevy 用 std RwLock；两者普通读都要取得分片共享锁。共享读者仍修改锁状态，四调用者可能产生缓存一致性成本。分片数增加还改变锁/表元数据、局部表容量、指令和数据局部性。这些是源码确认的执行关系，但不能给各项分配纳秒份额。

#64 的 Ir/op、SIGPROF、墙钟和 CPU/op 不是相互可直接替换的度量。尤其 0.752× 吞吐与 1.330× CPU/op 的乘积接近 1，符合相近总 CPU 预算下的总体成本差异，不能把两者视为两个独立证据而断言“安全哈希造成 33%”。`ordinary - prepared` 同时删除哈希/路由并改变句柄访问布局，不能直接用差值作为哈希独占时间。PMU 拒绝时 cache miss、锁线转移和宿主调度份额仍为未知。

源码：

- [Kevy 普通借用读取](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs)
- [Kevy 锁入口](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store.rs)
- [Kevy 字节哈希与安全边界](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs)

## prepared 应用收益的审查边界

稳定查询必须来自同一个存活 Store，且 Hash/Eq 身份在句柄存活期间保持不变。句柄不保存 entry 地址，因此增长、删除、重插、替换、TTL 和显式 shrink 可以继续由每次新查找观察。源码既有测试覆盖这些变化。Rust 借用阻止普通 Vec 被直接修改或销毁，但内部可变性类型仍需遵守文档的逻辑身份合同。

`PreparedRead<Q = Vec<u8>>` 保存瘦引用，通常为 24 B；`Q = [u8]` 保存胖引用，通常为 32 B，最终以运行 `size_of` 为准。不能将 #64 的 24 B 概括成所有查询类型。驻留还包括句柄数组容量、原查询生命周期和应用用来找到句柄的机制。若应用每次先从外部任意字节查询另一个 HashMap 才找到 prepared handle，新的路由开销可能重做原本想省掉的工作。

审查过本轮 `prepared/src/main.rs` 初稿：四路径均消费完整 payload，无读内克隆；每 key 在一生命周期内恰好读取 reuse 次，准备路径每 cycle 都重新分配/构造/销毁句柄，因此短复用不被免费准备掩盖。Vec 与借用 slice 的 Hash/Eq 语义相容，但应按 Vec/Vec、slice/slice 逐对比较，不挑选跨类型最佳结果。该工具明确是 synthetic 稳定查询模型，不是捕获的真实应用流；不能把结果宣称为 NazoAuth 线上收益。64 B 全值消费也不同于 #64 端点 fingerprint 负载。

初稿建议已发主控：在计时外增加 Vec/slice 同一个 RandomState 的哈希相等断言；miss 场景中除了验证查询结果，还重建所有 resident key/payload 做完整居民 oracle，避免只检查命中集合的不足。

## 交付与来源验证

结构工具位于 `research/read-convergence-after64/counts/`，只新增研究工具，没有生产改动。本审查者未编译、未计时，运行收据由主控另记。

`pinned-source-verification.json` 对官方 embedded 的 shard/ops/store/store_glue、map_keyed 与 hash 源码，比较 GitHub 固定 ref 返回的 blob SHA 与本地 registry 字节的 Git blob SHA，六项完全一致。`store.rs` 的冻结 Git blob 为 `dac2b1abf8fe36513eefbd36c7705104dda03f1f`。
