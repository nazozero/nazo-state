# Kevy 并行持久化审查与双日志候选协议审查

日期：2026-12-01。范围：官方 Kevy Embedded 7.0.0，补充核对 Kevy server 的并行合批机制；审查 Nazo-State 双完整事务日志候选。此文稿不包含新性能测量。

此为独立审查原稿的整理版。四方语义对照见 `SEMANTICS.zh_CN.md`，固定源码/行号索引见 `SOURCE_MAP.zh_CN.md`，全部来源指纹见 `source-manifest.json`。章节 8 的历史回执只覆盖其中给出的二进制，不自动覆盖后续格式修改。

## 1. 固定来源

实际竞品依赖是 crates.io `kevy-embedded = 7.0.0`，features=`core,persist`，default-features=false。其 `.cargo_vcs_info.json` 给出的源码提交为 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。

本地完整源码 checkout 是 `c9ab549dad6970f1ab4816b97e5ef306cb5aef16`，仍标记 7.0.0。这两者不能混作同一个固定版本。已经逐字节核对本次涉及的 12 个 Embedded/Persist 文件，内容全部相同；完整 SHA-256 见 `probe/source-fingerprints.json`。server 部分来自 c9ab549 checkout，不能当成 Embedded 已启用功能。

本地源码根目录：

- registry：`/workspace/scratch/f24e11454917/toolchain/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/kevy-embedded-7.0.0` 与 `kevy-persist-7.0.0`。
- 完整官方 checkout：`/workspace/scratch/f24e11454917/research-kevy-valkey/kevy-source`。

## 2. Embedded 的并行来自独立日志，并非同文件多个同步者

`kevy-embedded/src/store.rs:34–37` 的 `Shards` 是每个 shard 一个 `RwLock<Inner>`；`shard.rs:1–8,169–190` 为每个 shard 打开自己的 `aof-{i}.aof`。

普通 `Store::set` 的实际路径是：

1. `ops.rs:31–36`：获取目标 shard 写锁，修改底层内存，再执行 `commit_write`。
2. `store_glue.rs:48–51,82–84`：将借用的参数直接交给 `Aof::append`。
3. `kevy-persist/src/aof.rs:333–379`：编码记录；`Always` 且不在 group/queued 模式时，调用 `flush()` 与 `sync_data()`。
4. `set` 返回时 guard 才释放。

因此，单键 `Always` 写入具有每调用一次同步的成本；同 shard 调用者不能在同一持锁窗口内互相合批。不同 shard 的调用者各自持有自己的锁和文件，因而可以并行同步及独立返回。普通 Embedded 写路径没有进入 server 的后台 writer-lane 或 io_uring 队列。

`shard_restore.rs:186–202` 还明确禁用 `Always` 下的 staging 与 mapped append。不能用 `EverySec/No` 下 mmap/ring 的进程崩溃语义代替 `Always` 的稳定存储语义。

## 3. 三种原子性必须分别核查

| 路径 | 正常运行隔离 | 成功返回后的持久性 | 中途崩溃时的原子恢复 |
|---|---|---|---|
| 单键 `set`，Always | 目标 shard 写锁持有到同步完成 | 该记录的同步先于返回 | 单条有校验和的记录 |
| `atomic`，Always | shard 0 写锁覆盖闭包及提交 | 事务组同步先于返回 | 单文件 BEGIN/COMMIT；完整组全有，缺 COMMIT 全无 |
| `atomic_all_shards`，Always | 所有 shard 写锁覆盖闭包及提交 | 所有 shard 的 `end_group` 成功后才返回 | 各文件独立 BEGIN/COMMIT；跨文件未发现统一提交证明，已实际复现半事务 |
| server Always offload | 每 shard 执行顺序；另有网络/路由约束 | ACK 等待该回复对应记录的持久水位 | 仍以每 shard 文件为边界，不是 Embedded 跨 shard 原子恢复实现 |

### 3.1 单文件事务

`ops_atomic.rs:395–419` 获取 shard 0 写锁、执行闭包；闭包 `Err` 执行 undo，`Ok` 进入 `commit_group`。`commit_group` 在 `480–498` 行调用 `begin_group`、追加每条操作、`end_group`。

