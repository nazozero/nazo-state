# U12：首发事件与延迟评价合同

这是下一次外部实验的可执行准入与判定规约。本轮没有运行它，也没有修改生产引擎。
继续使用 U11 的 observer/PMU/scheduler 工具；本轮新增的 `first_trigger.py` 只做离线
请求链审计。没有收到的内核事件、实际 enqueue、内部阶段或硬件计数一律为 unknown。

## 1. 四类指标必须各有自己的实验身份

| 评价目标 | 观测边界 | 必报项目 | 不可替代成什么 |
|---|---|---|---|
| 单键工作成本、容量 | 固定完成数、无逐次计时阶段 | 同阶段 wall、进程/worker CPU、完成数、错误、语义校验、每 worker 数据 | 不能配上另一个 full/sample pass 的尾分位 |
| 旧协议的到达体验 | 绝对计划 due → adapter/API 返回 | 全部计划项、计划/开始/完成数、截止前完成、暖机传入、排空、按计划秒分布 | 不能称真实 producer enqueue → server completion |
| 实际端到端体验 | 客户端计划/实际提交 → 客户端完成 | producer lateness、实际队列驻留、API wall、传输/完成、drop/reject、资源总账 | 不隐藏未发出或未完成的计划项，不与旧隐式 FIFO 曲线拼接 |
| 引擎内部剩余成本 | 同请求内部语义阶段及线程状态 | hash/识别、锁尝试/取得/释放、查找/修改、callback、分配/Drop；同域事件和计数 | API wall、CPU 总差、PC 命中或 Callgrind Ir 都不直接等于某阶段 ns |

默认 Nazo 保留 RandomState。官方 Kevy 7.0.0 是主对照，私有高位路由或 prepared
读都只能单列诊断。固定键类型、payload、分片数、内存模式、所有权、校验及写语义。
mixed20 的幂等写、mixed50 的版本 1 写、changing_write 的交替真改值是不同合同。
取回原 CNB open trace 继续标 F8/U9；若要评价当前 F9，另冻结 F9 派生 harness 和新 ELF。

## 2. 先定义“首次”，再看数据

U9 原始字段为计划到达 a、前 API 结束 p、before_wait b、after_wait w、API 开始 s、结束 f。
同 worker 后项的计划到达记为 a_next。定义：

```text
I = max(p - a, 0)                         前 API 结束产生的继承欠账
G = max(b - max(a, p), 0)                 前项后处理及当前生成新增
W = w - max(a, b)                        pacer 返回新增
D = s - w                               返回后至 API 前
S = f - s                               adapter/API 墙钟区间
R = f - a = I + G + W + D + S
I_next = max(R - (a_next - a), 0)
```

**FIFO onset** 定义为 I=0 且 f>a_next 的请求。它使下一项开始继承欠账。
首发位置是 b/w/s/f 中首次越过 a_next 的区间；它只回答“在哪一段跨期”，不回答物理原因。
I=0 仅表示上一 API 已结束，不表示其 HDR/trace 等后处理已结束或 worker 空闲。
最后一项没有计划后项，不能凭空构造继承请求。f==a_next 不产生正欠账。

全场最早 onset、预注册阈值的第一次越线、最大尾事件的祖先是三个问题。当前分析器
只给无阈值 FIFO onset，不把最大事件称为最早，也不声称找到了首次微小 pacer 迟到。
完整 CSV 按 worker 输出；先比较同域的下一到达时刻，再确定最早跨期，不能按文件行号。
`earliest_measured_onset` 按发起项的 arrival cohort 选择；暖机项跨测量 due 的事件仍属于
warmup onset，其欠账必须在首个测量请求保留，不在边界清零。

`first_trigger.py` 要求显式完整/摘录声明、SHA、原始 schedule、顺序及前序链接。
完整声明须满足从每 worker 首项开始、所有计划项唯一连续、暖机及测量均覆盖。
片段可以复算局部位置，但全局 first 字段为 null。仅有每项前一 API 的标量指针不能
恢复更早事件；截断在正欠账处不能补造零欠账起点。exit 0=结构完整，1=摘录未知，2=无效。
这些状态都不等于物理归因通过或性能排名通过。

