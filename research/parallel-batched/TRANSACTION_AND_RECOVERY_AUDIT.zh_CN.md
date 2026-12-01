# 并行持久化的事务、恢复与 P 交接审查

审查日期：2026-12-01（Asia/Shanghai）。固定继承：`af3f425c13d345e168eddb91dec60ee53baee237`、[#64](https://github.com/nazozero/nazo-state/issues/64)、[#66](https://github.com/nazozero/nazo-state/issues/66)、[PR #65 / 83c20d4](https://github.com/nazozero/nazo-state/pull/65)，并读取 [#33](https://github.com/nazozero/nazo-state/issues/33) 全部 45 条现有评论。P 最新已完成交付是 [PR #61](https://github.com/nazozero/nazo-state/pull/61) 的 P10，未采用其 67 行 readonly 候选；本文不把该候选恢复为默认。

本审查负责 `src/parallel_journal.rs`、`src/journal.rs` 的有界恢复游标、独立的 `tests/parallel_checkpoint_edges.rs`，以及事务关系推导。没有修改 `Store` 的普通读取、事务准入、锁释放顺序、TTL 或原生值布局，也没有运行性能排名实验。吞吐和尾延迟采用决定由本轮独立运行表给出。

## 1. 必要顺序不等于一条全局同步队列

对一次事务 T，区分声明访问键集合 D(T)、实际写集合 W(T)、完整日志帧、内存发布和 API 成功返回。`Change::Keep` 对应的键仍可能是其它写入的读依赖，所以不能仅以 W(T) 计算隔离范围。当前 `Store::transact` 先按全局分片序获得 D(T) 所需的写锁，回调只执行一次，再在同一锁集内调用 `before_publish`，最后发布全部变化并释放锁。[固定源码](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L446-L557)

当前持久化成功路径满足：

`完整事务编码 → 对应日志同步成功 → 全部内存变化发布 → 解锁 → 最后健康检查与 API 返回`。

锁并非一直持有到调用者实际收到 ACK。B 可以在 A 已解锁、尚未返回时读取 A；这仍安全，因为 A 在发布之前已经持久化。条件回调的读取、写后读依赖和覆盖次序由现有锁建立；原生借用不能逸出回调，旧 owner 在解锁后同步销毁。没有为并行日志增加 epoch 读注册或每值引用计数。[持久化入口](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/durable.rs#L222-L250)

若 A 的结果参与 B 的计算，则：

`persist(A) < publish(A) < B 观察 A < assign_sequence(B)`。

A 自身的序号早于其同步，因此上述关系保证 `sequence(A) < sequence(B)`，并保证 B 不会在 A 尚未持久化时进入可发布状态。这是多日志恢复的前驱闭包依据。没有相依关系且调用区间重叠的事务不需要等待彼此的同步结果；数据分片数也不要求事务帧数与之相同。

## 2. 为何保留现有锁范围

FnOnce 回调不能在冲突后透明重跑；直接释放原锁再在提交时检查版本会引入失败重试语义。原样 upgradable/late-upgrade 也已有精确 TTL 反例：条件回调在期限 D 前见到 A 并决定写永久值，若同步期间允许 D 后的新读取先返回 None，再发布并返回条件成功，则无法给这两个调用安排满足期限语义的单一顺序。[P10 完成与反例交接](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7268269625)

这证明目前不能无条件删去冲突键的发布保护；并不证明每个不同键必须共用一个分片锁，也不否定另行证明过的 per-key intent/MVCC 机制。后者需要新表示、借用/搬移保护和读侧处理，本次双日志研究没有把这些成本转移给普通内存路径。

## 3. 单 inode 独立同步句柄的真实边界

PR #65 已正确识别 `dup`/共享 open-file-description 的错误游标问题：一个同步调用消费 EIO 后，在把错误公布到用户态之前暂停，另一个共享描述符的同步可能返回成功。因此，仅将 `failed` 改为更强原子序不能消除尚未执行的错误发布窗口。共享描述实现的封闭 epoch 会把所有在途结果收齐，代价是组内等待。

独立、预先打开的同步描述符可以在使用 Linux 通用 writeback 错误广播的本地文件系统上分别观察错误；但不能把它扩展为所有 Linux 文件系统的通用证明。官方 `fsync(2)` 明确区分多数本地文件系统的广播与 NFS 等按实际写入描述符更精确归因的情形。只负责 sync、从未负责 write 的独立 FD，未必具有其它 FD 的全部错误历史。[Linux VFS](https://www.kernel.org/doc/html/latest/filesystems/vfs.html#handling-errors-during-writeback) · [fsync(2), EIO](https://man7.org/linux/man-pages/man2/fsync.2.html) · [errseq](https://www.kernel.org/doc/html/latest/core-api/errseq.html)

本轮因此实现两个独立 inode。每条 lane 的 write 和 sync 始终由同一个独占 `Journal`/文件描述符完成；原 `Journal::append_batch` 的同步与失败合同直接保留。没有把同 inode 的成功前缀证明用于跨 inode 的独立 ACK。

## 4. 完整事务单 lane，无跨日志两阶段提交

每个事务仍只占一个由长度、反码长度和 CRC 保护的完整帧，帧中包含它的全部键变化。新增的全局 64 位序号位于 payload 尾部，受同一 CRC 覆盖。一个事务不拆成两个参与者，因此无需分别持久化 prepare 和 commit decision。不同 lane 之间仅需对已有依赖安排可重放顺序。

序号在调用者仍持原分片锁、进入全局 FIFO 待提交队列时分配。每条 lane 只取 FIFO 中一段完整的连续 ticket，单 lane 追加严格递增；不同 lane 可以先后完成。恢复读取每条 lane 的合法完整前缀，再按序号两路归并。全局序号空洞允许存在：它们可能对应崩溃时尚未完成的独立事务。依赖前驱不会成为允许的空洞，因为后继只有在前驱已经持久并发布后才能观察它。

这一证明依赖当前同步后发布与锁生命周期；如果 P 将来提前释放事务保护或允许读取尚未持久化的版本，需要重新建立依赖证据，不能直接沿用本结论。

## 5. 不给每个请求分配完成对象

两个 lane 共用一个已经就绪的 FIFO。拿到空闲 lane 的调用者一次取走全部当前 pending 请求，继承自然 Group Commit，没有定时凑批。

完成状态由一个连续前缀和最多一个已完成后缀区间表示。最早未完成批占用一个 lane；另一 lane 随后完成的 FIFO 批只能接在同一后缀之后。前一批完成后，后缀可以合并进前缀。请求只在自己的 ticket 落入已完成集合时成功，不能使用不同 inode 的 `max(completed)`。

另一个必须避免的错误是：等待者的旧 ticket 已经被别人的批次取走，醒来后抢到空闲 lane，提交一个更新的批次，然后直接为自己的旧请求返回成功。当前协调器只允许 `ticket > assigned` 的尚在 pending 内的调用者领批，保证领批者自己的请求包含在该批中。

这个结构无需每请求 Arc、完成树或持续增长的乱序结果表。尾部追加 8 字节序号可以避免前插，但 Vec 容量不足时仍可能重新分配，不能把它称作普遍的 zero-copy 保证。

## 6. 失败与独立 ACK

不同 inode 的 B 批次同步已经成功，A 批次尚未返回结果时，B 可以独立成功；A 之后报告自己的 I/O 错误不会撤回 B 已有的持久证据。已公布的全局失败仍使后续 API fail-stop，先前成功 ACK 的事务必须可恢复。当前实现保留保守的最终健康检查，因并发错误返回 Err 的操作可能已经完整落盘；Err 不等于必然回滚。

这与 PR #65 共享描述符下“先完成者也必须等所有错误结果”的 oracle 不同。不能机械要求多 inode 的独立成功者等待其它 inode 的延迟错误；新测试应检查自己的帧持久、依赖闭包、已经公布的错误状态和恢复集合。

## 7. 自描述磁盘格式与 checkpoint

外层仍使用原 Journal 的 `NZSTATE1` 容器及 CRC 帧。根目录的 `state.wal` 只保存一个自描述 control/snapshot 帧。其 payload 是 8 字节模式/版本 magic、16 字节数据库身份、8 字节 lane 数、8 字节 cutoff，再接原序列化快照。magic 首字节为零且仍有后续数据，使旧的 Postcard Vec 解码明确因尾随字节失败。此实验提供独立的 parallel open 入口，不静默迁移已有单 WAL 数据库。

每个 `lane-N/state.wal` 的首帧是 48 字节身份 marker：magic、数据库身份、lane 编号、base_cutoff、保留的零序号。后续事务的序号必须大于该 base_cutoff 且在 lane 内严格递增。交换 lane、混入别的数据库、重复零 marker、重复或倒序序号均被拒绝；已有 control 时缺失任何 lane 不自动新建。

Checkpoint 已持全部 store 分片，并从协调器取得两个空闲 lane：

1. 将快照 payload 与准确 cutoff 编进同一个 root 帧。
2. 对 root 临时文件同步、原子替换、同步根目录。
3. 再依次将每个 lane 替换为带新 base_cutoff 的身份 marker。

第二步之前失败，旧 root 与旧 lanes 仍是恢复依据；第二步之后，无论清理了零、一或两个 lane，root 都包含完整截止状态。恢复仍校验所有保留下来的旧帧，但只回放序号大于 cutoff 的事务。cutoff 以下的跨 lane 重复序号也被拒绝，避免借快照掩盖损坏。

根文件缺失与损坏另有独立防护。初始化先创建 root，再创建 lane；因此 root 不存在但有 lane 目录时立即拒绝。若 root 只剩合法的 8 字节外层 header，任何已有数据帧或非零 lane base_cutoff 都阻止误初始化。成功 checkpoint 清掉历史的同时，lane marker 会记住替代它的 snapshot cutoff，所以不会把丢失快照后的空 lane 当成新库。这个补充只增加两个冷 header 各 8 字节，没有新文件、额外 sync 或热路径状态。

## 8. 初始化失败与重试的边界

根目录 `.lock` 的存续覆盖整个初始化和恢复；lane 仍各自持原 Journal 的目录锁。

| 失败边界 | 重开依据 |
|---|---|
| root 或 lane 初建、尚未有完整身份帧 | 原 Journal 检查外层 header；合法不完整末帧可截去，随后重新同步文件和目录 |
| 一个或两个初始 lane marker 已同步，root control 尚未公布 | marker 的 base_cutoff 均为 0，且不允许已有事务数据；复用同一数据库身份后完成 control |
| root 初次 control 已替换，但目录同步返回错误 | 没有发放可用 store；重开看到旧或新 root 均有全部初始 lane 作为依据 |
| 有效 control 已存在，任意 lane 丢失或身份不符 | 拒绝，不创建空 lane |
| root 控制文件丢失，或 root cutoff 落后于已经清理的 lane | 拒绝，不用空状态覆盖历史 |

完整 CRC 损坏、未知格式、缺失已启用文件不属于可以猜测修复的断尾。它们返回错误。上述重试没有对已经 ACK 的数据进行初始化清理。

## 9. 有界恢复成本

第一遍复用 `Journal::open`，执行原有 CRC/断尾修复、同步和每 lane 序号校验；第二遍用两个只读 `FrameReader` 进行全局归并和跨 lane 去重。两个游标各只驻留一个最大帧，不缓存整个 WAL，不建立按事务数增长的依赖图。root 读取仍使用完整帧缓冲，并复制 snapshot payload 以待 lane 校验后重放；这一阶段可短暂同时持有两份编码快照字节。重放快照后释放该缓存，再开始双 cursor 归并。因此临时空间受快照和最大帧大小限制，不随 WAL 历史长度增长；没有声称快照恢复与基线具有相同的峰值内存。

代价是 lane 恢复有两遍读取与 CRC 校验；它属于冷恢复成本，不能隐去。普通单 WAL 的 `recover` 与新游标共用同一帧验证实现，写入热路径保持原有逻辑。除非完整恢复实测证明该双遍成本值得处理，本轮不继续增加复杂的延迟 open/借用 cursor 状态机。

## 10. 已执行的确定性验证

具体命令和原始输出见 `audit/journal-tests.log`、`audit/checkpoint-edge-tests.log`。测试统一使用 Rust 1.100.0，并持 `/tmp/nazo-state-round5-timing.lock`。

- 原 Journal 与新 parallel Journal 的定向回归覆盖完整帧、空 payload、断尾、CRC 错误、目录锁、checkpoint 失败及进程终止后的 ACK 恢复。
- 新 Journal 的九个测试覆盖双路排序、checkpoint cutoff、零/一/两条 lane 已清理的恢复、cutoff 以下重复序号、单 lane 倒序、缺 lane、换 lane/数据库身份、初始化重试及模式互拒。
- 独立公开 API 的 checkpoint 边界测试覆盖初始 control 发布失败重试、root 快照失败、lane 0/1 清理失败、控制文件丢失、控制 payload 被截空，以及完整但落后的旧 control。

其中 control-loss 检查确实发现并修复了第一版候选的两个错误：完成 checkpoint 后移除 control，或将其截到外层 8 字节 header，第一版会误开空库。修复前两个测试均在目标断言失败，原始输出保存在 `audit/control-loss-negative.log`。旧 `parallel_journal.rs` 的 SHA-256 是 `671c081390091ab722fd6ec5d96e32b86e68c5be463c52604216362f7a1f31d1`；`audit/revert-control-loss-fix.patch` 可从当前版本恢复该负控源码。新 base_cutoff 与缺文件检查使这两个公开 API 测试通过。该修改发生在正式性能筛选前，热路径未修改。

这些文件测试和进程 SIGKILL 均不等于设备掉电；系统缓存被保留的边界必须与受控 writeback/物理断电验证分开。其它 syscall 反序/EIO 场景由本轮独立 fault runner 记录，不在此重复计数。

## 11. #66 的秒级 shared-shard 尾部究竟定位到哪里

已逐源码核对 #66 方法包 `fullhash.py`、`tx_tail.py` 与其生成的客户端。严格全键哈希面板的四个事务路由固定为：

| caller | 声明分片 |
|---|---|
| 0 | 0、1 |
| 1 | 0、2 |
| 2 | 0、3 |
| 3 | 0、4 |

共同的 shard 0 总是第一个获取，第二个分片各自独占。该单体面板没有普通读者、checkpoint 或其它事务路径。因此，它不存在“先拿其它分片的前缀，再等共同分片”的锁链；唯一实际争用是 shard 0。其锁覆盖完整编码、同步和内存发布，其他事务根本进不了 WAL pending 队列。双 lane 本身不会在这个负载中创造合批或 I/O 并发。

数据包 `export/cnb/tx-tail.csv` 的三个基线共享分片轮次如下；分位分别对对应区间计算，不能相减视作同一个请求。

| 轮次 | 四 caller 完成数 | pre P99 | pre P99.9 | API P99.9 |
|---|---|---:|---:|---:|
| 0 | 63,497 / 25,000 / 30,849 / 29,058 | 550 ns | 1,126.650 ms | 1,127.814 ms |
| 1 | 71,425 / 30,700 / 30,721 / 25,000 | 450 ns | 1,218.587 ms | 1,220.126 ms |
| 2 | 86,273 / 26,567 / 25,066 / 25,000 | 430 ns | 1,289.767 ms | 1,291.277 ms |

这里的 pre 包含路由、锁获取与调度，仍没有逐次持有者交接证据。不过，绝大多数请求几乎不等待、少数请求等待一秒以上，加上明显不平衡的 caller 完成数，与持锁者连续重入/等待者饥饿相容。

必须使用实际依赖版本解释公平性。`parking_lot 0.13.0` 的 `rwlock.rs` 明确说明默认 unfair unlock 可能饿死等待者；`raw_rwlock.rs::unlock_exclusive_or_upgradable_slow` 释放所有权后发 `TOKEN_NORMAL`，显式 fair 分支才保留所有权并发 `TOKEN_HANDOFF`。不能套用较旧版本“每约 0.5 ms 自动公平”的说明。[本项目依赖版本](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/Cargo.lock) · [#66](https://github.com/nazozero/nazo-state/issues/66)

## 12. 给 P / #33 的可直接交接段

S 本轮只改变显式 parallel persistence 的日志协调和恢复，保持 Store 的事务锁、TTL、FnOnce 与原生生命周期。完整事务只占一个 lane，序号在原锁范围内分配，独立同步可独立完成；没有跨日志 2PC，也没有让无持久化的普通操作承担新协调状态。

#66 strict-full-hash shared-shard 面板的路由是 `[0,1] [0,2] [0,3] [0,4]`，共同分片总是最先获取；该面板的秒级 pre 尾部应优先针对 shard 0 的持有者重入与交接做因果干预，不能归给前缀锁链。实际 parking_lot 0.13 默认 unlock 不保证无饥饿。建议在同一冻结单 WAL 基线上只切换持久事务成功后的显式 fair handoff，记录每次 owner、连续成功次数、wait/hold 时间和完整每 caller 分布，再检查吞吐、CPU/op、RSS/PSS 与 P95/P99/P99.9；不要把该干预与本轮双日志一次性混在一起。

当前保持 `durable → publish → unlock` 使依赖前驱自然闭包；如果 P 进一步缩短持锁区间，尤其允许条件事务同步期间有新读者进入原键，必须重新处理精确 TTL 反例、FnOnce 与跨 lane 前驱证据。共同分片代表的不同键能否更细粒度保护仍是开放的表示问题，本轮没有提前否定它，也没有把它当成已有解法。
