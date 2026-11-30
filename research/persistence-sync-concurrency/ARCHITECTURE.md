# #49：同步并发方案与恢复约束独立审查

审查基准：`af3f425c13d345e168eddb91dec60ee53baee237`（PR #63）。本文件是设计与源码审查，不包含新设备性能结论，也未修改生产代码。

**最新审查意见：优先验证第9节的同WAL draining epoch候选。** 它在每个epoch收齐共享descriptor全部在途sync结果后才ACK，避免shared errseq消费空窗，也无需依赖不同文件系统对独立sync-only description的错误广播方式。第4/8节保留独立description方案及其成立前提，作为经过比较的备选，不是本轮已确定的生产实现。

## 1. 已确认事实与结论

现有 `Committer::append` 已经是调用者驱动的 Group Commit：持 state mutex 分配连续 ticket，leader 取得唯一 Journal，取走当时整批 pending，释放 mutex 后写各自完整帧并同步一次。同步结束才推进 completed 并唤醒 follower。任一时刻只有一个 Journal owner，因此只有一个 `sync_data` 在途。增加批处理机制并不能自动解除此串行点。

`DurableStore` 的全部写操作经 `Store::mutate`/`transact`/`change_expiration`，在受影响分片仍加锁时调用持久化 hook，hook 成功后才发布内存状态。跨分片事务锁定其声明的完整键集涉及分片。checkpoint 以同样的顺序取得所有分片，天然等候已进入的写事务结束；现有 Committer 额外检查没有 active journal owner 和 pending。以上是允许解除无冲突写之间同步依赖的关键基础。

#64 的 3.11× 控制实验保持四个文件和每次写后 `fdatasync`，只改变四条同步路径的互斥范围。它证明该 CNB 文件系统上四个文件的同步并发收益，未证明同一 inode 的并发同步收益，也未证明本机或用户生产设备同样有效。应先验证同一 inode 与多 inode 两种并发控制，才选择路径。

