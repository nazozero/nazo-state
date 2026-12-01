# #75 源码路径和替代边界

生产参照 af3f425c13d345e168eddb91dec60ee53baee237。官方参照为 Kevy Embedded 7.0.0（e756b61f68c90f889757914eed4ebe608e1ea0dd，core/persist）、Redis 8.12.0（215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2）、Valkey 9.2.1（d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef）。以下路径按对应源码版本核对。机制存在与机制贡献是两个不同的证据问题。

## 普通操作的完整路径

| 层面 | Nazo-State af3f425 | 官方 Kevy Embedded 7.0.0 | Redis 8.12 | Valkey 9.2.1 |
|---|---|---|---|---|
| 键值与布局 | 默认 RandomState，哈希供分片及 HashTable 定位复用。记录保存原生 K/V 和可选到期。以宿主拥有者与借用生命周期为边界。 | 路由与表使用官方无种子 KevyHash/Fx 哈希。SmallBytes、整数/小集合编码、大对象 Arc 等。每项持有到期、权重和访问时钟。哈希上游明确按可信域设计。 | 随机种子 SipHash；db → kvstore → dict。kvobj 合放键与可选元数据，长度合适时内联 SDS 值，较长字符串用 raw SDS；数值编码可避免反复解析与分配。小复合值使用 listpack 等表示。 | db → kvstore → hashtable，SipHash 默认路径。缓存行桶存指针和短标签，双表增量迁移，键可内嵌于对象；短字符串、整数、小集合有紧凑表示。 |
| 命中与所有权 | 哈希 → 读锁 → 查表与活性 → 借用回调 → 释放 guard。获取独立所有权时要由 API 具体操作决定。remove 提取记录并先释放 guard，再返回值。 | get_with 在政策允许时共享 shard 锁，借用内容；get 返回独立 Vec；get_shared_owned 针对大值可返回 Arc 所有者。读触摸需要时使用写锁。getdel 有字节/值表示和返回所有权的具体路径。 | RESP → 解析 → 命令查找/ACL → lookupKey → 被动到期/访问统计 → 类型 → 组装响应。大 reply 可走保留对象引用的复制规避路径，在 socket 发送后释放；具体由条件及对象表示决定。GETDEL 先形成响应再删除、重写传播为 DEL。 | RESP 解析 → 命令检查 → lookupKey/活性 → 类型 → 回复。网络层可保存带引用的片段并 writev。主执行路径串行发布普通命令；I/O 线程协调解释和收发。 |
| 写与并发 | 分片独立读写锁；普通写复用定位并可返回旧原生值；用户闭包用 Change 描述发布。跨键只锁声明键覆盖的分片，按顺序获取。 | RwLock 分片；公开 set 检查可写、获取 shard 写锁、从借用字节构造值并完成提交钩子。atomic 仅单分片，atomic_all_shards 按序持有全部分片，利用 undo 回滚闭包 Err。 | 普通命令在主执行路径运行，I/O 可委派。SET 支持条件、旧值与期限，字符串整数可在类型条件允许时原地更新。重新定位或已持有的插入链接取决于 SET 选项。 | 普通命令主要由事件循环执行，I/O 工作可交给 I/O 线程。SET/INCR 复用小表示与同线程执行。表增长迁移预算和 fork 子进程期间策略单独调节。 |
| TTL 与维护 | 命中时判断逻辑过期；通过热点无关的 shard 提示与调用方 sweep 回收；无常驻线程。sweep 的分片预算不能解释为固定执行时间。 | 被动过期，reaper 或手工 tick 做抽样；到期刻度可由宿主/后台刷新，缓存模式与手工模式读取成本不同。部分重对象可转后台释放；淘汰与内存记账可配。 | 被动过期与有时间/样本预算的 active expire，过期键通过传播路径统一。维护有 incremental rehash、lazyfree 与 maxmemory 策略；主动释放需计入 CPU、队列和内存。 | 同样分逻辑失效/预算回收，有多类 active-expiry job。哈希表支持分步迁移和增量释放旧表页；lazyfree 有对象复杂度阈值和所有权条件。 |
| 批处理与原子 | 有界键集合事务共享同一实现，无通用网络会话。独立借用循环的批读没有原子快照语义。 | mget_with 按键循环写锁并按顺序回调；mset 按分片组写，跨分片的读可见性和崩溃原子合同与 standalone MSET 不同。Pipeline 是并发/批处理 API，事务语义看具体入口。 | Pipeline 是线协议收发批次，命令分别执行。standalone MSET 单条执行。WATCH/MULTI/EXEC 是连接会话：入队错误、WATCH abort 和执行期单命令错误有不同合同；没有统一撤销执行期成功子项。 | 同样区分 Pipelining、standalone 多键命令和会话事务。EXEC 处理 WATCH 和排队错误，cluster 场景另有 slot 限制。 |
| 持久化、恢复 | 可选 DurableStore。改变编码成校验帧，自然合批一次 sync_data，成功后发布；严格恢复验证、显式 checkpoint 持锁编码并替换日志。 | 顺序日志、缓冲/分段、Sync 合批、checkpoint/rewrite/快照均取决于配置。跨 shard all-shards 的内存隔离并不推出跨文件原子恢复：commit_group_all 分 shard 写与 end_group，未见共同决定。 | AOF 命令传播与 RDB 快照可分别选择；事件循环可在写出回复前批量写/同步 AOF，everysec 委派 fsync；fork 子进程 rewrite/RDB，manifest 组织 base 与增量，恢复载入快照及日志。 | 多段 AOF/RDB、fork rewrite、按策略写盘和回放；可重叠 I/O 与主循环。回复前同步与引擎内存发布之前同步的观察边界不同。 |

