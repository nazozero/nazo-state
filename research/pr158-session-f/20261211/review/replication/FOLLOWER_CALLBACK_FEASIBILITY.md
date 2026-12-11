# F：Follower 两回调合并的只读可行性结论

2026-12-12 00:03 Asia/Shanghai（2026-12-11 16:03 UTC）。核查冻结父版 b266f875 与候选 03faf3de 的相同 `follower.rs`、测试及 `runtime::bind`；未改产品、未编译、未触发 CI。

**结论：存在不改 A/runtime 调用接口的私有二合一路径，但只能推导小幅固定状态节省，未证明总体净好处。本轮结案为留待 A 的共享 owner 设计，不实现独立产品改动。**

## 可行的最小形状

保留既有 `Arc<Follower>` 生命周期 owner 以及 `initialize(db, waiters, port)` / configure 等调用接口，把两个私有 `OnceLock<Box<dyn Fn...>>` 换成该 Follower 内的一个私有生命周期 binding。其内部是单个 Box，直接实现 `set_role(bool)` 和 `start(epoch, addr)` 两个方法；捕获同一份 `Weak<E>`、`Weak<Waiters>` 和 port。实现可由泛型私有 adapter 提供，无须把 Engine 本身变成 trait object，也无须 unsafe、额外序号或新线程。[S1、S3]

如果两个方法直接承载原回调逻辑，而不是再转调两个旧 Box，则各调用仍只经过一次动态分派，没有叠加间接层。正常数据命令路径不访问这个 binding，原 active 判断不必增加。该推导不保证编译后布局、指令缓存或执行时间完全不变。

结构上可少一个非空闭包 Box、一个 OnceLock/trait-object 存储槽，并去掉当前重复持有的一个 backend Weak。它**不能**消除现有 Follower/Primary/Failover Arc、另一个 failover 执行回调、inactive owner/check，或现有复制收发和持久化成本。这里只是每个服务实例的一次固定分配机会，没有吞吐、P99、RSS 或精确字节数证据。[S1]

把“包含两个旧 Box 的新 Box”作为 owner 会增加层次；额外建共享 Arc 再让两旧闭包引用它会增加固定拥有成本。把 binding 放入全局注册表或每命令做惰性查找也不符合本题约束。上述方案均不推荐。

## 必须保持的反例边界

1. **角色锁顺序。** `configure_inner` 保持 apply guard，但在 `set_replica_mode` 可能等待存储之前释放 metadata mutex。新 binding 不能为了读取自身上下文重新持有 metadata 锁，否则会重现 ROLE/INFO 被角色转换阻塞的问题。已有 `configure_keeps_the_previous_metadata_visible_until_storage_role_changes` 正是这一反例。[S1、S2]
2. **发布与失败回滚顺序。** 先执行存储角色变更，再发布新 metadata/active，再启动接收线程。启动失败必须恢复 upstream/active 并调用 `set_role(false)`；不能把两个操作压成一次“先启动再改角色”。已获准写入与 REPLICAOF/事务的顺序测试也须保留原断言。[S1、S2]
3. **Weak 语义。** backend 消失时，当前 set-role 是无操作；start 则返回 `NotConnected`。不可为合并而长期捕获强 Arc、统一两者错误行为，或跨两个方法保持额外强引用，从而改变实例存活时间与失败窗口。[S1]
4. **可用性与初始化边界。** `check_target` 和 configure 在 start 未安装时拒绝目标；非 atomic engine 不安装两个回调。现实现还允许测试分别注入 start/set-role，初始化也分两次 set，存在部分绑定/重复初始化错误路径。单次组合发布会改变这些私有中间态；不能未经证明就把“有 set-role”当成“可启动 transport”。必须由 A 明确初始化可观察性与测试注入合同，或在私有 binding 内准确保留所需可用性，不能用一次看似更简洁的绑定掩盖它。[S1、S2]
5. **线程与运行时归属。** start 仍只在显式 configure(Some) 时创建现有 `nazo-replica`，不在 initialize 时启动；epoch 退出、重连、错误日志和角色回滚保持现有协议。把 follower 与 failover 或 A 的中性 runtime owner 进一步合并，是另一个共享架构问题，不是本私有二合一推导已解决的事项。[S1、S3]

## 给 A 的取舍

两 Box 合并本身不必修改共享入口，机制上的固定分配减少是明确的；但它不会使完整构建闲置能力变成零成本，也没有证据表明这点节省值得单独引入新的私有 binding 抽象及初始化状态迁移。A 正在决定共享 owner/惰性入口时，独立落地很容易产生重复拥有或稍后再次改写。建议将上述边界作为 A 的输入，让统一 owner 在一次设计里决定是否顺带消除此重复；保持当前性能面板与产品树冻结。

## 冻结源码

- **S1**：[Follower 的字段、check_target、configure_inner、initialize](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/follower.rs)。
- **S2**：[metadata 可达性和已获准写入角色顺序测试](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/follower_tests.rs)。
- **S3**：[runtime::bind 的现有调用顺序](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/runtime.rs)。