源码证据：`src/commit.rs`、`src/journal.rs`、`src/durable.rs`、`src/store.rs`、`docs/semantics.md`。外部验收证据：[#64](https://github.com/nazozero/nazo-state/issues/64)。

## 2. 最低必要协调：只保留合同需要的边

令 A → B 表示 B 的计算或覆盖顺序依赖 A。对每个事务 T，必要条件为：

1. T 的完整逻辑变更存在一个可验证的原子恢复单元。
2. `durable(T) < publish(T) <= ACK(T)`。
3. A → B 时，恢复不能把 B 放在 A 之前；也不能恢复依赖缺失 A 的 B。
4. checkpoint 必须区分其包含的历史与之后历史，且新 checkpoint 未持久化前不能破坏旧的可恢复状态。
5. I/O 不确定后停止正常使用并允许重开决定状态；不得把失败解释为必然回滚。

现有锁 + 同步后发布已使 A → B 的写后读/写依赖满足 `durable(A) < observe_A(B)`。所以无冲突独立事务之间不存在必须串行同步的语义下界。一个共享 WAL 的追加位置仍需无重叠、保持完整帧顺序；这只是短暂的 append 序，不等于必须覆盖设备同步的全局锁。

这里没有移除受影响键锁、没有提前发布值、没有早释放锁。若未来移除这些条件，依赖闭包证明失效，需要额外持久依赖证据。Taurus 原论文讨论了早释放锁情况下跨日志前驱丢失，以及相反情况下可以借并发控制保证前驱先持久；这为本项目保留现有锁提供直接理论对应。[R5]

## 3. 方案比较

| 方案 | 能消除的串行范围 | 保留合同的工作 | 当前取舍 |
|---|---|---|---|
| 保留当前调用者 Group Commit | 用一同步服务多 ticket；同步自身仍串行 | 已实现 | 强基线，必须保留其单线程/CPU优势作为对照 |
| 主动延迟凑批 | 可能增大批次 | 延迟必须计入 API 和端到端尾部 | 仅在设备成本与负载证据支持时再考虑；不能拿排队延迟换表面吞吐 |
| 单 WAL：完整追加后并发同步 | append/CRC仍短串行，同步可重叠 | 封闭epoch错误汇聚或符合平台错误合同的独立预开sync handles，明确完成界、checkpoint quiescence | 若同inode设备对照有收益，是最小优先原型，原格式和恢复可保持 |
| 分离写/WAL与内存发布 pipeline | WAL和发布阶段重叠 | 保持有序发布/事务锁规则 | 当前独立分片发布已有并行可能；RocksDB pipeline 的收益不能直接外推为fdatasync并发 |
| 多 lane，每事务完整写入一个 lane | 多日志同步并行；每lane仍可Group Commit | 每事务顺序ID、跨lane恢复合并、snapshot cutoff/epoch、目录manifest/缺文件检测 | 同inode不获益而多inode获益时的下一个最小方案 |
| 每数据分片拆分事务日志 + 2PC | 分片独立I/O | 全部prepare与最终decision的持久协议、恢复未决事务 | 同一进程完整事务可写一个lane时，额外工作没有必要 |
| Taurus式依赖向量 | 可放宽全局序号和早释放锁 | 每键/事务依赖元数据，持久前沿，恢复偏序 | 四调用者当前瓶颈不支持增加此复杂性；保留其正确性论证，不复制整个机制 |

成熟实现对应：RocksDB 官方文档明确其 Group Commit 合并合资格写入，共享一次同步，而且不主动等待增大批次；其 Pipelined Write 指将下一批 WAL 阶段与前一批 memtable 阶段重叠，演示性能来自内存文件系统，不能当作持久设备同步并行收益。[R1][R2] PostgreSQL 官方文档说明 commit_delay 的批次收益会以延迟为代价，必须实测；不设延迟也会自然成批。[R3] 2PC 是跨独立参与者共同决策协议，不能把数据分片数误当作必须承担两阶段持久化的理由。[R6]

## 4. 最小单 inode 并发同步：必须避开的 EIO 反例

### 错误的简单实现

```
append_mutex { write_complete_frame(); }
shared_file.sync_data();
if !failed { ACK; }
```

Linux 的 writeback 错误记录按 open file description 推进观察 cursor。`dup`/Rust `File::try_clone` 共享这一 description。假设 A 的 sync 消费 EIO，但其线程在将失败写入用户态标志之前被暂停；B 对共享 description 的 sync 可能返回 0，B 检查 failed 仍为 false 并 ACK。这个 EIO 可能涉及 B 所依赖或自身文件数据。把失败标记改成 SeqCst 并不能修复“尚未写标记”的空窗。[R4][R7][R8]

只等待更早 ticket 的 sync 结果也不充分：一个更晚的在途 sync 可能先消费同一错误。若共享 description，要在封闭 epoch 中收齐所有可能消费错误的 sync，再统一放行 ACK。这样的完成屏障可能把吞吐和尾部重新绑回一个批次，必须测量。

### 最小安全候选

固定数量的同步槽位，每个槽位在任何写发生前用**独立 open 调用**打开同一 inode，槽位同一时刻只允许一个 sync。不能用 dup/try_clone 代替 open，也不能在写后临时 open 一个全新 cursor。具体边界：

- 完整帧追加必须在短 append 临界区内完成，部分 write/ENOSPC/异常立即 poison，禁止再追加完整帧到破损尾后。
- 每个请求至少等覆盖自身完整帧的同步成功后才能返回。初版可只等自己的 sync，不做额外 completed 前沿优化。
- 若共享成功 watermark，它必须是该次 sync **开始前**已完整写完的最大 ticket，不能读 sync 返回后发生的新追加 ticket。提前ACK新记录是明确反例。
- 同一同步槽位报告错误并建立全局失败状态后才能归还；等待槽位/等待批次的调用者都必须被唤醒并看到失败。
- 无用户代码在持有 journal 内部协调状态期间执行；unwind 必须 poison 且归还/封锁槽位，不可死锁。
- checkpoint 持全分片锁并验证无在途 append/sync；替换 WAL inode后，先完成替换文件及目录同步，再为新 inode重建所有sync槽位，成功才重新允许追加。
- 文件身份由目录独占锁与可信宿主合同保护；不能让一个旧inode sync给新inode上的帧发ACK。

Linux官方文档说明：所有在错误发生时已打开的独立 description 都能获得该错误；同description后续请求则可能返回0。独立预开句柄因此不是性能装饰，而是保留失败合同的必要设计之一。[R4] 该推导是针对Linux明确机制；跨平台实现必须逐平台核对，并可保留原串行实现作为有证据的路径。

## 5. 若设备只支持多 inode 收益：完整事务 lane 的最小恢复设计

每个事务仍只有一个 CRC 帧，完整写入选定 lane，绝不按数据分片拆开。事务在持有现有分片锁时分配严格递增唯一序号；将序号纳入 CRC 覆盖。每 lane 必须串行追加完整帧，允许不同 lane 的同步同时进行。独立事务允许乱序完成。

恢复分别验证各lane完整前缀，拒绝checksum/类型/序号错误，只容忍各lane不完整最终帧；然后按全局序号合并完整事务。全局序号的空洞可以来自未完成独立事务，不能仅因空洞拒绝所有较高事务。因冲突事务的前驱必先持久后发布，任何可能进入后继计算的前驱都应已存在；这个证明依赖“完整事务单lane”和原持锁生命周期，不能混入早释放锁。

必须显式覆盖的格式和checkpoint成本：

1. lane数量/格式/数据库身份必须持久化；已存在数据库的某lane缺失时不能默默创建空lane，否则可能悄悄丢ACK。
2. checkpoint获得全部分片锁，确保没有任何合法写在途，持久化snapshot与其已包含序号cutoff。只有snapshot文件和目录持久后才能逐lane截短或更换。
3. 重开时先按snapshot恢复，再只重放序号大于cutoff的帧。否则“snapshot成功，清空部分lane，崩溃”后剩余旧lane会把快照新值覆盖回旧值。
4. 更新active epoch/manifest采用原子替换与目录同步，恢复不能混用旧snapshot与已截短的新lane。若保留旧lane并依cutoff过滤，必须说明何时安全回收与重用名字。
5. 重开后序号起点至少大于 snapshot cutoff 和每lane已验证的最大序号；检测overflow、重复ID、非单调lane序。schema迁移/legacy WAL行为要显式拒绝或转换，不能静默误解。
6. checkpoint I/O失败仍全局fail-stop；返回错误不代表替换必然没有发生。

这比同inode方案增加了实际维护面。用户要求“少即是多”，所以只有多inode的目标设备收益足够大且单inode路径没有相近收益时才值得实现。

## 6. 必要证伪与故障矩阵

### 先测设备，不把设备probe当引擎胜出

同一目标路径、同一种真实同步、同字节和写入形态；对照单调用者与四调用者、64 B与4096 B；分别同inode全程串行、同inode只append串行+sync并行、四inode全局串行、四inode各自串行。完整回读字节，不把预分配overwrite与增长append混为一组。记录sync在途数、CPU、调用次数、文件系统和挂载参数。probe期间不并行编译或跑其他压力程序。

### 安全性必须失败的负对照

- shared-description EIO被一个同步消费后，暂停其错误上报，另一个返回0；旧错误算法必须错误ACK，安全方案必须拒绝。
- 同步已开始后追加新帧，前一sync返回时仍禁止新帧请求提前ACK。
- 部分header、部分payload、write=0、ENOSPC、EIO、sync EIO、sync中unwind：禁止后继追加/挂死，已确认帧全恢复。
- 多键事务跨不同数据分片，在帧任意边界截断，恢复应整组出现/整组缺失；完整CRC错误不得当作断尾丢弃。
- 交错单键/跨键事务覆盖相同键，检查真实依赖顺序；单纯不相交键压力不能验证恢复顺序。
- checkpoint替换前、文件sync后、rename后目录sync前、目录sync后sync-handle重建期间、首个新写后各崩溃点。
- 文件描述符耗尽/重建失败、目录sync失败及重试、第二writer竞争、slot等待中poison，全部应回归已有合同。

### 并行 ACK oracle 必须与串行 oracle 分开

#64 的 ACK17/257/4097 writer是串行的，故原来的“最终ACK_count+1”恢复上界只适用于该模式。并行验证需每请求唯一ID、每writer已发起集合、外部ACK集合、事务键集合与完整payload。恢复包含所有ACK事务，并且额外存在者只能来自实际发起但未ACK的完整事务；C调用者的inflight集合至多C个，不能用一个全局ACK_count推导所有键版本。覆盖冲突顺序与事务原子性，既不能误杀合法乱序完成，也不能把未发起的幽灵写当作允许尾部。

P99.9仍遵守#64每角色每轮100,000样本门；不足不补造数字，报告有效轮数。进程SIGKILL仍不能证明物理断电保证。

## 7. 主来源

- R1. RocksDB 官方 WAL Performance：同步、Group Commit、无主动等待、文件增长/元数据同步。https://github.com/meta/rocksdb/wiki/WAL-Performance
- R2. RocksDB 官方 Pipelined Write：WAL与memtable两个阶段重叠，公开基准为ramfs/tempfs。https://github.com/meta/rocksdb/wiki/Pipelined-Write
- R3. PostgreSQL 18 官方 WAL Configuration：XLogFlush、commit_delay、自然group commit、设备实测要求。https://www.postgresql.org/docs/18/wal-configuration.html
- R4. Linux kernel 官方 VFS 文档，Handling errors during writeback：同description错误报告推进与独立description广播。https://www.kernel.org/doc/html/latest/filesystems/vfs.html
- R5. Xia et al., Taurus, PVLDB 14(2), 189–201, 2021，§2.2与§3，作者机构原文。https://db.cs.cmu.edu/papers/2020/p189-xia.pdf
- R6. Gray & Lamport, Consensus on Transaction Commit, 作者原文。https://lamport.azurewebsites.net/video/consensus-on-transaction-commit.pdf ；PostgreSQL官方2PC概述：https://www.postgresql.org/docs/18/two-phase.html
- R7. Linux man-pages 项目，open(2)：open产生新open file description。https://man7.org/linux/man-pages/man2/open.2.html
- R8. Linux man-pages 项目，dup(2)：dup共享open file description。https://man7.org/linux/man-pages/man2/dup.2.html
- R9. Linux man-pages 项目，fsync(2)：数据、必要元数据、目录同步与EIO边界。https://man7.org/linux/man-pages/man2/fsync.2.html
- R10. Linux kernel 官方 errseq文档，错误cursor推进和独立观察者。https://www.kernel.org/doc/html/latest/core-api/errseq.html

检索日期：2026-12-01（Asia/Shanghai）。以上材料提供机制依据，不提供本项目候选的性能成绩。文件系统/设备支持、失败注入覆盖和完整引擎负载结果仍需实际运行。

## 8. 最小协调设计补充：同 inode 可以保留一个 completed 前沿

### 不必为每个请求增加完成对象

“多个sync乱序结束”并不自动要求每请求Arc、树或完成位图。对于**同一inode、顺序完整追加、已写前缀不再修改**，成功同步覆盖调用开始之前已经写完的文件前缀。leader在追加自己的完整batch后捕获末ticket `written_through`，随后独立description的sync成功，可执行：

```
state.completed = max(state.completed, written_through)
```

这证明较早帧也已持久，即使较早leader自己的sync尚未返回。该规则只用于同一WAL；多lane各自的sync不能证明其他lane前缀。捕获时机必须在完整append之后、sync之前，禁止使用sync返回后的`next_ticket`。独立预开description及全局fail-stop是此证明的失败边界，不能从证明中删掉。

### 保留 caller-driven Group Commit 的状态和顺序

可以沿用 `pending: Vec<Vec<u8>>`、`next_ticket`、`completed`、`journal: Option<Journal>`、一个mutex/condvar和failed原子。增加固定容量的独立sync File空闲池（移动File，不必Arc）与inflight计数。

1. 调用者在state锁下赋ticket并入pending，检查健康与completed。
2. 仅在writer Journal和一个空闲sync槽位同时可用时，某调用者取走全部当前pending、Journal和sync File；捕获batch末ticket，登记inflight。
3. 在state锁外顺序写所有完整帧，尚不同步。任意write失败或unwind，立刻全局poison；不允许归还一个健康writer让后续batch跨过断尾。
4. 写成功后把Journal归还state，允许下一批追加；sync File仍由本leader独占。若已有pending且尚有空闲slot，仅需notify_one以唤醒下一writer。
5. 对独立sync File执行sync_data。成功后推进捕获前沿，失败后poison。归还File、减少inflight并notify_all，允许已覆盖followers返回和下一批形成。
6. checkpoint仍须全部分片锁；内部同时检查pending为空、Journal可用、inflight=0，之后替换与重建sync pool。

每个sync槽位为一个batch的临时唯一token，其所有权本来就在leader栈内，无需额外分配完成对象。超过槽位数的调用者自然累积成batch；不加入定时等待。一个调用者会多经历一次“归还writer、保留sync”的mutex交接，这是真实候选成本，必须纳入single64/CPU-op的验收。

Journal的私有API需要明确拆出“只追加完整帧”和“同步完成”两种阶段，不能把现有`poisoned=true直到sync完成`原样用于writer复用。可把I/O失败统一交给Committer全局状态，但Journal独立测试API仍应维持原`append_batch`成功意味着同步完成。RAII guard应覆盖writer所有权和sync槽位所有权：任何异常退出都poison、归还或封锁资源并唤醒等待者。

### 两个不需要引入的机制

- 不需要后台线程或计时器：caller-driven可直接复用已有线程完成写与sync。
- 不需要等待较早sync调用本身返回才能ACK较晚成功同步覆盖的完整前缀；持久证据来自本次成功sync，前提是独立错误cursor与稳定同inode。若选择共享description，则此规则不能用来绕过错误汇聚。

## 9. 本轮优先候选：共享descriptor + 封闭完成epoch

在同WAL设备门之后，可以再减少句柄/跨平台错误广播前提：Journal的同一个File以Arc共享给各batch的sync。Arc每batch仅增加引用计数，不产生每请求的新分配。以下epoch把所有可能消费共享writeback错误的sync都纳入一次完成判定。

### 状态

保留pending、next_ticket、completed、可暂时取走的Journal、mutex/condvar、failed。新增 `active_batches`、`epoch_sealed`、`active_end`。没有每请求完成对象、树、固定四槽位或后台线程。

### 转换

1. 调用者入pending并取得ticket。仅在epoch未sealed且Journal可用时可成为追加leader。
2. 取走当前pending和Journal时，先将active_batches加一；该计数包含尚在write、尚未进入sync的已admitted batch。
3. leader锁外顺序write完整batch。成功后在state锁内更新active_end，并归还Journal；即使这时epoch已sealed，这个已经计入active的batch也必须继续sync。
4. 任一sync结果回到state锁，首先seal当前epoch，禁止新的batch admission；已经admitted的writer/sync继续完成。记录任何错误为全局failed，减少active_batches。
5. 只有active_batches为零且整个epoch没有错误/异常退出时，才把completed推进到这个epoch最终active_end，清seal，唤醒全部等待者。pending里可能已经有更高的未写ticket，因此绝不能用next_ticket替代active_end。
6. 所有leader同样等待自身ticket进入completed；不能因为自己的sync成功就绕过epoch drain提前ACK。

### 为什么挡住共享errseq反例

假设A的sync已经消费EIO，但A尚未把错误报告给state；A仍计入active，所以B成功结果只能seal，不能使active归零。B因此不能ACK。A恢复运行后把EIO加入epoch，所有该epoch调用失败；不会启动下一epoch消费剩余状态。无论消费EIO的是较早还是较晚ticket，均在同一active集合里。

成功epoch中，每个batch在自己的完整帧写完之后进行sync，全部返回且全部成功；每个已admitted帧都有覆盖自身的成功同步。于是completed到active_end有效，原帧格式与串行恢复顺序可保持。此论证仍以原本操作系统/设备sync保证为边界，不宣称处理谎报成功的设备或物理介质永久损坏。

### 不可遗漏的实现门

- first结果seal时仍在write的batch不能被拒绝继续sync；否则active永不归零或未同步帧被错误计入完成。
- active_end是最终所有成功已admitted写batch的末ticket，不是first seal瞬间只看到的部分，也不是包含未admitted pending的next_ticket。
- write error或write/sync期间unwind都必须failed、active--、归还Journal（若仍持有）、notify；结果已经计入active--后应解除RAII计数责任。
- 写失败留下部分尾时不能再允许健康追加，sync失败不能单独让某些epoch成员先ACK。
- checkpoint依旧获得全部分片锁，并检查pending空、Journal可用、active=0。它可以直接使用原替换过程，不存在跨inode在途sync。
- 同一File的追加offset仅由唯一Journal writer修改，sync不更改offset。

代价清楚且可以测量：epoch内已经完成sync的请求要等最慢在途sync。这可能影响尾延迟；它是为保留共享descriptor失败合同而引入的协调，不能藏在“引擎之外”。保留原Group Commit作为同设备对照，以单线程/多线程、大小对象和混合事务结果决定是否晋级。
