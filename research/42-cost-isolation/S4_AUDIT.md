# S3/S4 源码与必要协调审计

日期：2026-12-01。只读源码、精简报告和远端元数据；未运行新基准、未修改研究工作树、未重新传输制品。以下历史性能均引用原研究结果，不能称本次复现。

## 1. 身份与采用边界

- 生产基线：`af3f425c13d345e168eddb91dec60ee53baee237`。
- S3 最终研究：`ede36cb758581b7155b37966fee3409e7a28d3fa`，实现固定 `828c736c8e73a80f69ba1bb2c41c1189484290e5`。
- S4：`45b515461e7272e7afa7be01894d1e2a0b1ee658`，分支 `research/49-dual-wal-batch-admission`。
- [PR #68](https://github.com/nazozero/nazo-state/pull/68) 已于本轮回读为 open/draft，head 为 ede36cb，base 为 `convergence/42-final-engine`。源码与原始制品交付已经完成，[#49 最终交付回读](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7299423963)。S3/S4 不晋级的决定仍有效。
- 本地原件：`/workspace/scratch/5c0e8ea9238d/nazo-state`、`/workspace/scratch/5c0e8ea9238d/batched`。报告入口为前者 `research/parallel-batched/REPORT.zh_CN.md`。

## 2. 关键纠偏：普通 Store 并未增加 S3/S4 热路径协调

`git diff af3f425 -- src/store.rs` 为空，当前 `src/store.rs` 和基线 git blob 的 SHA-256 同为 `42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053`。普通 F memory backend 使用 `Store`，不是 `DurableStore`。S3 引入的 `Persistence::{Serial, Parallel}` enum 只在 DurableStore 内，不是普通读取/写入 dispatch。

旧 memory 守卫的 4 KiB changing_write 三轮吞吐均下降，配对中位 0.910，CPU/op 1.090；这确实否定了当时的“普通路径无回归验收”。但没有证据可把它解释成普通操作实际执行了 S4 准入、双 WAL 或全局序号。原研究已明确没有干预确认 CPU 根因。哈希种子、运行时表布局、代码布局、环境和测量都仍是需要区分的变量。Root 的同 PID、同 RandomState A/A 控制适合先确定误差尺度。

这不是用源码相同推翻历史测量，而是限定归因。改造普通 Store 去删除一个不存在的持久化热路径，会偏离证据。

来源：[普通路径审计](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/AUDIT_ORDINARY_MEMORY.md)。

## 3. S3/S4 已证实的实际成本

| 成本 | 代码位置 | 是否必要 / 是否独有 |
|---|---|---|
| 第二 lane 至少等待两笔 ready 记录 | S4 `src/parallel_commit.rs` 107–113 | 纯策略性等待，不是语义要求；S4 独有 |
| shard 写锁覆盖编码、排队、sync | `src/store.rs` 369–419、446–492，`src/durable.rs` 270–299、352–371 | 排除冲突 writer/稳定借用必要，但排除 reader 到 I/O 完成并非必要；基线已有 |
| pending 的 `mem::take` 丢掉下一批容量 | `src/parallel_commit.rs` 114；基线 `commit.rs` 61 | 每批再次分配不是必要，基线共有；不能凭静态成本断言性能提升 |
| payload `reserve(8)`，复制 LSN 至 CRC payload | `parallel_commit.rs` 85–97 | 序号不是普遍下界，恢复顺序信息有必要；当前全局 LSN 是实现选择 |
| 全局准入 mutex、完成区间 bookkeeping | `parallel_commit.rs` 88–128、179–190 | 当前协议需要；不等于任何正确引擎都必须这样做 |
| `notify_all` 唤醒与再竞争 | `parallel_commit.rs` 190、203 | 有效等待者需要被唤醒，全员唤醒不一定必要；基线共有 |
| 帧 header/payload 分开 `write_all` | `journal.rs::write_frame` | 不是帧原子恢复必须两次 syscall；旧 S 已试过合并/writev，不能当未研究的新结论 |
| checkpoint 再复制完整 snapshot | `parallel_journal.rs` 212–229、245–252 | 非必要副本，但冷路径专项未观察到相应 4 MiB 阶段峰值增量；不得把分配量等同 RSS/PSS |
| DurableStore runtime enum 检查 | `durable.rs` 25–52 | 强同步 serial wrapper 也承担分派；普通 Store 没有。静态类型可消除，但收益须计入代码布局与完整路径 |

S4 只有两个闭环调用者时，第二 lane 永不启动：一个在 I/O，另一个至多贡献一个 pending，永远达不到 2。独立 singleton 持有自己 shard 写锁等待无依赖的先前 I/O，读者也被阻塞。S4/S3 的两调用者 mixed20 读 P99.9 三轮比例为 1.447 [1.373,1.741]。精确幅度仍有不同 RandomState 的混杂，等待机制本身则可由代码直接构造。

S4 的局部正结果不可丢弃：4 调用者 4 KiB mixed_tx 吞吐配对中位 1.268，CPU/op 1.029；持续写 P99.9/base 0.826 [0.462,0.844]。但主吞吐三轮 1.176/1.054/0.916、CPU/op 1.010/1.183/1.450，未过预定综合门；S4/Kevy 持续写 P99.9 三轮仍更慢。来源：[精简最终报告](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/REPORT.zh_CN.md)。

## 4. 并行与合批的边界，不应靠策略隐藏

四个同步闭环调用者最多四个在途请求。两条 lane 若均活跃，平均至多两个请求/活跃 lane；真实可用数还会被计算、读请求和冲突锁减少。这是瞬时占用约束，不是任何时序下的总体平均 batch 上界。增加 lane 数不能凭空产生已就绪工作。

S3 立刻并行消除了 S1/S2 的整组 ACK 屏障，却缩小自然 batch，使 sync/op 从相应 serial 约 0.41 增至约 0.62。S4 约 0.51，以准入等待换回部分合批。诊断 cohort 之间不能直接配对，这些数只解释机制。公式 `T=O/(q*L)` 是同窗口计数恒等式，不是因果证明。

没有同时满足“所有独立 singleton 立即开始”和“每第二条同步必定至少两记录”的策略，除非改变工作来源或确认合同。增加异步在途深度能增加 batch 机会，但增加了显式内存责任、背压、确认与依赖管理，不能冒充免费并行。

在已用两文件、各自 single-owner 的 S3 下，已持久无依赖事务可独立 ACK；不存在强制恢复/ACK 全局连续前缀的语义下界。S4 的阈值可删除并回到 S3，但这只删除等待，同时恢复已知 q/CPU 回退，不能声称构成新的有效候选。

## 5. 最小值得验证的路径：I/O 期间保留 writer 预约，允许旧值读

这是本次静态推导的候选，尚无性能结果，不是采用结论。**后续审查发现，无条件使用 upgradable-read 会破坏既有精确 TTL 的线性化。** 若旧值在回调时尚 live，I/O 跨越其 deadline，期间 reader 返回 None，随后 writer 发布依赖旧值的新值，则 writer 无论排在 reader 前后都不能解释该历史。可继续验证的受限原型必须在任何声明读依赖存在 TTL 时，在回调之前全部升级成 exclusive；只有原值无 TTL 的集合可让读者跨 I/O 继续访问。

强同步合同是 `durable(A) → publish(A) → dependent observe(A)`。计算新值与编码时，原值只被不可变借用；I/O 阶段也没有修改表。必须排除冲突 writer、保证原值地址/生命周期稳定、保证 FnOnce 不重放，但不必把读旧值的 reader 也挡住。

可在 **durable 专用路径** 使用现有 `parking_lot::RwLockUpgradableReadGuard`：

1. 按全局 shard 顺序取得所有声明键涉及的 upgradable-read guards；包括 Keep 读依赖。
2. 若任一声明记录有 TTL，先将整个 guard 集合升级，再获取统一 TTL 时间；否则保留预约。在这些 guards 下执行一次回调、编码完整事务帧、完成所选持久化确认。
3. 将所有声明 shard guards 升级成 write guards；只有全部升级成功之后才开始任何内存修改。
4. 完整发布、释放 guards、在锁外回收旧 native 对象。

这保留当前表结构和 native values，不要求每 entry 新增版本、Arc、epoch、全局进展字或回调重试。普通 Store 仍采用原静态 write 路径，避免每普通操作多一个运行时 policy 判断。

已只读核验本地锁定依赖 `parking_lot-0.13.0/src/raw_rwlock.rs`：reader fast path 在 434–448 只因 WRITER_BIT 拒绝；upgradable acquisition 在 469–482 检查 WRITER_BIT|UPGRADABLE_BIT 并设置 UPGRADABLE_BIT；排队 writer 在 508–527 因已有 UPGRADABLE_BIT 等待，不能先设置 WRITER_BIT。故在 upgrade 之前，预约本身允许 reader 获取旧值。upgrade 在 275–285 置 WRITER_BIT 后等现存 readers 退出，阻止新 readers 持续推迟发布。

代价明确：每次成功 durable 修改增加一次升级原子操作；提交末尾可能等待读者回调；共享 shard 上仍只有一个 updater，不能把独立 key 落同 shard 的冲突消掉，也未解决 P2 的 writer handoff。需要实际验证额外 CPU 与 reader 尾部的权衡。它移除的是“不在修改期间排斥 reader”的等待，不保证所有普通操作或所有 durable 写都更快。

必要正确性检查：全部 guard 按相同顺序获取/升级；先全升级后 publish；无 TTL 集合在无变更/编码失败/I/O 失败时无需升级；已有 TTL 集合在回调前保守升级；panic 回收、TTL 时间点与原合同一致；checkpoint/sweep/shrink 的 exclusive 路径与新预约路径保持顺序；reader callback 禁止重入；不存在把 `&V` 跨越 guard 释放保存的路径。构建应固定 Rust 1.100.0、Edition 2024，与 baseline 同编译器/feature，禁止借用 1.100.1 正确性 probe 的性能身份。

## 6. 完全解锁不能免费获得的合同

如果把预约锁也在 I/O 前释放，另一个 writer 能修改或移除回调读过的值。原 `FnOnce` 结果不再必然与发布时状态一致，原 `&V` 地址可能失效，事务 Keep 读依赖也可能失效。至少要选择并付出一种成本：

- 保留旧不可变版本和生命周期管理，另记录冲突/依赖；
- 版本验证，冲突时失败或重试；原 FnOnce 不允许透明重试；
- 对变更集合保留 per-key/partition 写预约，实质仍是一种协调状态；
- 先发布再异步持久，以明确的新可见性/确认合同处理依赖与失败。

S3/S4 的两 lane 恢复证明只覆盖 durable-before-publish。若直接用 A2 提前 publish 再并行双日志，可能恢复依赖 B 却丢其未持久前驱 A，必须额外保存依赖闭包或限制 durable ACK。把 WAL 按 shard 分开也不能免费解决任意跨 shard 事务恢复：官方 Kevy Embedded 已有 ACK 前 1/0 的反例；只有每条完整事务在单 frame/单 lane，才避免每事务跨文件共同提交决定。

全局 LSN 可由局部依赖证书代替，但任意跨 key 读写关系总要有足以恢复顺序的信息；当前既有锁提供在线依赖排斥，却不会自动把跨文件顺序保存在磁盘上。没有证据支持换成每 key 版本和额外元数据会更便宜。现阶段不应为删除一个 8 B LSN 重新增加更大的依赖图。

来源：[第一性原则与成本账本](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/FIRST_PRINCIPLES.zh_CN.md)、[S4 静态边界](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/S4_ADMISSION_STATIC_REVIEW.zh_CN.md)、[#66](https://github.com/nazozero/nazo-state/issues/66)、[#49 P→S 合同交接](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7298673842)。

## 7. 本轮交接建议

保留 af3f425、S4 不直接拼入。先用可重复 A/A 界定普通路径测量问题；如继续做一个新最小候选，可把上面的 durable-only upgradable-read 路径作为清晰可证伪的 reader 等待干预。它不需要融合 P2/S4/A2，也没有宣称全面胜出。CPU、writer throughput、memory tx/mixed guard、reader/update 长尾任何一个未过门均保留负结果，不以 reader 局部优势覆盖回退。
