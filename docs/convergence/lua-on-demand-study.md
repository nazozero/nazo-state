# D：原生按需 Lua 全链路前瞻研究

## 当前冻结边界

生产共同基准为 `f7ca67585c30881278bb97f2153fb146707bac0a`，tree `08034138594034b3429e3634ae51eeb338bf970a`；候选为 `c75287c813c0bd89055128c993192cf76de910c5`，tree `51d8cd635cafd775f97609b33b158a21bdb2473c`。原生产基线是 `7b434a55b2d6718453ed5857234efed7c9eda8cb`。比较固定这两个生产树，共用研究驱动；研究工具提交和生产提交分别记账。

**协议已在私有门及其独立产物审计实际通过后冻结，尚无本研究性能结果。** 私有原始收据 34,600 字节，SHA256 `feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba`；独立原始收据 8,620 字节，SHA256 `1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f`。独立运行 `48836224319` 完成 857 项检查、零 findings，包括 567 个源输入的原生 Git 核对和两个测试 ELF 本体重哈希；rlib 本体未保留的限制仍在原收据内，不将其元数据冒充本体重哈希。协议状态为 `frozen`，分析器锁定 canonical 协议指纹。冻结不代表性能通过；两个性能臂仍须各自完成共同公开语义门与实际构建身份核验。

原始 gate 文件逐字保存在产物中，分析器核其 hash、来源 SHA/tree、原 `status=complete`、11 个指定 exact 全部通过、唯一预期反事实失败和四项输入恢复旗。原收据没有顶层 `passed`，不另包装为假想原件。独立审计也保存原字节，检查 `verified`、空 findings、实际 checks、candidate/tree、11 exact，以及 normal/negative 两个 ELF 的 SHA/bytes/实际 codegen。实际独审的 codegen 是平铺 flags，逐项对照 producer 的 `actual_codegen.flags`；完整 features 仍由 producer 验证。其 producer_receipt_sha256 必须绑定同一个原生产收据，evidence inventory 和 auditor source 指纹保留，不将普通文件 hash 冒充签名。原先对独审 codegen 包装形状的首次拒收日志保留；依据真实原件修正结构匹配，没有放宽任何编译参数或来源要求。

曾发布的 `e97b5a09177f3f16ac79c3224478cb348a143eb2` 在独立最小语言 probe 中暴露 E0499 捕获借用问题，c752 追加最小捕获修正。这里不把语言 probe 冒充产品 CI 日志；原 CI 与失败证据保留。修订发生在本研究产生性能数据之前。

本目录的 Python controls 仅使用合成收据，不执行 Rust、产品、服务或性能。它们检验测量合同及反证拒收，不替代私有/公共正确性门和实际构建。

## 固定的 54 个逻辑格

每组均覆盖 Embedded/TCP × Memory/Write/Sync，性能固定 RESP2。能力和语义的公共门另覆盖其源码模型定义的协议与存储行为。

| 组 | 工作负载 | 逻辑格 | 每格配对 | 每次观测 |
| --- | --- | ---: | ---: | --- |
| Cold | 首次 PING、EVAL、FUNCTION LOAD 后 FCALL | 18 | 6 block × 4 rep = 24 | 全新进程、构造、首 ACK、首业务 ACK、验证、关闭/必要重开 |
| Steady | 未使用 Lua 的 GET、已激活 Lua 的 GET、热 EVAL、热 FCALL | 24 | 6 block × 1 rep = 6 | cold 1、warmup 32，随后至少 5 秒且至少 10,000 个真实命令 |
| Activation | ordinary GET 与首次/热 EVAL 或 Function 事件并发 | 12 | 6 block × 4 rep = 24 | 5,000 GET/s，连续三个 2 秒窗口，每窗 10,000 个计划请求 |

