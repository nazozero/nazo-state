# V 对 G1 动态原子修改与服务接入的独立裁决

既有 V 在 #77 对两个新对象作增量验收。原生 Memory 的拥有型批量替换和删除通过有界功能门。Sync 对可依历史顺序重建的值通过本轮数据完整性检查，合法独占资源仍有一条已确认历史无法重开。限定 Linux 回环 RESP2 字节服务的 MSET、多键 DEL 在 Memory 和 Sync 两种模式通过功能门。F 与 C 的默认晋级均暂缓。原 #76、V 的原 Checkpoint 与 U 最终 Stock 补签使用原身份和原验收流程。

## 源码和实际构建

| 对象 | 固定提交 | 能证明的身份 |
|---|---|---|
| F 原生，Draft PR #83 | `c0e4b1f21f1eb214c9b0a956e886fdca0f468d61` | 直接父 `ed12cff7f682729ae020bfb4974e022b6c8030c6`，tree `728260d52c519299f9ed5c2f1de06ee32a287cb3`，137 项清单全部匹配 |
| C 服务，#82 | `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63` | 直接父是上述 F，tree `1f9235205e413e8b4a4ac539a1f8f5a77a0c9d0e`。差异仅为 engine.rs、engine_tests.rs、resp.rs、tests/tcp.rs |
| C 清单与证据 | `556fae46c7b09687ffa3b601453de0dc793d1991`、`8529bbace6ad1b7e3a16c861f1477c2ae316d866` | 原服务提交沿用 F 清单而有四项旧摘要。556f 只改清单，新清单全部 137 项逐字节匹配 726d。8529 相对 726d 的原有路径只改 .gitattributes、README 和清单，新增 69 个文档或证据路径 |

