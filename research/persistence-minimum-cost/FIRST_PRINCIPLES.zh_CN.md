# 等价持久化语义下的最低必要成本

本轮的结论是：**保留已有单 WAL、调用者驱动的就绪请求组提交和严格恢复协议，先消除提交路径的额外工作。** 已实现候选只改 `journal.rs`、`durable.rs`，相对基线增加 71 行、删除 22 行：最多四个已就绪事务帧组成一次向量写；只在持久化 TTL 时获取时钟映射。它没有增加后台线程、等待窗口、日志格式或新的提交协议。[固定生产差异][n-diff]

本报告的基线为 `306d40af3cbf2fa591ddc7735064078ce2000903`；候选为 `64edb1cb2b4b1203873b284272819c745368bd77`，生产两文件与 `a7d808c25b557201ec0f252f1a5d388e6c9b769c` 相同。以下区分必要条件、当前实现选择和已有证据，性能数字与采用判断另见 [完整实测报告](REPORT.zh_CN.md)。

## 1. 先推导必须保存什么、何时才能成功

持久化的必要对象是**足以唯一确定恢复结果的信息**。任意不可重建的新值必须留下相应信息；也可以保存确定性命令及其重放依赖，但不能依赖进程指针或重新执行有外部副作用的任意回调。不可压缩输入不能靠更换日志名称消除信息量。具体的 Serde 编码、20 字节帧头、独立 CRC 扫描或一次内存分配都不是普适理论下界；它们属于本实现及其既定兼容性约束。[当前编码与回放][n-durable]

成功确认和读到新状态之前，必须已有覆盖完整事务恢复证据的持久化完成事件。`write` 成功只说明提交了字节；一个同步完成可以覆盖多个完整事务，因此“每事务必须一次 fsync”并非下界。对于本实现，受影响的分片锁一直持有到 WAL 同步成功，随后才发布内存状态。遇到不确定 I/O 失败，当前句柄停止服务并要求重开；`Err` 不能解释为事务必定不存在。[发布顺序][n-store]、[组提交完成水位][n-commit]、[日志同步与失败状态][n-journal]

原子恢复要求同一事务全部出现或全部不出现，**未收到确认也不允许恢复半个事务**。单 WAL 的完整帧已经能表达这个恢复单位，无须为此次优化增设第二份事务决议日志。几个事务共享同步不使它们成为一个更大的事务：中断后可以保留若干完整、未确认的帧，但不能保留一帧内的部分操作。Nazo 先校验整帧并完整解码，再在尚未返回的私有 store 上重放；完整损坏帧拒绝打开，只有不完整末帧可截断。[日志恢复][n-journal]、[类型解码][n-durable]

WAL 是这里足够简单的成熟实现，不是持久化的唯一算法。无论采用 WAL、写时复制或其他布局，都仍须表达完整状态、提交边界和崩溃后选择规则。

## 2. 成本下界是有条件的，不能把等待当 CPU

设某次同步覆盖 `B` 个已就绪事务、总日志字节数为 `D`，该次屏障耗时为 `S(D)`。屏障服务成本可以摊为 `S(D)/B`，但每个调用仍要等待覆盖自己的完整屏障。它可能先排在上一组后面，再等待本组写入、同步、唤醒及调度。这个摊销量既不是单次延迟，也不是 CPU 下界；设备带宽、编码与校验、串行追加和锁冲突各自仍可能限制吞吐。

`B` 也不是任意可调的并发度。当前事务先持有全部相关分片锁才入队，重叠分片的事务不能同时就绪；热点可使有效 `B` 降为一。异步线程、更多队列或更大的向量数组不能凭空制造独立请求。只有真正已就绪的事务才能在不增加主动等待的情况下共享屏障。[队列与领导者交接][n-commit]、[分片锁范围][n-store]

当前四帧上限仅限制**一次 `writev` 的分块大小**，不限制同步组为四帧。一次组提交可以写多个四帧块，最后仍只调用原有的一次 `sync_data`。这里应分别报告字节数、写入调用数、同步次数、进程 CPU 和响应延迟，不能从任意一项直接推断其余各项。[候选 `append_batch`][n-journal]

## 3. 每一层保留什么、能省什么

