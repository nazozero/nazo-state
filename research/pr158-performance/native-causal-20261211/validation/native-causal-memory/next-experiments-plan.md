# 后续实验计划：构建布局反证与完整能力构建的运行时成本

状态：仅计划。本文未启动新编译、复测、profiling 或模块激活。273-cell Native 原始实验与其负面账本保持不变。

## 1. 先解释“不直接命中”的稳定负面

当前三块中，step03 的 SET 和 step07 的 GET 均持续退化，但对应源码分别改 scalar pop、已提交 patch 读取。不能把它们直接归因于目标算法，也不能以“噪声”删除。当前每个 stage 使用独立 worktree 路径，路径是尚未排除的构建变量。

### 1.1 最小同源三臂对照

每个 anchor 保留原始产物 A0，再产生 A1、A2。新产物需要原 CI 合同、原 driver、独立完整 manifest、实际 rustc argv、core/nio fresh=false；仍不修改原 builder。

| 臂 | 逻辑源码 | 构建源码路径 | 用途 |
|---|---|---|---|
| A0 | 原冻结 anchor | 原路径 | 已有产物 |
| A1 | 与 A0 完全相同的 Git head/tree | 与 A0 完全相同 | 检查重建确定性；若二进制相同，则同时形成同二进制运行时 A/A 对照 |
| A2 | 与 A0 完全相同的 Git head/tree | 新独立冻结路径 | 排查 Cargo crate identity、符号、链接布局与调试路径影响 |

第一组用 step03，workloads=`set,queue8`：3 arms × 2 workloads × 7 blocks = **42 cells，至少63秒测量**。第二组用 step07，workloads=`get,push,queue8`：3 × 3 × 7 = **63 cells，至少94.5秒测量**。两组共4个新构建、105 cells。先做第一组即可获得是否需要扩展第二组的信息。

二进制完整 SHA 不同并不证明机器指令不同：应同时保存 ELF section 尺寸、`.text` 内容 SHA、build-id、符号地址/尺寸，比较相关热点的归一化反汇编，区分仅 debug path 变化、地址/排列变化与真实指令变化。readelf/objdump/nm 已存在；当前尚未执行该比较。不要使用随机链接种子或反复挑选最快布局。

### 1.2 保持构建路径的相邻源码对照

若 A1/A2 说明构建路径有影响，不能因此撤销原结果。保留原 frozen worktrees，再用单个受控构建镜像路径分别检出 parent/candidate；每次构建前后验证精确 Git 身份、全量非 research 源 hash、freshness，独立保存产物和证据。原始 frozen 源不覆盖。

优先对照 step02↔step03 的 `set,queue8`，以及 step06↔step07 的 `get,push,queue8`；同路径两臂、每组7块，总 **70 cells、至少105秒测量**。重复构建只用于排除构建身份变量，所有结果均保留。若同源布局对照不能解释负面，继续调查实际热点指令、CPU调度/频率与分配状态，不能直接给该逻辑改动记“有效”。

### 1.3 最少终点复验

主线已经有足够明确的 queue8 回退，应继续改架构/实现；不必重复到得到有利结果。对新增候选，优先固定 `main, overwrite-parent, candidate`，覆盖 `get,set,mixed20,queue8,push,queue8192`，7块；保留所有正负指标。若只能先做窄诊断，用 `set,queue8,queue8192`，3×3×7=63 cells；此窄诊断不能代替最终六/七 workload 回归。

step10 的 mixed20 大幅波动、step04 的 mixed20、step09 的 queue8192、overwrite 的 push P99 已在完整账本保留。后续针对复验按机制与源变更选择，不能只复验有利项。

## 2. 能力模块化的验收对象

目标是 **完整能力已经编译、可调用，但尚未使用时不承担不必要的运行时成本**。关闭 search/json/key-watch 等 feature 的 Native 产物只可作为诊断参照，不能充当最终胜利条件。现有273-cell panel 的 Native features 仅为 default/fixed-clock/persistence，因此它没有证明这一新目标。

### 2.1 明确三个编译合同

| 合同 | 实际 core features / 产物 | 作用 |
|---|---|---|
| Native 最小功能参照 | 现有原 builder Native 阶段的 fixed-clock/persistence | 定位编译 feature 耦合，不作为完整能力验收 |
| 服务能力 union | 从同一 revision 的 server/commands 构建实际 core artifact 读取 feature 集合；当前 server Cargo.toml 选择 fixed-clock、key-watch、json、search 及依赖闭包 | 必须新增可追溯的 Native-service-union driver，直接链接该 core artifact；同时构建 Commands 与 TCP |
| core all-features | 对 core 明确 `--all-features`，实际 artifact features 写入 manifest | 确认所有 core 可选能力可用；继续使用统一 Native 存储，不实例化 sharded-bytes 另一存储路径 |

服务 union 与 core all-features 要分别记录，不能把 server 默认构建简称成“所有 Cargo features”。server 的唯一显式 package feature 是研究用途 `research-uring`；是否编译它应另行声明，运行时默认仍须固定当前原生 epoll 后端，不能通过换 I/O 后端获益。所有比较维持 Rust 1.100、O3、ThinLTO、debug1、core CGU1、service CGU128。

