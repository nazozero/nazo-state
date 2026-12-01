# P2 源码与普通路径审计（#42 新一轮输入）

日期：2026-12-01。只读审查；没有执行历史 ELF、重新实验或改动 P2 工作树。此文件由主研究者纳入新分支后成为本轮证据。所有下述数值均为既有实验报告，非本次新测量。

## 1. 固定源码与继承边界

- 生产基线：`af3f425c13d345e168eddb91dec60ee53baee237`。
- P2 被测源码：`42063b8143f822888fa230d9949b4b8ae0887d22`。
- P 归档提交：`97645a6f66e83ff96dd7a80f7abf6a69e40583ad`。
- 本地原 P 仓库：`/workspace/scratch/f544ad601d78/nazo-state`。
- 本地 P2 源码：`/workspace/scratch/f544ad601d78/nazo-33-evidence-final/sources/p2`；此次逐字节确认其 `store.rs/durable.rs/commit.rs/journal.rs` 与上述 P2 被测提交一致。
- 既有精简报告根目录：`/workspace/scratch/f544ad601d78/nazo-33-evidence-final/repo/research/33-durable-admission`。
- GitHub 最新 P 结论：[#33 最终交接](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7298667540)。其当时无法恢复本地证据；当前工作区已经能读取上述源码及精简报告，但本审查不声明远端归档完成。

P2 最终决定仍是“不采用，生产接收 0 行”。本轮应继承其正确性与因果证据，不能把历史普通内存回归当成已经解释或解决。

## 2. 真正改动与成本所在

源码 diff 是 `store.rs/durable.rs` 的编译期释放策略。`commit.rs`、`journal.rs` 与 af3f425 **逐字节相同**。没有新增队列、全局计数、字段、时钟或动态模式判断。

P2 `src/store.rs`：

- L97 `unlock_write<const FAIR: bool>`：true 调用 `RwLockWriteGuard::unlock_fair`，false 正常析构 guard。
- L266 等公开内存入口、L446 `transaction`：全部实例化 false。
- L305 `change_expiration`、L379 `mutate`、L456 `transact`：接收编译期策略。
- L327/L419/L429 和 L564–576：只在成功发布后使用策略；事务先完成全部内存变化，再按原 guard 顺序释放。

P2 `src/durable.rs` L170/L232/L314：只在持久化的 TTL、事务、单键改变入口实例化 true。

**新增公平交接工作属于 durable 成功退出路径。** 真实争用时，原持有者不能在唤醒线程实际运行前反复抢回锁；代价包括所有权交接和实际调度。仅凭代码不能给 context switch、cache transfer 等因素分配 CPU 百分比。

P1 只修改事务，单键 durable writer 仍可插队，曾出现单写 8757 次而三个事务各 108 次。P2 扩展到单键与 TTL 修改，是为覆盖这一反例；这不是对普通内存操作增加公平性。

## 3. 已成立的局部收益与不能抹去的代价

既有独立 ext4 guest 测量，并非 #66 CNB 原设备：

| 条件/指标 | af3f425 → P2 或 P2/base | 解释边界 |
|---|---|---|
| 共享分片 4KiB 两键事务 API P99.9，3 轮 | 389.068478→9.618639 ms；393.991856→11.804995 ms；404.849596→30.007370 ms | 长尾大幅改善；每进程≥100,000，但逐 caller 不够门限 |
| 同条件无仪器吞吐 | 中位 0.905440，范围 0.874170–1.004260 | 2/3 下降 |
| 同条件 CPU/op | 中位 1.203914 | 3/3 上升 |
| P50 | 0.551380→1.890947 ms | 公平化使常见请求不再享有连续抢锁红利 |
| mixed API 有 waiter 连续准入上限 | 971→1 | API 事件证据，不是 park 队列逐时刻 FIFO 证明 |
| shared-first 纯事务连续准入上限 | 1424→1 | 支持长尾放大机制，不证明每个历史尾样本唯一根因 |
| 互异分片 P99.9 比值 | 中位 1.141303，2/3 不利 | 不可宣称全负载支配 |

因此“公平交接降低饥饿尾部”和“降低最低执行成本”是不同目标。P2 做到了前者的特定因果干预，尚未同时达到吞吐、CPU 与 ordinary gate。

## 4. 普通内存回退：已排除什么，仍未知什么

既有 `ACTUAL_MEMORY_REVIEW.md` 审查的是实际验收 ELF，不只是另写的 wrapper：

- baseline SHA-256 `aed20308213389c6dbfd5234aa6b73282d18d6ec5bc708aed5ae2470485b65f5`；P2 `4a9139b2f90292e6593ab20957d43c2ec298ef6a27108c8c1df87e50a38f4bd0`。
- 13 个完整函数覆盖内联 tx2/read 的 worker、普通 mutate、HashTable reserve/rehash、guard Vec Drop、RwLock 慢路径、实际安全 hash、checked_value。
- 归一化后控制流、寄存器、静态指令数、调用目标相同；普通路径不调用 fair unlock，内联/外联决策相同。跳转表目标、literal、函数引用也已核对。
- 这排除了“const 参数留下运行时策略分支”“公平释放误进普通 Store”等具体猜测，**不证明运行时速度相同**。

初始普通内存 54 个过程的 tx2 吞吐三轮比值为 0.944942 / 0.760232 / 0.970156。后续固定 48 个过程的 tx2 block 比值为 1.027853 / 0.780899 / 0.744896，CPU/op 为 0.980185 / 1.284994 / 1.333750。

后续 A/A 吞吐 max/min：tx2 1.519810、mixed20 1.640817、mixed50 1.081161，全部未满足预注册稳定门；三 workload 最终分类均 unresolved。不能以 A/A 不稳扣除 A/B 回退，也不能说 P2 已因果导致这些全部差值。

尚未控制的变量包括：每进程独立 `RandomState::new()` 产生不同真实分片/表布局、ASLR/堆布局、CPU 调度、代码位置/对齐。请求 seed 只固定流，不固定安全哈希种子。原 54 份收据 cgroup cpu.stat 为 ENOENT，节流不可观测；不能说零节流。

**最小新增机制诊断**：同进程把同一 `RandomState` clone 传入两份完整 Store，通过现成 `with_hasher_and_shards` 比较；保留相同 key/value/请求流、固定操作数量、交替次序与 A/A。仍使用安全哈希，不改为弱 hash。此诊断不取代默认构造完整引擎验收，也不消除两个实现代码位置不同的限制。

不建议为了“修复普通路径”把 const 改 trait、复制整套 Store、盲目函数对齐或再加 admission 层：目前没有已证实的对应额外源级工作。

## 5. 第一性原则：必须保留的关系与非必要关系

必要的是关系，而不是特定锁/事务/WAL 名字：

1. 原生 `&V` 在 callback 内被借用期间，不能被移动、替换或析构；当前 inline HashTable 的一个 shard guard 同时保护对象寿命和桶位置。
2. `FnOnce` 条件更新的观察与发布不能被冲突写者使其失效；不能透明重新运行可能带外部副作用的 callback。
3. 原子跨键发布要求所有被声明依赖的观察/变化保持一致；`Keep` 也可能是读依赖，WAL write set 不是完整依赖集。
4. 严格同步合同需要 durable(A)→publish/unlock(A)→observe(B)。ACK 在同步及发布后；外部用户返回之间不必人为排序。
5. 完整 multi-key 操作须看见一致状态；两次单键 read 并不承诺跨调用快照。

不必要的是默认让普通 read 支付全局事务登记、排队、持久化序列或后台健康检查；**af3f425 普通 Store read 本来没有这些工作**。P2 也未新增。

不必要的是被唤醒 waiter 一直被原 owner 超越。P2 用强制 handoff 消除此机会，但支付了更强的调度策略成本。跨 lane 并行 I/O 并不能服务尚未取得共同 shard 的请求。

释放旧锁到 I/O 完成再重锁不能直接成立。反例：条件 callback 在期限 D 前看见 A，并决定成功写永久 B；释放保护期间，D 后新读返回 None；最后更新发布 B 并返回成功。把该更新线性化在读之前，则读应见 B；线性化在读之后，则条件观察不应仍见未过期 A。必须改变可见性/版本/准入协议才能解决，不能仅删锁。

可拆卸持久化应继续使用明确不同的可见性/确认合同。若异步发布已被依赖操作观察，其依赖闭包必须能恢复；不能把 S4 strict sync 的证明直接搬给 A2 early publish。是否需要全局序号取决于具体恢复编码；部分序允许优化但不免费移除依赖记录责任。

## 6. 对本轮实现选择的直接建议

- 不强行合入 P2，不把其 fairness 成本放进 A2 普通内存快路径。先保留 baseline Store 的结构及公开语义作为强对照。
- 严格同步路径若确实需要公平进展，P2 是现有已验证的最小候选；它的性能代价必须单列，不能用平均全局 P99 掩盖角色尾部。
- 先解决同一输入/同一安全哈希状态下是否仍有 ordinary 差距，再决定需要改代码还是测量/构建路径。
- 另一个真实源级成本是 baseline transaction 每调用 `Vec::with_capacity(N)` 分配 guard 存储（L477），但这是 baseline 已有工作，不是 P2 新增回退根因。若主研究选择消除该分配，可用安全固定容量实现作独立候选，保留升序锁获取/释放、N=0、panic/unwind、Drop 次序及大 N 栈成本；不要把其收益归因为修复 P2 fairness。
- 固定操作次数/clone RandomState 的诊断必须预先设定停止条件，不再重复旧 54+48 矩阵寻找有利结果。

## 7. 原证据定位与源码摘要

精简原报告：`DESIGN.md`、`ACTUAL_MEMORY_REVIEW.md`、`analysis/FORMAL_AUDIT_SUMMARY.md`、`analysis/memory-followup/REVIEW.md`、`analysis/memory-environment/CGROUP_CORRECTION.md`。

| 文件 | af3f425 SHA-256 | P2 SHA-256 |
|---|---|---|
| src/store.rs | 42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053 | 968cbdc422d7a83fefe48849de7ceeb2fb60e1e9bb64f1ee08a45e766820c334 |
| src/durable.rs | 7cf74489d432d1c3deca29dc1b4f7b2cceb5c9db158c60ad18288f5e75cf16d2 | 86a5009ad49ccb70d601cc661788ce7d7158042abcaf67dd45474e611530bb71 |
| src/commit.rs | f2bfb453b4814b47f85c7d0e4a1f2be35b0ea432eaa49484abde9ab798a280f6 | 相同 |
| src/journal.rs | 45fd1ace73856cc7e78b9d2cafdcb347c30efaa2a8163055893c536571da92a9 | 相同 |

本次新贡献仅为源码/继承边界的只读核对与下一步机制诊断建议；未重跑历史实验、未重新声明已有数值为独立复现、未发 GitHub 评论。
