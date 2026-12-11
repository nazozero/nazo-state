# 会话 F：复制 backlog 候选的架构结论

核查时间：2026-12-11 23:44（Asia/Shanghai；15:44 UTC）。只读冻结源码，未改产品、未重跑实验。

父版 `b266f875110e982443b9a03512973e52739253b2`；候选 `03faf3de748948bbdf0a33b5de83edbedd969618`。产品源码差异只有 `primary.rs` 的后缀选择与新增 backlog 测试；其他生产路径未改。真实面板 run `48815681613` 的执行结果独立记录，本文不预设其结果。

## 1. 改动降低了哪一项必要成本

定义 R 为当前保留的 chunk 数，S 为结束偏移大于 peer offset 的后缀 chunk 数，K 为经过 `stop_after` 筛选后克隆的 chunk 数，D 为实际发送字节数。R 不是数据库键数，也不是 backlog 字节数。

父版每次成功取得 history mutex 后线性检查 R 行，再克隆 K 个 `Arc`；候选用 `VecDeque::partition_point` 定位后缀。正常长期 peer 的 `stop_after=None`，因此 S=K，选择和持有引用的成本由 **O(R+K) 降为 O(log R+K)**。已追上的 peer 的 K=0，不再每轮扫描成熟 backlog；小幅落后的 peer 也能避免重读大段历史。发送 D 字节、维护连接和 ACK 的成本仍在。没有为每个 append、eviction 或 peer 新增索引状态。[源码 S1]

这里有两个必要限定：

- **固定 `stop_after`：** 后续仍是 `filter(start < end)`，不会遇到上界就停止。准确成本是 O(log R+S+K)，不能把有上界的所有情况都称为 O(log R+K)。冻结面板中的普通持续复制不设置该上界。
- **整个历史都待发：** S=K=R，仍是线性输出；额外二分和访问局部性可能使常数变差。R 很小时也不能仅凭渐进式判优。稳定吞吐、CPU、P99、内存与端到端完成必须由真实配对实验决定。

## 2. 等价性、生命周期与边界

| 边界 | 冻结源码的保证与限制 |
|---|---|
| 单调序列 | 空 append 不入队；非空 chunk 以当前 byte offset 为起点，随后推进 offset。前端淘汰只移除前缀；omitted publication 会清队列并推进偏移；reset 清队列、换身份并归零。因此在不发生算术溢出的有效域内，chunk 结束偏移严格递增，二分谓词构成单调前缀。 |
| VecDeque 回绕 | 搜索使用逻辑次序，不假设底层两个 slice 连续。已增加真实淘汰后 allocation wrap 的对照测试；这与整数 offset 回绕是两回事。 |
| offset 在 chunk 中段 | 选中结束偏移严格大于 offset 的首块，发送时保留 `skip=max(offset-start,0)`。正好位于块末尾的块被跳过；不重复已经发送的前缀。 |
| `stop_after` | 仍按 chunk 起点过滤，再按 end 截短最后一块；既有 ACK 解析、单调累计与 `ACK <= 已发送 offset` 校验不变。该筛选不减少上表所说的全部后缀扫描。 |
| 严重滞后 | 取得 mutex 后，仍先检查 `front.start > peer.offset` 并报 `replica exceeded backlog`。不会把已淘汰数据静默跳过。建立 PSYNC 时仍验证身份及 requested-offset 范围，必要时选择全量基线。 |
| 锁外发送 | 持有 mutex 时复制 `(start, Arc)` 到临时 Vec；离开锁后才 `write_all`。append/eviction 可以继续，已选 payload 由 Arc 保活。二分缩短锁内选择工作，但不改变锁协议、失败重试/20ms feedback read cadence，也不证明锁等待已经成为主要瓶颈。 |
| 内存与所有权 | 仍有 O(K) 临时元数据和 Arc 引用计数操作，payload 不因选择而深拷贝。已淘汰但正在发送的 Arc 可能继续存活；不能把 deque 的保留目标称为全进程严格内存上限。 |
| 超大 chunk | 淘汰条件包含 `len>1`，故至少保留一个完整 chunk；单个超大 chunk 可超过 1MiB。候选保留此语义。本面板小值、受限窗口不能证明任意大值的总内存界。 |
| 整数上界 | 新测试达到 `i64::MAX`，但没有越过它。`append` 与比较中的加法没有新增跨界协议；本文的复杂度/单调性论证明确限于非溢出域，不将 deque wrap 测试冒充 byte-offset wrap 证明。若要求跨界运行，应另设计 checked rollover、复制身份切换与重同步的完整协议。 |