## 3. 外部采集最小记录

运行清单至少绑定源码/依赖/ELF、命令、随机种子及 salt 生命周期、CPU/core/SMT/NUMA、
实际 affinity、PID/TID、cgroup 与所有祖先、boot/clock/time namespace、计时模式和阶段。
U9 的 worker 编号及 configured_cpu 不能代替 TID，进程相对 Instant 也不能事后猜为绝对
CLOCK_MONOTONIC。新采集保存同一时钟的绝对端点或夹逼锚及最大误差；误差大于要归因的
区间时保留未知。host/guest 同名时钟、相同 boot 信息不足以证明两个时钟域可直接相减。

每请求记录如下，未适用字段留 null，并注明观测位置，不能用 planned_due 填 actual_enqueue：

| 字段 | 意义 |
|---|---|
| run、phase、worker、TID、job、role、key identity | 运行及请求的可连接身份 |
| planned_due | 不随迟到重置的计划到达 |
| loop_enter、prepare_end、pacer_enter/return、loop_end | 生成、等待和记录开销；loop_end 与 API 返回分开 |
| actual_emit/enqueue、dequeue、client_complete | 仅真实外部 producer/队列协议记录 |
| api_enter/exit | 调用合同 wall；写 owner Drop 和读校验边界显式说明 |
| internal stage/lock identity | 仅诊断 pass 记录，不在默认低干扰容量 pass 强加逐阶段探针 |
| status、scheduled cohort、completed_before_cutoff | 所有计划项的完成、错误、超时、丢弃及截止状态 |

固定缓冲在测量前分配并触页，测量期间不格式化/写 CSV；记录丢失和 overflow 即使失败也保留。
保留暖机、无积压前缀、首发及恢复后缀。只在尾延迟出现后打开 tracing 会丢掉触发源。
若环形缓冲未保住起点则标为前史截断；不能用无丢包计数推断没有覆盖到的过去。
为取回原件可先只交完整轻量请求 CSV、计划、原始收据和 SHA，不必重跑 216 个进程。

## 4. 用“阶段 × 执行状态”记账

对每个实际请求阶段，以同域、无损、带初态的事件链分为：scheduled-oncpu、runnable-offcpu、
blocked-offcpu、unknown。各格按同一半开时间区间求交并精确相加。虚拟计划欠账是传播维度，
不能和线程物理时间相加；多个请求可能重复继承同一停顿，多 worker 的区间也可能重叠。

物理原因作为有证据的标签：

| 机制假说 | 首发窗必须出现的证据 | 反证或不足 |
|---|---|---|
| pacer 定时器迟到 | 本次 syscall/请求 deadline、对应 timer 到期、wakeup、恢复运行 | 函数端点没有证明 sleep 真正发生；无 expiry 不能区分晚到期与晚运行 |
| runnable 排队 | 明确 wakeup 或 runnable switch-out，至 switch-in 的同 TID 连续区间 | schedstat 总增量不定位请求；无法观测的 event gap 不是 runnable |
| 本层/祖先 quota | 精确 cgroup 身份、祖先预算和同窗 throttle/unthrottle 或可限定区间的原始证据 | 本层零增量只约束可见本层；不能排除祖先或 host |
| 引擎锁 | API 内 lock 尝试/获锁/释放、锁地址/owner 链及 owner 执行状态 | blocked 不等于锁；API 前 pacer 窗不支持当前请求持锁等待 |
| CPU 自旋/识别/比较 | 对应 API 内语义阶段的实际执行及正确 PMU/CPU 作用域 | sampled PC 位置不等于该指令 cycles，guest oncpu 仍可能被 host 停跑 |
| host 停跑 | host vCPU thread 的调度事件与 guest 时钟映射 | 投影 steal=0、guest sched_switch 或短校准不能单独排除 |

