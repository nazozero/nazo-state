# Q8 独立源码审查：容量演化、对象移动与退休成本

> 历史测量身份说明：本文关于候选实现/最终被测ELF的结论绑定`77c844da8009131f89fba02628f563c28c0d0503`及原BUILD。最终交付源已撤回一行退休候选，保留24行API；新源没有另行计时。原342项计划中断于253份归档，正式census为0/38。后续范围与采用决定见[主报告](../REPORT.zh_CN.md)和[第二次中断审查](SECOND_INTERRUPTION_REVIEW.md)。


本文件只给出固定源码机制、最小候选及其正确性边界，不包含性能测量结论。
审查者与后续 sweep 单行候选/定向测试作者为同一子代理；最终性能与实现审查须由另一代理复核。

## 固定输入

- Q7：`934fb464bcb800d6c4445d6ec83d191ff4fdcc5e`，本地
  `/workspace/scratch/a7b6c08cd8f1/nazo-state`。
- F7：`ac8f72426d1563c524b933df5c50b9980f461033`，本地
  `/workspace/scratch/7aa62d3af272/nazo-state`。已含事务定位复用、原子 TTL
  下界以及 P 最终 rejected-candidate 锁外同步 Drop 修正。
- hashbrown：registry `0.17.2`，`.cargo_vcs_info.json` 固定上游提交
  `838464314d0fac9e797c9dc1da99e5a4c07c54ae`。
- Q7 `src/store.rs` SHA-256：
  `802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4`。
- F7 `src/store.rs` SHA-256：
  `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`。
- hashbrown `src/raw.rs` SHA-256：
  `fc20094ab11331b6d53b1a077ffe86d2bc459d1f99f71364d4d0c0101228b424`；
  `src/table.rs`：
  `b26ec8acb9c14d01167b114db25e1457e3f0a7f223d773108cf1a0f2ae1eb2c1`；
  `src/control/group/sse2.rs`：
  `48d6a32bd33cab31ad02da118d7193c960c096f5619814613b927a5292cc0226`。

## 一、容量与删除的实际机制

F7 `Store::with_hasher_and_shards` 对每个分片预留
`ceil(requested_capacity / shard_count)`，由 HashTable 的容量几何进一步取整。
这是每分片下界，不是对实际随机分布的容量保证；部分分片仍可能先增长。

`Store::mutate` 只在当前 key 缺失且最终 `Change::Put` 时调用
`insert_unique`。已有 key 的替换只改 `expires_at` 和 Value，Key 与 cached hash
保持原位。`Keep`、已有 key 替换、callback panic、before_publish 失败都不会因此预扩容。
这个路径必须保留，不应改成预先 reserve 的 Entry。

hashbrown 的相关位置：

| 机制 | 固定源码位置 | 直接含义 |
|---|---|---|
| 容量取整 | `raw.rs:104–163` | 大表保留 1/8 空桶，桶数按二次幂增长。 |
| 删除 | `raw.rs:3231–3295` | 根据相邻 control group 判断 EMPTY/DELETED，不移动其他 live Record、不释放 backing allocation。 |
| 返回容量 | `raw.rs:1323–1329` | `capacity = items + growth_left`，是未来可插入下界，**不是物理桶数**。 |
| 惰性插入 | `raw.rs:1027–1048` | 先找可插入槽；填 tombstone 可以不用增长；只有 growth_left 为零且命中 EMPTY 才 reserve。 |
| 清墓碑或增长 | `raw.rs:2746–2794` | `new_items <= full_capacity/2` 才原地 rehash；否则至少扩到下一档，以避免高占用 churn 频繁原地重建。 |
| allocation 观测 | `table.rs:1567–1574` | `allocation_size()` 可观察 table 本身请求字节，但不含 K/V 自有堆 payload。 |

因此固定 live 数量的 delete/insert 轨迹可能造成 `capacity()` 下降、增长预算耗尽，
随后 table allocation 翻倍。不能把 `capacity()` 下降误读成释放内存，也不能仅用
live 数量解释增长。需要同时记录 `len / capacity / allocation_size / Record size+align`。
小表没有 tombstone 的细节也要保留，不能从一个分片规模外推。

这不是在此声称 hashbrown 的策略错误：更小 table 节省空间，频繁原地重建却可能付出
更高吞吐及尾延迟代价。任何策略替换都必须支付整个 churn 轨迹，而本轮没有理由更换其默认策略。