这些边界由 `State::append/reset`、`Publications::append_to`、`Primary::attach/send` 及七项新测试支持；不是通过削减 ACK、WAIT、持久化或 PSYNC 功能获得的成本下降。[源码 S1、S2]

## 3. O(1+K) 的每 peer cursor 为何仍只是待证方案

可以研究“首次附着按 byte offset 定位，随后使用逻辑 chunk 序号”的设计：在状态中维护 retained-base sequence/next chunk sequence，在 peer 中维护 incarnation、下一行序号及块内 byte position。锁内通过 `seq-base` 定位，普通连续跟随的稳态定位可为 O(1)，加上 K 项输出后为 O(1+K)；任意 PSYNC 起点仍需一次定位。

但物理 deque index、裸指针或旧迭代器不能跨 unlock 安全缓存。前缀淘汰、allocation 移动、omitted publication 清空、reset/snapshot replacement、身份变化及 counter 回绕都需要明确的失效规则。落后 cursor 必须检测 overrun，不能因 rebase 而跳过字节；中段 offset、固定上界、锁外发送和在途 Arc 仍须保持。`State.next` 当前是 peer 注册 token，不能直接混作 chunk sequence。[源码 S1]

这至少引入生产者 append/evict 的额外状态维护、每 peer 缓存、reset/incarnation 协议及更多状态组合。若只展示 reader 少了二分，却不计 writer 更新、cache traffic、内存、失效恢复与复杂度，就把成本移到了别处。应以相同语义和相同真实面板重新验证，再比较总体帕累托边界。**没有实现和实证，不能宣称 cursor 比本候选更优**；本轮也未把该提案加入冻结代码。

## 4. 能力模块化：编译关闭与完整构建闲置必须分开

编译关闭 replication 时，相应模块、Waiters 字段、初始化及带 `cfg` 的命令路径可被移除；`cluster` feature 依赖 replication，因此不能把“开 Cluster、关 Replication”当成有效闭包。Sentinel feature 独立。它们属于能力闭包与构建身份问题。[源码 S3、S4]

完整默认构建即使没有配置分布式能力，也仍分配 primary/follower 等共享状态，并保留命令路径的活跃性判断。inactive primary 已使 `lock_if_active_unless` 在取得 history 锁和执行排除分类前返回；effects scope 也按 `replication_active()` 短路。Cluster/Sentinel 未配置时各自 `open` 返回 `None`，避免其完整运行实例，但这不是所有编译后存在成本均为零的证明。[源码 S1、S3、S5、S6、S7]

本候选仅优化实际 downstream 的 backlog 选择，**不是**另一项编译边界重构，也没有证明默认完整构建的闲置分布式能力“零成本”。面板中的 standalone 控制能观察同一完整功能构建下该候选的净回归；因为两臂使用相同完整 feature 闭包，它不能测出开关 feature 的成本差，也不能单独归因所有残余 active checks 或初始化成本。

### 4.1 未启用时的具体成本边界

以下只指冻结父/候选中新建的原生服务：从未启用 primary history、没有 upstream/failover 请求、没有 Cluster/Sentinel 配置。**当前 replica 数为零不等于从未启用**；`Primary` 的 active 状态不能据空 peer 列表推断。