### 位置

- Nazo 原生 [Store 数据结构与 read](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L110-L251)、[remove](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L349-L368)、[事务](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L434-L554)、[sweep](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L566-L617)、[持久事务与 checkpoint](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/durable.rs#L221-L299)、[批同步](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/commit.rs#L40-L75)、[WAL 恢复](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/journal.rs#L168-L224)。
- Kevy [默认哈希安全边界](https://docs.rs/crate/kevy-hash/7.0.0/source/src/lib.rs)、[条目](https://docs.rs/crate/kevy-store/7.0.0/source/src/entry.rs)、[字节读取/共享所有者](https://docs.rs/crate/kevy-store/7.0.0/source/src/string.rs)、[公开 GET/SET](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/ops.rs)、[GETDEL](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/ops_p2.rs)、[批操作](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/ops_p3.rs)、[跨分片事务](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/ops_atomic_all.rs)、[reaper/rewrite](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/reaper.rs)、[持久策略](https://docs.rs/crate/kevy-persist/7.0.0/source/src/aof.rs)。
- Redis [对象](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/object.c#L52-L122)、[键定位和寿命](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/db.c#L302-L364)、[GET/GETDEL](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/t_string.c#L462-L570)、[回复对象](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/networking.c#L1387-L1416)、[writev](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/networking.c#L2718-L2785)、[EXEC](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/multi.c#L127-L224)、[过期](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/expire.c#L303-L479)、[lazyfree](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/lazyfree.c#L213-L234)、[AOF](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c#L1440-L1660)、[RDB](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/rdb.c#L2352-L2384)。
- Valkey [对象](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/object.c#L278-L364)、[缓存行桶](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/hashtable.c#L207-L312)、[查找](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/db.c#L87-L139)、[读和分派](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/networking.c#L4714-L4773)、[writev](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/networking.c#L3164-L3255)、[EXEC](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/multi.c#L313-L422)、[过期预算](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/expire.c#L206-L241)、[lazyfree](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/lazyfree.c#L196-L218)、[AOF 与回复排序](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L2057-L2124)、[RDB](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/rdb.c#L1895-L1929)。

## 哪些优势已经找到归属

1. **局部写、原生变更。** #71 多调用者稳态 SET TTL、续期、整数更新和替换支持 Nazo 优于 stock Kevy 的方向。原生型值避免字节业务往返；内置字节整数编码的竞品也能避免热路径反复解析，两种机制覆盖的 API 不同。收益限定在相应负载、正确性和信任域。
2. **读 hit 与 GETDEL。** #62 的主面板普通安全读仅 +0.829 ns/op，另一执行上下文方向更不利。官方 Kevy 默认路径有单信任域哈希和紧凑值，分开记录这两点，没有把两者的独立贡献测出。#73 的四调用者 GETDEL 即时释放 CPU 为 1.118×/1.250×，去掉值校验仍不利；锁外延后释放会反转，清理、内存和跨线程代价需重新计入。Redis/Valkey lazyfree 只转移够重且能安全转移的对象，对 64 B GETDEL 直接照搬缺乏依据。
3. **TCP Pipeline。** 两个成熟服务器都能积攒有序回复并减少系统写工作。相同桥接的运行时消融单独控制这一点，观察应用写调用、CPU 和尾延迟。保留 owner 引用对较大响应可能避免一次复制，尚缺所有权、积压和慢客户端综合证据。64 B 先复用小缓冲。
4. **恢复和维护。** RDB/AOF base/增量让历史重放量可控；fork 可把长编码从主线程移走，却同时带来 fork 停顿、COW、子进程资源峰值。Kevy 分文件与 rewrite 让小作用域的 Sync 写有较强稳态，#74 对应短程整生命周期反转及共同提交的边界。生产 WAL 保持严格错误行为。后台压缩优先建立恢复时间、峰值占用和暂停预算的实测需求。

## 直接替代的最小职责

| 层 | 当前 | 进入下一阶段前 |
|---|---|---|
| 原生核心 | typed K/V、自带所有权、借用、原生回调，明确的有限事务与选择性持久化。 | 先保存 API 和 lazy/zero-copy 生命周期。在真实工作量验证锁外释放与队列成本，默认哈希保留。 |
| 嵌入式字节兼容 | 可以做二进制 KV 适配，公开 Store 无完整 Kevy 命令面、通用游标、集合及通知。 | 最先定义字节/错误/TTL 合同；针对接入方使用的公开命令做差分测试。需要多键原子或快照时以该语义的 API 测试，不能拿逐键循环充数。 |
| 独立单机服务 | 目前只有本研究的固定负载测试夹具。 | 在独立前端落地有界收发、连接顺序、慢连接和请求/响应内存预算，继而实现实际客户端使用的命令、错误、初始化握手、隔离与可观测性。可先以 Redis/Valkey 单机 String + TTL + Pipeline 工作量作为明示兼容范围。AUTH/ACL/TLS/管理与运维是正式对外服务的验收项，嵌入式无需承担。 |
| Redis/Valkey 兼容面 | 原生任意 Value 能承载数据，命令规则仍须实现。 | hashes/lists/sets/zsets 等按真实客户端清单逐项增加并用紧凑表示做差分；脚本、Streams、Pub/Sub、阻塞命令、模块、故障切换取决于选定工作量。客户端命令与 Lua 出错、WATCH、复制、过期传播各有独立合同。 |
| 分布式与部署 | 嵌入式无需单独部署/连接池。同节点可比的范围有限。 | 复制和故障切换需确定本地发布、重启恢复和位点的共享合同；cluster/slot 路由、迁移、重定向、主从确认是上层功能。部署评估计入实际进程、客户端、TLS、运维、观测与升级。 |

采用顺序为回复缓冲和背压、实际命令合同、开放负载及稳定性。范围的增长由接入应用决定。TTL 主动回收可先在服务层调度现有 sweep，在集中到期下若无法同时达成回收速度和暂停目标，再验证期限索引或增量游标。Valkey 的双表分步迁移先用扩容尾部证据筛选。先测同合同，后移植机制。

