# F 独立审查 · 服务候选 49d1cd59

**结论。** 保留 epoll 就绪调度机制，接入错误隔离仍待修复。采用 Sync 连接间 250 µs 轮转和 MULTI/WATCH 入口拒绝。当前候选作为 C 的修复基线；完整 String/TTL 兼容性、原生目录接入与服务生产资格仍有缺口。

固定被审提交 `49d1cd59afd024985e770cdaa101c49a762d3615`，父提交 `48e666153c42611b50ded1d9c625835c86e2167a`，核心基线 `af3f425c13d345e168eddb91dec60ee53baee237`。Rust 1.100.0，Edition 2024，Linux loopback。F 只审查源码和正确性。此前性能、慢连接及 I/O 故障证据归 C，性能复验归 U。本交付只增加审查资料。[C 的检查点](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7312229383) · [C 的最终结果](../75-service/round77/TABLES.md)

## 三项采用决定

| 改动 | F 决定 | 决定依据 |
|---|---|---|
| 水平触发 epoll | 保留就绪调度，接入错误隔离待修 | 事件按槽位合并去重，有本地待办时零超时收集外部事件；先消费当前批次的令牌，再接入新连接复用槽位。缓冲残留可自行续跑，部分帧等待下一次可读。新连接的部分错误仍会结束整个 reactor。 |
| Sync 250 µs | 采用 | 只在完整命令之间检查，仅在可阻塞的泛型实例上启用计时。单次数据库调用、fdatasync、维护和其他连接均可使等待越过预算；同连接 FIFO 与同步后发布继续成立。 |
| MULTI/WATCH | 采用入口拒绝 | 命令在进入事务时返回错误并设置 closing，停止分派该连接后续帧。前序成功命令和回复保留，待发数据尽力排空。Memory、Sync 的真实连接均通过前序回复、关闭、重连后查后缀写缺失三项断言。 |

## 需由 C 处理的四项边界

