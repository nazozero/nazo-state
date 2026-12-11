# 会话 C：TCP、RESP 与网络执行路径

本目录记录本轮会话 C 的来源、反例和独立验证。性能研究工作流位于相邻的 `pr158-session-c-ci-20261211`；此处的函数 oracle、分配计数、汇编大小及正确性 CI 均不单独构成吞吐收益。主 PR #158 由 A 集成，本研究分支不合并 main。

`correctness-raw.tar.gz` 保留完整 CI 日志及实际 TCP 请求/回复、状态和 WAL，`correctness-raw.manifest.json` 给出每个成员的大小与 SHA-256。在本目录执行 `tar -xzf correctness-raw.tar.gz --strip-components=1` 可恢复相邻的原始日志目录；构建收据在 `build-receipts`，不随附可重建的 ELF/rlib。原编译器/测试日志的末尾空行和空格按原字节保留，局部 attributes 仅用于这些 raw logs，不改变生产源码检查。

## 冻结来源与独立改动

2026-12-11 启动后核验 main 为 `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`，PR head 为 `3207c15d75d926846fde6d3e368d4de81a4dca3d`。10:20 UTC 再次读取仍相同。本轮三个候选各自基于该 PR head，没有彼此叠加。10:32 UTC 最新 head 前进至 `957537d372674d093e4de7215e989daa2dd28013`：唯一生产改动为 `commands/catalog.rs::validate_family` 的 compact child metadata，另有测试与证据；已读取逐文件差异，与 C 三项生产修改无直接文件冲突。实验继续保持冻结的 3207，集成后的性能须另行确认，不把父版悄悄替换成新 head。

| 候选 | 专项分支最终源码 | 生产范围 | 已完成的独立证据 |
| --- | --- | --- | --- |
| RESP 长度解析 | `f6b5e43d8d6f1500807c8bca7a4635d2a0c64f61` | `resp.rs::header` | 共同函数 oracle、精确错误/分片行为、完整 CI |
| 大数组发送目录 | `f8b1f20333d3e535996a6b93324d32ba67ac94cd` | `lib.rs::send_large_array` | 每个短写切点、8/9 边界、真实分配观察、完整 CI |
| Tracking completion | `9e426c48db70d85ffaf9a74dccb7d412cedb6b8c` | `Record::complete_tracking` | 相同 14 项共同测试，父 13 过 1 败 / 候选 14 过；完整候选 CI |

Tracking 的共同父版为 `4089708b5a3a114181e3151c6bb307414c7e2b89`，只在 3207 上加入同一测试；实际性能父版仍用未改动的 3207。RESP 的生产提交是 `e1df96cf1cca4562b34f7c2e5a8e238e9f177c08`，后续 f6 仅修复测试的 Clippy byte-char-slices 写法及对应清单，生产函数不变。

## 成本与语义边界

| 执行段 | 必须保留的工作 | 本轮判断 |
| --- | --- | --- |
| TCP 接收 | 非阻塞读、真实收到的字节、增量 framing、半关闭及合法前缀顺序 | 继承动态 receive quantum、已消费前缀压缩及 idle buffer 释放；声明长度不触发最大分配 |
| RESP2/3 | binary-safe 参数范围、CRLF、错误优先级、大小限制、RESP3 attribute/streamed 输入及协商状态 | 窄化长度累加的数学范围；不加入按命令或基准输入的特殊解析器 |
| 分发 | 协议/连接状态、ACL、路由、事务、pause、角色、跟踪、回复控制 | 继承已完成的 metadata/route/Args 研究；不重新建立 KV 专用命令体系 |
| 完成路径 | CACHING 的一次性选择与 CLIENT/MULTI、EXEC、Lua 的时序 | 只让本连接实际启用 tracking 的普通命令进入 Hub completion；其他客户端的能力不应要求这个连接参与 Hub 状态更新 |
| 流水线与持久化 | 请求顺序、逐命令可观察结果、完整 WAL/ACK 合同、group eligibility | 不扩张 command budget、不延后 ACK、不把持久化移到未计时的任务 |
| 原生 I/O 与调度 | socket/token 生命周期、就绪注册、局部有界执行、公平轮转、背压 | 继承现有 epoll/kqueue/Windows 抽象及 reply continuation；不重复已否决的无条件额外 read/扩大队列研究 |
| 响应发送 | 借用期间最多一次非阻塞 scatter/gather、短写剩余数据归连接所有 | 小目录改为有界内联，payload、writev、短写/错误/释放策略不变；9 项以上保留 heap 后备 |

已有 PR 证据中的 queue8192、list payload、no-op accounting、额外 receive、公平性及 A/A 异常均作为反例继承，不以本轮新成果重复计数。`read_group_tail` 的 FIONREAD 还承担空提示不分配、EOF/重置及已有完整请求处理的边界，不能只根据“少一个 syscall”删除。共享 Engine/owner/tick、Lua、native storage、分布式能力分别与 A/B/D/E/F/G 协调，本轮不覆盖这些共享修改。

## RESP 候选的证明范围

旧 header 最多扫描 18 字节。每个参与累加的 digit 不大于 9，所以累加不超过 `10^18 - 1`，可在 u64 内完成；完整合法 CRLF 时再做一次 usize 转换。合法长度头最多 17 位，读取 LF 必须仍在完整 after slice 上，不能在截成 18 字节的局部 slice 上丢掉第 19 字节。非法 digit 的报错时刻、bad terminator 优先级、未收完整头的 None 和下一帧边界全部保留。

