# Optional durability: official competitor semantic evidence

审查日期：2026-12-01（Asia/Shanghai）。本文件初稿完成于源码审查与实验设计阶段；当时该审查没有运行性能负载、修改竞品源码或重新运行历史 crash probe。随后，协调执行阶段已构建并运行本文固定版本的官方 Redis、Valkey，以及官方 Kevy Embedded。阶段事实以 [PLAN.md](PLAN.md)、[MEASUREMENT_AUDIT.md](MEASUREMENT_AUDIT.md) 和各案例原始回执为准；原 `screen-v4` 保留 419 个有效结果与第 231 项无效结果，独立 `recovery-v4` 另存补测，不回填原样本。本文的源码语义结论、继承证据与实测阶段身份仍分别保留。

## 1. 固定来源

| 项目 | 固定版本/源码 | 核验方式 |
| --- | --- | --- |
| Kevy Embedded | crates.io `kevy-embedded = "=7.0.0"`；registry VCS `e756b61f68c90f889757914eed4ebe608e1ea0dd` | 本机 registry `.cargo_vcs_info.json`；embedded/persist 的下列 9 个相关文件与官方 tag checkout 字节相同 |
| Kevy 官方源码及 server runtime | tag `v7.0.0` checkout `c9ab549dad6970f1ab4816b97e5ef306cb5aef16` | 本地 git HEAD；GitHub 插件按该 commit 回读 `config.rs`、`reaper.rs`、`aof_sync.rs`、`aof_writer.rs` |
| Valkey | `9.2.1` / `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` | 本轮 GitHub 插件按 commit 核验 `version.h`、`server.c`、`replication.c`、`bio.c`，本地阅读 `aof.c` |
| Redis | `8.12.0` / `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2` | 本轮 `/releases/latest` 返回 8.12.0，`git/ref/tags/8.12.0` 返回该 commit；按 commit 阅读 `aof.c`、`replication.c` |

Kevy 发布包的 VCS commit 和 tag commit **不混为同一个 commit**。本轮逐字节复核：`config.rs`、`shard_restore.rs`、`store_persist.rs`、`reaper.rs`、`aof.rs`、`aof_sync.rs`、`aof_stage.rs`、`stage_ring.rs`、`aof_queue.rs` 均相同。`kevy-rt` 不在已缓存 registry 包内；server runtime 来自固定官方 checkout，并回读 GitHub 核验。

## 2. 最重要的比较边界

### Kevy Embedded 默认异步路径包含 shared mapping staging

**不能把默认 Kevy EverySec/No 描述成只有 256 KiB 用户态 BufWriter。** `Config::default()` 为每 shard 配置 4 MiB staging ring；Linux 默认 `mapped_aof=false`，Apple 默认 `true`。`shard_restore::open_stage` 仅对 EverySec/No 启用 ring 或 mapped AOF；Always 绕过两者。

普通 direct `Store::set` 在分片写锁内先修改内存，再 `commit_write` 编码日志。默认 EverySec/No 将完整带 CRC 的记录写入 shared file mapping，再以 Release store 发布 ring 的 committed offset。其设计目标是已返回记录在仅进程被杀时仍可恢复；这比 heap-only Async 的进程崩溃保留承诺更强，不能拿来当成同一合同。

ring 满、记录超过 ring 容量或事务中间发生 drain 时，请求线程仍可能同步 drain/write。`aof_stage::drain_stage` 将完整记录顺序写到 AOF 并更新 ring 已排空位置；事务溢出后，该事务剩余部分直接写文件，避免事务前后半部无法关联。因此这不是“任意负载下完全无文件 I/O 的请求路径”。显式 `.with_stage_ring(0).with_mapped_aof(false)` 才得到 BufWriter 控制组；必须在结果表写明该非默认配置。

证据：[配置](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/config.rs)、[打开分支](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/shard_restore.rs)、[staging](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof_stage.rs)、[ring](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/stage_ring.rs)、[direct set](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops.rs)。

