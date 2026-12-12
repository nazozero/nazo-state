> r3 身份附记：以下生产设计与门合同继承R5；r1编译失败和r2额外oracle断言失败均完整保留。r3只移动既有GET作为同一reactor释放边界，cold667:5不变；实际两源commit/tree以root-source-publication.json和product-pins.json为准。新的共同oracle改动详见ORACLE_R3.md；运行/解析核心逐字继承c95。

# Lua execution owner 延迟启动：c721 独立源码候选 R5

## 当前状态

本候选基于 `c7218b734c300c207c6f69959338aad2eb4e9fb3` / tree `080fec200f737e4b37a514b3742de488670668e4`。目前仅完成隔离源码准备、自审和 rustfmt 解析；**Cargo、产品、实际测试、性能窗口均为 0**。共同源、候选源与生产差异分开保存，未创建或更新任何 ref、PR、merge。

旧 Context worker R3 的不利性能结果、completion-event 的普通路径负项、Arc 144 的资格失败/负项，以及 EVALSHA lookup-name 最新 144 的不采纳结论全部保留。本候选没有叠加其中任何生产改动。

## 实际改变

`runtime::bind` 在原 Lua install 位置捕获 startup 信息；正常情况下不创建 Lua Task channel、线程或额外 Source 强引用。两个真实 serve 入口持有一个私有 `Bound<E>`，它与原 tuple 一样拥有 Source/Waiters 两个 Arc，另持仅 TCP 使用的 inline affinity 信息。它提供一个借用 closure；closure 不 Box、不 Arc、不保存到 Waiters，也不占有新的 Source lease。

原 `Executor::claim` 仍决定唯一执行 owner。只有已标记 `script_offload` 的连接进入 dispatch；原 sender 缺失才调用 starter。启动成功后仍是原 `sender.get() -> try_send`。没有给每条 Lua 请求增加初始化 Mutex，没有改变 busy Arc、完成队列、完成轮询或任务执行预算。

能力配置与已启动 sender 分离。`configured()` 现在读取一个 AtomicBool，以一次 Acquire load 替代原 OnceLock 的状态查询；没有使用 `flag || sender.get()` 增加第二次查询，也没有向 embedded 路径新增调用。普通 TCP E/F 仍使用原查询位置。该字段在 runtime bind 或旧 eager install 成功时发布，dead sender 保持 configured。新增字段本体是一字节；实际结构 padding/布局变化仍需编译后的观察，不能由字段大小断言整个 Executor 只增长一字节。

生产改动限定在 work.rs、runtime.rs、reactor.rs、admission.rs、shutdown.rs。四个旧 cluster cfg(test) fixture 只适配私有 bind 返回值的解构。公共服务 API、embedded API、协议、配置键、原生存储和持久格式没有修改。

## 冷启动的顺序与所有权

1. reactor 已取得原 busy claim，并持有完整 Connection/Permit。
2. 缺 sender 时调用借用 starter；已有 sender 的热态直接 try_send。
3. starter 用现有 `Shutdown.active` Mutex 与最终 STOPPED 串行化；STOPPED 先发生则拒绝。
4. 创建原容量 1 Task channel 和一次性的容量 0 readiness channel，工作线程按系统允许的集合恢复 affinity。
5. 工作线程在 **Source.with_engine 之前**发布 readiness，然后等待第一个 Task。Source 的任意阻塞、重入或异常均不在启动握手内。
6. starter 发布 sender，释放 Shutdown.active，随后原 dispatch 接受 Task。任意 Source callback 只能发生在这一顺序之后。
7. 未发布启动失败先关闭 sender，离开 Shutdown.active 后再 join；join 完成后 dispatch 销毁 Task/Permit，再释放 busy 并唤醒等待者。一次性 readiness 资源不保留在热态。

旧 eager install 只供捕获失败时保持原继承位置，以及已有私有测试 fixture。首次错误从 bind 移到真实 offload 的时间变化必须明确：成功 bind 后的未发布启动失败会关闭该请求连接、保留普通连接，并允许后续首启重试；一旦 sender 发布，worker 断连就是原终态，绝不自动重启或重放脚本。

### 原任务生命周期没有再重写