| 项目和证据等级 | 观察 | 最小修复验收 |
|---|---|---|
| **绝对期限严格比较，实际 TCP 差分** | 同一未来时间 X 先设定、再以 GT 重设。PEXPIREAT 和 EXPIREAT 在 Memory/Sync 四格均有 24/24 次错误返回 1，两种参照在四类比较里均为 0/24。本轮 LT 未见误判。每次以新 Instant 加上 X 与整毫秒墙钟之差，带入各次采样相位。 | 在协议时间单位内保持严格相等与次序。相同 X 的 GT/LT 均为 0，临近的 X±1 ms 可以正确区分；覆盖秒/毫秒等价值与 Sync 重开。添加宽容区间会损失相邻时间的次序。代码见 engine.rs 108–129、248–264。 |
| **多参数 EXISTS 的命令时间，进程内定向验证** | 同键出现两次，第一次真实读取时存活，第二次真实读取时自然过期。固定解析器与命令执行器返回 1；单一命令时刻的结果只能为 0 或 2。夹具只在两次原生读取之间安排一次停顿，未改写键。 | 为整条命令提供一致的可见时刻，或明确收窄多参数支持。将来允许其他写者时还需满足跨键可见性。该夹具证明可达性，没有测量自然出现频率。见 engine.rs 395–402、store.rs 77–80。[夹具](exists_clock.rs) · [收据](exists-clock.txt) |
| **已有原生目录的超限值，源码确认** | 服务能打开同型 DurableStore 旧目录，原生值可以超过服务的 512 KiB 上限。回复编码器向 tx 加入 ERR 后仍返回正常控制流。取走旧值、替换旧值或改期限的命令可在回复遭拒时变更状态。服务自身的有效 SET 不能产生这类超限值。 | 定义旧目录接入条件，或在原子变更决定中先判断旧值能否作为回复。发出超限拒绝时，旧值与期限应可在本进程及重开后核对。认证正常服务生成的数据与认证任意原生目录是两个范围。见 main.rs 369–376、engine.rs 185–208、287–299、385–393 和 resp.rs 153–158。本项没有独立运行收据。 |
| **新连接的接入错误，源码及 Linux 合同确认** | accept 除 Interrupted/WouldBlock 外直接向外返回；Linux 可在这里返回新连接自身的暂态网络错误。针对新 socket 的 epoll 注册失败也直接传播，例如用户级 watch 配额不足。两条分支都可能使已有连接随 serve 退出。前者继承自旧 poll，后者位于新 reactor。 | 隔离单次接入失败并归还预留槽位，资源压力时限制重试，保留 listener/epoll 本身失效时的致命错误。在接入接口用模拟返回值验收既有连接可继续、下次接入可成功、槽位无泄漏。见 reactor.rs 143–165、main.rs 323–337、373–376。此项未制造系统级故障。[Linux accept](https://man7.org/linux/man-pages/man2/accept.2.html) · [epoll_ctl](https://man7.org/linux/man-pages/man2/epoll_ctl.2.html) |

绝对期限对照的每次请求均从新设期限开始，期望由同一整数 X 决定。[Redis PEXPIREAT](https://redis.io/docs/latest/commands/pexpireat/) · [逐格收据](probe.json)

## 连接、资源与持久化合同

- RESP2 数组支持 1–64 个 bulk 参数，每参数至多 512 KiB，每帧至多 1 MiB + 4 KiB。解码器保存偏移；压缩 rx 时同时平移游标及已记录区间，发送期间不保留借用 rx 或核心值的引用。普通 GET 在借用内复制到 tx，guard 在网络发送前释放。普通 SET 复制一份键值并移交核心；GETDEL 取出自有值；GETEX 改期限可以复制原值。[resp.rs](../75-service/src/resp.rs) · [engine.rs](../75-service/src/engine.rs)
- 每轮最多 64 条命令，每次读至多 16 KiB；32 KiB 是加入一个完整回复后才检查的阈值，单连接逻辑 tx 可达 557,066 B。短写按 sent 偏移续发；有待发 tx 时只监听可写，同连接不再读入或执行新命令。已进入本机 TCP 队列的数据可能尚未被客户端读取。FIN 前完整帧维持顺序，不完整帧不产生变更；错误可能使未送达回复丢失。普通命令错误可继续，协议错误、事务入口、QUIT、存储失败会停止后续分派。[连接状态机](../75-service/src/main.rs#L103-L247)
- 上限 1–512 个连接，每轮至多 16 次接入。半帧从首次判定不完整起计时，输出阻塞从最近一次进展起计时。10 s 超时由约 50 ms 的维护轮检查。仍有周期性的槽位扫描、同线程 sweep 和系统调度延迟。Vec 容量、内核队列、KV 数据集和 WAL 各有独立成本。C 的停读记录为服务 PSS 约 138.3 MiB，另有约 241.5 MiB 内核排队载荷；数据集没有总量硬限额。[reactor.rs](../75-service/src/reactor.rs) · [C 的资源收据](../75-service/round77/evidence/boundary-epoll.jsonl)
- 严格 Sync 通过 DurableStore 在分片保护下编码并提交，成功同步后才发布变更。核心出错时，服务把 tx 截回当前命令的起始位置、保留之前的回复、追加 MISCONF 并停止该连接分派。已失败句柄的后续存储访问失败，无存储访问的 PING 可独立响应。未收到 ACK 的完整记录可能在恢复时出现。F 验证正常 Sync 关闭重开。C 的既有收据覆盖 256 条有序回复后 SIGKILL 重开，以及真实同步后注入 EIO；物理掉电未验证。[原生提交路径](../../src/durable.rs#L304-L335) · [日志同步](../../src/journal.rs#L104-L118) · [C 的故障收据](../75-service/round77/evidence/fault-epoll.jsonl)
- 条件 EXPIRE/PERSIST 先 inspect，再调用 set_expiration。当前执行线程独占分派，两步间其他连接和 sweep 不会插入，第二次核心调用会复核键是否仍存活。并发化后，其他写者可能替换成同键的新值，过时条件会误改新值。届时需要在同一决定内完成条件检查与变更，或维持冲突命令串行。仅恢复回复顺序不足以恢复执行顺序。异步完成还需约束待处理数、输入所有权及关闭后完成项的归属。本轮没有引入执行线程池。

## 直接替代的职责与范围

生产基线、父提交、固定候选的核心 src/ 树对象均为 `754bfe0a6207a7a16c17e6db1949bd57eb90d27f`。根 Cargo.toml、Cargo.lock、rust-toolchain.toml、tests/ 同样逐对象相等。根 workspace 只有自身；服务有独立 workspace 并单向依赖核心。默认嵌入式的直接依赖为 hashbrown 和 parking_lot。嵌入式沿用既有泛型存储、原生所有权、TTL、原子操作与可选持久化合同，服务层没有向该路径增加网络、协议序列化或调度工作。服务的普通读写仍需支付协议缓冲与复制成本。[构建输入](source-blobs.txt) · [核心 manifest](../../Cargo.toml) · [服务 manifest](../75-service/Cargo.toml)

| 能力 | 本轮结论 |
|---|---|
| 可用面 | 单库、loopback、RESP2 bulk 数组、二进制空键/空值、独立命令 pipeline。支持 PING/ECHO、String 读写、单键 DEL、GETDEL/GETSET/GETEX、计数器、STRLEN、EXISTS 与 TTL 命令族；精确语义受上表反例限制。 |
| 客户端初始化与拒绝 | SELECT 0 成功；非零库返回错误，连接仍留在当前库。CLIENT SETINFO 只确认两个支持的参数形态。MULTI/WATCH 明确报错关闭。普通未知命令错误没有事务入口的后缀丢弃保证。 |
| 未实现 | Redis 事务、RESP3、通用多键写、其他集合类型、认证/TLS、复制/集群、maxmemory/逐出和服务端 checkpoint/shrink。命令兼容、服务可用性、内存边界及部署持久化合同需要分别满足才能作直接替代声明。 |

小的兼容差异也保留在本轮范围内。重复相同到期单位的 SET 被候选拒绝，而两个参照可接受并用最后一个值。缺失键的 GETEX 若附带无效期限参数，Redis 8.12.0 可先返回 nil，Valkey 9.2.1 与候选先报参数错误。它们与上表的状态一致性问题分别处理。

## 独立回归与复核

Rust 1.100.0 (`0ef1bc386`)、Edition 2024、Linux x86_64，按服务 Cargo.lock 离线 release 构建，未启用 study。候选 ELF SHA-256 为 `38228f1076aa7896f7f535137489c2f63595126f2607006bbf5ba22e452bfbdd`。Redis 8.12.0 与 Valkey 9.2.1 对照 ELF 分别为 `c327d27f2655255a3678921a92b0c66bde8ebc53dd009230654bd94aff00ffac`、`8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937`。两侧 db.c、expire.c、t_string.c 已对照 C 固定版本的 Git blob。F 的构建仅用于功能审查。

`probe.json` 记录两种部署的二进制/空值、分段输入、140 个 ECHO 跨轮转后半关闭的回复顺序、MULTI/WATCH/QUIT 后缀丢弃、NX/PERSIST，以及 Sync 重开。所有正常路径断言通过。绝对期限的错误次数逐格列出。夹具收据覆盖多参数 EXISTS 的时间一致性。本轮没有复跑 C 的性能矩阵和压力面板，也没有引入 P/T/S 的候选。

从仓库根执行正常连接回归，R 和 V 为固定版本的可执行文件。探针同时记录候选的兼容差异；进程成功退出代表收据完整，差异数见 JSON。

```sh
d=research/75-service
cargo +1.100.0 build --release --locked --bin nazo-service-research --manifest-path "$d/Cargo.toml"
python3 research/42-service-review/probe.py --root . --candidate "$d/target/release/nazo-service-research" --redis "$R" --valkey "$V"
```

进程内 EXISTS 夹具可作为服务临时 Cargo example 运行，在独立检出中设置 `NAZO_SERVICE_SRC` 为该检出的 `research/75-service/src` 绝对路径并将本目录的 `exists_clock.rs` 置入该服务的 examples/。运行 `cargo +1.100.0 run --release --locked --manifest-path research/75-service/Cargo.toml --example exists_clock`。夹具断言固定候选的实际反例。
