# Tiny transaction clock：最终正确性与兼容性复查

2026-12-01。本次只复查固定源码、已有验证收据及临时副本的机械适配；没有新增性能、组合编译、故障或崩溃实验。执行者此前实现了此补丁，因此这是与性能数值分离的源码复查，不标成作者之外的独立审计。

## 1. 源码身份与复查结论

| 身份 | 固定值 |
|---|---|
| 生产基线 | `af3f425c13d345e168eddb91dec60ee53baee237` |
| 本地被测 tiny commit | `352140a095a9ea7e0bea85356b6a6bca3704480e` |
| 公开等树 commit | `2e2dd3d9e9b04fa280e543924f0751f81a061ef5` |
| 完整 source tree | `2302c306b4299c36b68807a6f461727f536f43d5` |
| `src/store.rs` SHA-256 | `08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e` |

本地 commit 的完整 tree 和文件哈希已重新计算，并与
[公开源码身份收据](PUBLIC_SOURCE_IDENTITY.json)一致。公开 commit 对象当前不在本地；按任务范围没有重新抓取 GitHub。因此这里核对的是已固定的远端身份文件与本地被测源码，不将本次复查描述成新的远端下载验证。

**源码层面没有发现此窄补丁引入生命周期、回调重试、部分发布、TTL 多时刻快照或持久化保证变化。** 它只取消原生事务观察阶段无条件的 `Instant::now()`，不处理持久化编码取时、WAL 排队、I/O、同步合批或确认等待；不能用于声称这些瓶颈已经解决。

## 2. 必须保留的语义逐项核对

| 核对项 | 源码结论与理由 |
|---|---|
| 所有声明键的保护 | 分片号计算、排序、去重、write guard 获取及 `locked` Vec 完全不变。取得所有 guard 后才查找桶、构建观察、执行 callback。没有预扫描、额外 guard 或放锁窗口。 |
| 单一 TTL 快照 | `now` 是当前事务栈上的一个 `Option<Instant>`。`Record::at` 只在自身 `expires_at=Some` 分支调用 `get_or_insert_with(Instant::now)`；首次填值，后续记录读取同一值。不会每个键重新读钟。 |
| 无 TTL 与缺失记录 | 空数组和缺失记录不调用 `Record::at`；无 TTL resident 的 `is_none_or` 直接为 true，不调用时钟闭包。它们不需要时间来判断当前观察。用户 callback 自己主动调用时钟不属于该删除承诺。 |
| 排他截止时间 | 仍然是 `snapshot < deadline` 才存活；等于 deadline 或已过去均返回 None。已有但已过期的 resident 仍属于 Some(deadline)，不会因优化被当成永久值。 |
| 返回借用 | `Record::at<'a>(&'a self, now: &mut Option<Instant>) -> Option<EntryRef<'a,V>>` 把返回值生命周期明确绑定 record；不会绑到临时可变时钟借用。原生值仍在 guard 保护期间借用，时钟不持有值/键/guard。 |
| `FnOnce` | `update(entries)` 的唯一调用位置、调用次数、Keep 分支及 `before_publish` 顺序均未修改；没有条件重试、隐藏重试或 callback 移出保护。 |
| 原子发布及失败 | 仍先观察与 callback，再运行 `before_publish`，成功后完整发布。`before_publish` 错误直接返回；没有提前修改 table 或让部分事务可见。 |
| Drop 与原生所有权 | `locked`、`changes`、`retired_records` 的原有释放顺序和转移语句未修改。新增 Option 只包含 Copy 的 Instant，不持有用户对象，也没有自定义析构。 |
| 公共 API 与存储表示 | 只修改私有 `Record::at` 签名及其唯一事务调用点。公共函数、泛型要求、Store/Shard/Record 字段、哈希器和编码格式均未修改。没有新增堆分配、原子或共享元数据。 |
| 普通单键操作 | 单键 read/mutate、TTL 维护、sweep/shrink 的实现没有修改。这里不把源级未修改等同于所有最终二进制布局/运行环境下的性能完全相同。 |
| 持久化责任 | tiny 不修改 DurableStore、AsyncStore、Committer 或 Journal。各包装器原有的编码、准入、失败、发布、同步和 ACK 先后关系继续由各自实现承担。 |

### 合法观察时刻的后移

基线在桶查找前取得时钟；tiny 在所有 guard 已持有、索引查找完成后，构造 entries 时遇到第一个 TTL resident 才取时。这个时刻仍在受保护的观察区间内。此前构造的永久值观察与时间无关，所有 TTL 值又共享这一个快照，因此整个观察集合能对应这一共同时间点。