- **固定状态仍在：** `runtime::bind` / `Waiters` 持有 primary、follower、failover 的 Arc；对象内仍有空集合、mutex、atomic、OnceLock 等元数据。对 atomic engine，`follower::initialize` 安装两个带 Weak 引用的 Box 回调；`failover::bind` 安装带 Weak 引用的 Arc 执行回调。它们是预先绑定的状态，不是已经运行的线程。这里不推断优化后的精确分配次数或字节数。[S3、S8]
- **空 owner 快路径：** `Pending::new` 会调用一次 `primary.active()` 再构造 `Owner`，并保留空的 replication publication 容器。`Owner::enter(false)` 返回 `Owner(None,…)`，不执行 `NEXT.fetch_add` 或 TLS owner 交换；Drop 也不恢复 TLS。`Command::begin_enabled(false)` 不进入捕获集合/前像查询。这个“一次”仅指该构造点；完整命令还可能经过 follower、history、engine 等其他活跃性检查，不能称为全命令仅一次判断。[S6、S9]
- **确实未启动的复制工作：** 没有 `attach` 就没有 `nazo-primary-replica` sender；只安装 start 回调而未 `configure(Some(addr))` 不会启动 `nazo-replica`、upstream 连接或重连日志；`bind` 本身不启动 `nazo-failover`。未启用 history 时，不注册该 primary 的 key observer、不进行复制 afterimage/RDB snapshot 捕获；`Primary::sweep` 的 inactive 分支仍执行正常本地 sweep/memory/search 维护，再返回而不 `capture`。因此不能将“没有复制扫描”说成“没有任何数据库维护或持久化工作”。[S1、S8]
- **配置门在 I/O 之前：** `Sentinel::open` 遇到 `CONFIG=None`，在 lock-file 打开、JSON 状态读取、save、脚本队列构造和 `monitor::start` 之前返回 `None`；没有 Sentinel monitor 线程及其探测连接。`Cluster::open` 同样在配置文件/状态初始化及 `bus::start` 前返回。这里只排除了这两类模块的配置与后台 I/O，未排除原生 Sync 自己的 WAL/数据加载、客户端监听和正常日志。[S7]

若相应 feature 在有效依赖闭包中编译关闭，则 `cfg` 下的 Waiters/Session/Pending 字段、模块与 bind/命令路径消失，而非保留上述 inactive 判断。共享本地 PubSub、key-watch、存储和维护不因此都消失。以上只核查 b266/03 相同的初始化与快路径；没有推定 A 后续“中性 runtime”的实现，也没有测量或宣称零成本/最优性。[S3、S4、S5、S9]

## 5. 本轮真实实验的可证明范围

冻结合同覆盖全默认功能下八格、同 profile 的父/候选、一个 writer 与最多一个真实 Nazo follower、成熟 Memory backlog 和严格 Sync、局部回复/同连接 WAIT/全局已应用 prefix，以及 measured generation 在强制停止后二目录独立重开。六对同 ELF AA 是进入 AB 的必要门；失败即零 AB。只在这些门通过和原始记录一致后，才能讨论该工作负载与拓扑下的速度、CPU、P99、RSS/PSS 变化。

它不能直接证明多 peer 扩展、慢网/断网、远端硬件、任意数据类型/值大小、任意 PSYNC 或故障转移组合，也不能代替 Cluster/Sentinel 自动选举的独立正确性研究。O3/LTO-off/debug0/CGU128 结果不自动外推到默认 ThinLTO；最少 1000 个完整窗口的尾部证据有限；process clocks 不含不可归属异步内核线程；进程停止后 Sync 重开不等于物理掉电证明。本文不据渐进复杂度宣称实测收益，性能结论另以 run 原始证据为准。

## 冻结源码索引

- **S1**：[候选 primary.rs](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/primary.rs)；[父版同文件](https://github.com/nazozero/nazo-state/blob/b266f875110e982443b9a03512973e52739253b2/crates/nazo-state-server/src/replication/primary.rs)。
- **S2**：[七项 backlog 对照与发送边界测试](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/primary/backlog_tests.rs)。
- **S3**：[runtime 初始化](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/runtime.rs)；[Waiters 字段](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/session.rs)。
- **S4**：[服务 feature 闭包](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/Cargo.toml)。
- **S5**：[命令执行与 inactive 分支](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/lib.rs)。
- **S6**：[effects scope](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/effects.rs)。
- **S7**：[Cluster::open](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/cluster.rs)；[Sentinel::open](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/sentinel.rs)。
- **S8**：[Follower::default/initialize/configure_inner](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/follower.rs)；[Failover::command 与 bind](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/replication/failover.rs)。
- **S9**：[Pending::new 与 cfg 字段](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/pubsub.rs)；[Database::replication_active](https://github.com/nazozero/nazo-state/blob/03faf3de748948bbdf0a33b5de83edbedd969618/crates/nazo-state-server/src/database.rs)。