| 层次 | 必须保留的工作 | 本轮消除或暂不引入的工作 |
|---|---|---|
| WAL 与事务边界 | 可恢复的变更、完整事务边界、顺序和错误处理 | 不把共享同步变成共享事务；空事务和全 `Keep` 仍不入日志。[编码][n-durable]、[核心事务][n-store] |
| 就绪请求组提交 | 每个请求等待自己的 durable ticket，失败唤醒所有等待者 | 直接沿用已有协调器；不增加计时器、凑批等待或专用线程。[协调器][n-commit] |
| 序列化 | 当前泛型值必须有可重放的表示；失败不能发布变更 | 保留一次成功编码后入队，避免为预计算长度再执行一次用户 `Serialize`。先编码再碰 WAL 是当前协议选择，并非所有持久化算法的普适要求。[编码][n-durable] |
| 数据复制 | 队列中已编码字节必须活到 I/O 完成；API 所有权要求仍成立 | 借用现有 payload 组成 iovec，不新增拼接复制。**基线本来就没有头部与 payload 的拼接复制**，本补丁不能声称删除了一次已有 payload 复制，也不能称端到端零拷贝。[前后差异][n-diff]、[基准输入所有权][n-bench] |
| 校验 | 保留长度、反码长度和 payload CRC，以及严格损坏拒绝 | CRC 可能与编码融合以减少一次遍历，但此次不改编码器。CRC 是有限概率的意外损坏检测，不是认证；不能为追平外部 AOF 格式删除它。[帧与恢复][n-journal] |
| 系统调用 | 写完实际返回的字节前缀，正确处理短写、`EINTR`、零进度和错误 | 正常 Linux 路径由每帧头部、payload 各写一次，改为每四帧至多八个向量一起写；短写仍可能增加调用次数。[写入循环][n-journal] |
| 同步与文件名 | 发布前的同步覆盖；新文件及替换所需的目录持久化 | 不取消、不延后 `sync_data`，不把 every-second 同步当逐次同步确认。`fdatasync` 不替代目录项同步。[日志生命周期][n-journal]、[Linux 同步语义][fsync] |
| TTL 时钟 | 同一事务复用同一 wall/monotonic 映射，运行中按单调时钟判断 | 非过期 Put、Delete 不再读取持久化映射；首次 TTL 才捕获。核心事务自己的可见性时钟仍存在，不能称“无 TTL 零时钟”。[TTL 编码][n-durable]、[核心事务][n-store] |
| 恢复 | 校验保留日志的完整帧、类型及尾部规则，恢复后再交出句柄 | 不跳过已被覆盖的历史 payload 类型验证；那会改变既有损坏检测语义。当前路径允许复用帧缓冲，但仍需完整读取与验证。[恢复][n-journal]、[解码][n-durable] |
| 快照 | 一致状态、完整替代文件、文件同步、原子替换、目录同步和持续目录所有权 | 保留现有全分片锁和显式 checkpoint。临时文件存在不代表提交，不自动提升遗留临时文件。[快照编码][n-durable]、[替换协议][n-journal] |

### 两文件补丁为何没有改变保证

帧格式和 payload 编码不变；每帧仍各算 CRC。向量写只改变这些相同字节如何交给内核，不能替代崩溃原子性。写入循环只推进实际写出的前缀；同步成功后才解除 journal poison、推进完成水位和允许发布。快照仍按“完整写入 → 文件同步 → 同目录 rename → 目录同步”完成。TTL 映射捕获时间后移到首次需要转换时，已过期的新值仍记作删除，不会复活先前版本。[生产差异][n-diff]、[协调器][n-commit]

当前候选已通过独立 **22/22** 系统调用故障场景，包括跨帧短写、第二写入块失败、append sync、快照文件 sync、rename 和目录 sync 失败；并保留原有并发、帧尾截断、完整损坏拒绝及进程终止测试。审阅未发现阻断此次改动的正确性缺陷。它是有限测试与源码证据，不是全部并发交错或物理掉电的形式化证明。[固定审阅][n-audit]、[固定故障结果][n-faults]

## 4. 为什么暂不采用更复杂的替代方案

