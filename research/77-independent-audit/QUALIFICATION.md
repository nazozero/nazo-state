# 冻结生产候选的发布裁决

本裁决只适用于 F 的 [Draft PR #76](https://github.com/nazozero/nazo-state/pull/76) 提交 `ce9613752e4dcde5eaca050302e612e53300a7e2`。比较基线分别为原生 af3f425 和服务 fc14d56a。判据取自冻结的 [INTEGRATION.md](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/docs/convergence/INTEGRATION.md)、[HANDOFF.md](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/docs/convergence/HANDOFF.md) 及 [criteria.json](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/acceptance/criteria.json)。完整候选的通用发布资格被持久化反例阻断。性能改善不能解除该阻断。

| 范围 | 裁决及适用条件 |
|---|---|
| 原生嵌入式 Memory | **已声明 API 的正确性与架构通过。** 保留所有权、借用、非 Clone、Hash/Eq、FnOnce、有限键原子性和到期可见性。在用户遵守稳定 Hash/Eq、禁止回调重入、外部副作用不回滚等合同的前提下，具备该限定范围的功能发布资格。 |
| 原生嵌入式 Sync | **通用发布拒绝。** schema 与编码均有效的排他资源值，在一次到期时间更新和两次成功确认后，正常关机仍可永久卡在现有 WAL 的第二次对象构造。已测字节与可并存历史值的有限场景，可单列；本审计没有替项目收窄公共类型合同。 |
| 独立服务 | **限定字节服务的行为验收通过。** Linux 回环、可信端口访问与目录、单库、二进制 RESP2 数组、规定命令和限制是放行范围。采用字节值，因此不触发排他对象重建。普通 Redis/Valkey CLI 访问有对照；两者的 --pipe 批导入、重复选项及部分错误优先级有实际不兼容。运维准入和容量目标应按同配置、同负载证据裁决。 |
| 性能声称 | **拒绝“无回退”、全面性能优越或完整竞品替代。** 存在有资格的五对、六对反例。每个面板的分母、配对、无资格与不利重复分别复核；判据要求每种角色至少 100,000 样本方可报 P99.9、每正式格至少五进程。特殊资源诊断和单次一小时轨迹各自单列。 |
| 完整性与剩余风险 | 原生及服务各有不同的受验面。Redis、Valkey 和 Kevy Embedded 的完整替代资格均未成立。候选未实现的数据类型、协议、持久化迁移、安全、运维与 HA 能力见下文。 |

## 可重现的放行阻断与兼容边界

| 情形 | 观察与验收判据 |
|---|---|
| 合法排他对象冷启动 | 用非 Clone 值独占一个文件锁，编码只写路径，解码重新取锁。一次 insert ACK、一次只改 TTL 的 ACK，干净退出后由新进程打开；第二帧解码报 WouldBlock，open 返回 InvalidData。单 Put 或在续期后做 checkpoint 可成功。续期前 checkpoint、续期后追加 Delete 均不能确保打开。验收要求每个已确认前缀在新进程恢复最终值和期限或最终缺失，释放资源，同时继续拒绝损坏帧并支持既有 WAL。完整步骤与逐帧 CRC 见[持久化报告](durability/REPORT.md)。 |
| 已确认故障后的在途用户写回调 | 已过初次健康检查的 update/transaction 在其他线程令 handle 失败后，仍可能执行一次外部用户回调才返回 Err。普通和动态读控制均抑制回调，原 WAL 和重开状态正确。若要承诺抑制这类写回调，应在同一屏障下得到回调数 0、WAL 及恢复值不变。原公共合同把外部副作用排除在事务回滚之外。[原生源与控制](native/REPORT.md) |
| 官方客户端的导入退出码 | 两个官方 CLI 各自对 Nazo Memory/Sync 的三条合法请求依次写入 7、加 5、读取。结束哨兵前的额外 CRLF 触发协议错误，CLI 退出 1；另起连接读到 12。相同客户端对原生 Redis/Valkey 退出 0，回复 3、错误 0。仅靠进程退出码重试整个批次会重复已经执行的业务。放宽兼容范围的判据是两个 CLI 的退出码、响应数、错误数及最终状态全相符。[实测记录](service/CLIENTS.md) |
| 选项与错误优先级 | 对重复 PX、重复 PERSIST、缺失键加非法 GETEX 期限，比较完整回复与最终键状态。Nazo 的前两项拒绝，Redis、Valkey 接受；最后一项 Nazo 与 Valkey 报错，Redis 回复 nil。发布兼容声明需要明确目标版本与期望结果。[逐命令对照](service/REPORT.md) |

## 证据类型与适用边界

- **实际执行**。冻结身份、全套编译和测试、借用逃逸编译负控、强行哈希碰撞、真实文件锁、TCP 客户端、目录同步出错重试、SIGKILL 和 EIO 故障控制均有命令与收据。独立四引擎、三个 ACK 切点各 12 项全通过；V 和 U 各自一次，不合并为 24 个独立合同。每次分别从原始账本复核 17,484 条确认与 384 个恢复位置。每个切口都出现一笔额外完整的未确认版本，在预定单写者界内。[独立跨引擎收据](gates/cross-engine/verified.json) · [U 的独立复算](gates/cross-engine/u-verified.json)
- **源码审查**。根内存库正常依赖为 hashbrown、parking_lot 及其平台依赖；协议、epoll、网络调度在独立服务 crate。持久化 WAL、分片到提交器的单向锁序、按票号同步后发布、临时快照同步和目录同步，均可定位到冻结源码。服务同连接依次执行，在第一条存储失败后发送 MISCONF 并关闭。普通线程池、持久化 I/O 隔离、同连接后缀共享一次决定、异步持久化确认及其他未晋级方案保持在研究分支。[采用清单](identity/ADOPTION.md) · [WAL 与票据的逐阶段核对](durability/ORDERING.md)
- **有限模型与实验**。192 组真实并发历史由顺序规范搜索检验，含撕裂事务、过时读取负控。23,669 组借用快照有独立位置/对象 oracle。没有覆盖所有调度、弱内存、用户自定义 Hash/Eq/析构器或所有失败时序的形式证明。[原生验收](native/REPORT.md)
- **环境**。实际故障试验涵盖 Linux 来宾、真实文件接口与进程退出；跨引擎 ACK 来自带 nobarrier、data=writeback 的 ext4。设备突然掉电、控制器缓存、不可见宿主竞争与配额、内核及物理设备的真实写回故障仍需相应环境。固定 RustSec 快照的版本核对不覆盖后来公告或未知漏洞。[构建与数据库身份](identity/verified.json) · [ACK 运行](https://github.com/nazozero/nazo-state/actions/runs/46689634924)

## 未实现能力和运维条件

当前服务未实现 MGET/MSET、多键 DEL、SCAN、高级数据类型、Pub/Sub、脚本、网络事务、RESP3、RDB/AOF 导入导出、周期或异步持久确认、远程 checkpoint、全局数据集 maxmemory/淘汰、ACL/AUTH、TLS、复制、故障转移及集群。原生事务不能替网络客户端提供 MULTI/WATCH。单线程内联 reactor 的 250 µs 检查在命令之间，长时间的同步写或 sweep 可使其余连接和维护计时器一起等待。每连接上限不限制数据集或内核缓冲。绝对期限在一次运行中按固定映射执行，重启重新采墙钟；对新进程将墙钟后移一小时，已 sweep 且驻留为零的旧 Put 在原生和 TCP GET 中再次可见；成功 checkpoint 对照持续缺失。[四组实测](durability/rollback/REPORT.md)。[冻结能力清单](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/docs/convergence/INTEGRATION.md)

## 2026-12-02 最终 Stock 签署

U final `fff6756337cc5f4d91c8997403ef7134c0d4d9d7` 已固定。V 签收证据不完整结案：1,274 计划中 66 个有效终态、1 个仅有启动、1,207 个两者皆无。缺终态 1,208，实际物理终态未知；Stock 合格五对指标 0。五项发布裁决不变，原生通用 Sync 及全面无回退、优越、替代声称仍拒绝。[最终报告](REPORT.md) · [独立收据](performance/stock/final-signoff.json)。