### Embedded 的 EverySec、Always、显式屏障

`Aof::tick` 在锁内 drain staging 并 flush 用户态缓冲；EverySec 到期时复制文件句柄并返回 `PendingSync`，调用者释放分片锁后再运行 `sync_data`。`sync_started/sync_confirmed` 区分已经发起和真正成功，后续屏障不能只看 dirty。默认后台 reaper 每轮逐 shard 做 upkeep 与 sync，不能假设默认周期 sync 对所有 shard 并发。

`run_tick_sync` 丢弃 `sync.run()` 的错误；未确认 generation 会在后续 tick 重试，但应用没有由该处收到独立失败通知。普通 direct write 的日志错误返回 `Err`，内存此前已经改变，所以 `Err` 不表示回滚。这些行为都不适合被 Nazo 的“真实错误反馈”合同照搬。

Always 在 direct append 时 `flush + sync_data`；transaction/group 窗口只在末尾同步一次。`Store::fsync_aof()` 顺序取得各 shard 写锁并 `sync_now()`，成功覆盖调用前已确认写；这是实际发起 flush/sync 的全 store 屏障，不是只查询 watermark。

证据：[同步](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof_sync.rs)、[后台处理](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/reaper.rs)、[显式屏障](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store_persist.rs)、[sync_now](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof_queue.rs)。

### Kevy server 的 offload 是另一个调用路径

官方 server runtime 的 epoll/kqueue lane 默认开启每 shard 一个 writer thread。一个 `mpsc::channel` 承载 `Append(Vec<u8>)`、`Fsync { covers }`、`Reopen(File)`，按队列顺序执行。EverySec/No 回复不等 AOF；Always 把响应挂到 record watermark，成功 fsync 才推进 `durable_watermark` 并释放响应。io_uring lane 把带 explicit offset 的 chunk 提交为 write SQE，保留字节所有权直到 CQE，短写只重交剩余部分。

这正是“可见性与持久化确认分离”的成熟参考，但不能用 server 行为解释 embedded direct benchmark。尚有两个与 Nazo 设计直接相关的限制：

- thread lane 使用无界 channel，uring 使用可增长 `VecDeque`，这些 lane 的局部代码没有 WAL byte budget；不能推导出异步内存有界性。
- 当前同步调度要求所有 append 工作排空，持续积压可能持续推迟 sync；Nazo 应按截断前缀安排 barrier，不能要求未来新增工作也排空。

另有需单独故障实验证伪的风险：thread worker 在 `write_all` 错误后从头重试整个 chunk；若调用先写了一部分再报错，O_APPEND 上重试整段可能重复前缀。这里只指出条件性源码风险，本轮没有证明实际故障。Nazo 应维护已写字节位置，或首次不可恢复错误后 fail-stop，不能把“重试”当成自动正确。

证据：[thread lane](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/aof_writer.rs)、[uring lane](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/uring_aof.rs)、[reply gate](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/shard_flush.rs)。

### 跨分片原子性必须另列

Kevy `atomic_all_shards` 为每 shard 写 BEGIN/COMMIT，顺序完成各 shard 的 `end_group`，没有全局持久化决策记录。继承的独立 probe 在第一个 shard 的真实 fdatasync 成功后、第二个 shard commit 前 `_exit(88)`；无事务 ACK，恢复 `(1,0)`。这证明未 ACK 的跨分片事务可以部分恢复；**不证明已 ACK 的事务丢失**。因此单 key 可用 Always 做 durable-on-ACK 比较；跨分片 crash-atomic 事务不能标成完全等价。

继承原始证据：`/workspace/scratch/5c0e8ea9238d/kevy-probe/{README.md,probe.rs,run.py,results.json,source-fingerprints.json}`。原 probe 编译器是 Rust **1.100.1**，不是用户规定的 1.100.0；它只能作为正确性证据，不能当本轮性能结果。

## 3. Redis 8.12.0 / Valkey 9.2.1