| 可用方案 | 判断与本轮不实施理由 |
|---|---|
| 更大向量批次 | 可以减少更多写入调用，但不是免费。固定 Linux v6.18 的快速导入数组为八项，超出会分配内核数组；四帧八向量保留这个路径。八帧十六向量是否更快仍需测量；此源码事实不能冒充当前厂商内核的实测分配结果。[内核数组][linux-uio]、[导入实现][linux-iov] |
| 延迟凑批、独立写线程、异步提交 | 可能改善某些并发负载，但仍需等待自己的持久化完成；会新增排队、调度或生命周期处理。已有就绪组提交足以提供无主动等待的同步摊销，暂无证据要求更换它。 |
| 多 WAL / 提前释放业务锁 | 能增加并行机会，却必须额外解决跨日志原子决议、冲突顺序和发布前可见性。Kevy 的独立分片提交反例表明不能仅把日志拆开；本轮不引入另一个协议。[Kevy 跨日志提交][k-all] |
| 流式编码、编码时 CRC、压缩、缓冲复用 | 都可成为局部后续优化，需先确认 CPU、分配或带宽是瓶颈。不得重复执行不可假定纯函数的泛型编码器，也不能把编码失败变为未定义的半帧提交。 |
| 只回放最后版本、增量 TTL 日志 | 可以针对性减少字节或恢复工作，但必须保留历史校验与兼容性要求；继承的 #37 原型采用了不同的串行提交及懒类型恢复，不整体移植。[#37 固定原型][renew] |
| 后台、增量或写时复制快照 | 可以换取更短前台停顿，但会增加版本、内存或并发一致性管理；新文件及目录提交仍不可省。此次先独立测量现有 checkpoint 的暂停、CPU、内存边界和恢复，不替换生命周期协议。 |

这些方案均无须追求原创。是否采用由完整路径收益与额外正确性责任决定，不能仅以代码更复杂或理论并行度更高为理由。

## 5. 外部对照共有的契约与明确不等价的部分

固定对照为 Kevy Embedded **7.0.0**（`e756b61f…`）、Redis **8.12.0**（`215f2e33…`）、Valkey **9.2.1**（`d1a55172…`）。共同工作负载是合法字节值的同步成功写入及所选原子恢复单位。`tx2` 实际为 **Nazo 一次 transaction / 一帧、Kevy 单 shard 的 `atomic`、Redis/Valkey 一个 `MSET`**，是两键盲写；没有用两条独立 SET，也不是任意回调或读改写事务。`MULTI`/`EXEC` 是其他合法工作集可采用的机制，不是本矩阵测量路径。[基准][n-bench]、[Kevy 单分片事务][k-atomic]、[Redis MSET][r-string]、[Valkey MSET][v-string]

Redis/Valkey 使用 `appendonly yes`、`appendfsync always`、`no-appendfsync-on-rewrite no`，本追加阶段禁用自动 rewrite；响应前的 AOF flush/sync 也约束读取响应，不能把它们简化成“只有写 ACK 等待同步”。AOF `always` 的致命写入/同步失败会结束进程。Kevy `Always` 的单键成功路径持锁至同步，但其错误路径会在返回 I/O 错误后允许读到修改值；跨分片 `atomic_all_shards` 已有部分恢复反例，因此只能保留明确标注的成功路径控制，不能称全保证等价。[Redis 响应顺序][r-server]、[Redis AOF][r-aof]、[Valkey 响应顺序][v-server]、[Valkey AOF][v-aof]、[Kevy 写入][k-set]、[固定反例][n-kevy]

完整性契约也不同：Nazo 完整帧 CRC 不符拒绝打开；Kevy 新 V2 为逐 record CRC32C，默认 `Strict` 停止并隔离/截断损坏后缀，旧 V1 没有 record CRC；Redis/Valkey 普通增量 SET/MSET AOF 是 RESP，没有逐命令 checksum，同长度且语法合法的值字节变更可能正常重放。RDB base 的校验不保护后续增量命令。Nazo 保留额外校验，同时不把这一格式差别泛化为外部引擎在所有方面更弱。[Nazo 恢复][n-journal]、[Kevy 格式][k-record]、[Kevy 恢复策略][k-modes]、[Redis AOF][r-aof]、[Valkey AOF][v-aof]、[Redis RDB][r-rdb]、[Valkey RDB][v-rdb]

