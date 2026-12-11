# Native TimeSeries 后续可行性：只读收口

状态：方案与反例，未实现、未构建、未运行新实验，不改变旧 Native packed 的 HOLD。

基准为 `7b434a55b2d6718453ed5857234efed7c9eda8cb`；当前检查的 `d34931731a2aeb5585c93c7d323a76c079c8ea8c` 实际父为 `09f23e17ad2ef4369ea2629f3c31a8446e3b8703`，不冒充 direct-7b 产品。Chunk、TimeSeries、Selection、查询合并、server Cargo、脚本路由和 query.lua 七个相关 Git blob 在两者相同。本次仅用当前原生 Git 和已取得的 bare objects；未拉历史、读旧性能原包或重跑研究。

## 1. 当前能力依赖与测试边界

`timeseries` Cargo feature 只启用 core timeseries，没有启用 `lua`。但 `timeseries_cluster::collect` 对每个 peer 新建 TcpStream，再发送 EVAL_RO；数据读取还按需要使用 AUTH、MULTI / ACL GETUSER / EVAL_RO / EXEC。脚本路由仅在 `feature="lua"` 时存在。因此依赖准确地落在**被查询 peer 的 Lua 能力**：无 Lua 的协调节点可以向有 Lua 的 peer 发请求；两个 TS-only 节点的合法跨节点查询不能由这条路径完成。没有 Lua 的 peer 不会因为启用了 TS 就取得 EVAL_RO 路由。

`Selection` 的参数/arity 检查先于远端 collect；私有四工作线程 arity fixture 可以在 TS-only 构建通过，却不证明有效跨节点读取。已检查的 capability Rust 测试主要覆盖命令库存、缺能力拒绝和单节点 compaction/MULTI；CI 有 without-lua 构建。它们不能替代 TS-only 对端上的有效多节点查询。README 描述各能力开关，但相关段落没有说明这个远端 Lua 依赖。此处为静态源证据，不声称已实测新的失败案例。

证据：server Cargo.toml 9–19、30–38；session/route.rs 89–91；timeseries_cluster.rs 684–718、729–759；commands/timeseries/query.rs 208–223、312、403–434；tests/protocol/timeseries_capability.rs 113–124；ci.yml 78–79；README 127–169。

## 2. 当前并非所有远端数据都先展开成 sample raw

`query.lua` 17–20、29–48 在读取样本的分支（mode ≠ 0），已对数字参数或 lastTimestamp 达到 2^53 的情况使用 DUMP；若有 source，连 source 的 DUMP 一起返回。协调端随后恢复 encoded series 并执行当前 Selection/LATEST 路径。故不能把旧 6d3 的 sample-raw 成本直接外推到当前 7b/d349：必须分别比较普通 EVAL_RO 结果和已有整值 DUMP 分支。新协议的机会包括删除 Lua/RESP 样本包装及 RDB→native 的转换，但这还不是已证实收益。

## 3. Chunk 复用可行，但最低成本不是“零解码、零复制”

已有 Chunk 暴露 compressed、header[10]、data/count/first/last。`decode` 仅结构检查并 Cow 借用；`from_parts` 还遍历所有样本、检查时间顺序，不能把两者视为等价免费构造。压缩 append 对 NaN 会规范化；传现存 bytes 则保留**已存储**的 f64 bits，不能为传输重新 append 而偷偷改变位模式。data 已是初始化过的 words，不能再提出删除整块预留容量 padding 的“收益”。

可研究的最小分支是**只读 native peer endpoint + 每段明确表示的完整原 chunk / 现有选择结果 raw 混合**。完整、无洞、无需改写的 chunk 借用其字节拷入有界响应；边界/过滤/聚合等先保留现有 selector，结果不强制再压缩。这样有机会消除发送端 sample Vec、中间 raw 编码或重压缩。压缩 wire 长度约为 Σdata_len + 描述符；短块/高熵块可能比 16×样本数更大，必须按真实长度选择，并把描述符和复制成本一起算入。

现有错误语义仍可能要求发送端完整遍历验证；接收端输出样本也须解码。即使保留这一次遍历，只去掉 Vec materialization/recompression 也可以是独立研究对象，不能先称零解码。聚合输出通常更小，应继续使用已聚合结果，不把计算/网络成本推给协调端。

