# Embedded、server、Nazo serial 与 S3：独立语义对照

此表比较固定实现及指定模式。Kevy Embedded 为官方 registry 7.0.0、`core,persist`、Always；server 为官方 c9ab549 的 **Always + writer lane/io_uring offload** 路径。Nazo serial 为 af3f425，S3 为 828c736。完整 commit、文件 SHA-256 见 `source-manifest.json`；下文证据编号见 [SOURCE_MAP.zh_CN.md](SOURCE_MAP.zh_CN.md)。表格是源码和运行证据的边界说明，不是产品排名。

| 语义维度 | 官方 Kevy Embedded | 官方 Kevy server | Nazo serial | Nazo S3 |
|---|---|---|---|---|
| 普通日志布局 | 每 shard 独立 `aof-{i}.aof` | 每 shard AOF；由启用的 offload driver 驱动 | 一个完整事务 WAL | 两个独立 lane WAL；另有权威 control/snapshot |
| 普通单键 Always 写 | shard 写锁内修改内存、append、flush、sync，返回后解锁 | reactor 执行命令并排队记录；回复等待所属日志的 durable watermark | 编码事务帧进入共享 pending；一个 caller 领队持久整批 | 编码完整事务帧进入共享 pending；最多两个 caller 分别拥有 lane |
| 同日志跨调用者合批 | 普通 `set` 没有跨 caller 的 group window；同 shard 锁覆盖其 sync | fsync window/队列中的多次 append 共享一次 sync；不同事务边界不被合并 | 一个领队取走当时全部 pending；一批一 sync | 每个空闲 lane 取走当时全部 pending；每 lane 一批一 sync |
| I/O 并行边界 | 不同 shard/不同文件的 caller 可以并行 | 不同 shard 文件可并行；每文件最多一个 sync 在飞 | 一个日志的同步顺序执行 | 两个不同 inode 的同步可并行；不要求同时完成 |
| 成功 ACK 的必要覆盖 | 普通调用覆盖本条记录；`atomic_all_shards` 等所有 shard 的 `end_group` 成功 | 该回复/响应批涉及的 queued watermark 已由成功 sync 覆盖；同连接输出顺序可增加等待 | 所在 batch 的成功 sync，完成票号覆盖本调用 | 所在 lane batch 成功 sync，准确完成区间覆盖本调用，并通过全局健康检查 |
| 单文件事务恢复单位 | 新格式 BEGIN/COMMIT；不完整组不交付重放；旧 v1 格式另有升级边界 | 本地 EXEC 的事务 marker 与 fsync-only window 分离 | 一条完整 CRC frame 包含所有声明变化 | 一条完整 CRC frame 包含所有声明变化和全局 LSN |
| 跨 shard 的正常运行协调 | `atomic_all_shards` 同时持所有 shard 写锁 | queued EXEC 可 fan-out；本地 marker 只覆盖 connection shard；不能从该循环推导全局隔离/提交 | 声明 shard 锁覆盖计算、持久、发布 | 保留相同声明 shard 锁与发布顺序 |
| 跨 shard、ACK 前崩溃 | 两文件可只恢复其中一部分；已用官方库复现 `(1,0)` | 事务 marker/replay 的范围为每 shard；本审查未对 server 运行相同反例，也未建立全局崩溃原子性证明 | 完整事务 frame 全部恢复或不恢复 | 完整事务 frame 全部恢复或不恢复；事务不跨 lane 拆分 |
| 跨 shard、成功 ACK 后 | 所有 `end_group` 已成功；反例不涉及 ACK 丢失 | offload 回复的持久水位门控针对其记录覆盖；本文不把它扩大到所有命令/配置的证明 | 已 ACK 的完整事务必须恢复 | 已 ACK 的完整事务必须恢复，即使另一 lane 存在合法未完成尾部 |
| 内存发布与失败后的可见性 | 普通写在 sync 前已改内存，但该 shard 锁阻止并发访问；I/O Err 不走通用全局回滚/fail-closed | 命令执行状态与异步持久化解耦；门控对象为回复，不能等同于 Nazo 的 `before_publish` 合同 | 持久前不发布；I/O Err 后后续 API fail-closed，需重开 | 同样持久后发布；任一 lane 错误使后续 API fail-closed，需重开 |
| 同步错误 | 库返回错误；闭包自身 Err 的 undo 与提交阶段 I/O Err 是不同分支 | 审查的 offload 路径不推进失败同步的 durable watermark，等待回复保持等待并可重试；不等同于 Nazo 全局 poison | poisoned journal，唤醒等待者；未 ACK 结果可能已持久 | poisoned/global failed，唤醒等待者；别的 lane 在故障前独立成功的 ACK 仍有持久证明 |
| 恢复顺序 | 各 shard 独立 AOF replay | 各 shard replay；marker 按本文件解释 | 单 WAL 顺序 | 各 lane 验证后按受 CRC 保护的 LSN 流式归并；允许独立事务的跨 lane 缺口 |
| 本轮证据强度 | 源码审查 + 已执行 1.100.1 correctness-only 跨 shard 反例；正式性能另有 1.100.0 构建 | 固定官方源码静态审查；本目录未跑 server 性能或故障实验 | 固定基线源码及继承的验收体系；本目录未重跑性能 | 源码审查 + 集成/SIGKILL/七模式故障记录；每份回执只覆盖对应构建 |

