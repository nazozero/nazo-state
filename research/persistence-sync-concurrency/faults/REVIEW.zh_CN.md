# 持久化并发候选：独立故障与恢复复核

日期：2026-12-01。基线为 PR #63 的 `af3f425c13d345e168eddb91dec60ee53baee237`。
本复核独立编写公共 API 测试、Linux 故障控制器和 Python 恢复 oracle，没有修改生产源码。
性能是否足够晋级由完整性能面板另行判定。

## 结论

**当前 draining-epoch 候选通过本轮新增的 13 种故障场景，以及 5 场保留完整外部账本和恢复字节的并发崩溃验证。**
554 条完整 ACK 全部具有可恢复的完整事务见证。独立 Python 从原始 START/ACK 和恢复状态重新推导依赖图、逐字节重放，5/5 通过；压缩后再次独立回读，结论相同。
一个仅移除 `active == 0` 完成条件的独立负控，被测试明确判定为提前 ACK；没有把负控的编译失败或超时当成有效反例。

这些结果支持当前候选在所执行场景中维持原子发布、ACK 后恢复和 fail-stop。它们不是物理掉电认证、内核 writeback 错误注入实验、全平台证明或性能晋级结论。

## 源码不变量审查

候选保持单个 WAL、原完整事务帧、原 CRC、原恢复字节顺序，以及普通操作/事务的全部分片保护。新增并发只发生在持久化子系统。

1. `Committer` 取走 journal 并准备完整批次时，先把该批记入 `active`，然后释放状态锁。这也包含尚未开始同步的已准入批次。
2. `Journal::write_batch` 仍独占地写完整帧。成功后 `release_writer` 按实际完整写入顺序推进 `written_through`，并归还写权；此时原批可以同步，另一批可以继续 append。
3. 第一份同步结果被分类时关闭新批准入。已经计入 `active` 的写者即使遇到 sealed，也能归还写权并完成自己的同步，避免等待自身 epoch 的死锁。
4. 只有 `active == 0` 且没有任何故障，才能将 `completed` 推进至 `written_through`。`next_ticket` 可能包含尚未写入的排队请求，不能用它替代完成边界。
5. I/O 失败或持有批次期间 unwind 会 poison、唤醒等待者并拒绝后续 API。成功分类但尚未完成 epoch 的调用者仍然等待，不会提前发布。
6. 每个已准入调用者在进入持久化层以前，已经持有全部所需分片，之后不再请求新分片；因此 epoch 等待不会与新事务或 checkpoint 形成分片锁环。
7. Checkpoint 继续持全部分片，确认无排队/在途工作，完成 replacement sync、rename、directory sync 后，才更新用于同步的新 inode 句柄。句柄复制失败同样 fail-stop。