`aof_txn.rs:36–38,91–94,115–139` 定义 BEGIN/COMMIT，先写 COMMIT，再同步整个 group。`replay_walk.rs:171–202` 只在看到同一文件的 COMMIT 后才交付被 BEGIN 缓冲的操作；不完整尾组丢弃。大事务即使写缓冲提前刷出，也不会在单个文件内部分重放。旧 v1 AOF 无这些标记，直到 rewrite 才升级，这一边界写在 `aof_txn.rs:77–80`。

`atomic` 实际锁 shard 0 (`store.rs:419–420`)，不能把文档的“全部键位于同一 shard”解释成任意非 0 shard 可直接通过该 API 路由。用于正确比较的简洁配置是 1 shard。

### 3.2 跨文件事务

`ops_atomic_all.rs:386–410` 取得全部 shard 写锁，闭包成功后进入 `commit_group_all`。`467–495` 的实现为所有文件开始 group、分发操作，然后 **按 shard 顺序** 逐个 `end_group()`。每个 `end_group()` 同步自己的文件。

`shard_restore.rs:18–47,145–169` 独立重放各 shard；`replay_walk.rs` 中没有跨文件事务 ID、参与者集合或统一 COMMIT 决策。于是两个不同事实同时成立：

- API 成功 ACK 后，所有触及 shard 已同步。
- ACK 前，若只同步了 shard 0，就崩溃，则恢复可以只保留该事务在 shard 0 的部分。

官方 `docs/persistence.md:123–162,396–401,553–570` 对 `atomic_all_shards` 的措辞存在容易混淆的地方。本审查以实际代码和故障注入为准，不把含糊文档扩大成全局崩溃原子性承诺。

### 3.3 失败处理也不同

Embedded `set` 先改内存后记录（`ops.rs:34–35`），日志错误通过 `?` 返回，没有 Nazo-State 那种通用全局 fail-closed 标志；事务闭包自身 `Err` 会 undo，但 `commit_group[_all]` 的 I/O `Err` 不在闭包 undo 分支内。不能把这种错误合同直接移植到 Nazo。

`aof_txn.rs:91–94` 的 begin marker 错误还只决定 `in_txn` 布尔值。若未来扩展故障注入，应专门覆盖标记写失败，而不是只覆盖 fsync 失败。本次没有对该分支作运行时结论。

## 4. 已执行的跨 shard 崩溃反例

源码、构建命令和原始回执在 `probe/`：`probe.rs`、`crash_after_sync.c`、`build.py`、`build-command.json`、`Cargo.toml`、`Cargo.lock`、`run.py`、`results.json`、`source-fingerprints.json`。

实验只在新建临时数据目录操作；未修改 Kevy 源码。

1. 两 shard，Always，关闭自动 reaper。分别选择 hash 落到 shard 0/1 的键。
2. 初始化两个值为 0，正常持久返回。
3. 子进程执行 `atomic_all_shards`，两键都更新为 1。
4. LD_PRELOAD 包装 `fdatasync`：先调用真正的同步函数，确认成功；当对象是 shard 0 AOF 且事务已经显式 arm 时，立即 `_exit(88)`。没有返回事务 ACK，没有运行 Rust 析构器。
5. 使用原库重新打开该目录。

观察结果：

```text
transaction child exit = 88
recovered shard0 = 1
recovered shard1 = 0
```

原始文件长度：shard 0 180 字节，shard 1 62 字节。两文件均以正常记录结束；不是人为破坏文件或伪造校验和。反例只证明 **未 ACK 的跨 shard 事务可能部分恢复**，没有证明成功 ACK 丢失。

**工具链声明：该 correctness probe 实际使用现成 Rust 1.100.1 (20ddd0171, 2026-11-25) 与已编译官方依赖。它不是 Rust 1.100.0 性能实验，不能纳入吞吐、CPU/op 或尾延迟对比。** 可移植重现命令在 probe 的 README；依赖已锁定。

## 5. server 如何让并行和合批共存

这一部分来自官方 checkout c9ab549。

### 5.1 每文件一个同步者，跨文件并行

