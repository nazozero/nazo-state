# PR #158 · 会话 D · 元数据与参数桥接完整实测

实际资料截面：2026-12-11 12:47:53 UTC / 北京时间 20:47:53。研究继续，本文不宣布完整 PR 达到全局帕累托最优。

两项研究的实测与独立审计均完成。compact 元数据避免在 Lua 高频命令检查中构造/访问 rich COMMAND 目录；字符串借读将原生命令参数直接追加到最终计费缓冲。它们有可重复的目标路径收益，也各有普通控制或尾延迟反面。两个 delta 分开保存，不相乘、不混池，也不把它们当 main→最终 PR 的合并收益。

## 1. 冻结对象及实际验证

| 因子 | 精确共同父 | 精确测量候选 | 独立生产提交 |
|---|---|---|---|
| Compact metadata | `646642035c36eba606498fa7ecc3f091f1c7af98` | `3275445c947e484031b6cca34f038b63c3541c50` | 同候选；两个生产文件，8 insertions / 15 deletions |
| Borrowed arguments | `a6fc6a162af3360e3ffa1af51d4d8ab959d6ecf7` | `da4ba03a734aa79ebba27f974d9ea5832514dad0` | 同候选；runtime `with_bytes` 与 Lua native argument bridge |

研究头 `74644443e79e3129766936d0fdda37b90455fe1e`，实际 [run 48776731625](https://github.com/nazozero/nazo-state/actions/runs/48776731625)：metadata job `149954419560`、arguments job `149954420036` 均 success。两 job 使用不同隔离 runner；每个内部父/候选使用相同绝对源码/target 路径、完整原生功能和相同实际依赖/feature/profile。两个冻结测量父不相同，不能横比两个表的绝对速率。

两项均为 Rust 1.100.0、O3、LTO off、debug 0、CGU 128。实际两端各 163 个 Cargo artifact 身份/feature/profile 签名相等。Lua runtime/stdlib 均启用 coroutine/debug；完整 native JSON/Search/Vector/TimeSeries/Probabilistic、Sentinel 等能力按各冻结 package 的实际 feature 形状核验。没有通过关闭功能换性能，也不冒充默认 ThinLTO 构建的性能。

Metadata 测量 builder 实际在父/候选各执行两个 O3 public oracle：TCP exact 各 1 passed/67 filtered；embedded_commands exact 各 1 passed/12 filtered。共同源码覆盖 EVAL/EVAL_RO/FCALL/FCALL_RO、错误顺序、arity、命令族 ACL identity、只读及错误前写入、Memory/Write/Sync × RESP2/3；embedded durable 有普通关闭重开。TCP oracle 没有服务器重启，新增 oracle 也不声称穷尽 ACL key-pattern/denied 或实际 Sentinel 模式。

Metadata 普通 CI 首次仅因 test module 排序未通过 fmt，默认 release 已通过。格式修订头 `3429e1bee7f80b6ccf247f82264e9da49ca1e8cf` 的 [48777854291](https://github.com/nazozero/nazo-state/actions/runs/48777854291) correctness/ThinLTO release 均通过，生产与冻结性能候选一致。

Arguments 原共同 public oracle 首次实际失败：它把参数转换阶段产生的 Lua error 错当成 redis.pcall 返回 error table。原始失败 run `48775713623` 与普通 workspace failure 全部保留。严格修订使用外层 Lua pcall 捕获该相同错误，检查固定错误内容、原值不变和新键不存在，未改变生产代码。共同父 `c626b99265f885f7b102d467f12f667b49a18876`、修订候选 `be045a50ea393e2238c1354da6ae304e84d7167d` 在 [48778334758](https://github.com/nazozero/nazo-state/actions/runs/48778334758) 实跑 7 个 exact：父 public 2 + 候选 public 2 + 候选 runtime private 3，独立审计 699 checks/0 errors。private 覆盖 GC/嵌套 heap、quota/释放、host unwind；三个名称各 1 passed/82 filtered，不冒称全 runtime 套件通过。`be045a50` 普通 [48778335036](https://github.com/nazozero/nazo-state/actions/runs/48778335036) correctness/ThinLTO release 均通过。

此 oracle 修订不是性能重跑。性能 ZIP 只证明原共同 oracle 文件在冻结两端相同，未含这 7 项后来的执行，不将两份证据混为同一 run。

## 2. 测量与归因合同

每 case 六个 A/A 配对及六个 A/B 配对，每类 3 AB + 3 BA；每格至少 1.5 秒、至少 1000 条完整公开命令，另有一次 cold 和 32 warmup。串行 driver、固定每条回复核验；一次 FCALL 内 32 条 INCR 仍只记一次公开 FCALL。Memory/Write/Sync 分别留存。Embedded 原生共享 store 四 shard；TCP 的位置参数 32 是连接上限，实际 shard 数未观测。

A/A 预声明门仍为 throughput/CPU median ratio 0.95–1.05，P99 0.85–1.15。未通过的 case 不作 A/B 归因，未做 A/A 扣除、选择最佳轮、删除低值或重试测量。每格 10k 命令只是 P99 报告底线，达到也不证明长期稳定尾延迟。

延迟覆盖公开调用与回复读取；CPU 包含 driver 的校验/采样，Embedded 还含 native 引擎，TCP 分别记录 server 与 client。RSS/PSS 是采样快照，不是峰值/分配数。没有扣除空闲基线，也没有假定 hosted runner 独占宿主。保留启动原始记录，不用少量 cold 数据声称启动 P99。

256 B/64 KiB 二进制 payload 按 byte(i×73+19) 构造，含全部 256 字节，每次经 ARGV→SET→GET 并核全回复、长度与最终值；Embedded 还核直接 Native 字节，durable 核普通重开。首字节 0x13，因此不扩大为覆盖 0xff 首字节逃逸。固定 payload 重复写不等于每个 sample 产生新 WAL/fsync；32 INCR calls 是实际改变值的写入。

## 3. Compact metadata：完整 16 case

候选以已有 compact `metadata::resolve` 替换 Lua 参数 arity 与 redis.acl_check_cmd 的 rich lookup，保留 qualified family identity、CONFIG|GET、错误优先级与原生 ACL 判定。没有另一份业务目录或另一套 store。

**384 格全部有效，A/A 15/16；独立检查 5502 项，0 个未解决错误。** 原 ZIP 1694 成员 CRC 全部通过，1693 留存索引项 byte/SHA 相符；六个 measurement ELF 原本未上传，仅保留 runner 哈希。实际四次 O3 oracle、两端共同 Git 字节、构建签名都独立核验。

下列均为六个候选/父版配对比的中位数。吞吐大于 1 较好；CPU/延迟/PSS 小于 1 较好。

| 入口 | 模式 | 场景 | 吞吐 C/P | CPU/op C/P | P99 C/P | PSS after C/P | A/A | 每格 P99 样本 ≥10k |
|---|---|---|---:|---:|---:|---:|---|---|
| embedded | memory | fcall_acl | 1.094988 | 0.913312 | 0.913593 | 0.829124 | 通过 | 是 |
| embedded | memory | fcall_calls | 1.017126 | 0.983184 | 0.981843 | 0.852840 | 通过 | 否，仅观察 |
| embedded | memory | fcall_loop | 0.986255 | 1.013939 | 1.029290 | 1.012724 | 通过 | 否，仅观察 |
| embedded | memory | get | 0.989245 | 1.010870 | 1.006026 | 0.996728 | 通过 | 是 |
| tcp | memory | fcall_acl | 1.047826 | 0.953881 | 0.956804 | 0.858816 | 通过 | 是 |
| tcp | memory | fcall_calls | 1.018543 | 0.982080 | 0.986523 | 0.869359 | 通过 | 否，仅观察 |
| tcp | memory | fcall_loop | 1.006295 | 0.992964 | 0.997557 | 0.999783 | 通过 | 否，仅观察 |
| tcp | memory | get | 1.008604 | 0.987935 | 0.990694 | 1.005907 | 通过 | 是 |
| embedded | sync | fcall_calls | 1.007422 | 0.991264 | 0.939090 | 0.857010 | 通过 | 否，仅观察 |
| embedded | sync | get | 0.994946 | 1.005073 | 1.011386 | 1.000215 | 通过 | 是 |
| embedded | write | fcall_calls | 1.017608 | 0.982674 | 0.991981 | 0.852875 | 通过 | 否，仅观察 |
| embedded | write | get | 1.004951 | 0.995074 | 1.003294 | 1.001249 | 通过 | 是 |
| tcp | sync | fcall_calls | 1.000468 | 0.990016 | 0.994572 | 0.862003 | 通过 | 否，仅观察 |
| tcp | sync | get | 0.998917 | 1.002484 | 0.995093 | 1.003358 | 通过 | 是 |
| tcp | write | fcall_calls | 1.002994 | 0.978366 | 0.955920 | 0.867472 | 通过 | 否，仅观察 |
| tcp | write | get | 1.165994 | 0.875200 | 0.976592 | 1.006511 | 失败，仅诊断 | 是 |

Memory ACL 的 Embedded/TCP 吞吐分别 +9.499%/+4.783%，两者六对全部更快、CPU 全部下降。Memory calls 分别 +1.713%/+1.854%。但 Embedded loop 的吞吐 0.986255、CPU 1.013939、P99 1.029290，六对三指标全部不利；Embedded Sync GET 也六对吞吐下降/CPU增加，幅度约 0.5%。它们保留为真实观察，不给代码布局或调度未经验证的因果解释。

TCP Write GET 的 A/A throughput 0.936732、CPU 1.061713 越门，P99 1.017405 在界内。其 AB 吞吐中位 1.165994 包含一个 3.454175 的配对异常，**不能当作候选收益**。四面板低于 10k 的格数分别为 42/48/36/46。

PSS 在 ACL/calls 场景下降约 13%–17%，与 compact 路径未触发进程内 rich COMMAND OnceLock 目录这一源级差异相符；这只是有条件的解释。普通客户端一旦调用完整 COMMAND 等 rich 目录消费者，目录仍须实例化。没有声称该占用收益对所有应用持续成立。下一独立目录状态实验将在两端先通过公开 COMMAND 完整预热，固定本次生产 pair、原阈值和 6/6 配对；它不替代或覆盖此处 cold 目录反面。

## 4. Borrowed arguments：完整 22 case

候选让 rooted Lua string 在其 heap/GC 保护范围内提供只读字节视图，直接追加到现有最终 BudgetBuffer；数值转换、复制后的计费、quota 和 unwind 仍保留。没有新 unsafe、全局分配器、特殊 benchmark 路径、原生存储副本或 WAL/原子性改动。

**528 格、264 配对、1,507,182 个 histogram bins、72,593,882 条 measured commands** 已从原始数据独立复算；**34564 checks/0 errors**。原 ZIP 2248 成员、2247 留存索引文件重哈希通过，六个未上传 ELF 只核 runner record。22 个 A/A 全过，只有 8/22 个 A/B case 的所有格满足 P99 10k 底线。

| 入口 | 模式 | 场景 | 吞吐 C/P | CPU/op C/P | P99 C/P | PSS after C/P | A/A | 每格 P99 样本 ≥10k |
|---|---|---|---:|---:|---:|---:|---|---|
| embedded | memory | eval_loop | 0.997658 | 1.002328 | 0.991380 | 1.008242 | 通过 | 否，仅观察 |
| embedded | memory | fcall_bytes_large | 1.012306 | 0.987889 | 1.020565 | 1.005707 | 通过 | 否，仅观察 |
| embedded | memory | fcall_bytes_small | 1.033156 | 0.967893 | 0.928371 | 1.008712 | 通过 | 是 |
| embedded | memory | fcall_calls | 1.027596 | 0.973168 | 0.980581 | 1.004664 | 通过 | 否，仅观察 |
| embedded | memory | get | 0.990680 | 1.009395 | 0.977521 | 0.998053 | 通过 | 是 |
| tcp | memory | eval_loop | 1.011352 | 0.988865 | 0.991999 | 1.005391 | 通过 | 否，仅观察 |
| tcp | memory | fcall_bytes_large | 1.025032 | 0.971976 | 0.975713 | 0.998429 | 通过 | 否，仅观察 |
| tcp | memory | fcall_bytes_small | 1.009949 | 0.989962 | 0.992489 | 0.981286 | 通过 | 否，仅观察 |
| tcp | memory | fcall_calls | 1.023923 | 0.976771 | 0.951773 | 0.997812 | 通过 | 否，仅观察 |
| tcp | memory | get | 0.992126 | 1.010873 | 1.007592 | 1.017249 | 通过 | 是 |
| embedded | sync | fcall_bytes_small | 1.000668 | 0.992604 | 0.972997 | 0.992915 | 通过 | 否，仅观察 |
| embedded | sync | fcall_calls | 1.024631 | 0.957053 | 0.994942 | 1.002957 | 通过 | 否，仅观察 |
| embedded | sync | get | 0.990731 | 1.009712 | 1.006936 | 0.995645 | 通过 | 是 |
| embedded | write | fcall_bytes_small | 0.996950 | 1.003298 | 1.032918 | 0.990089 | 通过 | 是 |
| embedded | write | fcall_calls | 1.023523 | 0.977008 | 0.930820 | 1.000929 | 通过 | 否，仅观察 |
| embedded | write | get | 1.005130 | 0.994909 | 0.993060 | 1.003108 | 通过 | 是 |
| tcp | sync | fcall_bytes_small | 1.004720 | 0.994098 | 1.093642 | 0.993665 | 通过 | 否，仅观察 |
| tcp | sync | fcall_calls | 1.022220 | 0.974266 | 0.966076 | 0.994721 | 通过 | 否，仅观察 |
| tcp | sync | get | 0.996415 | 1.006130 | 1.006810 | 0.994664 | 通过 | 是 |
| tcp | write | fcall_bytes_small | 1.010078 | 1.000154 | 0.995398 | 0.998443 | 通过 | 否，仅观察 |
| tcp | write | fcall_calls | 1.031499 | 0.970387 | 0.930580 | 0.991473 | 通过 | 否，仅观察 |
| tcp | write | get | 0.971645 | 1.048451 | 1.026061 | 1.000114 | 通过 | 是 |

六个 FCALL native-calls case 的吞吐中位均提高 +2.222%～+3.150%，CPU/op 均降低 2.299%～4.295%；Memory 与 Write 的两入口均六对吞吐/CPU正向，Sync 吞吐方向较混合。这六个 case 均不足每格 10k，P99 只报告观察值。Embedded Memory small bytes 吞吐 +3.316%、CPU −3.211%、P99 −7.163%，达到计数底线。

普通控制仍有代价：Memory GET 两入口六对吞吐都下降，中位约 −0.932%/−0.787%；TCP Write GET −2.836%/+4.845%/+2.606%（吞吐/CPU/P99），四对吞吐与 CPU 不利，A/A 合格、计数过门。Embedded Write small bytes −0.305%/+0.330%/+3.292%，计数过门；TCP Sync small bytes P99 +9.364% 且六对上升，但计数不足。RSS/PSS 在不同 case 双向变化，没有一致内存收益。

192 个 binary cells 保留完整校验，96 个 Embedded direct Native 终值、48 个 binary durable direct Native 重开值、144 个全部 Embedded durable terminal GET 重开记录均与原 driver 控制流/实际成功记录一致；这是核验实际原始证据，不是审计机再次运行服务。普通关闭重开不扩大成断电证明。

## 5. 分析器修订、采用判断和完整保留

原分析器 `2abeca2d…` 已会使缺失 complete.json 的整体面板失败，但单 case A/A 属性未绑定面板完整性。修订 `46726540…` 补此约束；原 hook raw 与“复制 raw 后移去一个 complete.json”的分析负控保留。此次两份实际 bridge raw 用修订分析器复算，全部测量值、配对、聚合与门结果与原输出精确相同，仅来源路径/时间/分析器身份和新增面板完整性字段不同。没有重跑产品测量。

Metadata 首版 helper 的 197 个错误来自 Git 缩写长度、实际命令含 --color never、TCP embedded_api 为 null 三个审计假设，首版脚本/收据仍在。Arguments 成功首跑也保留；随后只修 helper 在假想零比值时 geomean 的一般边界，本数据全为非零，复算所有数字不变。

两项生产均可以单独审查，当前证据支持目标 Lua 桥接路径的局部收益；**没有证明全局帕累托改进**。metadata 的目录状态限制和 Embedded loop 反面还需前瞻验证；borrowed 的普通 GET 控制反面不被局部 FCALL 收益抹去。A 的组合门与主线对照仍独立执行，不乘多个独立实验比值。D 不合并 main、不另开 PR。

完整原 ZIP 原字节、全部分析版本与复算收据见 `bridge-evidence-index.json`。`evidence/bridge-metadata.zip.part*` 与 `bridge-arguments.zip.part*` 按原字节顺序保存两个实际 artifact，分块不重压缩；`assemble_bridge_evidence.py` 校验每块与完整原 ZIP SHA256 后复原。原 12,618,846 B 与 16,193,959 B 及所有分析数据未变；`bridge-audits.tar.xz` 保存 23 个审计/复算文件与成员 SHA 索引。内含复查布局说明，只读复算不需要运行 Rust 或性能任务。此前六包、hook-repeat 与 continuation-audit 原档未改动。
