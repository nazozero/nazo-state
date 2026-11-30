# S 未冻结候选的预接收审查

## 结论与身份

**本次只读审查没有发现能够从已复制的生产源码构造出的 ACK 提前放行、跨事务恢复乱序或 checkpoint 跨 inode 同步错误。当前不得合入：S 仍在开发，尚未提供冻结交付及其完整验收。** 这是提前审查接收条件，不是 S 的最终正确性认证或性能晋级。

来源：`/workspace/scratch/3dd28f6bb068/nazo-state`，Git HEAD 为 `af3f425c13d345e168eddb91dec60ee53baee237`，`commit.rs`、`journal.rs`、`durable.rs` 未提交。初始快照保存于本目录，14 个文件复制前后 SHA256 全部一致。时间为北京时间 2026-12-01 02:53:33。初始关键 SHA：

| 文件 | SHA256 |
|---|---|
| src/commit.rs | 4a8668ec7e9fa46078dbe21bdb4feace81f8b91793b7a3dd64d6609de50daba7 |
| src/journal.rs | a1936090d79a5778e34d83e63d6071aaa06175b0ce14d7750bfe28e4dddec305 |
| src/durable.rs | 0308a6a36a24788325be96e6150d488d7e58a242124eb9f8ddfbd0cbfbce62c8 |

审查结束复核发现 `commit.rs` 新增三个 epoch 单元测试，`concurrent_durability.rs` 重新排版。后续文件保存在 `update-1857/`，读取前后 SHA 一致，且 `commit.rs` 的生产部分与初始快照逐字节相同。不能把这次一致性窗口说成 S 已冻结；完整记录见 `SNAPSHOT.json`、`SNAPSHOT-AFTER-REVIEW.json` 和 `update-1857/SNAPSHOT.json`。

本审查未修改 S、未编译、未运行测试或基准、未向外部发送消息。下面的“满足”均指源码关系已确认；实际验收结果仍需 S 给出对应固定源码的收据。

## 1. Epoch ACK 屏障

实现确实是共享 descriptor 加 draining epoch，而非独立 description 池。`Journal::sync_handle` 使用 `File::try_clone`，`Committer` 以 `Arc<File>` 分享同步句柄。Linux 官方文档说明共享错误观察游标上的一个调用报告错误后，后续调用可能返回成功；因此“自己的 sync 成功就 ACK”不足以保护重叠调用。本文复核了内核官方 VFS 的 writeback error 章节和 errseq 文档：

- https://www.kernel.org/doc/html/latest/filesystems/vfs.html#handling-errors-during-writeback
- https://www.kernel.org/doc/html/latest/core-api/errseq.html

候选按以下不变量避免该空窗：

1. 取得 Journal 和 batch 时，在 state mutex 内先 `active += 1`，之后才释放 state。因此还未完成 write、还未进入 sync 的 batch 也已计入。
2. 唯一 Journal owner 顺序追加完整帧；追加成功后，在 state mutex 内更新 `written_through` 并归还 writer。同步句柄的 clone 不改变 append offset。
3. 第一个完成结果分类时，若仍有 active batch，则 `sealed = true`。后续不能 admission 新 batch；已经 admission 的 writer 不检查 sealed 而继续完成自己的 write 和 sync。
4. 只有 `active == 0 && !failed` 才推进 `completed = written_through`。有 EIO 已返回内核但用户线程尚未分类时，它仍占一个 active token，其他成功调用不能越过这个屏障。
5. leader 不是例外：`finish` 还要等自己的 ticket 进入 completed。普通 follower 也只有在健康状态且 completed 覆盖 ticket 时返回。

一个较早或较晚 ticket 的错误无论最后由谁分类，都在同一 active 集合中。同步返回后到状态分类之前的暂停只会延长 epoch，不会产生 ACK 空窗。等待最慢 active 成员是这里真实存在的协调成本，应计入应用尾延迟。

## 2. pending 与已写前沿

`through` 取自领取 pending batch 时的 `next_ticket`。后续新到请求可能继续增加 next_ticket，但它们留在新的 pending vector，不能修改当前 batch 的 through。Journal 所有权使 `release_writer(through)` 按文件追加顺序发生，因此 written_through 单调推进。

completed 使用 written_through，不使用 next_ticket。这正好避免“某次 sync 结束时把只排队而未写的 ticket 一并确认”。written_through 可以保留上一 epoch 的值，无需清零；成功新 epoch 只会将其推进到更高连续文件前缀。

生产实现没有每请求完成树或新 WAL 序号，原帧格式保持。依赖事务仍在受影响分片锁内等待 durable hook，后继无法观察尚未持久化的前驱，因此原有文件顺序仍可作为恢复顺序。无冲突事务的内存发布时间可以不同于文件次序，但它们不改变彼此结果。

## 3. write/sync 失败与 panic

`write_batch` 写前设置 Journal.poisoned；任一完整帧写失败或 iterator unwind 不会恢复健康。Committer 的 `finish(Err)` 先设置全局 failed，再清 pending、归还仍持有的 Journal、减少 active、唤醒全部等待者。它不推进 completed。后继尚未 admission 的调用在健康检查处失败，不会越过部分帧尾继续正常追加。

