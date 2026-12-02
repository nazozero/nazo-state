# 官方竞品实际合同映射

2026-12-02，针对 #92 `3c439011`。W=完整事务离开进程私有缓冲、交给 OS；V=其他调用可观察；D=按既有文件系统/设备同步假设稳定；R=成功回复。对等必须同时说明 W/V/D/R、恢复与失败边界，不能只比配置名。此文件是源码审查，不是新增竞品性能数据。

固定官方版本与完整身份沿用 [acceptance/versions.json](../../acceptance/versions.json)。本轮逐段复查的官方 Git blob 与行号见 [official-source-review.json](results/official-source-review.json)，无需重新下载大归档。

| 对象与配置 | 实际成功边界 | 与 #92 的关系 | 性能资格 |
|---|---|---|---|
| Nazo Store | 原生状态原子发布后返回；无 WAL/同步 | Memory | 与普通嵌入式 Memory 接口比较 |
| Nazo WriteStore | 整帧 W → V → R；显式 receipt.sync 才确认至少捕获前缀 | 新 Write 最小合同 | 不与每笔 Sync 混排 |
| Nazo DurableStore | 整批 W → D → V → R | 现有 Sync | 同步后发布及错误合同均须匹配 |
| Kevy Embedded 7.0.0 默认 Config | data_dir=None；虽然 aof=true、EverySec，未创建持久目录时没有 AOF 稳定确认；默认还有 TTL 维护等独立成本 | 官方默认与显式 Memory 配置分别报告 | 不称默认就是持久化实例 |
| Kevy 持久目录、No / EverySec | 记录可先留在 stage ring 或 BufWriter；正常返回不普遍保证 W；EverySec 由维护 drain/flush/sync | 最接近弱 ACK + 可选屏障，但弱 ACK 比 Nazo Write 更弱；无硬 1 秒 RPO | 只能按明确定义的共同子合同比较 |
| Kevy fsync_aof() | 依次取得每分片写锁、flush+同步；成功覆盖调用前已确认的写；无 AOF 时也可能返回 Ok | 有真正的显式稳定能力；不是公开的实例固定票据；跨分片原子恢复不能从此推导 | 单分片/独立键可作屏障生命周期对照，跨分片合同另审 |
| Kevy Always | 每文件事务组结束时 flush+同步；多个分片分别结束自己的 group | 独立键的成功 ACK 可匹配稳定确认子集；多分片并非一个共同持久提交决定 | 不授予完整 Nazo 跨分片 Sync 等价资格 |
| Redis 8.12.0 / Valkey 9.2.1 官方服务默认 | AOF 关闭，默认 RDB 快照规则存在 | 不等于无后台持久化成本的 Memory | 官方默认单列；纯 Memory 显式 save ""、appendonly no |
| Redis/Valkey AOF no | 正常主循环会写 AOF，但有内部缓冲/并发网络路径；无每笔同步 | 不依据名字断言每个 ACK 都达到 Nazo W→V | 不授予完整 Write 等价资格 |
| Redis/Valkey AOF everysec | 正常后台周期同步；写回/排队及延迟会扩大未稳定后缀 | 有周期稳定能力，ACK 不是 Sync；也不能普遍保证 Write 的发布边界 | 单列配置与允许损失模型，不宣称等价领先 |
| Redis/Valkey AOF always | 正常成功回复之前同步；命令已先在内部内存执行；同步错误可退出服务 | 成功 ACK 的本地稳定子集接近 Sync；内存可见性、原生对象、错误与恢复合同仍不同 | 仅 TCP/RESP、匹配操作及共同保证比较，含客户端成本 |
| Redis/Valkey WAITAOF 1 0 timeout | 等待本连接先前写对应 offset 的本地 fsynced 进展；检查返回计数 | 不是 Nazo 实例全局固定 receipt；命令本身不等于主动请求一次本地 fsync | everysec/always 下按实际进展比较；no 下不能假定有界完成 |

Kevy 的 [Config 默认](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/config.rs#L395)、[stage 写入](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof_stage.rs#L190)、[append 路径](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs#L325)、[每片屏障](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_persist.rs#L60) 和 [跨片 group 结束](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic_all.rs#L460) 支持上述区分。阶段环、队列、映射及回退路径受 feature/平台/配置影响，不能把某一分支的行为泛化到全部配置。

Redis 的 [EverySec 推迟写入](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c#L1430)、[同步策略](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c#L1603)、[flush 与 pending output](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c#L2096) 和 [WAITAOF](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/replication.c#L4998) 是实际入口。Valkey 的 [IO 线程提前发送条件](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/networking.c#L2609)、[flush 后续执行](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L2064)、[同步](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/aof.c#L1360) 和 [WAITAOF](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/replication.c#L5756) 另列，不能沿用 Redis 的单一推断。

## 本轮可作出的决定

1. 默认比较必须保留真实默认；等价比较显式关闭不需要的服务/维护功能，但双方遵守相同工作、TTL、错误与完成边界。
2. 一个操作序列后共同执行一次成功的本地稳定屏障，可以比较这一整段的共同稳定保证；不能把屏障前较弱 ACK 冒充 Nazo Write，也不能把末次同步时间从成本窗删掉。
3. 多连接服务若使用 WAITAOF，每个连接的先前写及回复计数必须分别覆盖。一个连接的 WAITAOF 不自动成为所有连接的全局 receipt。
4. 不额外要求没有业务需求的每笔 D、自动周期、长期索引或复制；也不将不同能力的缺省值改名为等价。需要不同实例间依赖的业务自行建立持久先驱，#92 没有提供跨可靠性域事务。
5. 作者 238 个进程和 U 68 个进程没有形成当前 Write 对这三个竞品的同合同新面板。**本轮没有新增等价合同全面性能领先资格**。既有数据只按原版本、原路径、原合同继承。

普通 API 生命周期、跨片事务恢复、故障后状态仍属于真实语义差异；这些差异只限制相应比较，不要求缓存业务为更强但不需要的保证付费。完整 G3、恶意替换/旧文件新鲜性及物理掉电不属于本轮已经取得的资格。