从 `Retain the accepted first Task` 注释到原 worker closure 末尾的 **4,975 字节**生产主体，与 c721 逐字相同，SHA256 为 `a4eef5680e1633480c508a0e76522eecc5d5c8716d82299f7c93c15f520de2af`。它包括已确认的 Source-prelude retirement 修复、receiver-before-release、panic 传播、completion/permit 回交，以及健康任务内层作用域中 Task/Delivery/Waiters 的完整析构。

新启动逻辑只位于该主体之前。它没有将任意 Source view 放进 Shutdown.active 锁内，没有只丢弃 waiters 而留下 Task 尾部，也没有引入常驻强 Waiters 或 Source factory 环。

## 平台与未使用成本

服务自身改变 reactor affinity 的调用在 admission.rs 中全部受 `target_os = "linux"` 约束。非 Linux 的 Affinity 是空值，capture/apply 无系统调用，使用同一延迟启动路径；不再以没有实证的继承风险维持非 Linux eager worker。当前尚未在其他平台编译或执行，这只是源码边界结论。

Linux 在旧 install 的准确位置做一次 sched_getaffinity，避免首次 offload 从已固定 CPU 的 reactor 继承窄 mask。固定 CPU 环境下，新线程仅在当前 mask 与 bind 快照不同时请求还原；相同时不尝试 set。成功请求由内核按当时存在且允许的 CPU 集合过滤，不再要求 readback 与旧快照精确相等。若原快照与合法可用集合已完全不相交，sched_setaffinity 的 EINVAL 保留新线程当前合法的 inherited mask；其余初始化错误继续返回。这是调度还原，未改变任何数据、Lua 或持久化边界；不承诺外部逐线程重绑时的调度轨迹逐字相同。