原 builder 有意先独立编译 Native，因此**不能**拿其 Native binary 当作 service feature union。新产物生成方式应作为新的、版本化的诊断构建入口，保留原 builder 与旧证据；不能暗改 features 后复用旧 manifest 标签。

主要因果比较是同一完整 feature 合同下“当前源码 vs 模块化候选”。main 只提供共有 legacy API 的参考：main 不支持 EmbeddedCommands，就明确 N/A，不制造一个新 main adapter 当旧基线。

## 3. 运行时生命周期，不把初始化移出账本

每个模块使用独立 fresh process / store，避免前一个模块污染。记录以下阶段：

| 阶段 | 条件 | 记录内容 |
|---|---|---|
| U0 | 进程启动、还没建 store | 镜像/映射、线程、初始 CPU/内存 |
| U1 | store open 完成 | 存储构造与必要持久化线程 |
| U2 | service runtime / listener / embedded runtime 完成 | 运行时固定成本；TCP与Embedded分开 |
| U3 | 连接建立，普通命令 warmup；模块从未使用 | 普通路径吞吐/P99/CPU、资源与未使用 hook 次数 |
| F | 第一次模块调用 | 首用延迟、CPU、alloc、同步、线程/映射增量；包含lazy-init |
| A0 | 模块已激活，普通工作集与它无关 | 例如 search 前缀 `module:`，legacy probes 仍在 `base:` |
| A1 | 模块实际命中 | 功能、并发、正确性与性能；不与“未使用”的操作合同混比 |
| Q | 停止模块流量但保持合法模块状态 | 立即与固定静止期后：线程、CPU、RSS/映射、无关普通路径 |
| R | 通过现有API注销/关闭订阅/关闭tracking/删索引等 | 残留资源与再次启用；不删除需要持久保存的库定义/用户数据 |

U0→F 的总 CPU/分配、F 单次成本、稳态及 Q/R 残留都报告。把工作从启动挪到首用，不自动算净收益。首用应来自独立 fresh 实例；同进程清键不能冒充首次初始化。

先做每个可用 surface/模块32次独立首用与资源轨迹以识别结构性问题，只报告分布、median/max，不报告“可靠P99”。若首用 P99 成为验收指标，需至少1000个独立首用事件，保留失败与超时；不能用warmup后的1000次重复调用替代。

## 4. 最小、逐层扩展的真实矩阵

### 4.1 完整能力“从未使用”的首要屏障

对当前与候选两个完整构建 revision：Native-service-union、EmbeddedCommands.command、TCP1 各跑 `get,set,mixed20,queue8`；TCP4 跑其受支持的 `get,set,mixed20`。共 **(4+4+4+3) × 2 revisions × 3 blocks = 90 cells，至少135秒测量**。请求、回复校验、CPU affinity、数据、连接数、min1000/1.5s、随机规则一致。

core all-features Native 用同一四 workload 补一组 **4×2×3=24 cells，至少36秒**。若实际 feature 集合与服务 union 相同则凭 artifact 元数据去重，不能凭名字猜相同。最小 feature Native 只在需要隔离某个 feature 的原因时作为诊断臂加入。

这些是 Memory 定位屏障，不代替 Write/Sync。入选后在相同存储与 ACK/可见性合同下对各 surface 补 `set,mixed20,queue8` 的 Write/Sync；保留原 WAL 预算、sample/time gate与reopen验证，不用group/publish-first替代strict合同。

### 4.2 模块状态与首用资源盘点

先做下列模块族的一次完整生命周期/每次独立实例，失败不跳过。仅在实际支持的 surface 上调用真实API；没有Native公开命令入口时标N/A，不能经隐藏服务创建把Native定义改变。

| 模块族 | 激活入口应取现有功能测试 | 必须拆开的状态/反证 |
|---|---|---|
| Search/JSON | 建索引、HASH/JSON文档、第一次真实查询 | 从未建索引；无关前缀；命中前缀；drop后；持久重开；索引数1与多索引的无关写入 |
| Watch / Tracking | Native watch/observer；服务 CLIENT TRACKING | 从未注册；已注册无关键；读后失效推送；OFF/断连后；保留WATCH/MULTI线性化 |
| Lua/Functions | SCRIPT LOAD与第一次EVAL/FCALL分别记账 | 缓存建立≠VM首用；持久函数库；慢脚本隔离/BUSY/KILL；普通命令未用时资源 |
| PubSub / Blocking | SUBSCRIBE/UNSUBSCRIBE；真实BLPOP或流等待 | broker初始化、首个通知fd、等待/取消、最后订阅/等待者离开；不能提前消费或丢唤醒 |
| 内存访问/驱逐/field TTL | 当前configure_access/配置命令及真实子键TTL | 默认未启用；启用未命中；访问统计/驱逐真实工作；停用；过期删除与恢复 |
| 诊断/监控/ACL | 现有启停配置与命令 | 必须保留历史计数和权限语义；区分必要语义工作与无人使用的扩展hook |
| Search/TS分布式协调 | 仅拥有的loopback测试集群，真实分片查询 | 本地查询不应偷偷启动分布式池；首次分发；静止；关闭；准确deadline/取消/ACL |