- `kevy-rt/src/aof_writer.rs:94–155`：每 shard writer 线程；mpsc 顺序执行 append 和 fsync。
- `aof_writer.rs:262–292`：同一 lane 最多一个 fsync 在飞；队列的 append 完成后，记录 `covers=queued_watermark()` 再提交 fsync。
- `aof_writer.rs:222–259`：成功同步只推进本 lane 的 `durable_watermark`；失败不推进，原来等待的 ACK 不能释放。
- `aof_writer.rs:331–346` 与 `shard_flush.rs:258–291`：回复带需要覆盖的记录水位；比较该回复的水位，而不是等待所有 shard。

io_uring 对应逻辑在 `uring_aof.rs:144–208,227–260`：append 使用显式不重叠偏移，正确处理短写；只有记录的写完成才允许覆盖它的同步。同文件最多一个 DATASYNC 在飞，不是多个 fdatasync 的普遍并行。

server 的事务边界另见 `kevy-rt/src/exec_txn.rs:1–5,111–134`：真实 EXEC 的 BEGIN/COMMIT 包住 connection shard 的本地 AOF appends，queued commands 仍可跨 shard fan-out。该代码不提供跨文件统一恢复决策；本审查没有在 server 上运行 Embedded 的反例。`inbox.rs:159–200` 还区分真实事务入口、fsync-only 入口及记录错误的分支。

### 5.2 合批不等于把多个独立事务合成原子组

`kevy-persist/src/aof_txn.rs:96–109` 的 `begin_fsync_window` 仅推迟同步，不附加事务标记。真正事务另走 `begin_group`。多个网络连接能共享一次 sync，但每条记录仍保持各自语义。

这是可迁移的关键：**I/O 覆盖关系决定可共用一次同步；事务边界决定恢复的全有或全无；二者不必一致。** 同一文件的 batch 已经被一次成功 sync 覆盖后，整批返回没有额外持久等待；跨不同文件/不同 sync 的调用者则没有理由被一个全局 group barrier 绑在一起。

同一回复缓冲/连接保留最高水位会有协议顺序要求导致的等待；Nazo 同步函数的独立调用者并没有这条网络缓冲约束，不应照搬。

另：`ops_pipeline.rs:196–205,211–215` 实际逐操作调用 facade，未看到 begin/end fsync window；该文件及文档的“每 shard 合批”描述不能独立作为性能证据。本审查不使用 pipeline 的注释证明其同步次数。

## 6. Nazo 候选：两条完整事务日志，共享 pending，自然合批

本节保留实现前的协议推导；第 8/9 节补入实现与验证。固定 S3 为 828c736c8e73a80f69ba1bb2c41c1189484290e5，本文没有将协议推导当作性能结果。其前提是原生 store 保持“锁定声明键/分片→计算及编码→持久→发布→解锁”，不提前发布未持久版本。

### 6.1 最小正确顺序

共享队列在现有 mutex 内分配全局单调 LSN。每事务的全部变化只进入一条日志的一帧。某个空闲 lane 取走当前全部 pending 成为一批，顺序追加各事务帧，再同步自己的文件。一个 lane 同时只允许一个 owner；完成后归还 lane，并立即通知相关等待者。

事务 T 的 ACK 仅需该事务所在 batch 的成功同步证明，以及未观察到全局故障。无需等待另一条日志的无依赖事务。既不需要把事务拆成多个文件，也不需要每事务两阶段提交。

### 6.2 为什么恢复可跨 lane 归并

若 B 必须观察/覆盖 A 的状态，B 只能在 A 已持久并发布、相应锁已释放后进入日志队列，所以 `LSN(A) < LSN(B)`，且 B 写日志之前 A 已有持久证明。任意可恢复 B 的前驱不会只是另一条日志里还没有持久的暂存状态。

恢复应分别验证每条日志，截掉各自唯一不完整尾帧，然后按全局 LSN 归并有效帧。两 lane 内各自 LSN 严格递增，可以流式双路归并，内存只需各一个当前帧，不必把完整日志读入 RAM 排序。