共同 oracle 6/6 通过，包含 13,122,560 次字节编辑/前缀分片比较及 100,000 组确定性混合数字/二进制输入的所有前缀，开启 debug assertions 和 overflow checks。该结果对应归档中的精确函数及测试源；最终 f6 的生产函数逐字相同。

曾尝试 `iter().take(18)` 的 u64 版本，其独立导出函数在当前 x86-64/Rust1.100 下膨胀至 1,520 字节，因此保留为负面证据。最终 bounded slice 版本为 313 字节，父版 340 字节。这是独立机器码形态，不能当作真实服务调用点、ThinLTO 或吞吐结论。

首次 e1 CI 的 Clippy 在测试 byte-char-slices 写法停止，失败日志保留；f6 的 correctness 与 release-correctness 均成功。对应 run 为 [48757432285](https://github.com/nazozero/nazo-state/actions/runs/48757432285)。push 下 native-service/optimized-correctness 被工作流跳过，不宣称这两项或跨平台通过。

## 数组候选的证明范围与代价

目录为 `SmallVec<[[u8; 24]; 8]>` 和 `SmallVec<[IoSlice; 25]>`。值仍从同一读取保护范围借用，首个 array prefix 发出前已检查全部 size limit；EAGAIN/EINTR 作为零进度，WriteZero/BrokenPipe 和每个短写切点保持相同行为。

独立测试父/候选各 2/2，RESP2/3 × dense/missing/mixed、8/9 内联边界均覆盖。84 条分配观察显示 n=1/4/8 的两个目录分配由 2 次变为 0 次；n=9/16/32/256 双方仍是 2 次。目录对象的 `size_of` 合计由 48 变为 608 字节；这是类型布局，尚不是编译器最终 stack frame 的实测值。栈、code size 和宽数组控制也必须计入采用判断。

实际服务入口限 Memory、已解析到当前输入尾部、输出为空、完整回复至少 32KiB；P1 通常能进入，而 P16、Write/Sync 主要作为绕过/负控制。不能用一个未进入此函数的通用 MGET 面板证明该分配改动。

首次抽取 oracle 因模块路径/依赖查找 E0583/E0463 失败，修正工具后的 v2 原始命令与结果均保留。候选完整 CI run [48756435788](https://github.com/nazozero/nazo-state/actions/runs/48756435788) 成功，限定同上两个实际执行 job。

## Tracking 的实际因果反例

旧 completion 在本连接 tracking 未开启时仍尝试 Weak upgrade。若另一个客户端已启用 tracking，Hub enabled 会让这个普通连接等待全局 Hub mutex。候选只在 `client_command || in_multi || !record.tracking` 时提前返回，保留实际注册连接的 completion 及 staged configuration 发布顺序；不修改 `Hub::complete`、Read::finish、observer、clock tick 或关闭连接的其他状态。

共同 oracle 的精确文件 SHA-256 为 `78ef084e4d7a477e2874d17f1c1d68b8ca47c5e4259f4a81ef0f65091186e3bc`。父版 run [48761290929](https://github.com/nazozero/nazo-state/actions/runs/48761290929)、job149901601613 实际为新增 13 过 1 败。唯一失败为 `completion_inactive_record_skips_another_clients_locked_hub`，原断言包含 `previously_tracking=false`；代码先释放真实 mutex、接收结果、join 工作线程，再普通断言失败，进程正常以 101 退出。不是外部 timeout，也不能说父版之后的 previously-tracking=true 分支已执行。

候选 run [48758088897](https://github.com/nazozero/nazo-state/actions/runs/48758088897)、job149890620363 中相同 14 项逐名实际 ok，含 eligible 连接仍须等待真实锁的正控制、CLIENT/MULTI、OPTIN/OPTOUT、连续读、EXEC/WATCH/DISCARD、Lua、RESET/关闭及原子发布/丢弃边界。correctness 与 release-correctness 全部成功。

## 全链路 fixture 与性能解释

本机完整父版已实际通过 network fixture 101/101（Memory/Write/Sync × RESP2/3，精确响应、128 条混合 pipeline、二进制值、partial frame、大小/错误优先级、非零 DB、扩展 RESP3、n8/n9 真背压和 ACK 后 SIGKILL/reopen），另一个同版本 O3/off 父版通过 tracking TCP fixture 45/45。这两次是正确性观察，构建合同不同，不构成 A/B。

背压测试要求实际回复大于系统 TCP send buffer 上界加真实接收 buffer，读前缀后由另一连接确认 queued marker 尚未执行，再读完后检查 SET/GET/PING 顺序。Write/Sync 重开证明进程中止后的恢复，不外推物理断电。Tracking fixture 不在两次受测读之间插入会消耗 one-shot 状态的 PING；EVAL_RO 实际经历 Lua worker 后再检查下一命令。

本机已经完整构建 tracking 候选 O3/LTO-off/debug0/所有包 CGU128，完整 core features 为 fixed-clock/json/key-watch/persistence/probabilistic/search/timeseries/vector，service 为 default/probabilistic/sentinel/timeseries/vector。共享锁持续 busy，未产生任何可用性能样本；4 行驱动 smoke 仅为语义，构建重叠且样本不足，不计 A/A 或性能。

远端研究对每项候选在同一 runner、同一绝对 source/target 路径串行构建并冻结产物，再用同一 wire 驱动做同 ELF A/A 与平衡 A/B。吞吐按真实命令计数，P99 是客户端整批延迟；TCP4 保留每客户端样本和汇总直方图。同时记录服务和客户端 CPU/内存，全部状态/重开/时间/样本数门必须满足。A/A 原始漂移不从 A/B 中扣除；噪声不合格格子降为诊断，不当作已证明收益。最终采用结论必须引用独立性能结果，不能由本 README 的机制证据提前推出。