单面板 1,728 次观测：Cold 864、Steady 288、Activation 576；AA/AB 总计 3,456 次。计划按 block、case、rep、order 展开，case 按组、path、mode、workload 的协议顺序排列。每对相邻执行；`(case_index + block + rep) % 2 == 0` 时 parent 先，反之 peer 先。Cold/Activation 每 block 两对 parent 先、两对 peer 先，Steady 六 block 总体三对各先。

**全部 54 格 AA 完成并通过后才能开始任何 AB。** AA 两角色使用完全相同的实际 ELF 字节。不能按组提前放行 AB，不能删去不利配对、替换离群值、重复失败格或调整阈值。所有 6/24 个配对比值与六个 block median 保留；24 对不假设统计独立，不做伪精确的 IID 置信区间。零分母保留为不可计算，必需的 AA 门失败。

既有 completion 原实验的独立复算提供了新的顺序反例：TCP Memory GET 的同 ELF AA 六对比值为 `[0.8870, 1.1242, 0.7191, 1.2460, 0.8479, 1.3202]`。总 median=1.0056 会通过原 ±5% 门，但两种先后顺序明显翻转。原 completion 门和原始数据不回改、不重跑。当前按需研究尚无数据，因此事前增加质量约束：每个 AA 主指标的总 median、parent-first 分组 median、peer-first 分组 median 必须分别满足原同一上下界。Steady 每层 3 对，Cold/Activation 每层 12 对，全部配对仍保留；不增加样本、不放宽阈值、不择优重测。反证控制使用上述实际比值，确认总门通过而新顺序门拒绝。

## 原生完整能力与实际二进制

沿 A 冻结源码的原生默认 release：O3、ThinLTO、debug 1、CGU 1。完整默认能力包括 Lua、replication、cluster、sentinel、vector、timeseries、probabilistic、JSON、search。实际 Cargo artifacts、runtime rlib 字节、rustc 参数和依赖 feature/profile 都需核验，不能把 default、all-features 或旧 D 的显式 feature 列表混为一谈。研究不采用旧 LTO off/debug 0/CGU 128 配置。

库可作为 ThinLTO 输入在最终链接时完成优化，不能要求每个库的命令字面含 `lto=thin`；最终服务器、驱动、公共测试 ELF 必须实际采用该设置，库不得显式关闭 LTO/bitcode。附加的 `retained_path`/`artifact_path` 仅指保存位置，不能误判为构建时输入变化。库一致性比较使用原 path/SHA256/bytes。

原生产基线 7b434 的 tree 为 `a3c943e2e5a95b24196718f14f611f824f8caddf`；CI 另外证明从它到公共模型基准 f7ca 只有公共测试/研究说明与 manifest 差分，没有生产实现变化。

两个公共 exact 是 `cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage` 和 `protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage`，分别位于 `lua_runtime`、`tcp`。它们使用与被测产品相同的真实 runtime rlib；冻结 f7/c752 的七个公共源码文件及 Cargo 配置逐字比对。按需资源、停止准入和反事实失败门由独立的私有正确性研究证明，不借公共 exact 名称扩大覆盖。

## Cold：完整的构造至首业务 ACK

Embedded 的起点在 Store 构造之前；TCP 的起点是 Python 记录的实际服务器 `before_spawn_ns`，包含进程创建、监听器就绪和客户端连接。不能用客户端 connect 开始时间替代 TCP 服务端启动成本。TCP 就绪只读取服务器 stdout 的 listener-ready 行，不发送 PING、INFO 或探测连接。核 owned PID 的 INFO 统一在业务完成后的 verify 阶段；核对失败使整格拒收。

首次 Function 包括 FUNCTION LOAD 和随后 FCALL。分别保存构造至 LOAD ACK、LOAD 自身 send→ACK、FCALL 自身 send→ACK；主 `first_use_cost_ns` 从构造计到 FCALL ACK。首次 EVAL/PING 计至对应 ACK。没有首 ACK 前的 SET、脚本、函数或 catalog 预热。