## 二、大对象到底在哪些路径移动

HashTable resize 在 `raw.rs:2892–2961` 建新表，使用 cached hash 定位，再按
`layout.size` 复制整个 Record。旧表释放而不 Drop 迁移的 K/V；所有权不是 Clone。
原地 rehash 在 `raw.rs:3026–3076` 需要时按 Record stride 移动/交换；同一探测组可避免搬移。

- `V=[u8;4096]` 的内容属于 Record，增长、重建和返回所有权的确包含这些 bytes 的移动义务。
- `V=Vec<u8>`/`String`/`Box<T>` 的 payload 在堆上，重建移动的是 owner header；不复制整块 payload。
- `Store::remove` 和 `mutate Delete` 的返回合同需要把拥有权带出 shard guard；不能为了消除移动把用户析构放回锁内。
- `mutate Put` 命中路径只有旧 Value 的 `mem::replace`，并无必须删除的 whole-Record 重建。
- 值的借用存续期间由 shard guard 保证不移动；两次借用之间可以迁移，普通非 Clone 对象不要求永久稳定地址。

复制字节数是算法层面的移动量，不等于真实 DRAM 流量。编译器可以删掉未观察字段的
临时传输，cache 可以吸收访问。要用实际 ELF 及独立计数验证，不能直接从源码推断 cache miss。

## 三、sweep 有一项可删的退休状态

F7 `store.rs:539–559` 的完整路径是：

1. 在独占 shard guard 下 extract 精确到期记录；同时计算 surviving deadlines 的最小值。
2. 收集 `Vec<Record<K,V>>`，发布新的 TTL 下界。
3. 解锁，随后同步 Drop 所有退休 Record。

退休集合已不参与后续定位、过期判断和恢复。它只需要保留有析构行为的 Key/Value，
不再需要 cached hash 和 deadline。对于 `needs_drop::<(K,V)>() == false` 的单态化，
整个退休值集合甚至没有可观察的析构工作。

本子代理依 parent 请求实际写入 Q8 的候选仅在 `.collect()` 前增加：

```rust
.filter_map(|e| std::mem::needs_drop::<(K, V)>().then_some((e.key, e.value)))
```

该表达式保持 extract 的完整消费；false 仍执行所有到期删除与 next-expiry 更新。
`then_some` 的参数求值是 eager，但 false 类型没有用户析构可观察。
不能仅凭此源码断言实际机器码不搬运大值：需要确认常量折叠、空 Vec 无分配，以及旧
collect 没有已经被优化掉。后续计数/ELF/完整路径 timing 才能说明净收益。

true 类型保留锁外同步 Drop；tuple 字段顺序 Key→Value 与原 Record 的拥有权字段顺序相同。
没有新增字段、锁、计数器、后台队列或 runtime 策略，也不改变普通查询/更新源码。
Tuple 的尺寸差额仍应在实际 target/类型上测量，不能假定任意对齐下都刚好少固定字节。

### 已完成的定向正确性验证

`tests/storage_reclaim.rs` 含三项测试：

- **Key 有 Drop、Value 无 Drop**：退休 Key 阻塞时，同 shard 的读和 owned remove 可以完成；原 sweep 等 Key Drop 完成才返回，恰好一次析构。
- **非 Clone 拥有 payload**：验证退休 Key 先于 Value Drop；4KiB Vec 内容仍完整；Value Drop 阻塞时同 shard 可以读和写，原 sweep 不提前返回，Key/Value 均恰好一次析构。
- **non-Clone 4KiB inline、needs_drop=false**：强制完整 hash 碰撞，混合过去/未来/无期限值，验证精确清除、幸存数据、PreparedRead、重新插入、全量过期及空状态。

三项测试在 Rust 1.100.0 debug/release 均通过，指定 test 的 strict Clippy 通过。
只做语义验证，没有运行 benchmark。最终修改后命令：

