# HANDOFF · Nazo-State 最小可靠性合同

2026-12-02（北京时间）。对象为独立合同研究。交给 F 的是可实现的语义，交给 U/V 的是可判真假的门槛。没有修改生产仓库、默认行为或公共 API，也没有签发候选工程通过。

## 恢复本轮工作

1. 阅读同目录的 `RELIABILITY-CONTRACT.zh-CN.md`。第 1–3 节给出能力、状态和屏障，第 4–5 节给出错误、恢复与退休，第 6 节的 V1–V10 是独立验收表，第 7–8 节固定竞品与采用范围。
2. 核对远程 main 与候选 SHA。若已经变化，只核查影响下列合同的增量。研究起始与交付时 GitHub main 均为 `5498d2ee9c779de99644a19342225681ce82d7e4`。[生产提交](https://github.com/nazozero/nazo-state/commit/5498d2ee9c779de99644a19342225681ce82d7e4)
3. 标准 Python 3 运行 `python3 prefix_oracle.py`。三笔 Write 中，A 原子写 x/y，B 读取已发布的 A 后写 b，C 独立写 c；两个屏障各捕获一次已准入队尾。检查器枚举 10,507 个可达状态、32,276 条有向转换、23,555 个“状态 × 允许崩溃切点”配对。错误变体在仅同步至 1 时也确认目标 2，恢复缺 c；正控在已写至 2 后同步，两屏障都可成功。它还给出独立事务早 ACK、依赖者早于先驱调用者收到 ACK 的轨迹。模型假设整帧、单一 I/O 所有者、健康设备和后缀丢失，不模拟字节 I/O、分片锁实现、checkpoint、设备故障或系统调度概率。

## 给下一位的决定

**F** 复用 NZSTATE1、原提交顺序、原生多键发布与 checkpoint。新能力只需覆盖 W→V→成功，以及主动稳定固定前缀。保留旧的 D→V→成功。以同一打开实例作用域捕获目标；同一实例内的 checkpoint 可以更换 inode，目标的逻辑身份仍有效。重点先查现有全分片 checkpoint 假设 journal 空闲的条件，与不持分片锁的屏障是否相容。上游接口选名、是否公开票据和编码复用方式仍由工程与产品决定。[票据与 checkpoint 断言](https://github.com/nazozero/nazo-state/blob/5498d2ee9c779de99644a19342225681ce82d7e4/src/commit.rs#L40-L95)

**V** 优先运行 V1/V5/V7。它们分别能证伪“只等回包却提前发布”“按同步完成时队尾误发确认”“在退休 fd 上同步却宣布新代稳定”。随后完成逐阶段错误与恢复门，特别是非零 d 后的弱后缀、目录同步错误、第一次修短尾后新写再开，以及另一分片首错令已发布操作最后返回 Err 的交错。对有效输入的拒开记可用性失败；对完整坏帧的拒开记完整性通过并单列不可用。故障后排查时只在副本上首次打开。

**U** 比较同一事务和同一可见/确认事件。分别记录 Write 返回，应用做完 N 笔后一次屏障的摊销和等待，以及每次 Sync 返回。若宣称 CPU 或尾延迟改进，计入自然合批、并发、排空、实际完成工作量；不把正常 checkpoint/open 的同步归为每笔 Write。Memory 与旧 Sync 保留现有非回归门，竞品对照严格按合同第 7 节。此处没有要求重跑历史全矩阵。

## 证据索引

| 对象 | 继承事项及证据边界 |
|---|---|
| 两份输入 | 《运行状态需要何种可靠性》确立业务权威来源、W/V/D 分界和竞品观测。《最新有效状态、原子替换与空间复用》保留旧表示至替代内容可达且稳定的约束、旧帧复活及 G3 的限制。会话链接未能直接读取，两附件与固定 GitHub 原件构成本轮输入。附件 SHA-256 分别为 `11d13020f2eca03354ca18ff74f280803703944bf4d6c264ba491b836878a199`、`b792015f5a97f61bba661cedc7d3e2eecc02a47600b06ebf2283b20aeb27b00d`。 |
| 生产 main | 原队列的 next_ticket 在准入时分配，整批同步成功才完成。分片发布和 ACK 不要求按票序。生产 checkpoint 同步临时文件后 rename，再同步目录并换 fd。生产逐帧校验/解码，仅截可识别短尾；open 最后同步文件与目录。[提交器](https://github.com/nazozero/nazo-state/blob/5498d2ee9c779de99644a19342225681ce82d7e4/src/commit.rs#L40-L142) · [journal](https://github.com/nazozero/nazo-state/blob/5498d2ee9c779de99644a19342225681ce82d7e4/src/journal.rs#L98-L222) |
| #49 | A→B 依赖跨流独立落盘可恢复成旧 A、新 B。合法 569 B 同像又证明无法从现有业务字节辨出局部取像重影与两次真实构造；错误、资源生命期和外部效果可能不同。[跨流证据](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7331737121) · [泛型同像](https://github.com/nazozero/nazo-state/blob/583b0d227f1afd704e3007b7d4437b9366da99a4/research/49-generic-recovery-boundary/README.md) |
| #69 | Draft 头 `05972e0732ecd1a3b36aff8f5637c753fd45bc6e`；A2 源码 `5729c1784b0f0784243f1eed4b6b7be11565305c` 与实测 `7d7c39bd55708e81141c93fc29c9494973ffaa5e` 同树。旧 Accepted 允许先发布；旧 wait_written 证明写出，旧 barrier 返回 receipt 后仍需等待 durable。A1 三个 Async SIGKILL 实丢 28、193、42 笔连续后缀，三个 Write 切点均保住外部见证写。A2 四例 9,188 个完整外部 ACK、9,192 笔恢复，四例 D 均为 0，均无实际非空半尾。没有据此取得新发布顺序、非零稳定前缀或断电资格。未传输的大归档沿用原证据缺口。[候选与来源](https://github.com/nazozero/nazo-state/pull/69) · [合同与实验](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/REPORT.zh_CN.md#L188-L225) |
| #74 | 空间已分配不能证明帧有效或已提交。真实 EOF 的短尾、完整坏 CRC、可解析旧帧是不同故障。整段已确认尾及所有见证若同时消失，文件与“从未写过”的历史不可区分。[原件](https://github.com/nazozero/nazo-state/blob/5ea1751e3d12f8586715b9bc8f372d455ec0ca72/research/74-wal-extents/evidence/RESULTS.md) · [故障边界](https://github.com/nazozero/nazo-state/blob/088a77c1b7505bc45e9fddb1e18a7cb41bc1edb3/research/74-local-durability/evidence/RESULTS.md) |
| #75 | 有序服务首条真实结果决定后继准入，真实同步成功与成功后上报 EIO 可产生同像 WAL；预写后继破坏首错抑制，同 pipeline 不同键也一样。独立就绪事务的自然合批仍成立。[物理反例](https://github.com/nazozero/nazo-state/blob/d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a/research/75-service/round80/README.md) |
| #78 | 另一分片首错后，已准入回调可能继续；受支持路径保留锁外释放。合法解码器可分别要求旧值先析构、或一直存活到新值构造；仅写期限也会改变 Serde 错误和对象身份。[冻结结论](https://github.com/nazozero/nazo-state/blob/9504b52c918180ba8224de4e7213138f07dd428e/research/c-next/README.md) |
| #90 | 开放且未合并 Draft，`2ead29eb44ba82f2e9dcf724bf62a4658664c565`；正式测量对象 `793dddd0ec913965f89909470ccd2a28c7904d4c`。单路索引 AOF v2 对最终有效 V 定位后构造、特定非 Clone 独占资源控制通过；新库独立格式，未授予既有 WAL 迁移、历史类型兼容或通用 G3。原测 ELF 与冻结源码分别计。[PR](https://github.com/nazozero/nazo-state/pull/90) · [冻结审计](https://github.com/nazozero/nazo-state/blob/2ead29eb44ba82f2e9dcf724bf62a4658664c565/research/durability-final-audit/README.md) |

## 尚待签收

本轮新执行的工作为有限状态检查及固定源码复核。实际候选须给出 W 前不可见、主动屏障、非零稳定前缀、首错、换代和非回归的收据。诚实同步与命名、健康存储、可恢复对象和可信时钟是明确前提。对足长坏尾自动恢复、单卷丢失/回滚、任意外部资源和真实拉电无新增认证。若要求开放任意旧票等待、跨实例承诺、硬 RPO 或坏尾仍自动可用，需另行确定业务承诺。其余工作到工程签收门为止。