事前审查发现 `/proc` 和 JSON/histogram 观测会夹进冷链，已在任何采样前修正：cold 的 open/first/business_first 仅保留轻量 monotonic/CPU 边界，内存字段为 null，明确 `deferred_until_business_ack`。cold lifecycle 初始内存也为 null，标记 `initial_snapshot_deferred_until_business_ack`；cold TCP ready 的原 `/proc` 字段为 null，不做该次探针。只有最终业务 ACK 后的 `cold_after_memory={observed_ns,memory}` 才记录第一次 RSS/PSS/threads，真实时间不得早于 ACK/最后 quiet phase 的冻结结束，或晚于 verify 开始。其他阶段不能使用该例外；这些延后数据不能称为构造或 ready 时的内存。

JSON、histogram、预分配、观测和正常关闭成本仍在 driver lifecycle/complete-cell 总账内。Cold 只报告每次实际样本、配对 median/min/max 与六 block median，**不估计 Cold P99**。

## Steady：热路径及未使用 Lua 的负控

prepare 含普通 32 字节值和计数器 0 的两个 SET；GET-active 另做一次 EVAL，FCALL 另做一次 FUNCTION LOAD。相应首次请求 1 次、warmup 32 次之后，测量同时满足至少 5 秒和 10,000 个 ACK。prepare、cold、warmup、verify、close/reopen 和 driver lifecycle 均保留，提前初始化的成本没有消失。

主吞吐使用实际 measure ACK 数/measure wall。主 CPU 使用该阶段的独立进程 CPU：Embedded 只计 driver 一次，TCP 计 driver+server 两个不同 PID。P99 从完整整数纳秒频数用 nearest rank `ceil(N×99/100)` 计算。send→ACK 是请求发出边界至原始回复接收的观测；协议编码/nonce 准备、校验和直方图等也在相应 phase 或 lifecycle 总账中，不能把 scoped latency 解释为单独的 Lua 引擎耗时。

终态要求 GET-unused counter=0 且存在；GET-active counter=1；热 EVAL/FCALL counter=N+33，nonce 与全部已 ACK 的业务 Lua 前缀相等。FUNCTION LOAD 执行 Lua 注册代码，但不增加业务计数器，不能把它称为未执行 Lua。

## Activation：固定到达计划、首次激活及热事件

两个 lane 就绪后记录 `start_ready_ns`，epoch 固定为该时刻后 20 ms；线程启动、等待和余量均计入 pulse/whole。ordinary lane 保留成功完整格的全部 30,000 行 `[index, scheduled_ns, send_ns, ack_ns]`。`scheduled = epoch + index × 200,000 ns`；迟到后追赶原计划，不能重置 epoch、删除等待或将晚 ACK 移到后窗。按 index/10,000 划分窗口，分别重算 schedule→ACK 和 send→ACK 两套完整频数，每窗各 10,000 个样本。

第一 Lua 计划在 epoch+2s，热事件在 epoch+4s；首次 Function 是 LOAD→FCALL，热事件为 FCALL。保留事件每条实际 send/ACK、counter/nonce、完整 first/hot bracket。首次激活越过第二事件计划时，必须报告 spill，第二事件等前一事件完成，原定窗口和计划不移动，实际迟到不裁剪。这里只观察真实公开 API 的并发行为，不将其冒充内部 pending>1 或特定原子区间的证明。

同时保留 ordinary 的 `[send,ACK)` 与 `[scheduled,ACK)` 对 first/hot 实际半开 bracket 的两套 overlap。零长度区间不相交；空集合 count=0/max=null。小于 10,000 的 overlap 或事件集合只给个体/count/max，不据此宣称 P99 改善。Lua 单个事件不报告 P99。固定 offered rate 不属于吞吐改善；实际 drain wall、迟到、全部 ACK 都保留。

pulse 一个粗阶段包含 spawn、启动、三个窗口、所有 ACK drain 和 join。两个 lane 的延迟之和可以超过该阶段 wall，不能套单连接串行不等式；每条 lane 自己的请求与 event 顺序仍严格核验。核心循环不做周期性 RSS；first/hot 业务 ACK 后各做一次真实内存采样，ordinary 继续，观测成本仍在总账。

