# P10：显式只读多键观察与最低必要协调

这是独立架构审查，已对实际新增的 `Store::read_many` / `DurableStore::read_many` 方法正文进行只读复核。它提出可以删除的具体工作及证明责任，不宣称尚未测得的性能收益。基线源为 F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`；已只读核对 F9 本地生产源码 `0315067ab2db031e88f5e73a81ff8d7a663ae543`、P9 `4be945cf1aa7582beda3d85eb3cf57524eda709a`、U9 `8b6db7ed8535135e0b1b342f76215fc071202954`。F9 本地报告尚未公开，不将其作为已发布 GitHub 链接。正式输入身份由本轮 source manifest 绑定；本文不将审查时尚在编辑的工作树称为固定提交。

## 1. 先区分逻辑冲突和物理冲突

一次操作的逻辑支持是它需要观察、保持或改变的那些键。当前实现的物理支持是这些键映射到的分片及其 inline HashTable。两个不同键可能落在同一分片；插入、删除或扩容还可能移动该表的其他记录。因此，在这个表示下，拿到某条 native `&V` 后，不能立即释放分片保护而继续使用该引用。

当前普通 `read` 的完整引擎路径是 hash → 一个分片共享锁 → table probe/完整 Eq → 必要时判断 TTL → 消费真实借用值 → 解锁。它不经过事务的 guard Vec、排序、重复键检查或全分片锁。P9 的准入 helper 不在这个普通路径内；U9 的历史 memory mixed20 没有 transaction/checkpoint/WAL，不能由本轮多键只读 API 解释其旧 44 ms 尾部。

当前写事务先锁声明键涉及的全部分片，之后才执行 `FnOnce` callback。返回 `Change::Keep` 的分支只有在 callback 执行完毕后才知道。调用期间 callback 本可观察旧值并决定替换，因此即使某个调用最终全部 Keep，通用事务仍预先获取独占锁。这是一个真实的接口信息限制，并不表示原子多键观察在语义上必然需要独占锁。

## 2. 最小架构分离

新增独立的 `read_many`：调用者事先选择只读多键语义；引擎只接受返回普通结果的 readonly callback，不接收 `Change`。对声明键涉及的分片去重，按既有全局递增顺序取得共享 guards，完整锁集保持到 callback 返回。普通单键 `read`、写入、写事务、发布、持久化、回收路径无需增加任何字段或检查。

建议接口接受借用查询，例如 `[&Q; N]`，并向 callback 传递 `[Option<EntryRef<'_, V>>; N]`。这样不要求克隆 K/V，也不为了只读而拥有、移动或析构查询键。重复逻辑查询可以合法存在：两个不可变引用指向同一个 V 是安全的；重复分片仍只锁一次。若最终实现为了兼容现有 API 选择拒绝重复键，也必须单独说明，不能将这个限制当作 readonly 的必要条件。

它直接删除的是只读事务的读读排斥及只为未知写能力准备的工作，如 staged `Change` 数组、其全 Keep 判定和 owned key 工作。排序、完整键定位、原生借用保护及统一 TTL 观察仍有必要。新方法本身仍可能需要保存 guards；它不是零分配或零协调 API，除非实际代码和计数另有证明。

这属于已成熟的、按声明资源集实施的严格两阶段锁定：先取得整个相关共享锁集，在观察完成前不释放。新意不在另造锁算法，而在接口提前表达只读意图，避免让只读调用承担未使用的写权限成本。

## 3. 同一观察时点为什么成立

令完成最后一个相关分片锁获取的时刻为 `t_lock`。在此之前获取的每个 guard 都仍持有，因此这些分片的表、key/value 及 deadline 不会被通过 Store API 的写者改变。最后一个分片也已经受保护。故在 `t_lock` 之后、释放任一 guard 之前，所有声明键的物理状态同时存在。

在这个区间读取一次共同的 `Instant`，记为 `t_obs`。对全部条目以同一个 `t_obs` 判断存活，可把返回的多键观察线性化到 `t_obs`。查询参数的顺序只影响返回数组顺序，不影响锁顺序。共享 guard 释放之后，其他事务可以发布；这不改变已完成观察的合法性。

callback 可以持续到某个 deadline 之后；它看到的是 `t_obs` 的统一 TTL 状态，不是 callback 每条表达式执行时的动态存活状态。不能对每个键分别调用普通 `read` 并宣称相同合同。也不能把一个键的 `.live()` 时刻复用成与另一个晚得多的查询自然一致的快照。

不将这一证明扩展到外部别名或 V 的内部可变状态。现有 API 明确将这些行为排除于隔离/回滚保证之外；`read_many` 保持同一边界。

## 4. 与写事务的关系

现有写事务按同一全局分片顺序取得独占 guards，在完整锁集取得后调用一次 callback，并在全部变化发布之前保留完整锁集。`read_many` 遇到其中任意重叠分片就必须与写事务互斥；这是阻止读到部分发布状态的必要成本。

无重叠分片的操作无需参与这些 guards。不同逻辑键但同一分片的写操作仍可能受到阻塞，因为当前物理表示允许表变化移动记录；本方法没有消除这一粗粒度物理冲突。不同只读操作可以共享同一分片，正是本轮删除的独占关联。

所有 multi-shard 操作必须遵守同一递增获取顺序，即使所有新 guards 都是共享模式。反例：reader 先读锁高编号 B，随后等待低编号 A；writer 已写锁 A，随后等写锁 B。双方都保留一个 guard，形成死锁。按 caller 输入顺序获取 readonly locks 因而不安全。

先释放已有 guard 再取得下一 guard 虽然能避开某些等待，却会失去同时观察的见证。若 callback 已执行，还不能在冲突后重跑：任意 `FnOnce` callback 可以有不可重复的外部副作用，或消耗唯一拥有的输入。自动重试不是等价实现。

## 5. 原生生命周期与错误出口

本方法在 callback 中只产生由实际 guards 保护的 `&V`，不引入数字句柄、generation、Arc、epoch 或额外退休队列。callback 的返回类型 R 不得借用传入的 `EntryRef`；编译失败用例必须验证不可逃逸。能够返回的只是独立拥有的结果或原本与该借用无关的引用。

写者替换、删除、扩容以及 sweep 必须先取得相同分片的独占锁，因此不会在 readonly callback 仍使用 V 时移动、销毁该 V。callback 正常结束或 unwind 后，guards 以 RAII 释放，后继写者仍执行原来的同步退休流程。这里保证的是借用期间的原生对象存活及地址稳定，不保证跨调用地址不变，也不推迟旧值析构到后台。

“定位后先解锁再 callback”不是可接受优化：并发删除可使该引用失效；并发扩容可能移动 inline Record；重新查同名键也可能得到另一 incarnation。使用 Arc/稳定节点可以另行解决一部分寿命问题，但会增加拥有权/间接访问/回收成本，不能在此当作免费替换。

持久化版本不写 journal，也不新增 sync，但必须保留明确的失败检查合同。现有单键 `DurableStore::read` 在持有 read guard 的 callback 内检查一次健康状态；现有 `transaction` 在调用前和返回前各检查一次。实际新增 durable wrapper 选择与 all-Keep transaction 对齐：在 `inner.read_many` 前后各调用一次 `healthy`，不新加第三次锁内检查。若失败在第一次检查之后、callback 之前发生，callback 仍可能执行，而最后的检查返回错误；这保留旧事务的窗口，并非声称 callback 只会在 journal 始终健康时执行。读取不会让未 sync 的写提前可见：原写者在 sync 成功及发布之前仍持有独占 guards。

## 6. 不承诺无条件读进展

固定依赖 parking_lot 0.13.0 的默认 RawRwLock 会让新 readers 排在 pending writer 之后。其 `try_lock_shared_fast` 在 writer bit 设置时拒绝新的 shared acquisition。这意味着 readonly callback 持锁期间，如果 writer 已排队，另一个 ordinary read 仍可能被阻塞。

因此受控进展见证只能证明：在没有 pending writer 的指定调度中，已有 `read_many` 不以独占权限排斥另一个同分片只读操作。它不能证明任意并发写负载下 reader 无等待、无饥饿或有有限最大延迟。正式 mixed 的写 P99/P99.9 必须同时观察，不能只报读侧收益。

## 7. 最小、可证伪的验证

以下验证分别针对不同错误，不能互相替代：

1. 一对跨分片值由原写事务始终同时更新；新只读多键调用每次必须观察相同版本。用“两次普通 read”作为受控负例，在二次读取之间完成 writer，必须可观察旧/新混合。不能把未见错当作证明。
2. 持有新 readonly callback，确保没有 pending writer；另一 ordinary read 在同一个相关分片内完成。原 all-Keep 独占事务作为负控，应在 callback 释放前不能完成。
3. 原生 non-Clone V 的 Drop 由见证记录：readonly callback 使用期间不能析构；writer 返回后旧值应已按原合同同步析构。测试拥有权返回、替换、删除和 unwind；不得由额外 Arc 保活掩盖错误。
4. 同 deadline 的多个键使用统一观察时刻；重复查询、缺失键、已过期键、零键及同分片多个键均保留合法结果。真实 TTL 时间测试要避免依赖极窄调度窗口。
5. 共享 guards 按递增分片获取；源审查和有界受控竞争覆盖与相反 caller-key 顺序的 writer/readers。单纯超时不是正确性的完整证明。
6. 完整性能负载同时包含 ordinary read、independent write、readonly multi-key、write transaction。按真实公共调用计数给出完整 CPU/op，并逐角色给出尾部，吞吐另 pass；没有独立角色 CPU 计量就不拆造角色 CPU 占比。read-many 与原 all-Keep callback 消费相同实际值，不能把两次普通读、缓存副本或减小 payload 当作等价对照。

## 8. 强对照与停止线

parking_lot Mutex 可作为另一种成熟互斥实现，但这里没有其减少原子操作的证据：固定 0.13.0 的 Mutex unlock 和 shared RwLock unlock 都使用 Release `fetch_sub`，正常 acquisition 也都含原子 RMW。把所有 ordinary reads 改为 exclusive 不会验证本轮只读事务接口分离，反而扩大无关改变，因此不建议为此另开性能面板。

若需要分离本轮收益来源，更相关的研究控制是：保持 `read_many` 的借用查询、hash、排序、完整定位、统一 TTL 及 callback 完全相同，仅把其 shared guards 改为 exclusive guards。本轮选择将它用于正确性负控：持 readonly callback 时，另一个同分片 ordinary read 在 exclusive 变体中应无法完成。这个负控隔离的是准入性质，不是性能贡献百分比。它没有独立正式性能面板，故报告不得把全部吞吐/CPU/尾部收益百分比归给锁模式。

完整性能面板对比实际可调用 API 的整体代价：旧 all-Keep transaction 与新 read_many 同时还存在 key ownership、重复键检查、staging 框架及单态化/代码布局的差别。即使源码改动只新增方法，整个 worker 的机器码布局也可能变化；无 read_many 的普通控制必须保留。短共享 guest 实验和大样本数都不自动证明物理独占、无调度干扰或生产开放到达 SLO。P99/P99.9 的逐轮正负方向及绝对值需要同时报告。

RCU、MVCC、key-level locks 或 per-value Arc 不能只按没有 reader CAS 来比较。它们还必须满足任意 native V、不可重跑 FnOnce、原子 multi-key 观察以及同步拥有权回收；需要计算稳定寻址、版本、注册/保护、回收、额外 indirection 和写冲突成本。本轮没有实现这些机制，因此不作性能判断或宣称普遍下界。

采用门是当前普通混合负载的完整证据。新 API 有确定的语义价值，也不自动意味着其完整引擎调用路径必然更快。若写尾部、CPU 或普通控制出现反例，应保留并限制采用结论；不能通过热点负载、只列中位数或额外补跑挑选更好结果。即使本轮成功，也只解决事先可声明 readonly 的多键观察，不能声称修复无 readonly transaction 的 mixed20，或已全面超过 Kevy/Redis/Valkey。

## 本地源码依据

- F8/F9 `src/store.rs`：`PreparedRead::read`、`Store::read`、`Store::mutate`、`Store::transact`、`Store::remove` 和 `Store::sweep`。
- F9 `src/durable.rs`：`DurableStore::read`、`DurableStore::transaction`；写前 sync 通过现有 `before_publish` 路径保持。
- F9 `src/lib.rs`：`#![forbid(unsafe_code)]` 与公开借用 API。
- 固定依赖 `parking_lot-0.13.0/src/raw_rwlock.rs`：`try_lock_shared_fast`、`unlock_shared`、`lock_exclusive`；`raw_mutex.rs`：`lock`、`unlock_inner`。
- P9 `research/33-coordination-round9/REPORT.zh_CN.md` 及 F_HANDOFF；U9 `research/tail-stability-round9/REPORT.zh_CN.md`。本文不将各自正式性能数字转移到新 API。