同一个锁等待可以由 owner 被调度出去延长；同一个 runnable 区间可以与 quota 重叠。
不把 lock+quota+runqueue+steal+FIFO 作为五个独立“成本份额”相加。每个字段保留 unknown
预算，缺 PMU 就不报 cycles/IPC/缓存份额。真实事件转换器须在目标内核已验证，保留原始
event format、初态、loss 与时钟证明；U11 的 overlap 检查器不能替代采集。

## 5. 低干扰与因果验证的最小顺序

1. **恢复既有原件。** 先取 #62 两个选中运行的完整 warmup→drain trace、原始 receipt 和
   trace audit，再扩大到其余已存在的原件。可重建全部 onset/传播/恢复；当时没有采集的
   sched、timer、host 数据仍然缺失。不要用重跑生成的文件冒充旧 run。
2. **准入一次。** 优先四个独占物理 worker 核和独立 housekeeping/producer 核，控制 SMT
   sibling、IRQ、NUMA、频率策略与其他进程。若是 guest，诚实保留共享层级；记录全部
   quota 祖先。验证 PMU event 身份/非零计数/时间覆盖和完整调度事件，失败即停止该归因。
3. **验证测量系统。** 用相同到达序列的 noop、指定 API 前 pause、指定 API 内 pause、
   已知锁 owner、受控同核竞争等有限正负对照。期望首发段和已知事件必须匹配。quota 对照
   只有在可控独立 cgroup 且祖先可见时执行。合成时间戳通过不等于这些真实正对照已完成。
4. **有选择地补真实首发窗。** 原 U9 协议复测沿用其原身份另起 run；当前 F9 必须另建
   对称新协议。固定到达率、工作量、计划窗口、最多运行数和停止条件。为观察稀有事件
   预先限定暴露时长；没有遇到事件仅记未观察到，不自适应反复追加直到得到想要的尾。
5. **保持 observer 独立。** 容量用固定量 none；同进程 none/clock/sample/full 平衡顺序
   固定表、盐、线程和请求流，每 pass 用自己的完成量、CPU 与延迟。API/内部 trace 是独立
   诊断状态，控制其记录成本、页面和代码路径。任何差值是整个干预效应，不是可移植读钟常数。
6. **只为通过因果门的引擎成本做候选。** 同 API 内、同安全语义、可重复剩余成本，加能
   预测并被反证的对称干预。验证默认安全读、普通混合、真改值写与同负载 tail；同时报告 CPU
   和超期/排空，保留不利重复。若收益不稳定、靠改协议/削弱安全或损失写入优势，停止候选。

线程自己 sleep 与独立 producer 是不同协议；改变 timer slack、spin、批量 admission 或丢弃
迟到请求也是协议/调度干预。可以用于检验机制，不能包装成引擎优化。删除某个暂停的离线回放
最多是固定其余时刻的会计反事实，不能承诺真实吞吐或 P99 改善。

## 6. 报告与停止条件

P99.9 按自己的请求群体保留至少 100,000 样本门；这只避免极少尾样本，不证明独立同分布。
报告请求级结果同时报告独立 run 和 episode；同一次停顿传播出的数百项不是数百个独立首因。
完整计划里的未完成/超时不能从分母删去。不要相减分位数；逐项可加的区间只在逐项上相加。

当前已知结论：选中 21.363 ms 位于 API 前，FIFO 传播已验证；机制尚未知。主 F9 官方读
CPU 差约 +0.83 ns/op，但另一同进程合同为 1.167×，两者均保留；这既不是稳定普遍缺陷，
也不是所有引擎内部差额的上界或“已经最优”的证明。Callgrind/prepared 可用于提出识别路径
假说，不能为这个 API 外停顿提供引擎补丁依据。

只要首次触发事件仍缺连续调度/定时器/祖先或 host 链，就停在对应 unknown。没有新的已证实
引擎成本，就保持生产代码 0 改动；不以更多相同跑分替代缺失证据。