V 从两个干净的 detached checkout 分别作 locked、offline、release 构建。Rust 1.100.0、Edition 2024。两者根 Cargo.lock SHA-256 都是 `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`，acceptance/Cargo.lock 都是 `48daf4e1c457ac1ca3870fde4b193ee7eef2a1268ab0d1c6b48c34d63c24f5d7`。V 的服务 ELF SHA-256 是 `76535ca1bfbdee9b0421121cfce4ca859cbb0ef49531810789b59a5fe8069424`，每次启动与 /proc/pid/exe 对核。V 的功能 ELF 与作者的计时 ELF 分别登记。上游三次成功 CI 的实际 head 依次为 c0e4、556f、8529。初次并行编译遭 SIGKILL，限制到单个 Cargo 编译任务后两个冻结版本均成功。F 全量测试最终 109 通过、6 个标记 ignored 的子进程或专用入口，C 12 通过。父测试和专用故障驱动另有执行记录，计数不相加。[身份](identity.json) · [上游树核验](upstream-tree.json) · [F 完整回归](f-serial-full.log) · [C 完整回归](c-serial.log) · [F CI](https://github.com/nazozero/nazo-state/actions/runs/46712096763) · [清单 CI](https://github.com/nazozero/nazo-state/actions/runs/46712566253) · [证据 CI](https://github.com/nazozero/nazo-state/actions/runs/46714641232)

## 原生与持久化

- V 对四种同哈希、按 Eq 区分的非 Clone 键穷举了长度 0–5 的全部 1,365 个序列，每个序列分别运行替换及删除。检查最后一个重复值及堆地址、命中键清 TTL、未触及键保留期限、过期驻留清理、按不同活键计数，再查 64/65 个原始位置界限。穷举期间 14,694 个值全数析构。另用旧值 Drop 阻塞替换或删除，在方法仍未返回时，独立读者已能读到整个新态。[V 调用方](native.rs) · [运行收据](native-results.txt)
- 源码按原始位置检查上限，在锁外按完整 Hash/Eq 归并，按分片号递增取得所有写锁。替换先预留容量并修正迁移后的 bucket，再提交；发布先覆盖原有项，再插入新项。删除在所有锁已持有时取一个 Instant，暂存完整 Record，失败或 unwind 以缓存哈希恢复。成功路径先释放写锁，再析构退休对象。公共调用继续移动 K/V，受作用域限制的借用读与既有 FnOnce 回调接口保持原形。F 新增接口没有把网络、RESP、连接调度或异步运行时引入默认 crate。C 通过独立服务 crate 的 path 依赖选择 fixed-clock。[核心批操作](https://github.com/nazozero/nazo-state/blob/c0e4b1f21f1eb214c9b0a956e886fdca0f468d61/src/store/batch.rs) · [实际依赖树](identity.json)
- 非空合法批次沿用一个带校验和的事务帧，Put 仅含去重后末值，Delete 包括缺失与过期键。既有票据要等所覆盖的 WAL 同步成功才允许发布；写或同步错误使 journal 进入故障态。健康空输入不写帧，故障句柄拒绝空操作。checkpoint 持全分片锁写替换文件、同步文件、rename、同步目录。打开既有 WAL 按帧读取并处理残尾。独立运行了冻结回归中的错误、panic、编解码、完整重开与 ACK 检查。复跑 F 的 12 个 ext4 原生故障驱动用例，并注入父目录 fsync EIO，实测顺序为首次错误、重试真实同步成功、ACK。[12 项 WAL 收据](f-syscalls.json) · [目录顺序](directory-results.txt) · [持久入口](https://github.com/nazozero/nazo-state/blob/c0e4b1f21f1eb214c9b0a956e886fdca0f468d61/src/durable.rs)
- 独立编译并重跑 F 的 Eq unwind 和 Sync 并发夹具。第二个驻留键 Eq panic 后，两项原值和原期限均恢复，两个输入析构时另一线程可读取。两个分片布局共 8,192 次动态读取无混代。自由竞争段单分片看到 285 次有值、3,811 次空，跨分片本次 4,096 次均为空。另有确定性门控分别让竞争读者跨越替换和删除并核对结果。实际分布限制自由竞争段单独能支持的结论。[独立执行日志](f-extra.log)

### 通用 Sync 发布阻断

V 自写公共 API 复现使用一个非 Clone 值持有一个真实 OS 文件独占锁。从空库发出重复键批量替换并取得 ACK，赢家占用 first 和 second；另一个输入 loser 已释放。仅以该批次退出可重开，两个赢家各构造一次。另一正控批量删除两项并获 ACK，再按交换后的键重新取得两把资源并获 ACK，重放得到交换后的两项。两种情况下均无 loser 构造。

失败序列只需在初次批量替换 ACK 后对 first 的键执行普通 TTL 续期，取得第二个 ACK 并正常退出。独立进程先证实两把 OS 锁都可获取。随后 fresh open 构造 first、second、再构造 first，第三次因旧实例持锁返回 WouldBlock，外层 open 返回 InvalidData。续期后先取得 checkpoint ACK 的对照可重开。影响是此类合法值的已确认历史无法恢复，无需故障注入。该行为属于 #76 已有的通用恢复限制，G1 批量写入可到达它。单次批量确认对字节值的恢复结论独立成立。解除阻断的验收判据是原历史无需额外 checkpoint 即可重开、对象各自可用、精确期限在恢复后仍有效，并保留既有合法解码顺序合同。[最小调用方](resource.rs) · [分进程运行器](run-resource.py) · [四组完整输出](resource-results.txt)

## 服务语义、ACK 与恢复

MSET 支持 1–31 对，最后一个重复键生效并清除 TTL。DEL 支持 1–63 键，单键仍走原路径，多键交给原子核心；计数针对同一时刻的不同活键。服务保持原 RESP2 64 参数上限及原帧边界，校验成对后才构造批量输入。两种模式均检查空串、二进制键值、半对、超限拒绝无副作用、顺序、重复及全缺失；Sync 的拒绝同时检查了 WAL 字节摘要。

- V 的三条读连接与一条写连接在两种模式各取得 960 份含重复位置的 17 槽快照。每种模式 96 代替换、32 次整批删除，1,920 份快照都是整代或全空。Sync 重启后逐项核对 49 个位置。故意拆开单键修改的负控确实读到混代。16 键设置同一绝对期限，Memory/Sync 各 9 个期限前、边界附近或期限后时序，返回只出现 0、16。Sync 检查每次 WAL 仅增加一帧，17 个不同声明键各有一个墓碑，包括缺失键。[并发与故障运行](wire-results.json) · [共同期限](expiry-results.json)
- V 在慢连接保有实际内核发送积压时接入新连接，四个 Memory/Sync × 排空/断开用例都能读到旧态。排空后按顺序得到 MSET、DEL 的确认和新态；在后缀前断开则保留旧态。Sync 两种结局均另开进程复核。[V 背压收据](peer-results.json)
- MSET 和多键 DEL 各测下表五个 ext4 窗口。V 核对旧 WAL 前缀、帧数、CRC、每个最终操作及 TTL、未触及键、依赖后缀是否执行、重开后是否可写。错误注入选中该进程的 WAL inode。下表的杀进程均由独立调用方执行。[TCP 驱动](wire.py) · [系统调用门](wire_gate.c) · [逐格数据](wire-results.json)

| 窗口 | 客户端观测 | 两种命令各自的重开结果 |
|---|---|---|
| 真写部分载荷，后续写返回 ENOSPC | MISCONF 后 EOF，依赖后缀未执行 | 完整旧态，尾部截回完整帧 |
| 真实 fdatasync 成功，随后报告 EIO | MISCONF 后 EOF，依赖后缀未执行 | 完整未确认新态 |
| 暂停于 fdatasync 之前，SIGKILL | 暂停时套接字无 ACK | 本机两例均得完整新态；该切点允许完整旧态或新态 |
| 真实同步成功但尚未返回时 SIGKILL | 暂停时无 ACK | 完整未确认新态 |
| 同步前暂挂再放行，读完 ACK 后杀进程 | 放行前无 ACK，放行后取得 ACK，同连接后续读见完整新态 | 已确认新态完整恢复 |

## 性能证据与采用

V 读取 F 的计划、原始直方图和 Sync 原始输出及 C 的固定计划、进程摘要、逐对表和同步控制。未启动性能矩阵。F 的 324 个 Memory 进程对应九格、六对、三种独立观察方式。逐进程核验工作数、键位置、checksum、分配/操作、合格延迟样本，复算 99 行配对指标。F Sync 有 24 个进程，49,152 个批次，每臂 2,048 笔，P99 可报告，P99.9 留空。C 的 228 个 TCP 进程逐项对计划和双方 ELF，330 行指标重新计算每轮方向、中位数与范围。按每个计时进程、每个相关角色核 P99.9 至少 100,000 个观察，pipeline 取整批时延。C 发布了每进程摘要和原始输出摘要哈希；在此证据树可复算逐对值，未据此宣称逐请求重算 C 的分位数。[V 的复算程序](reduce.py) · [复算收据](performance.json)

| 面板 | 成本证据及裁决依据 |
|---|---|
| F Memory，同义静态双键 → 动态双键 | 动态/静态替换吞吐 0.7841、CPU/op 1.2772、分配 1→5；删除 0.7780、1.2878、分配 2→4。两格 CPU 均 6/6 不利。比较包含调用方创建并移入 Vec 的成本。普通 GET 对原生父基线 0.8606 / 1.1627，4/6 不利。普通消费者代码段相同，原因未定位。保留功能，暂缓默认采用。 |
| F Sync | 双键删除 P99 为 1.1804×，六对中四对不利。真实同步调用与命令级原子性分别核定。 |
| C 新命令对 Redis 8.12.0 / Valkey 9.2.1 | 每条测量 MSET 覆盖两个值；成功 DEL 从 208,192 个预填键开始，热身与测量目标分离，每条确实删除两个键，分母仍是一条请求。六百万测量请求涵盖两命令、各臂及两观察组。吞吐和总 CPU/op 有利，MSET P95 为 1.1429/1.1329，DEL 为 1.1601/1.1768，四格各 5/5 不利。DEL 总 PSS 1.0854/1.1896，服务端中位 41.88/35.23/28.19 MiB。首个 DEL 生命周期与进度汇总重叠，原轮保留；归因尚缺分配器证据。暂缓默认晋级。 |
| C 直接父、累计与同步 | 直接父六个普通负载各六对，七项主指标中位未越预设线，单键 DEL P99.9 最差约 1.256×。另配对 ce961375 的累计 GET64，全计时 P99.9 最差约 1.132×，保留 #81 历史负例。36 个非计时 Sync/AOF always 控制各改 32 个键，16 条双键命令对应 16 次 fdatasync，拆成 32 次确认则是 32 次调用。拆分改变原子边界，调用数测试不能推导跨引擎的故障语义。 |

作者的客户端对照和 CI 有各自的身份。V 的独立服务探针通过真实 RESP2 套接字执行。证据范围是 Linux x86_64 和本次 guest ext4 的应用可见错误、系统调用顺序、进程终止与重开；并发观察和有限枚举没有给出全部调度的形式化证明。设备断电、控制器易失缓存、其他文件系统及跨机复制未实测。研究增量没有引入普通命令线程池、持久化 I/O 隔离、依赖命令共享确认或异步持久化。服务仍缺 RESP3、网络事务、常见集合类型、脚本、Redis 数据迁移、TLS/ACL、复制及故障转移。G1 只给上述原生操作和限定字节命令的功能判定；Redis、Valkey、Kevy Embedded 的全面替代资格仍未成立。[复现入口](REPRODUCE.md) · [F 证据包](https://github.com/nazozero/nazo-state/tree/284f1bad69a230b2be27b42e7272f3d406a1f60e/docs/convergence/21001/receipts) · [C 证据包](https://github.com/nazozero/nazo-state/tree/8529bbace6ad1b7e3a16c861f1477c2ae316d866/research/atomic-wire)