**必须允许全局 LSN 有缺口**：例如 slow lane 的 LSN 1 还未形成完整帧，fast lane 的 LSN 2 已同步且 ACK。按全局连续前缀停止在 1，会丢掉已确认的 2。这里缺口的合法性来自上述未持久版本不被发布的前提，不是任意跳过损坏数据的许可。

若 P 后续释放 I/O 期间的 shard 锁、发布暂存版本或允许基于未持久前驱继续提交，这个证明立即需要重新审查；那时可能需要显式依赖证书、验证和失败传播。

### 6.3 完成状态不能用最大票号

`completed=max(completed,batch_last)` 会把较早慢 lane 中的未持久票误判为完成。固定两 lane 且每次整队排空时，可用很小的状态：

- 已连续完成的前缀 `frontier`；
- 最多一个前面仍有洞的已完成区间 `[lo, hi]`；
- 已分配进任意在飞 batch 的最高票 `assigned`。

判断自己的完成条件是 `ticket<=frontier` 或 `lo<=ticket<=hi`。早洞完成后合并进前缀；快 lane 连续完成的新批只把后区间向右延伸。若引入更多 lane 或允许拆队/重排，需要推广状态，不可沿用这个两 lane 特有的简化。

等待者若 `ticket<=assigned` 且尚未完成，说明自己的记录已在其他在飞 batch 内。此时即使看到空闲 lane，也不能执行一个空 batch 然后直接返回成功。最简单的领队资格是自己的票仍在 pending（`ticket>assigned`）；否则继续等自己那批。若允许帮忙写新 batch，完成后仍需回到等待自己的循环。

### 6.4 失败传播

任一 write/fsync 错误或持有 lane 时 unwind：全局 fail-closed、清除未发出的 pending、唤醒所有等待者，禁止后续新提交。每 lane 本身也应保持 poisoned，不能因为其他 lane 成功而复活。

另一 lane 的本地 I/O 成功后，在持有 shared state mutex 时检查全局故障，再发放可返回/发布的成功结果。已经在其他 lane 故障发生前独立成功 ACK 的事务不需被追溯撤销；其完整帧已经持久。失败或未 ACK 的事务可能在重启后出现，但必须整笔出现或整笔缺失。

保持现有 I/O 错误须重开的合同。序列化错误发生在入队前，不应制造票号洞、污染日志或触发全局 poison。

### 6.5 格式、checkpoint 和重启是主要风险

全局 LSN 必须受校验和保护；各 lane 内递增、跨 lane 不重复，出现违反时 fail closed。每次重开取 `max(checkpoint cutoff, 所有有效帧 LSN)+1`，不得重置为 1。事务内容解码和 schema 错误也不能伪装成合法尾部截断。

多日志不能逐个以“快照覆盖旧文件”完成 checkpoint：两个 rename 之间崩溃会形成不同代的文件集合。可采用成熟而简单的冷路径：

1. 持所有原生 shard 锁；确认所有 lane idle、pending 空、全局健康。
2. 写新代完整 snapshot、两条新代日志，sync 文件与目录。
3. 原子替换并持久化 CURRENT/manifest，使它成为新代唯一权威入口。
4. 新代明确可恢复后，再清理旧代文件；崩溃遗留文件视为 orphan。

另一种可行最小方案是单个权威 snapshot 携带全局 cutoff：先持久化 snapshot 并 sync 目录，再逐个安全替换旧 lane；恢复从 snapshot 开始并忽略 `LSN<=cutoff` 的旧日志。必须正确处理每个替换边界、文件缺失、旧代识别和下一 LSN，不能只加一个内存 cutoff。

初次创建与 legacy 升级也需要持久化文件集合的完整性标记；已启用双 lane 后缺一条日志，不能当作一个空新库悄悄创建，因为那可能丢失成功 ACK。检查点/manifest 是冷路径，没有理由为了省冷路径代码增加每事务的额外 commit sync。

### 6.6 性能判断条件

两个 lane 给“每条日志维持合批、不同日志并行”留下空间，但不自动保证吞吐或 CPU 获益。四个闭环调用者下，并行度提高本来就可能减少排队中可合批的记录；应记录每操作 sync 数、batch 分布、各 lane I/O 时长、唤醒/等待次数，以及 ACK 自身覆盖证明已到但仍不能返回的时间。