## 如何使用这张表

### 普通持久写可以形成有意义的强对照

Always 单键成功返回后的同步要求，可用于比较 Embedded 的 shard-file 并行和 Nazo 的单/双日志协调成本。比较时仍要固定 payload、调用者、变更语义、shard 数、实际编译器与预热/计时边界。Embedded 与 server 是两个运行路径，不应拿 server 的后台合批解释 Embedded 普通 `set` 的实测结果。[E1、E2、S1、S2。]

### 跨 shard 事务不能只对齐 API 名称

Nazo 的声明事务在任意 shard 分布下都进入单个完整持久记录。Embedded 的 `atomic_all_shards` 有全 shard 运行时锁和成功返回前逐文件同步，但已执行反例表明其文件集合没有同样的中途崩溃恢复单位。server `exec_txn.rs` 也明确只给本地 appends 加 marker，跨 shard 走 fan-out。需要相同崩溃原子性时，应比较满足该合同的路径；这不妨碍独立持久写的性能对照或从 server 学习合批机制。[E3–E5、S4、N1–N3。]

### 独立 ACK 需要精确覆盖集合

两条日志上的 A、B 无数据依赖时，B 的真实 sync 成功不必等 A。S3 已执行的 `reverse` 模式观察到 B 在 A 的真实 sync 返回仍被阻塞时先 ACK。若随后 A 收到合成 EIO，`error-race` 观察到 B 保留已 ACK 的完整值，A 返回 Err 并全局 fail-closed。A 可能恢复为新值，因为故障是在其真实 sync 后合成；Err 从不等于“磁盘上一定没有该事务”。详见 `REVIEW.zh_CN.md` 第 8 节及该节绑定的二进制指纹。[N2、N3。]

### 合批窗口与事务边界应分别保持

一个 sync 可以证明多个完整事务记录已经持久；恢复仍逐事务判断完整性。Kevy server 的 `begin_fsync_window` 不附加 BEGIN/COMMIT，真实事务使用另一条 marker 路径。Nazo `append_batch` 同样写多个独立 frame 后只 sync 一次。可迁移的是“多个原子恢复单位共享一次覆盖证明”，不需要增加每事务的额外 commit sync。[E4、S3、N1、N2。]

## 限定与版本

本目录没有对 server 的所有命令、驱动、EverySec/No、复制、客户端读依赖或真实介质故障进行完整认证。未执行的行为以静态审查标注，不将一个反例或一条成功路径推广到所有配置。

S3 此处指固定两 lane 的完整事务日志协议。40 B 与 48 B lane header 是不能互开的实验格式；48 B 的 base cutoff 是 checkpoint/control 防回退信息。它不改变本表的热路径事务单位或 ACK 范围，也不让先前二进制的故障回执自动覆盖新构建。