这一变化允许临近到期的记录在两个合法采样点产生不同结果。**不保证在每一种真实时间调度下，基线和候选对临界 TTL 返回逐字相同结果。** 它保留的是精确排他期限与一次事务的共同快照合同，不是旧机器指令位置的时间采样。也没有把保护释放到 I/O 期间；此前 reader 原型的 TTL 反例不能借 tiny 获得豁免。

## 3. 已有正确性与实际调用证据

本次复查读取现有收据，没有重跑这些 gate：

| gate | 固定候选结果 |
|---|---|
| Rust 1.100.0 / Edition 2024，all features | 83 passed / 0 failed / 5 个既有 ignored |
| no default features | 44 passed / 0 failed / 0 ignored |
| all features / all targets strict Clippy | 通过 |
| fmt / diff check | 通过 |

新增定向测试验证无 TTL 不填时钟、返回引用不借用时钟、首次 TTL 初始化、全部后续 TTL 复用固定时间、等于截止时间即过期。已有模型、并发事务、原生生命周期、失败、TTL、持久化与恢复测试同样通过。5 个 ignored 保留为原有子进程或外部验收入口，不能称全部外部故障门已执行。详见 [候选验证说明](candidates/transaction-clock-verification.md)。

此外，[真实动态调用计数](transaction-clock-count/result.json)的正控证明当前平台可截获 `Instant::now()` 对应的 CLOCK_MONOTONIC 调用：每组 10,000 次完整 API，基线在 N=0、全缺失、两无 TTL 命中、两 TTL 命中均调用 10,000 次；tiny 前三组为 0，TTL 组仍为 10,000。原源码未加探针，所有返回内容核验通过。这是实际函数调用次数，不是 syscall 次数，也不是吞吐或延迟改善证明。

## 4. P2、S4、A2 的机械适配

从固定 commit 读取各自的完整 `src/store.rs`，放入独立临时目录。对完整 `af3f425..352140a` patch（包括测试）执行 `git apply --check`，成功后仅在该临时副本应用并计算结果哈希；随后清理临时目录。没有修改三个原工作树，没有使用强制适配、忽略空白或上下文重写。

| 目标 | 固定 commit | 完整 patch check | 应用后的源码关系 |
|---|---|---|---|
| P2 | `42063b8143f822888fa230d9949b4b8ae0887d22` | 通过，退出码 0 | 保留 P2 独有静态公平释放逻辑；临时结果 SHA-256 `0fb4753e23e969be8e9726b924bcc6b46a3ed2eed0dc9a5744a200cac32bfd70` |
| S4 | `45b515461e7272e7afa7be01894d1e2a0b1ee658` | 通过，退出码 0 | 原 Store 与基线相同；临时结果逐字节等于独立 tiny Store |
| A2 | `7d7c39bd55708e81141c93fc29c9494973ffaa5e` | 通过，退出码 0 | 原 Store 与基线相同；临时结果逐字节等于独立 tiny Store |

机器可读步骤与 SHA-256 收据见 [TINY_COMPATIBILITY_CHECK.json](TINY_COMPATIBILITY_CHECK.json)。**clean apply 是机械兼容证据，三个组合均未在本次编译、故障测试或性能验收。**

P2 的 `FAIR_UNLOCK` 分支仍在成功完成全部发布之后；Keep、错误和正常内存入口的原行为不受本 patch 编辑。tiny 不删除或掩盖 P2 公平唤醒/调度成本。S4 的并行日志、完成范围和 durable-before-publication 证明也不因 native 观察少一次时钟而改变。A2 的提前发布、FIFO 先驱闭包、A/W/D 进度、失败和容量合同继续保持原状；tiny 不把 Async 的 durable receipt 变为先持久后可见。

尤其是 **A2+S4 仍需要独立的先驱闭包协议与组合验证**：A 提前可见但未持久，B 观察 A 后在另一 lane 获得持久 ACK，崩溃只恢复 B 的反例，与是否惰性获取 TTL 时间无关。三份 tiny patch 都能 clean apply，并不授权把 P2/S4/A2 强行拼接为已经证明的统一方案。

## 5. 交接判断

这个 tiny 候选具备明确、可计数的工作删除和保留现有合同的局部论证。其作用范围是**原生事务对不依赖 TTL 的当前状态进行观察时，不为该观察取时**。是否采用还要服从当前固定完整路径的性能与回退门；本文件不替性能报告作晋级决定。它没有解决持久化 I/O、日志并行化、排队、确认等待或全部普通操作性能问题，也不改变 af3f425 的生产保留决定。

## 作者之外的补充核对

另一位复核者已逐 hunk 比较被测 352140a 和公开 2e2dd3d9 的 diff：EntryRef 只借用 record，首个 TTL 的真实时刻在全部原有 write guards 内取得并复用，因此 reader 预约原型的晚升级 TTL 反例不适用于 tiny。未发现该窄改动削弱已述合同；意见限于源码，不是组合证明或 ELF 性能无回退证据。