近似关系是 `throughput ≈ 并行 lane 数 × 平均 batch 大小 / 每 lane sync 周期`；CPU/op 则至少包含每记录成本、`sync CPU / batch 大小` 与协调成本。候选是否推进只能由完整引擎及隔离实验决定，本审查不作预判。

## 7. 最小正确性验证建议

针对新风险，而非镜像实现写测试：

1. 慢 lane 一直未完成，快 lane 已 ACK；快 lane 必须能独立返回，慢 lane 不能被高票误 ACK。
2. 同一键的更新跨 lane 交替，反序同步/崩溃后仍恢复最高已持久语义，且所有已 ACK 记录都在。
3. 跨 shard 事务一帧的每个截断边界恢复全有或全无；另一 lane 已 ACK 不受合法尾帧截断牵连。
4. 一条 lane 写失败/同步失败，另一条恰好成功，验证全局 fail-closed、等待者都醒来、不死锁；重开不出现半事务。
5. 正在飞行的旧票被唤醒并看到空闲 lane，不得借空 batch 误返回。
6. checkpoint 所有 install/rename/sync/cleanup 边界的重启；旧代残留不能覆盖新值，目录缺失或损坏不能静默丢数据。
7. 重开后再次提交再重开，验证 LSN 不重复，合法跨 lane 缺口不导致误截断。

以上验证无需改变普通内存读取、hash 或 native value 所有权路径。

## 8. 具体协调实现与已执行验证

随后审查了当前候选 `src/parallel_commit.rs`。它实现了两 lane、共享 FIFO、`assigned`、连续 `completed` 和单个 `ahead` 区间；本次静态审查没有发现违反上述协调不变量的路径。固定 S3 已将序列尾部扩容 `payload.reserve(8)` 放到共享 state mutex 之前，以免大 payload 的重新分配/复制进入全局入队临界区；这不构成已测量的性能结论。

`tests/parallel_durability.rs` 已新增针对候选 public API 的验证，使用指定性能互斥锁、Rust **1.100.0** 执行结果为 **3 passed / 2 ignored**。实际通过：

- 四调用者的独立双键事务与共享依赖事务交错，checkpoint 后连续三次重开与再次写入。
- 串行/并行格式互相误开均拒绝，原有值保持。
- SIGKILL 在 0/1/9/33 个观测 ACK 处打断四调用者；逐键、逐 4 KiB 字节验证 token/receipt/last 关系，每个 ACK 都可恢复，各调用者的真实依赖链不出现断裂，随后再次写入、checkpoint、重开可用。

两个 ignored test 是子进程入口，不是跳过的验收结论：`parallel_crash_writer` 已由上述 SIGKILL 测试调用；`parallel_fault_actor` 也已由 `research/parallel-faults/run.py` 的外部控制器实际执行。

已独立回读 `/workspace/scratch/5c0e8ea9238d/results/faults-v1/` 下七个模式的 `stdout.txt` 与 `receipt.json`，七项均 `passed=true`、退出码 0。对应被测二进制 SHA-256 为 `e962d06867915a46ed98a308708dc95cd1931ec09a593e7b738da2530fab0b0b`；控制器/runner/共享库哈希见该目录 `identity.json`。

| 模式 | 观察事件与恢复结果 | 结论范围 |
|---|---|---|
| reverse | B 在 A 的真实 sync 返回仍被 hold 时先 ACK；释放后 A 成功；两键完整 NEW | 独立 inode 的持久证明支持独立 ACK，不需要跨 lane 等待 |
| error-race | B 先 ACK；释放 A 时合成 EIO，A Err、所有 API fail-closed；恢复两键完整 NEW | 已成功 ACK 的独立事务保留；失败调用可能已经持久，符合不确定结果合同 |
| write-short | 重试后成功 ACK；两键完整 NEW | `write_all` 正确完成短写 |
| write-eintr | 重试后成功 ACK；两键完整 NEW | EINTR 重试不破坏记录 |
| write-zero | Err、fail-closed；两键完整 OLD | 零写不会产生假 ACK |
| write-eio | 部分 frame header 后 EIO，Err、fail-closed；两键完整 OLD | 恢复只丢弃合法不完整尾帧，不出现半事务 |
| sync-eio | 真实 sync 后合成 EIO，Err、fail-closed；两键完整 NEW | API Err 不等于落盘回滚，不错误承诺未提交 |