证据：src/native/timeseries/chunk.rs 7–12、23–58、59–98、100–118、247–290、343–395；src/native/timeseries.rs 187–295、431–432。

## 4. 所有权下界：先复制选中编码字节，再释放存储 guard，再做 I/O

NativeBackend::native_read/read_many 只向回调交付 borrowed slices。ByteStore::visit_live_rows 明确在 shard read guards 下调用；BytePreparedRead 只是缓存 key/hash 路由，没有拥有值字节；SnapshotEntry 的 value 是 owned Vec。本次检查的真实查询路径未提供可脱锁持有的、不可变原字节 owner。

因此不能把 Cow::Borrowed chunk 留到 socket I/O 后，也不能在 scan/transaction 回调里慢写网络以冒充零复制——那会把成本转给写者等待和尾延迟。可行下界是只复制选中的编码 payload/必要元数据到独立有界缓冲，在原快照边界完成复制，释放所有 guard，再发送。把整个值复制/包进 Arc 会保留无关 chunk/元数据；即便未来有共享 owner，也必须计量其整值 pinning 和回收延迟。全局改为 Arc backing 会改变普通 KV 路径，不能作为这个小协议优化的隐性前提。

证据：src/native/mod.rs 344–348、370、950–952、1251–1253；src/byte_memory/scan.rs 45–62；src/byte_memory/transaction.rs 353–375；server database.rs 431–438。

## 5. 必须保留的反例/约束

| 情形 | 不能省掉的工作或错误语义 |
|---|---|
| COUNT 0/1，或很窄时间范围 | 当前 rows 遍历全流，在 reverse/truncate 之前检查响应容量。提前停止会漏掉后段解码错误，甚至把原本超过服务限额的合法大查询变成成功。 |
| FILTER_BY_TS / VALUE、retention 截断 | 结果可以在块内有洞；发送整块给协调端再过滤会传额外数据并转移 CPU/预算。一般先沿用旧 selector；只有完整保留的段能直接转发。 |
| 边界裁剪 | Gorilla 后续点依赖前序 timestamp delta、value/window 状态；无法任意切 payload 后就从中点解码。边界需要前缀遍历、重建 restart 状态或 raw 结果，不是简单 byte slice。 |
| TWA / EMPTY / LATEST / 多聚合 | TWA 可能需要查询边界之外的邻点；LATEST 来自 source rule 的一致快照。按块独立聚合或裁掉上下文会改结果；浮点归约顺序也不能重排。 |
| 倒序 | 位流是前向状态机；现有路径先计算再 reverse。逆序读不能假装只反转压缩 bytes，也不能改变 COUNT 在 reverse 后的顺序。 |
| 短块、随机位、超高压缩率 | 前者可能 wire 膨胀；后者不能只按压缩字节收费，仍须保留逻辑样本/输出容量、累计内存、deadline 和四路并发预算。 |
| 权限、错误与旧节点 | 运输凭据不能替代原 caller 的 key grant。权限和数据必须保持同一次远端快照/事务边界；不得把 ACL/损坏/timeout 当能力缺失后静默 fallback。旧节点兼容要保留真实额外连接/字节成本。 |

上述限制来自当前 Selection.rows 389–419、aggregate 422–511、query.rs 329–362/386–455，以及 QueryBudget/collect 的既有边界。尤其 `from_parts` 的更强检查不能无分析地替代 `decode`；错误集合和检查顺序须对冻结父实现做差分，不能把“更严格”自动称为等价。

## 6. 给 A 的决策点

值得保留为后续方向：先把 TS 的只读跨节点能力从 Lua 路由依赖中解开，同时给完整块一个不重压缩的表示；以保留现有 selector 的混合形式控制范围。当前证据只支持可行性，不要求立刻再做候选，也没有性能采纳结论。

需 A 先确认：私有命令/版本与旧节点策略；caller ACL 与一致快照接口；压缩字节和逻辑输出的双预算及错误原子性；owned 响应缓冲的生命周期；可选能力路由不得给未用 TS 的其他路径添加资源；不得顺带修改持久化 Chunk 格式或全局 backing storage。旧 packed HOLD/反例持续有效，新的源版本、所有权和真实分支应形成独立冻结合同之后，才考虑实现与实验。