该边界来自 Linux API 的实际合同：sched_setaffinity 成功后的有效集合可被内核静默收窄；请求不含当前存在且被允许的 CPU 时可返回 EINVAL。仓库 admission.rs 的 colocated 也明确考虑运行服务失去原 CPU 集合。此处仅做源码与 API 审查，**未修改 cgroup/cpuset、未运行动态集合实验或新增异常探针**。来源：[Linux man-pages sched_setaffinity(2)](https://man7.org/linux/man-pages/man2/sched_setaffinity.2.html)，ERRORS 与 NOTES。

初始 mask 不可观察时保留旧位置 eager inheritance。这条降级仍有线程/通道成本，不能写作所有 Linux 环境均零资源。Linux 固定大于 CPU_SETSIZE 的 mask 同样可能落入原点 eager fallback；不增加动态 mask 分配或通用调度框架。

| 路径 | 本候选的成本边界 |
| --- | --- |
| 未编译 Lua | 新 worker/Startup/capability 代码均受原 feature cfg 移除；实际 no-Lua build 尚待执行 |
| 完整构建，embedded | 不调用 bind/prepare，不创建 TCP worker；没有新增 capability 查询；结构布局仍待测 |
| 完整构建，TCP 未 offload | 正常 capture 成功时无线程、Task channel 或额外 Source lease；Linux 一次 capture syscall，TCP owner 持 inline mask |
| 普通 GET/SET turn | 原 offload 判断以外没有 starter 调用、初始化锁或 Source clone；完成轮询仍原样存在 |
| 首次真实 Lua handoff | 新线程、原 Task channel、短暂 readiness channel、affinity 与 shutdown fence 成本全部发生在首启内 |
| 已启动 Lua handoff | 原 sender 查询/try_send；新增借用 starter 参数不被调用，实际寄存器/代码布局代价需正常 O3 验证 |
| 已发布 worker 死亡 | 原 disconnected sender 保留，释放拒收 Task/Permit/busy；无重启 |

原 busy Arc、每 reactor eager Completions Arc/Mutex，以及两个 Config/共享 Random 等资源仍存在。本候选只解决 worker/channel 的启动边界，不能据此宣称整项 Lua 模块化已完成。

## 共同 oracle 的证据边界

共同 work_lifecycle_tests.rs 和 embedded oracle 在两臂逐字相同。新增观察点是 cfg(test) 的真实 Task channel 创建计数、真实 `nazo-lua` 线程入口/出口，以及 Source Arc/Drop；它们不是另一个 runtime 或虚构的 Source view 标记。测试通过真实 bind 和真实 reactor，candidate 的薄适配器只把真实 Bound 借用 starter 传入真实 run/dispatch。

冷资源 oracle 先跑普通 SET/GET/EXISTS/EXPIRE，再跑不 offload 的 FUNCTION LIST/FLUSH、排队后 DISCARD 和 SCRIPT LOAD。普通响应必须相同，新增资源不得出现。然后它完整退出 reactor、销毁 runtime、确认所有 owner 已退休，才直接断言 `(Task channels, worker entries, Source owners, sender handle) == (0, 0, 1, false)`。parent 预期是 `(1, 1, 2, true)` 的精确断言失败。watchdog、timeout、零测试、其他 panic 都不能充当此反证。

其余测试覆盖首次/热态 EVALSHA、EVAL_RO、带 Lua EXEC、FUNCTION LOAD/FCALL、两个 reactor 同一首次 owner、Source prelude 重入 shutdown、真实 binder 路径的已接受 Task 后 Source 失败、公开 SHUTDOWN 后冷 handoff、嵌入式 Commands/Request 同步路径与 Linux affinity。启动拒绝通过明确 cfg(test) hook 注入，不声称人为耗尽 OS 资源。Linux affinity 初始化拒绝的线程退出钩子会读取 shutdown.info；它必须在 starter 释放 active 锁后完成，避免仅靠静态注释宣称 join 在锁外。

五个已发布 work_tests 断言保留；仅两处直接写私有 sender 的 fixture 改经显式测试发布适配器。反向替换这两个调用后，原文件的非空白 token 序列完全相等。parent adapter 只有原 sender.set；candidate adapter 同时标记网络 capability。健康 Task 与 Source-prelude 的原断言没有删减。

当前计划 Linux full-default 每臂选择 16 项：11 个新共同测试加原 5 项。预期总共 31 正例和 1 个精确冷资源基线断言；这只是计划，实际执行数仍为 0。至少两 CPU 的 affinity 门禁是明确的环境要求，不能在单 CPU 上当作验证成功。

## 后续验证与接受标准

先用当前同源 oracle 冻结两个实际源码叶，再在新鲜 full-default O0 libtest 上执行；另外执行最小 no-Lua 实际 build。保留完整源/锁/rustc argv/Cargo producer/ELF body/所有权回执，两个臂都必须真实重编 first-party，不能接受共享 target 的陈旧产物。详见 GATE_PLAN.md。

正确性只允许进入正常 O3 实验。继续使用原完整 5 driver、6 ELF builder 和原 Lua driver/fixtures/run，不引入专用优化 benchmark。原 run 已有 `process_cpu_before_lua_ns`、`process_cpu_through_first_ns`、`startup_through_first_observed_wall_ns`、preparation/first/warm 分段；必须比较构造至首次的累计 CPU 和 wall time，不能仅用绑定时少一条线程或预热吞吐认定收益。普通 TCP P1/P16/TCP4、embedded、真实 A/A、所有负项和资格失败均需保留。

目前没有任何可接受的性能结论。已有 EVALSHA 微优化的普通路径退化也说明，局部指令减少与全局 Pareto 改善之间必须靠真实完整构建验证。

## 本地冻结身份（尚无研究 commit）

- common planned tree：`c505a99d95e717c3ced44ff7f7ba480222be7eb7`。5 个源码覆盖文件加完整 manifest，共 6 个路径。
- candidate planned tree：`d72e3d13adf09e588db351d8eac7640ca9147208`。13 个源码覆盖文件加完整 manifest，共 14 个路径。
- 两臂唯一计划 parent 均为 c721；manifest 各 2732 条，已有 2730 条按基线逐条保留，仅更新改变文件并加入两个 oracle 文件。
- 冷资源精确目标断言位于冻结 `script/work_lifecycle_tests.rs:667:5`；共同源码两臂逐字相同。
- rustfmt 29 个隔离文件实际 exit0；两个 planned tree 的 `git diff-tree --check` 实际 exit0。无 Cargo、rustc、产品、实际单测、性能执行或 ref 更新。

首次 freeze 的 Python 逆变换校验因为 rustfmt 把私有测试 setter 拆行而 exit1，发生在写树之前；原脚本/输出/回执保存于 `preparation-failures/freeze-r1`。修订仅将空白归一移到两个精确 inverse 替换之前，保留两个调用数量与完整旧测试 token 相等断言；第二次准备 exit0。此失败不计为产品编译或测试。

交付以 `source-review-pins.json`、`source-leaf-planning.json` 和两个 `root-freeze-*.json` 为准。早期 draft/pins 与旧 affinity 精确 readback 方案完整保留在历史目录，不能用它们替代当前冻结身份。