共同正常路径：先原子地执行命令并编码进 `aof_buf`；事件循环 `beforeSleep` 中 flush AOF，再发送待发回复。Always 将一轮已执行命令自然合批，write 后同步 `fdatasync`；write 或 sync 失败时退出，避免发出强持久化成功回复。内存改动不能回滚。

EverySec 的 fsync 在后台 BIO thread，AOF write 仍在事件循环线程。若上一个 fsync 未完成，flush 可推迟约两秒，期间 ACK 可以先返回；随后强制 write 可能阻塞。因此“EverySec 每次 ACK 已进内核”不成立，“丢失严格不超过一秒”也不能从周期配置推导。实际窗口至少受同步时间、调度、排队和失败影响。

No 健康常态在回复前 write，不主动 fsync；但非 Always 的 write 失败会留下 aof_buf 并阻止后续写，当前批次内存改动与回复没有逐条 rollback/receipt。因此把它当“严格每个成功 ACK 都已 write 成功”的模式仍须验证故障边界。持续吞吐测试应将它标成官方 No 策略，不隐去此区别。

`WAITAOF 1 0 timeout_ms` 依据当前连接先前写的 replication offset 等待 local fsync watermark，返回数组首项达到 1 才可宣称成功。timeout 到期也会返回数组，不能把命令完成视为 durable。命令不主动请求新的 local fsync，因此不能用 No + WAITAOF 冒充“按需 flush barrier”。EverySec + WAITAOF 是周期同步下的独立确认；Always 是逐请求 durable ACK。`WAIT` 是复制确认，不等价于磁盘确认。