因此，共同 fault model 要假设操作系统和设备兑现成功同步、已稳定的字节不再静默变更；损坏和截断采用各自明确报告的策略。它不包含所有 schema、位损坏、错误可见性或文件名生命周期的完全等价。测前对初始文件和目录的外部同步只建立初始命名空间，不能修补 Kevy 后续缺少显式目录同步的创建/替换路径。详细矩阵及相应固定源码见 [COMPARABILITY.md](COMPARABILITY.md)。

## 6. 证据能支持哪些最终表述

**可以说：** 已在实际 Linux 内核和磁盘文件系统调用路径验证此最小候选，保留原有保证，故障边界有明确复现证据；完整路径性能必须按冻结 ELF、固定源版本、完整数据校验和独立环境结果陈述。**不能说：** 已证明物理掉电安全、所有引擎完全等价、达到设备无关理论最优，或仅凭调用次数减少已赢得吞吐与 P99.9。[固定故障审阅][n-audit]、[本地环境记录][n-env]

现有环境是虚拟 guest 的真实文件系统，物理介质和宿主机独占性未经证明。`SIGKILL` / `_exit` 不清除操作系统页缓存；真实同步后立即终止能验证特定提交边界，不能替代断电、内核崩溃或控制器丢缓存实验。主基准中的 embedded 是正常 drop/reopen，RESP 是全部确认后 kill/restart；并发中断和故障注入属于独立正确性套件。[基准范围][n-bench-doc]、[故障范围][n-audit]、[Kevy 探针][n-kevy]

报告还应保留以下边界：CPU 包括测试循环及 RESP 客户端与已知服务端；RSS/PSS 是区间端点，`VmHWM` 是进程整个生命周期上限，均不等于维护阶段峰值；闭环服务延迟不是固定到达率 SLO。每轮至少 100,000 个样本是 P99.9 的准入门槛，不是置信度证明。可选 `cpu-clock:u` 只解释用户态 on-CPU 样本，不解释同步睡眠时间。独立 checkpoint 实验目前只覆盖 Nazo，不能据此比较四种引擎完整维护成本。[测量实现][n-bench]、[测量口径][n-bench-doc]、[采样脚本][n-profile]

首轮 CI 在 Valkey `LOADING` 就绪检测处中断，其残缺结果单独保留，不与修复后的重跑拼接。本报告不据此给出性能胜负。替代完整矩阵现已通过独立数值、固定源码归属及正确性 oracle 验收，实际 ELF 本体未随 artifact 归档的边界仍保留。结果包含 CPU 收益和吞吐/尾延迟退步，不支持全局采用；详见 [最终报告](REPORT.zh_CN.md)。[首轮中断记录](evidence/aborted-ci-first-attempt.json)

[n-diff]: https://github.com/nazozero/nazo-state/compare/306d40af3cbf2fa591ddc7735064078ce2000903...64edb1cb2b4b1203873b284272819c745368bd77
[n-journal]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/src/journal.rs
[n-durable]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/src/durable.rs
[n-commit]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/src/commit.rs
[n-store]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/src/store.rs
[n-bench]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/bench/src/main.rs
[n-bench-doc]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/bench/README.md
[n-audit]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/tests/AUDIT_BATCH4.md
[n-faults]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/tests/BATCH4_RESULTS.json
[n-kevy]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/kevy-audit/README.md
[n-env]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/ENVIRONMENT.json
[n-profile]: https://github.com/nazozero/nazo-state/blob/64edb1cb2b4b1203873b284272819c745368bd77/research/persistence-minimum-cost/profile.sh
[k-set]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs
[k-atomic]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic.rs
[k-all]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic_all.rs
[k-record]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/record.rs
[k-modes]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/modes.rs
[r-server]: https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c
[r-aof]: https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c
[r-string]: https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/t_string.c
[r-rdb]: https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/rdb.c
[v-server]: https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c
[v-aof]: https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/aof.c
[v-string]: https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/t_string.c
[v-rdb]: https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/rdb.c
[linux-uio]: https://github.com/torvalds/linux/blob/v6.18/include/uapi/linux/uio.h
[linux-iov]: https://github.com/torvalds/linux/blob/v6.18/lib/iov_iter.c
[renew]: https://github.com/nazozero/nazo-state/commit/1913b57fa0e561acf9b83e95c1f75e26e9434886
[fsync]: https://man7.org/linux/man-pages/man2/fsync.2.html
