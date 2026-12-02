# U 最终验收 · Draft #76 · ce961375

**U 裁决：固定候选的 Stock 正式验收以证据不完整结案。** 三个预注册小时运行、两次独立的四引擎 ACK-crash，以及已有的原生、服务、开放到达和压力实验证据有效。已具备配对资格的回退支持拒绝“全面无回退”“全面优越”及直接替代 Kevy Embedded、Redis、Valkey 三项声称。原生通用 Sync 另有 V 已复现的发布阻断。此文为接任 U 的最终签收，原 V 对本次交付的独立签章由 #77 另行记录。

## 1,274 个预注册 ID 的终态

2026-12-02（北京时间），U 从 Git 原件重建全部八份计划，用归档内的每个启动文件、终态收据、stdout 和声明的文件散列逐项核验，并复查原宿主路径和 GitHub 的存档。旧 durable 与 active durable-volume 为同一批 160 项，只计后者。下表列的是本次回收结果。

| 正式计划 | 计划 | 已完成且有效 | 有启动标记、缺终态 | 无启动标记亦无终态 | 缺终态收据合计 |
|---|---:|---:|---:|---:|---:|
| core | 640 | 28 | 0 | 612 | 612 |
| durable-volume | 160 | 34 | 1 | 125 | 126 |
| observer | 4 | 4 | 0 | 0 | 0 |
| size | 120 | 0 | 0 | 120 | 120 |
| tuning | 80 | 0 | 0 | 80 | 80 |
| pipeline | 120 | 0 | 0 | 120 | 120 |
| open | 150 | 0 | 0 | 150 | 150 |
| **合计** | **1,274** | **66** | **1** | **1,207** | **1,208** |

- **已完成与有效**：66 个 ID 有终态，66 份均有效。已取回的失败终态 0、无效收据 0。原宿主实际完成总数的下界为 66，启动总数的下界为 67。
- **失败、中断、未启动**：可确认的失败或中断 ID 均为 0。可确认在原宿主最终从未启动的 ID 也为 0；这三个物理终态的实际总数未知。1,207 行只有注册、无启动证据，另 1 行有启动证据。合计 1,208 行无法从终态收据判定。原 V 快照中的 `unstarted` 表示当时和归档中未见启动文件。最终逐行 CSV 的 `original_host_outcome` 专门记录结案时能证明的物理终态。
- **唯一可证启动但无终态**：`durable-0034-r1-redis-changing_write-latency`。原宿主 12 月 1 日 17:17:42 UTC 写下 attempt，V 同期看到非空 AOF。570 秒为该行配置的超时时间。没有退出状态、信号、失败收据或完成收据可证实其后果。
- **配对**：对全部 ID 做了 26,324 项字段核对，32 个 observer 阶段逐个匹配；重建 4 个配置、28 个同轮指标比值，8 个单轮越过复核线。达到预注册五对资格的 Stock 指标为 **0**。独立核对逐轮数值及归档收据均为零差异。observer 四次过程不计入五对。34 个 durable 性能收据均有正常关闭重开 oracle。