这些结果是确定性返回顺序/合成 errno 的正确性实验。它们不是硬件断电、实际控制器缓存丢失或真实介质写回失败实验；也没有把它们用于性能结论。

此外，已与事务审查分工同步 control 缺失/回退的冷路径识别问题。对应修改由负责 `parallel_journal.rs` 的研究员实施：lane 身份头携带 checkpoint base cutoff，用于拒绝控制快照落后于已清理的日志；不会引入每事务同步或原生内存路径工作。最终版本应在该修改后统一重建并复验；上述 faults-v1 回执只证明其固定二进制，不自动扩展到后续改动。

## 9. 格式完整性修复与已执行冷路径验证

已静态复核当前 48 字节 lane 身份头的 `base_cutoff` 修复：初始化 base=0；checkpoint 先将完整 snapshot 与 cutoff 写入同一个受 CRC 保护的控制记录并同步，再清理各 lane、把其 base 提升到 cutoff。恢复拒绝控制文件缺失而 lane 目录已存在、lane base 高于控制 cutoff，以及 lane 内记录序号不高于 base 的情况。正常初始化中断仍允许 base=0 的 header 重试。该修复没有增加每事务帧或同步。

旧实验 lane header 为 40 字节，新实现为 48 字节，两种实验格式不可互开：旧实验数据会被新 decoder 安全拒绝，旧 decoder 同样拒绝新长度，没有隐式迁移；目前 magic 名称仍相同。实验结果必须绑定源码/二进制指纹，前后版本各自生成等价历史。若该格式未来公开稳定，应给版本标记明确升级规则。

`research/parallel-cold/` 已准备独立冷路径 probe、构建/计划/测量脚本与方法文档，用同 64 B/4 KiB、同 ACK 数、同 live key 集比较固定 serial baseline、parallel 以及可选格式修复前版本。open 墙钟时间与 RSS/PSS 观察分开进程，checkpoint 另计墙钟和文件数/逻辑及分配字节；恢复验证逐值逐字节。PSS 只报告采样最大值及采样间隔，不冒充精确峰值；RSS VmHWM 明确含新进程启动。

上述脚本最初在主线 screen-v2 的测量窗口内只做静态准备。随后固定 serial baseline 与修复后的 S3 使用实际 Rust 1.100.0 完成构建，16/16 准备进程与 144/144 冷路径观测进程均成功；独立审计读取全部回执、完整值 oracle 与 1,271 条原始 RSS/PSS 样本，没有扫描数据库镜像或重跑实验。逐 rep 配对时间、RSS/PSS、8 倍 history、checkpoint 和文件成本见 [AUDIT_COLD.md](../AUDIT_COLD.md)。本次没有执行格式修复前版本的性能比较。

静态审查还确认 checkpoint 同时保留 live values、`durable.rs:326` 的完整 snapshot 编码，以及 `parallel_journal.rs:245–252` 的 control 编码全量副本。原 144 过程只在 open 阶段采样内存，不能据此排除 checkpoint 额外约 4 MiB 的 buffer。针对此具体剩余风险，独立预注册后复用两种 4,096-ACK prepared snapshot 与原 ELF，追加 12/12 个 checkpoint/memory 进程；全值 oracle 通过，保留 152 条样本，最大实际间隔 3.096025 ms。4 KiB 格 S3−serial 的采样 PSS 峰值差为 +32、+80、+64 KiB；这个相对过程峰值与源码中额外全量 buffer 的静态存在不等价，不能互相否定或代替。完整结果及边界见 [AUDIT_CHECKPOINT_MEMORY.md](../AUDIT_CHECKPOINT_MEMORY.md)。

这些完成状态属于 Nazo 的独立冷路径验证，不把历史 Kevy correctness probe 的 Rust 1.100.1 结果转作 Rust 1.100.0 性能证据；也没有运行 Kevy server 的新实验。