```sh
source /workspace/scratch/f24e11454917/toolchain/env.sh
CARGO_TARGET_DIR=/tmp/nazo-q8-reclaim-tests cargo +1.100.0 test --offline --locked --test storage_reclaim
CARGO_TARGET_DIR=/tmp/nazo-q8-reclaim-tests cargo +1.100.0 test --offline --locked --release --test storage_reclaim
RUSTUP_HOME=/workspace/scratch/d692b3b2d8c8/toolchain/rustup CARGO_TARGET_DIR=/tmp/nazo-q8-reclaim-tests cargo +1.100.0 clippy --offline --locked --test storage_reclaim -- -D warnings
```

测试文件用 d692 的精确 1.100.0 rustfmt 单独格式化；未整文件重写 parent 同时编辑的 store.rs。
初次构建遇到 No space left on device，随后宿主空间恢复并改用独立 tmpfs target，最终验证成功。

## 四、显式缩容可以仅在维护调用付费

基线和 F7 都没有公共 reserve/shrink。删除、sweep 不释放 table allocation，是生命周期
高水位保留的直接来源；其中 K/V 已拥有的堆资源可已释放，进程 allocator 仍可能保留页面。

最小新增能力可以只是显式 `Store::shrink_to_fit()`：逐 shard 获取 write guard 后调用
`entries.shrink_to_fit(|e| e.hash)`。HashTable 本身已有完整成熟实现（`table.rs:769–770`，
`raw.rs:853–906`），无需新字段、自动阈值、后台任务或普通路径分支。
该候选由 parent 实现，本子代理没有修改维护 API。

正确性推导：

- 只迁移 resident Record，Hash/Eq身份与Value所有权、exact deadline保持不变；cached hash避免调用用户 Key Hash。
- shard write guard 排除读取借用和事务；F 的 bucket indices 只在同批 write guards 下存活，不跨调用保存。
- PreparedRead 缓存的是 query hash 与 shard 引用，不保存 bucket index，缩容后仍重新定位。
- TTL summary 原本是保守下界，纯迁移不改变任何 deadline，因此无需修正 summary。
- DurableStore 物理缩容不改变逻辑状态，不应 append WAL；进入时 healthy check 可沿既有 sweep 的形态处理，reopen 验证仍必要。
- 方法逐 shard 执行，不能承诺原子全局容量快照；需要某 shard 的 concurrent writer 仍会等待该 shard 的 allocation/copy/free。

采用边界必须由完整轨迹决定。缩容在低水位期释放 table request bytes，但下一次增长要
重新分配与搬运，并可能产生一次长阻塞。不能无条件自动插入到 remove/sweep；要包括
高水位建立→删除→可选维护→低水位读写→再次增长→Drop 的 CPU、总分配和尾部代价。
空表 shrink 到 RawTableInner::NEW 后可释放整个 backing allocation；非空则通常新旧表
短暂共存，可能提高瞬时 requested peak。进程 RSS/PSS 不由单次 dealloc保证下降。

## 五、应保留及本轮不应扩展的方向

- 保留 Inline SwissTable、cached resident hash、精确 Eq、absent-only 插入；Q7 已否决的六谓词过滤不重新尝试。
- 不为了“删除后更小”修改 SwissTable tombstone/rehash 阈值；那是另一个完整轨迹问题。
- 不自动装箱所有 V；Box 降低 Record stride 的同时引入每项 allocation、额外依赖和 payload 局部性成本。
- 不把 `Vec::with_capacity(before)` 用于所有 sweep：密集期可减少增长，稀疏期却按全部 resident 数量预留。
- 事务退休 Vec 也可能存在纯析构用途的可删工作，但本轮 sweep 验证不替代事务路径验证。暂不扩大 patch。
- P 已否决 guard-array 默认化；少一次 allocation 不是采用理由。F7 事务/expiry组合的普通路径回退应保留。

## 六、最小测量要求

容量系列同时保留 len/capacity/allocation_size，区分大小对象 inline/owned header/Box；
固定 live churn 及先收缩后再增长都要纳入。sweep系列包含 noDrop 标量、大inline、原生
owned Drop、稀疏/密集到期；普通路径作为回退哨兵。构造、销毁、query fixture与allocator
状态应分开记账，最终判断仍计完整生命周期。

每个阶段正确性 oracle 必须看所有幸存 key/value/payload/deadline、exact Drop与 final zero owner，
不能只有 checksum或“操作没报错”。noDrop计数和分配观测与低干扰性能测量分开。
共享 guest 无 PMU 时，不把 CPU/ns归因于 cache miss、RFO或碎片；每进程完整全样本保留。