## CPU、内存、持久化及 AA 门

CPU 隔离按 Linux guest 实际 sysfs 的 `(physical_package_id, core_id)` 整组划分：以二元组升序排列，最后一整组给 driver，其余所有整组给 server，组内 CPU 升序。至少观察到两组，否则在产品构建前拒绝。每个 allowed CPU 的 package/core/siblings 三份原始 ASCII、路径、字节数和 SHA256 均保留；分析器根据原文重建分组、核 `siblings∩allowed`、检查完整唯一覆盖，并核角色不共享观察到的核心。server 的列表按组顺序展开，不误要求跨组数字排序。部分 affinity 可以只包含某核心的一部分 siblings，但未允许的 CPU 不擅自加入。AA/AB 必须保留同一 topology 原件。

这些证据只说明 guest 观察到的拓扑与本研究角色划分，不证明宿主物理独占。旧 completion 使用的 server `0,1,2` / driver `3` 在其观察到的 `[0,1]` / `[2,3]` 两组上共享核心；这是新协议事前收紧隔离的具体动机，不把它宣称为旧顺序效应的原因，也不改写旧研究结果。新比较始终限于本次记录的 CPU 组及 partition，样本数、窗口和 AA 阈值保持原定值。

| 组 | 主 AA 指标 | 成对 median 容差 |
| --- | --- | --- |
| Cold | first-use、完整 cell wall、完整子进程族 CPU | 各 ±10% |
| Steady | throughput、measure 独立进程 CPU/ACK | 各 ±5% |
| Steady | measure P99 | ±15% |
| Activation | 三个窗口各自 schedule→ACK P99 | 各 ±15% |
| Activation | 完整子进程族 CPU / 实际 pulse ACK | ±5% |

Activation CPU 分母为 EVAL 的 30,002 或 Function 的 30,003 个真实 workload ACK；其分子完整包含启动、prepare、verify、关闭及必要重开的子进程 CPU，明确是摊销账，不能把它说成 2 秒窗口或单个 Lua 请求 CPU。同时保留 pulse 内独立 PID CPU/ACK 作诊断。outer `RUSAGE_CHILDREN` 已包含等待回收的 driver/server/reopen，不能再与 inner CPU 相加；Python runner CPU 单独披露。同一个 panel collector 在格间只做 Python 文件/哈希/审计工作，不创建或回收子进程，因此下一格的 children-before 必须等于前一格的 children-after（user/system 分别检查），避免累计账被反复从零开始而重复摊销，或漏掉格间活动；collector CPU 必须单调。AA 与 AB 是两个独立 Python collector，这项连续性检查不会跨面板硬拼。

原始 CPU 前后计数、PID、wall 起止、RSS/PSS/threads、样本向量占用都保留。内存是整个进程的观测，不减去测量工具或库的估算开销，不执行 GC/trim。浮点 rusage 秒转 ns 是单位换算，不承诺实际纳秒精度；仅有固定 1 ms 的“outer 未漏掉 inner CPU”舍入校验余量，不能用于调整收益。

每个真实回复都由同源 Rust 驱动核验。最终 GET 和 FUNCTION LIST WITHCODE 原始字节进一步由独立分析器解析；函数库数量、名字、完整源码和函数名都检查。业务回复要求 `[source_id, bulk nonce, integer counter]`，source_id 区分 EVAL/Function。原始逐请求 wire 转录并未全部保存，不能把 source-verified histogram 宣称为那种转录。

Write/Sync 正常关闭后重开同一原生存储，再核 counter、普通值和必要函数源码，不再执行 INCR。Embedded 同时直接读原生存储。只承诺实际正常 close/reopen 的保证，不外推 crash、断电或所有失败路径。

## 执行、原始数据与拒收