证据：[Redis AOF](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c)、[Redis waitaofCommand](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/replication.c)、[Valkey AOF](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/aof.c)、[Valkey beforeSleep](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c)、[Valkey BIO](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/bio.c)、[Valkey waitaofCommand](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/replication.c)。官方文档补充：[Redis WAITAOF](https://redis.io/docs/latest/commands/waitaof/)、[Valkey WAITAOF](https://valkey.io/commands/waitaof/)。

`MULTI/EXEC` 的正常执行不被其他客户端插入，但执行期错误不回滚其他命令。公平事务对照限于预校验成功且共同支持的批量变更，不能泛化成任意 rollback closure。单实例日志里的完整事务边界与 Kevy 多文件事务不同；集群跨 slot 不纳入等价对照。

## 4. 推荐对照矩阵

| Nazo 保证 | Kevy Embedded 控制 | Redis/Valkey 控制 | 结果使用条件 |
| --- | --- | --- | --- |
| Memory，仅内存原子发布 | 无 data_dir | `appendonly no`，`save ""` | 都关闭持久化；区分 direct call 与 TCP 成本 |
| Async，允许进程崩溃丢失尚未写出部分 | EverySec 默认 ring 与 ring=0 分列 | EverySec | 不宣称完全同等进程崩溃合同；同步周期、实际 lag、丢失范围必须单列 |
| Write，明确 write 完成 receipt，尚无 stable ACK | No 默认 ring 是 process-kill 语义的接近控制；没有相同的独立 write token | No | 仅正常成功路径近似；错误边界不等价，不用于“同保证全胜”结论 |
| Sync，成功 ACK 已稳定持久化 | `AppendFsync::Always` | `appendfsync always` | 单 key 和等价日志单位；Kevy 跨 shard crash atomic 不合格 |
| Async + 后续 durable receipt | EverySec + `fsync_aof()` | EverySec + `WAITAOF 1 0 timeout` | 前者主动同步、后者等周期，必须报告不同调度及完成条件 |

Nazo 的 Async 队列更弱的 process-crash 保留率不能隐藏，且 Async 比 Sync 的收益不能计入 #49 的强持久化性能验收。

## 5. 可执行配置与实验合同

Kevy dependency 使用 `kevy-embedded = { version = "=7.0.0", default-features = false, features = ["core", "persist"] }`；具体 feature 集必须与固定 adapter 保持一致。从同一 `Config` 只改变持久化策略；显式固定 `.with_shards(N)`、后台 reaper 设置和 auto rewrite 配置。普通 GET 比较用借用读取 `get_with`，不与复制 `get` 混用。记录 default ring=4 MiB/shard 的 RSS/PSS 和文件空间，勿仅计算 heap。

配置示例（最后应以 runner 的显式 argv 启动，不通过字符串拼接构造 shell）：

```text
Memory: redis-server|valkey-server --bind 127.0.0.1 --port PORT --save "" --appendonly no
No:     ... --save "" --appendonly yes --appendfsync no       --no-appendfsync-on-rewrite no --dir FRESH_DIR
Async:  ... --save "" --appendonly yes --appendfsync everysec --no-appendfsync-on-rewrite no --dir FRESH_DIR
Sync:   ... --save "" --appendonly yes --appendfsync always   --no-appendfsync-on-rewrite no --dir FRESH_DIR
```

小对象/4 KiB、1/4 请求线程、独立 shard/共享 shard、单 key/事务、64/256/1024 shards（内存相关）均需明确。保持持续写入超过队列容量与同步周期；轮末 drain/barrier 的耗时、CPU 和内存必须计入或单列，不能用塞满队列的短跑吞吐冒充稳定写出吞吐。

强持久化验收同时固定 `auto-aof-rewrite-percentage` 等配置；若为因果隔离关闭 rewrite，该实验不得声称覆盖长期 compaction 稳态。总体 CPU 包含 worker/reaper/server，TCP 部署比较同时报告客户端。P95/P99/P99.9 至少分发布 ACK 与 durable completion 两组；lag 记录 accepted/written/durable 三个边界，不以任务入队时间替代 durable 时间。

崩溃验证分三层：①只杀进程，②注入 short write/EIO/ENOSPC/worker panic，③真正可控的宿主/设备断电恢复。只有①不能证明断电丢失窗口。恢复必须验证事务全有或全无、前缀/依赖完整、重复非幂等操作，以及 durable receipt 之前已确认记录的覆盖。用 barrier 后 SIGKILL 能验证进程恢复协议，但不能校准设备缓存的真实断电保证。

初稿源码审查时，环境中的 `command -v redis-server valkey-server` 尚未找到服务二进制，已有材料为可读源码和 Kevy 缓存；这只是当时的环境状态。后续协调执行已从固定官方来源构建 Redis 8.12.0 与 Valkey 9.2.1，并以实际 RESP TCP 路径完成 96 项部署对照；Kevy Embedded 7.0.0 也进入正式面板。版本、实际 ELF、启动 argv、有效配置与 CPU/内存原始观测保存在 [results/screen-v4](results/screen-v4) 的逐案例回执中，独立数值核验见 [validation/measurement-audit.json](validation/measurement-audit.json)。Rust 1.100.0、编译与设备/挂载证据见 [validation/toolchain-environment.json](validation/toolchain-environment.json) 和构建 source/ELF receipts。没有运行的控制及更强故障模型仍不能由这些已执行结果替代；尤其没有由 SIGKILL 推导设备掉电保证。

## 6. 对最小实现的直接启发

1. 模式名字不应代替证据边界。把 Memory published、Write completed、Sync completed 分成可观察的不同事件；ACK 准确表达满足哪个事件。
2. 单写入者队列可以保证日志前缀与自然合批，但必须按 bytes 给 pending + in-flight 总和设预算，不能只约束 channel 元素数。
3. 显式 barrier 捕获固定目标序号；在此前缀写完后同步，不等待 barrier 后新增工作。恢复顺序与提交顺序保持同一依赖拓扑。
4. 任何已发布 Async 事务发生 I/O 失败，都不能伪称已经回滚或 durable。receipt/health 必须报告失败边界，后续 admission 要有明确定义。
5. 真正 remove I/O 的普通请求路径仍受资源耗尽约束：满队列返回未发布的背压错误，或显式等待；不要悄悄同步 drain 再宣称无 I/O 的请求延迟。