同步失败可能发生在 writer 已归还之后。此时 `Leadership.active` 仍为 true，`finish(Err)` 或 Drop 仍能 poison 整个 epoch。其他已经 admission 的 writer 可以完成在途 I/O，但当前 epoch 不会 ACK；它们的记录恢复后可存在，也可因不完整尾不存在，符合错误结果不保证回滚的合同。

RAII Drop 在“仍持有 writer”或“仍持有 active token”任一状态下执行 fail-stop，并归还/释放资源、notify_all。`finish` 完成 active 减计数后立即解除自身 token 责任，正常返回时不会重复 active--。用户原生值不在这个 state mutex 内析构，pending 只是 `Vec<u8>` 序列化载荷。

源码上此路径是合理的，但必须区分源码检查与故障实验。实际内核 writeback EIO、API 层合成 EIO、状态机直接传 Err 是三个不同证据层次，不得混称。

## 4. Checkpoint 与故障后的行为

DurableStore.checkpoint 按原顺序取得所有分片写锁。这排除了合法的 active/pending 写操作；Committer 又明确检查 Journal 可用、pending 为空、active 为零。替换仍按新文件写入、sync_all、rename、目录 sync_all 执行，成功后才将 Journal.file 换成 replacement。

候选随后对 replacement 重新 `try_clone`，并在 `finish` 中替换共享 sync Arc。原 inode 不可能仍有合法在途 sync，因为 checkpoint 进入前 active 已为零。try_clone 失败也进入全局 fail-stop；虽然新文件此时可能已安装，调用返回错误并要求 reopen，符合不确定结果合同。

durable.rs 相对固定候选只改 `Committer::new(journal)` 为可失败的 `Committer::new(journal)?`；读、事务、TTL 和发布 hook 位置未变。新增初始化 dup 失败会让 open 失败并释放 directory lock。

## 5. 已看到的测试源码与剩余接收门

已看到的新增测试方向是有效的：

- 三个确定性 epoch 测试覆盖成功结果等延迟错误/同步阶段 unwind、queued 未写 ticket 不进入 completed、seal 时仍在 write 的 admitted batch 必须继续同步。
- 公共 API crash oracle 使用每事务两个唯一 witness，检查外部 START/ACK 集、依赖闭包、每键历史无分叉、完整 payload 和最终值；没有把串行 ACK_count+1 上界错误用于并发。
- Linux interposer 提供逆序 sync 返回、延迟合成 EIO、short/EINTR/zero/partial-write EIO、sync EIO 及 checkpoint 四个 I/O 失败位置。run.py 在第一同步结果保持未分类时检查第二调用不应 ACK。

这些测试源码在审查期间仍在变化，本次未查看最终运行收据。因此接收 S 前需要以下有限门；没有证据的项明确保持 pending，不能以设备 probe 代替：

| 门 | 需要的具体证据 |
|---|---|
| 冻结身份 | 单一提交 SHA、production diff、依赖/toolchain/ELF SHA、完整可重放命令、原始失败也保留 |
| 原合同回归 | 固定候选原有 native/transaction/TTL/恢复/目录重试/Drop/schema 检查，debug 和 release 及 fmt/Clippy |
| Epoch 边界 | 上述三个新单元测试的实际收据；至少一个会提前 ACK 的错误协议负控应被相同 oracle 拒绝 |
| Write-phase unwind | 确认 active=true 且 writer 尚未归还时 unwind 也 active--、fail-stop、唤醒；旧 active=false ownership unwind 不能独自替代该覆盖 |
| API 故障 | 十一个 interposer schedule 的源码与 ELF 对应收据；合成 EIO 清楚标注，不能宣称真实介质 EIO |
| 新句柄失败 | 初始化 dup 失败，以及 checkpoint 已替换后重新 dup 失败的收据或等价受控故障；失败后所有公开 API 拒绝，重开可继续 |
| 并发恢复 | START/ACK 完整排空、真正 SIGKILL、64 B/4 KiB、混合冲突/不冲突事务、与 checkpoint 重叠，所有 ACK witness 和依赖恢复 |
| 性能 | 单/多调用者、64 B/4 KiB、混合事务、吞吐、CPU/op、RSS/PSS、P95/P99/P99.9；按角色样本数门，不能隐藏最慢成员等待或单线程退化 |
| 设备边界 | 明确是本机已验证设备还是用户目标设备；同 inode 的收益与 #64 四 inode 控制分开；无物理掉电证据时维持原声明边界 |

两个文档小项应在冻结交付时更新：DurableStore 的“One journal serializes durable commits”容易被理解为同步仍完全串行，宜明确是帧追加顺序；Journal 的 write_batch 私有阶段成功只代表写入完整帧，持久成功属于 Committer 的 epoch，不应由旧 append 文档产生误解。

## 接收决定

当前接收状态为 **pending**，生产仍固定 PR #63 候选。S 若通过正确性与完整性能门，可以按其最终固定提交做最小整合；若出现尾延迟/单线程/CPU 的通用回退，则保留原 Committer。这里的源码初审没有授权或触发任何整合。