完整工作流 `d-demand-performance.yml` 的 job 300 分钟；全局软预算 270 分钟，每格 180 秒。编译与公共/私有门先完成，测量不与它们重叠。独占重型锁、不同 driver/server CPU 集和逐格新存储保证研究内部资源隔离；保留主机计数和 AA 自检，不声称完全控制共享 runner 的其他任务。

每个 cell 的 driver.stdout 单独存放，runs.jsonl 只存相对路径、bytes/SHA256、角色和 outer 生命周期。分析器先将每个 panel role 的完整 identity 绑定到协调器 manifest.builds 的实际 parent/candidate，再核原 link-driver 命令、core/server 的直接 extern 输入、Cargo.lock 源证明、common source 库存及已保存的 driver 源字节。它逐格读取、对原文件和 command.json 核 hash、实际参数、命令起止，再复算时序、计数、终态和全部频数；不在内存积累整张 arrival 原表。完整派生窗口频数流式写入分析结果旁的 `*.windows-N.jsonl`，主报告只留摘要、频数指纹及全部成对比值。

成功完整格才保证全部 30,000 个 arrival 原始行。普通错误会尽量输出已验证的 arrival/Lua 前缀；panic、SIGKILL 或进程级失败可能只保留周期性计数，不能声称失败格原始表完整。任何 partial、超时、遗漏、重复、错序、坏 hash、未经验证回复或终态差异都使整格拒收，保留失败材料，不用于性能、不重测选择有利数据。该研究不评价故障性能。

离线审计入口：

```sh
python3 tools/redis_compat/lua_demand_analyze.py \
  --protocol tools/redis_compat/demand_protocol.json \
  --input /path/to/evidence/demand-aa \
  --input /path/to/evidence/demand-ab \
  --output /path/to/audit/demand-comparison.json
```

单独 AA 可作为 preflight；独立 AB 单输入明确拒绝。凡验收 AB，都必须在同一次调用中输入 AA、AB 并重新审计原 AA；不接受旧摘要或 manifest 旗标替代这次重算。只有本次 AA 的全部门通过才继续审计 AB。单面板输出只保存一份摘要，避免同时在顶层及 panels[0] 重复序列化。双面板复核 AA/AB 时序、同一 parent ELF、两份相互绑定的私有收据、同一 guest topology 原件和全局预算。AA 主门同时要求总配对中位数与两个先后顺序分组中位数全部合格。该 measurement auditor 核实际构建/门的身份收据，但不声称重新 hash ELF 本体；实际 ELF/rlib 均上传，由独立源码/字节审计闭合。

轻量反证控制：

```sh
python3 -m unittest discover -s tools/redis_compat -p test_lua_demand_study.py -v
```

控制覆盖每种合法 case shape，以及 coordinated omission、日程重置、延迟与直方图不符、LOAD 漏计、spill 隐藏、低样本尾部冒进、CPU 双计/漏计、冷链观测混用、原始终态/函数源码篡改、normal reopen/强制关闭混淆、错误公共 exact、旧编译配置、保留路径误判、文件越界和 hash 漂移。控制通过仅证明这些审计规则的行为，不是产品性能成果。


## 事前审查的具体闭合

在任何按需性能数据产生之前，又审查了三个原审计器缺口：panel 内部自洽的二进制声明未必与协调器的实际构建身份相同；AB 单输入未能证明同次完整 AA 重算；逐格 child CPU 差额未约束同一 collector 的累计账连续。三项均已收紧，并增加只针对新边界的反证。正常 producer 的字段和执行顺序经独立源码读审确认，不为通过审计而改写计量范围或成本分母。

计时方面，phase/whole/raw CPU 时钟需单调且相互包含，TCP first-use 始于实际服务端 spawn；首 Function 的终点是 FCALL ACK；pulse 的原始计划、逐条实际 send/ACK、完整 drain 和固定 index 窗口均交叉核验。低样本 Lua 事件/overlap 不给 P99，Cold 不给 P99。partial、坏 hash、缺失原始表或终态错误始终拒收，不能用完成标志覆盖。这些结论是工具边界审查，不是尚未执行的产品性能验收。