共享 `File`/`try_clone` 的同步结果不能用一个普通 atomic 健康标志独立放行：某次系统调用可能已经消费错误，但其线程尚未在用户态发布失败。draining epoch 等所有同期结果都被分类后再 ACK，正是本轮需要保留的故障屏障。
这一问题的系统合同依据为 [Linux VFS writeback errors](https://docs.kernel.org/filesystems/vfs.html#handling-errors-during-writeback)、[errseq](https://docs.kernel.org/core-api/errseq.html) 和 [Rust File::try_clone](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_clone)。

## 5 场并发 ACK / SIGKILL 的完整复算

每次调用是一个四键事务：两个可变工作键，加两个不复用的见证键。见证保存本事务 ID、两个工作键及各自观察到的前驱版本。四调用者混合独立键对和重叠键对。ID 在取得锁前分配，因此 oracle 不把数值 ID 当成提交顺序。

| 值大小 | 竞争 checkpoint | 触发 ACK 阈值 | 完整 START | 排空后的 ACK | 恢复事务 | 未 ACK 但完整恢复 | 已完成 checkpoint |
|---|---:|---:|---:|---:|---:|---:|---:|
| 64 B | 否 | 3 | 7 | 3 | 5 | 2 | 0 |
| 64 B | 否 | 17 | 21 | 17 | 20 | 3 | 0 |
| 4 KiB | 否 | 257 | 262 | 258 | 258 | 0 | 0 |
| 64 B | 是 | 17 | 22 | 18 | 20 | 2 | 3 |
| 4 KiB | 是 | 257 | 262 | 258 | 258 | 0 | 30 |
| 合计 | | | **574** | **554** | **561** | **7** | **33** |

触发阈值与最终 ACK 数量不同，因为父进程在 SIGKILL 后继续完整排空管道。每个调用者至多一个已 START、尚未 ACK 的请求；并发测试没有套用串行 writer 的 `ACK_count + 1` 上界。

独立 oracle 核对：

- 全部 ACK 的两个见证都存在，且所有 payload 字节正确；只存在一个见证即失败。
- 每个恢复见证均来自真实 START；不能凭空恢复未调用的事务。
- 每个非初始前驱都完整恢复；每个工作键的前驱链不能分叉；联合事务依赖图不能有环。
- 按依赖图拓扑重放得到的全部键值，与恢复状态逐字节相同；resident 数量也必须一致，不能把额外键藏在导出范围之外。
- 重建 checkpoint、第二次重开与继续一次持久写入均成功。

主证据为 `../evidence/fault-validation-v2/crash-ledgers/`。每场保留 `writer.stdout`、输入和实际计数、完整 `recovered-state.bin.xz`、resident 数量及 Rust oracle 结果；`independent-review.json` 是 Python 对这些原件的独立复算。解压前后原字节 SHA-256 一致。

## 13 种故障场景

| 场景 | 验证边界 | 结果 |
|---|---|---|
| error-race | A 的真实 sync 已完成，但结果被控制器暂停；B 的真实 sync 返回成功；A 最后返回合成 EIO | 暂停期间无 ACK；释放后两调用均 Err；全部 API fail-stop；重开保留实际已同步字节 |
| reverse | B 的 sync 返回早于 A | epoch 内无提前 ACK；最终两个完整更新均成功并恢复 |
| write-short | 真实短 write 后继续写剩余字节 | 完整提交和重开通过 |
| write-eintr | write 返回 EINTR | 重试后完整提交和重开通过 |
| write-zero | write 无进展 | Err、fail-stop、旧 ACK 状态完整恢复 |
| write-eio | 实际写入部分帧头后 EIO | Err、fail-stop、仅截断合法不完整尾部 |
| sync-eio | 真实 fdatasync 成功后合成 EIO | Err、fail-stop；恢复允许保留该失败调用的完整写 |
| cp-temp-write | checkpoint 临时文件写失败 | fail-stop；旧 ACK 状态恢复 |
| cp-temp-sync | checkpoint 临时文件同步失败 | fail-stop；旧 ACK 状态恢复 |
| cp-rename | checkpoint rename 失败 | fail-stop；旧 ACK 状态恢复 |
| cp-dir-sync | rename 后目录同步失败 | fail-stop；完整状态恢复 |
| cp-dup | rename 和目录同步成功后，复制同步句柄 EMFILE | fail-stop；替换后的完整状态可重开 |
| open-dup | Committer 构造时复制同步句柄 EMFILE | open 返回 Err；目录所有权释放；禁用注入后恢复原 ACK 并继续写入/重开 |

前 11 项在 `fault-validation-v2/positive-faults/`；新增句柄边界在 `fault-handle-boundaries-v1/positive-faults/`，2/2 通过。没有为了新增两项重跑性能面板。所有编译/执行阶段均持 `/tmp/nazo-state-round5-timing.lock`。

fail-stop 断言覆盖普通读、prepared read、insert、insert_if_absent、update Keep、remove、transaction Keep、set_expiration、checkpoint、sweep、shrink_to_fit 和 resident_len。open-dup 尚未构造出可用对象，验证的是返回 Err、锁释放和重开，不把它混算成活跃对象上的 API fail-stop。

并发故障测试先通过公共 API 观察到两个不同受保护分片，才开始注入。没有假设两个 u64 键一定分到不同 shard。

## 提前 ACK 负控与来源身份

独立生成的负控仅把生产代码：

```rust
if state.active == 0 && !self.owner.is_failed() {
```

改为：

```rust
if !self.owner.is_failed() {
```

负控正常编译，在 A 的 sync 结果仍暂停时出现 B 的成功结果，被控制器以
`ACK escaped while another epoch sync result was unclassified` 拒绝，controller exit 1。
这证明 oracle 对本候选最关键的完成条件具有灵敏度。负控的生成源码、精确补丁、构建/ELF 哈希及原始日志均保留；它从未写回候选的生产文件。

三组执行的生产输入 SHA-256 完全相同：

| 文件 | SHA-256 |
|---|---|
| `src/commit.rs` | `95a5708e8ba55712b7e6c4ec6f304e3dd10d72087a56fe60c50682cba30cceba` |
| `src/journal.rs` | `a1936090d79a5778e34d83e63d6071aaa06175b0ce14d7750bfe28e4dddec305` |
| `src/durable.rs` | `0308a6a36a24788325be96e6150d488d7e58a242124eb9f8ddfbd0cbfbce62c8` |

v2 helper ELF 为 `0fa8b712d9f7459817193fd25e9a4b635810cc98da69a328de5ee6d7ff04edf3`。
新增 open-dup 入口后的 helper ELF 为 `c66ae5da407875ae2b7a3c44aedf68e74033d483e33f019edd51a5551240a75d`；只有测试入口扩展，生产输入不变。每份收据保留自己的实际工具/controller/ELF 身份，没有平移为最终 ELF 的测量。

## 保留的 v1 修正说明

原 `fault-validation-v1` 不覆盖、不删除，其两个元数据问题明确纠正：

1. `validation.json` 的 scope 曾写 five，实际 helper 只有四场：64/noCP/3、4096/noCP/17、64/CP/17、4096/CP/65。v1 没有完整落盘每场原始账本/恢复导出，所以不能把它当作 v2 的原件复核。v2 才是本报告主表的五场完整证据。
2. v1 的负控 `run.py` 收据从控制器所在候选目录采集了 `source_sha256`，该字段不能解释为负控 ELF 的源清单。`negative-identity.json` 的负控构建源和 ELF 身份正确。v2 已将 controller sources 与实际 helper source root 分开，负控显式传入其生成目录。

v1/v2 的负控控制器退出码和提前 ACK 断言完整保留；原控制器没有另存被其主动终止的 helper 的最终数字状态，不能从这些原件补造该数字。当前 runner 已补保存该字段供未来执行使用，不据此重标旧数据。

## 紧凑保留与复现

`RETENTION.json` 逐项登记原始路径、SHA、压缩原件和明确不保留的编译中间产物。所有恢复快照和 fault WAL 均先压缩并逐字节验证，才删除本研究自己的临时副本；负控源码完整归档，负控构建树和 controller 动态库可由固定命令重建。原始执行收据不改写，故其中一部分绝对二进制路径会指向已清理的中间产物。

离线重验完整主证据：

```sh
python3 research/persistence-sync-concurrency/faults/verify_crash.py research/persistence-sync-concurrency/evidence/fault-validation-v2/crash-ledgers
```

重建并执行全部新增正确性入口：

```sh
python3 research/persistence-sync-concurrency/faults/validate.py --output NEW_VALIDATION_DIRECTORY
```

该入口固定 Rust 1.100.0，拒绝覆盖已存在结果目录，并在独立生成目录构建负控。现有 TTL、CRC/完整帧损坏、类型解码、原生生命周期、目录同步重试和根库回归测试仍需由主验收执行；本复核补充其没有覆盖的同步并发边界。