资源盘点后，只把出现无用资源或路径耦合的模块投入稳态状态矩阵，避免一开始把所有模块×所有状态×所有命令全笛卡尔乘积。每个命中的模块：两revision、可用surface，比较U3/A0/Q/R的`set`与`queue8`；读侧observer另加`get`。每个surface、每个module最小为 **2 revisions×4 states×2 workloads×3 blocks=48 cells**。U3可以复用同轮共享对照，前提是相同fresh实例合同、时间块和编译身份；不同时间轮次不能冒充配对。

模块的真实 A1 工作独立成对验证；A0无关键测试不能替代命中正确性/持久化。遇到不能撤销的持久模块状态，R明确N/A并测试合法runtime关闭/重开，不伪造“零状态”。

## 5. 可行的资源与分配/同步观测

当前只检查了工具存在性与proc入口：strace/readelf/objdump/nm/taskset存在；perf命令不存在；perf_event_paranoid=2。尚未尝试attach或perf_event_open，不能据此声称硬件计数可用或不可用。

| 量 | 观测办法 | 限制 |
|---|---|---|
| 线程/FD | 同一exec/PID命名空间内父observer读取 `/proc/pid/task/*/{comm,status,stat,schedstat}`、fd目录 | 需要区分服务必要worker与模块worker；不跨exec假设PID可见；不把每线程VmSize相加 |
| 虚拟/驻留 | status的VmSize/VmRSS/VmHWM/RssAnon/RssFile/RssShmem；smaps_rollup与smaps的Size/Rss/Pss/Anonymous/Private_* | VmSize、文件映射、匿名驻留、实际live heap分开；映射了冷代码不等于已驻留全部代码；未归属anon保留unknown |
| 线程栈 | task信息和映射/guard变化，并保留原始maps | 未具备可靠地址归属时只报候选栈映射，不把所有匿名页称作线程栈 |
| CPU/调度 | 原process CPU ns/command；阶段CPU差值、每TID上下文切换与schedstat | 原始时长/吞吐与CPU共同看；小幅P99变化不以三块直接推断原因 |
| syscall同步/线程/映射 | 单独诊断轮使用strace的futex/clone/clone3/mmap/mprotect/munmap/brk | 不是正式吞吐产物；futex=0不能证明无锁/无原子，因为无竞争锁通常不入内核 |
| 分配 | 另做纯Rust诊断binary，用转发System的GlobalAlloc计数器统计alloc/realloc/dealloc/bytes/live/peak；边界归零、线程注册前置 | 同时做当前/候选；计数器本身不能递归分配；不能把instrumented吞吐当正式性能，也不能把它当生产优化 |
| 无用hook/锁准入 | 诊断版为module入口、初始化、observer、tracking、index admission等加独立计数 | formal binary完全无诊断计数；避免用futex替代所有同步次数；不能凭源码上的inline属性断言零成本 |

资源快照应在ready/measured/activation/cleanup边界收集；正式计时区间避免连续扫描smaps或strace。保留完整二进制/driver/feature/CPU/环境身份。任何不可用指标标缺失，不以估计补成实测。

## 6. 当前源码已确定的实验入口

基于冻结 core-source d99565f4b2d8b5b09371f5dc658427fe01b2c6f0，只是源码事实，不是性能测量：

- `crates/nazo-state-server/Cargo.toml` 明确让core启用fixed-clock、key-watch、json、search。
- `crates/nazo-state-server/src/embedded.rs` 的runtime持有Waiters与PubSub，connect建立Session/注册client；普通dispatch调用memory.initialize。
- `crates/nazo-state-server/src/session.rs` 的Waiters默认包含scripts、tracking、search/TS coordinators、replication/persistence、诊断关联对象、broker等。默认存在字段不等于每个模块已创建线程，但Arc/default构造成本可实测。
- `crates/nazo-state-server/src/replication/follower.rs::bind` 无条件调用 `script::work::install`；`script/work.rs::install` 创建名为nazo-lua的线程。因此“普通命令没有创建VM”不足以证明未用Lua没有线程/栈成本。
- `search_cluster.rs` 与 `timeseries_cluster.rs` 在queue为空的首次分发建立各4个线程；未使用、首次实际分发、静止与关闭必须分别观察。
- `client/tracking.rs::Hub` 保留observer OnceLock；停用后是否还为无关写入承担回调/同步成本需要真实R状态反证。
- `src/byte_memory/mod.rs` 在search cfg下持有Cache，native_expiry为OnceLock；全feature编译的Never-used状态必须直接测，不能拿cfg裁掉后的binary代替。

完整源路径与对象身份见native-causal-source-index.json；新增模块矩阵的源码还需独立冻结、正确性门与新产物manifest。本文不把计划写成已完成实验。
