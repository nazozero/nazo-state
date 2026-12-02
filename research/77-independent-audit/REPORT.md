# Nazo-State 完整生产候选独立验收报告

**冻结提交 ce9613752e4dcde5eaca050302e612e53300a7e2 的完整通用发布不通过。** 原生 Memory 和限定 Linux 回环字节服务分别通过各自功能验收；通用原生 Sync 有两次已确认操作后无法正常重开的实证。已有足够配对重复的性能回退，不能签署全面无回退、全面优越或完整竞品替代。V 在此固定发布裁决。U 原始正式矩阵已按证据不完整正式结案；V 已独立签收最终证据，不签署完整矩阵合格。

[独立审计 #77](https://github.com/nazozero/nazo-state/issues/77) · [主事项 #42](https://github.com/nazozero/nazo-state/issues/42) · [冻结 Draft #76](https://github.com/nazozero/nazo-state/pull/76) · [U 对接 #51](https://github.com/nazozero/nazo-state/issues/51)

## 身份与独立复建

| 项目 | 已核身份 |
|---|---|
| Commit / tree | ce9613752e4dcde5eaca050302e612e53300a7e2 / fe2861e3d4b7f3bc3c40deecf1aa9a2a5d17338b |
| 直接父提交 | af3f425c13d345e168eddb91dec60ee53baee237 |
| 清单 | 130/130 项通过，清单 SHA-256 为 8235451b8ba0bfc04b41f104421c16cefb4a236e0ec1db62c23ee90f6b078d99。另核 F 的 15 项构建输入。 |
| 根 Cargo.lock | 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02 |
| 验收 Cargo.lock | 48daf4e1c457ac1ca3870fde4b193ee7eef2a1268ab0d1c6b48c34d63c24f5d7 |
| 工具链 | rustc 1.100.0，0ef1bc386059596dada8fb65b50425aab2ea637a，Edition 2024，x86_64 Linux |
| 实际服务 ELF | F 完整文件 0fbfb64d49ff…，V 两份分别为 2d3f644281d7…、4087f304778e…。三者 424,416 字节的可执行 PT_LOAD 逐字节相同，SHA-256 为 c6a92288d84e738abf522ddd8fce141dd39b5cb1a04b000ceaf377bd3e6c1b5a。历史数据分别按实际 ELF 归属。 |
| 变更范围 | 审计分支保存报告、收据、外部驱动与单独的 CI 工作流。冻结生产源码、Cargo manifest 及锁文件未经修改。PR #76 保持 open/draft，未合并 main。 |

[完整身份与逐段散列](identity/verified.json) · [PR 和审计分支差异](identity/branch-scope.json) · [采用及排除清单](identity/ADOPTION.md)

## 五项裁决

| 项目 | 裁决 |
|---|---|
| 原生嵌入式 | **Memory 限合同功能放行；通用 Sync 拒绝。** 非 Clone 值独占文件锁，插入成功，只改 TTL 再获确认。正常退出后重开，WAL 两帧完整、CRC 正确。第二次反序列化试图获取由上一帧对象仍持有的同一把锁，返回 InvalidData。续期后完成 checkpoint 是成功的正控。若维持通用合同，放行条件是每个已确认前缀能重建正确值和期限、尾随删除能恢复为空，并保持既有 WAL 兼容。[独立最小复现与判据](durability/REPORT.md) |
| 独立服务 | **Linux 回环、可信目录、单库、规范 RESP2 数组、文档命令子集放行。** 字节值不触发上述反例。已核连接顺序、重复键 EXISTS 的单一可见时刻、精确绝对期限、超限返回旧值前拒绝、慢读背压、接入失败隔离、同步后 ACK 及错误后缀抑制。官方 redis-cli/valkey-cli 的普通操作通过，二者的 --pipe 都在三条业务命令已生效后退出 1；三组重复选项及错误优先级有明确差异。[服务报告](service/REPORT.md) · [官方 CLI 复现与判据](service/CLIENTS.md) |
| 性能证据 | **已固定的分项可按其合同使用，全面无回退与全面优越性拒绝。** 65,536 键、4 调用者 GET 对 af3 的吞吐比 0.842，CPU/op 比 1.216；对 Kevy 为 0.903 与 1.162。Memory 120,000/s 在三方零拒绝时，读/写 P99.9 分别是 Redis 的 1.191/1.234、Valkey 的 1.457/1.415，两组 P99 均更低。另有封闭式混合负载的吞吐/CPU 优势。所有比值先轮内配对，再按同角色合格样本汇总。[逐合同证据裁决](performance/READOUT.md) |
| 未实现功能 | MGET/MSET、多键 DEL、SCAN、复杂数据类型、Pub/Sub、脚本、网络事务、RESP3、RDB/AOF 迁移、异步持久确认、全局 maxmemory/淘汰、AUTH/ACL、TLS、复制、故障转移、集群等仍缺。**Redis、Valkey 和 Kevy Embedded 完整替代资格均不成立。** [功能边界](QUALIFICATION.md) |
| 剩余风险 | 在途写回调可能在另一线程已经确认持久化故障后才执行，随后方法返回 Err；外部副作用不会回滚。新进程墙钟后移一小时，已 sweep 的旧 Put 在原生以及 TCP GET 中再现，成功 checkpoint 的对照持续缺失。内联服务在 fsync 或长命令上可阻塞全部连接。宿主竞争、硬件掉电、恶意目录、任意用户实现与无限期运营均超出本次验证。[原生边界](native/REPORT.md) · [墙钟四个对照](durability/rollback/REPORT.md) |

## 证据等级

- **实际运行。** 无默认特性 55 项通过，持久化配置 95 项通过，完整工作区 debug、release 各 102 项通过，各自另有 5 个标记 ignored 的子进程入口。不同配置的计数独立。fmt、clippy、11 项验收工具测试、目录 fsync 故障重试通过。还有真实文件锁反例、10 组 checkpoint/append SIGKILL 或 EIO 切点。V、U 两次独立四引擎运行每次各通过 12/12 案，每次复核 17,484 条 ACK 和 384 个逐键恢复位置。每案有一笔额外完整未确认版本，符合串行写者合同。[命令与测试收据](gates/commands.txt) · [原始跨引擎收据](gates/cross-engine/) · [目录同步](gates/directory-sync.json)
- **源码审查。** 根内存库依赖 hashbrown、parking_lot 及其正常平台依赖。服务单向依赖原生库，其 fixed-clock 特性带入持久化。完整 Hash/Eq、FnOnce/Drop、借用生命周期和错误/释放顺序均有定位。写者先取得有序分片锁、再进入提交器，每笔事务独立成帧，自己的票据同步成功后发布；checkpoint 在全分片写锁下同步临时文件、rename、同步目录。同连接命令不会提前共用持久化决定。普通线程池、I/O 隔离和异步确认等未进入生产默认路径。[采用清单](identity/ADOPTION.md) · [WAL 与票据的逐阶段检查](durability/ORDERING.md)
- **有限模型。** 对 192 组实际并发历史依顺序规范搜索合法线性化，含过时读、撕裂事务负控；另有 23,669 组快照 oracle 和 5 项编译负控。没有涵盖全部调度、弱内存或所有用户实现的形式证明。[原生核查与模型边界](native/REPORT.md)
- **环境。** 进程 SIGKILL 保留内核缓存；跨引擎 ext4 来宾挂载含 nobarrier、data=writeback。设备掉电、存储控制器缓存行为、宿主物理独占，以及缺少时戳的排队/同步子阶段未获认证。[故障运行环境](gates/cross-engine/verified.json)

## U 的实测与独立复算

- **原生、线协议与竞品。** 原生补充 540/540 个进程，2,616 个已发布数值复算一致。W1 两类测量按实际 ELF 归属。W2/W3 的 3,402 个已发表值复算一致；W3 的 144 个原始向量合计 1,440 万次 RTT。另核 105 个开放负载进程、60 个压力进程、短资源控制及 C 的五对短时证据。[原生](performance/native/REPORT.md) · [W1](performance/wire/REPORT.md) · [W2/W3、开放和压力](performance/comparators/README.md) · [W3 原始向量](performance/comparators/w3-raw/) · [C 的五对数据](performance/c83/REPORT.md)
- **服务长稳。** Memory 40,000/s、Sync 250/s 分别完成 144,000,000 与 900,000 条，零拒绝、零错误。每项 60 个分钟窗口，释放后 65 秒服务 FD 分别回到 5 与 8。两个负载各有一次完整轨迹。驱动留下五段汇总，没有每个普通请求或每分钟角色尾部的原始时戳。[实测与原始 ZIP](performance/hour/REPORT.md)
- **原生长稳。** 一个 Memory Store、两名调用者在私有键集按 16,000/s 运行一小时。57,600,000 条普通操作全在截止前完成，72,000 次 TTL 周转、3,600 次清扫，暖晚 PSS 中位增量 520 KiB，正常析构后全部 32,768 个被跟踪值均无强所有者。汇总保留六类角色与分钟的样本数及分位点，缺少逐笔时戳或无损桶。[独立小时报告与释放收据](performance/native-hour/REPORT.md)

## U 最终证据签署（2026-12-02）

**结案：证据不完整，非全矩阵合格。** U 已在同一候选 `ce9613752e4dcde5eaca050302e612e53300a7e2` 上正式签收 `fff6756337cc5f4d91c8997403ef7134c0d4d9d7`（报告 SHA-256 `236f71bc30e5e02d774b822ca6d03f70526bce1f19efbe47bda461b7c0b271c6`）。V 核实 #76 仍 open、draft、未合并且 head 不变。U final 的父提交为 `9741ef6e76ea11ce9f7c009bc44e500a621c0aaf`，只增加 19 个 final 目录文件，原 Git blob 无变化。因此复用 V 此前已实际执行 verify.py/归档重放及 archive_check.py 的原件级收据（a0800737），不把 U 自己的执行当作本次独立执行，也不重跑性能矩阵。

| 套件 | 注册 | 有效终态 | 仅启动 | 无启动或终态证据 | 缺终态 |
|---|---:|---:|---:|---:|---:|
| core | 640 | 28 | 0 | 612 | 612 |
| durable-volume | 160 | 34 | 1 | 125 | 126 |
| observer | 4 | 4 | 0 | 0 | 0 |
| size | 120 | 0 | 0 | 120 | 120 |
| tuning | 80 | 0 | 0 | 80 | 80 |
| pipeline | 120 | 0 | 0 | 120 | 120 |
| open | 150 | 0 | 0 | 150 | 150 |
| **合计** | **1,274** | **66** | **1** | **1,207** | **1,208** |

V 从不可变 Git 重新取得全部八份 gzip 注册计划，实际解压并按 17 个字段逐行匹配 U final，逐行确认五 CPU 预算及 taskset 参数，初版 durable 160 个 ID/非路径字段与 active 版一致、仅计 active。28,217 次计划/身份检查零差异。再将 U final 与 V 既有逐 ID、receipt/stdout SHA、角色资格、同轮配对收据交叉核对：8,941 次检查零差异，独立复算 62 个非 observer 进程的实际完成分母、CPU/op、吞吐；218 个角色/模式计数和 32 个 observer 阶段，28 个配对比值，8 个单轮越线；0 个达到五对资格。全部 66 个 receipt/stdout SHA 与原 V 收据一致。四个 observer 进程不当作独立五对。缺失物理终态不可称失败、超时或最终未启动：唯一已启 ID `durable-0034-r1-redis-changing_write-latency` 没有退出收据，1,207 个 ID 无启动/终态原件。可确认的实际失败、中断和最终未启动数量均为零个有证据的 ID，不代表实际数量为零。66/1,274 = 5.18% 有效覆盖。

原 V 部分原件包及 U 五个 observer 归档（含 audit）本次从 Git 二进制重新取回、逐文件重算 SHA-256 与长度，全部匹配既有 V 收据；U final REPORT 散列匹配 Checkpoint。此前 V 已实际解包 251 成员的部分原件和四组 observer 重复并重放六个派生文件、校验收据声明的原始文件，结果逐字节一致。此次运行环境无法直接 Git clone 或执行这些 Python 程序于原件目录，故对未变原件复用该既有独立原件级重放，不声称本次又执行 verify.py、archive_check.py 或 u_crosscheck.py；本次以独立逻辑复算上述最终导出与既有 V 逐轮值（相当于 u_crosscheck.py 的单轮配对、计数和缺中位检查）。U final 报告中的 26,324 字段、七套 archive_check 与完整 process_crosscheck 为 U 的新增自验，不能冒称本次 V 新执行。此限制已明确记录，不影响对同一原件集合的不完整签收。

冻结源码 Git tree 全量回读：候选原有 blob 在 U/V 唯一差异均为证据 CI 工作流，两个锁文件、Rust 1.100.0、四个负载 ELF、Redis/Valkey 版本/commit/ELF 与原登记及 V 收据一致。ELF 散列复用原实测收据，未重新构建或读取已经丢失的原宿主 ELF。八件 Actions 制品原件的 Git blob 与 U final 登记一致；正式 stock Actions contract 为 skipped，早期 ACK job 为 failure，后续独立 ACK 成功不改变前者。原宿主 21 路径不可恢复是 U 的实查记录，新环境不能推断原控制器终态。五逻辑 CPU allowlist 不等同物理独占。34 个 durable 有 clean reopen oracle，两个独立的四引擎 ACK-crash 各 12/12，物理掉电仍未认证。原生 Nazo/Kevy 是同进程 API，Redis/Valkey stock 是 TCP；不混合部署、观察模式、角色、未完成工作量或非等价持久语义。三个一小时轨迹总计 202,500,000 最终完成、零错误，Memory 服务两次在截止之后完成；不把一次轨迹替换五对正式矩阵。

**五项最终裁决保持不变：** 限定原生 Memory 功能通过，通用原生 Sync 拒绝；限定 Linux 回环 RESP2 字节服务行为通过、完整客户端兼容未成立；性能全面无回退/全面优越拒绝，stock 覆盖不足；三竞品完整替代资格拒绝；剩余恢复/时钟/阻塞/宿主及物理设备风险保留。G1 的 88d93317 判决独立，不能代替本对象。证据验收结案不等于发布批准，不改变 #76 draft 或 main。

[U final 报告](https://github.com/nazozero/nazo-state/blob/fff6756337cc5f4d91c8997403ef7134c0d4d9d7/research/51-frozen/final/REPORT.md) · [U final 逐 ID](https://github.com/nazozero/nazo-state/blob/fff6756337cc5f4d91c8997403ef7134c0d4d9d7/research/51-frozen/final/stock/stock-processes.csv) · [U final 配对](https://github.com/nazozero/nazo-state/blob/fff6756337cc5f4d91c8997403ef7134c0d4d9d7/research/51-frozen/final/stock/stock-paired.csv) · [U final 重放命令](https://github.com/nazozero/nazo-state/blob/fff6756337cc5f4d91c8997403ef7134c0d4d9d7/research/51-frozen/final/REPRODUCE.md) · [V 新增独立收据](performance/stock/final-signoff.json) · [既有 V 原件级重放](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/stock/REPORT.md) · [U 正式交接](https://github.com/nazozero/nazo-state/issues/77#issuecomment-7330384318).