[逐 ID、分角色分母与收据 SHA](stock/stock-processes.csv) · [全部同轮配对](stock/stock-paired.csv) · [逐项交叉验证](stock/crosschecks.json) · [32 个观察阶段](stock/stock-observer-phases.csv) · [冻结 V 的资格、逐轮越线标记与原始档](https://github.com/nazozero/nazo-state/tree/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/stock)

## 原执行环境与制品

原 U 证据分支在本次取证前为 `9741ef6e76ea11ce9f7c009bc44e500a621c0aaf`。当时 #51、#77、U/V 相关远程 refs 及分支的全部 14 次 Actions run 未发现晚于归档切片的 Stock 终态原件。六个 U51 专项下的 8 份 Actions ZIP 已重新下载，合计 16,002,222 字节；核验 662 个成员的 CRC、每份 SHA-256、Git blob 和既有 U/V 存档位置。三份小时原件已经 V 固定，其余五份已经 U 固定。原始 ZIP 和大日志均留在现有证据位置。

原 Actions 运行 `46689187599` 的正式 Stock 作业被跳过：其资源检查得到四个可用逻辑 CPU，正式门要求至少五个。该次运行的首个 ACK 作业在构建环境检查中失败，未产出 ACK 收据；独立修正后的 U、V 两次 ACK 作业分别 12/12 成功。本次复核宿主可见 9 个逻辑 CPU，原控制目录、tmpfs、ext4 campaign、原四个负载 ELF 和对照服务均不可恢复，21 个登记路径均未找到，未见原控制器。即使在新宿主构建程序，也无法判断哪些 ID 在旧切片之后已执行，无法保证只补未执行项，且新运行不能提供旧尝试的退出状态。因此本次启动性能实验数为 **0**。

[Actions、逐件制品与实际散列](actions-evidence.json) · [宿主实查](original-environment.json) · [U 的原计划、构建及工具登记](https://github.com/nazozero/nazo-state/blob/9741ef6e76ea11ce9f7c009bc44e500a621c0aaf/research/51-frozen/receipts/registered.json)

## 七项核心指标

下列是同一配置下五个独立重复的候选/对照配对中位数。三个比较均为四调用者、64 B 原生操作。GET 使用 65,536 键，80/20 混合使用 8,192 键。同一负载的七列可追溯到各自计时和采样方式。吞吐越高越好，其余六列越低越好。CPU/op 为进程 CPU，RSS、PSS 为该面板的内存口径。注册审查线为吞吐 < 0.95、CPU/op 或内存 > 1.05、合格尾延迟 > 1.10；P99.9 按角色、重复和窗口分别要求至少 100,000 个样本。

| 原生场景及对照 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|
| GET / af3f425 | 0.8421 | 1.2158 | 1.0000 | 1.0000 | 1.0660 | 1.0649 | 1.1350 |
| GET / Kevy Embedded 7.0.0 | 0.9030 | 1.1620 | 0.9765 | 0.9760 | 1.0846 | 0.9984 | 1.0000 |
| 8,192 键，80% 读、20% 写 / Kevy Embedded 7.0.0 | 1.2013 | 0.9035 | 0.9109 | 0.9047 | 0.3011 | 0.3496 | 0.4287 |

上述数据出自已完成的 **540/540 个补充原生进程**。W1 保留同 ELF 的容量/请求计时对照，W2 保留服务与客户端 CPU、工作量和语义边界，W3 保留 1,440 万 RTT；W2/W3 的 3,402 个已发表数值已有独立复算。Redis 8.12.0 和 Valkey 9.2.1 只在等价网络部署中与候选服务相比。原生 Kevy 7.0.0 是进程内 API。开放负载的排队、截止、拒绝、排空与 TCP 到解码各有分母；跨引擎同步写的 clean reopen、进程 SIGKILL 和物理断电也各有独立资格。

[七项及全部不利轮次的证据索引](METRICS.md) · [原生五对原表](https://github.com/nazozero/nazo-state/blob/9741ef6e76ea11ce9f7c009bc44e500a621c0aaf/research/51-frozen/receipts/native/native-pairs.csv) · [V 逐面板复算](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/READOUT.md)

## 小时运行、故障与压力

| 独立一小时轨迹 | 固定供给 | 截止前完成 | 最终完成 | 错误 |
|---|---:|---:|---:|---:|
| 原生 Memory | 16,000/s | 57,600,000 | 57,600,000 | 0 |
| 服务 Memory | 40,000/s | 143,999,998 | 144,000,000 | 0 |
| 服务 Sync | 250/s | 900,000 | 900,000 | 0 |

三条轨迹共完成 202,500,000 项，服务 Memory 有 2 项在截止后完成。服务端在连接释放 65 秒后分别回到 5、8 个 FD，前后暖窗口的服务端 PSS 中位数分别维持 10,205、11,076 KiB。负载进程的 PSS 和服务 PSS 分列。各轨迹各执行一次，服务小时保留五段分位摘要。

- 两次独立四引擎 ACK-crash 均为 12/12。在 17、257、4097 个 ACK 处实际 SIGKILL，再重开核对。每次 17,484 条 ACK、384 个逐键恢复位置；物理掉电仍未获证。
- 开放负载保存 105 个进程。Memory 120k/s 相对 Redis、Valkey 的读 P99.9 为 1.191×、1.457×，写 P99.9 为 1.234×、1.415×。240k/s 三方供给相等、拒绝数不同，不能给出同完成量的五对 CPU 或尾部排序。
- 压力对照保存 60 个进程。65,536 键集中到期时探针 P99.9 相对 Redis、Valkey 为 0.744×、0.726×；持久键对照为 1.100418×、1.290459×。探针为前 63 键。无大回复竞争时普通 GET P99.9 为 1.246×、1.183×；加入 512 KiB 大回复后各引擎完成的大回复数不同。
- 服务 W3，Memory 单键 EXISTS、深度 32，对直接旧服务 fc14d56a 的吞吐 0.910×、服务 CPU/op 1.105×、总 CPU/op 1.075×。C 的固定短时对照还保留 Sync 单连接 Pipeline32 GET 的整批 P99.9 1.330×、Memory 四连接 4 KiB GET 的未逐笔计时吞吐 0.687×。请求 RTT 与批次耗时各自归属原面板。

[原生小时](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/native-hour/REPORT.md) · [服务小时](https://github.com/nazozero/nazo-state/blob/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/performance/hour/REPORT.md) · [ACK 原始记录与复核](https://github.com/nazozero/nazo-state/tree/a0800737975af809189f9620e4658f8a5fffaacc/research/77-independent-audit/gates/cross-engine)

## 源码、功能范围与 V 交接

Draft #76 经复核 open、draft、未合并，候选为 `ce9613752e4dcde5eaca050302e612e53300a7e2`，源码 tree 为 `fe2861e3d4b7f3bc3c40deecf1aa9a2a5d17338b`。逐字节复核 130 项清单，共 1,448,727 字节，全部和冻结清单相符。与归档分支 9741ef6e 对读，129 项字节和 Git blob 相同，唯一差异是证据分支的 .github/workflows/ci.yml。两把 Cargo.lock、Rust 1.100.0、验收驱动、各次实际 ELF 按来源固定。预注册原生/服务基线分别是 af3f425 / fc14d56a。U 本机服务、Actions 服务小时、原生小时驱动具有各自完整文件散列。

V 的 `a0800737` 裁决放行限定原生 Memory 及 Linux 回环 RESP2 字节服务。合法非 Clone 排他文件锁对象在写入与 TTL 续期两次 ACK、干净退出后，冷启动报 InvalidData，阻断通用原生 Sync。两个官方 CLI 的 --pipe 可先部分执行再以失败退出；重复选项和错误优先级差异保留。V 的 `88d93317` 独立评估 F/C 的 G1 增量，默认采用暂缓，其对象和性能成绩没有计入 #76。

本次 U 固定所有可恢复的原件、遗漏与七项指标。既有 V 在 #77 单独签收这份归档的覆盖与结论；在出现该回执前，V 既有签章的范围止于其原报告。源码或发布资格没有随证据提交而变更。

[源码和编译身份](SOURCE.json) · [固定验收合同](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/docs/convergence/HANDOFF.md) · [原 V 裁决](https://github.com/nazozero/nazo-state/issues/77#issuecomment-7319616260) · [V 的 G1 裁决](https://github.com/nazozero/nazo-state/issues/77#issuecomment-7321712654) · [仅重放原件的复现命令](REPRODUCE.md)
