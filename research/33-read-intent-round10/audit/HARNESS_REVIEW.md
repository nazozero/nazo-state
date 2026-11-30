# P10 完整混合负载独立审查

审查对象为 `bench-design/src/main.rs` 的四角色原生状态引擎 harness，以及 root 确认的有限正式面板。审查稿 main.rs SHA-256 为 `1715d9573e736e0d7177a16804e4a2989f7cc5b2a89a601d2c79c02ef1b8da85`，461 行。此次审查不运行性能、不占用实验机计时资源、不修改 harness。编译、准入、最终 source/ELF 身份和正式执行另有回执；本文不把源审查写成测试通过。移入正式目录、fmt 或后续修改后的实际输入以最终 manifest 为准。

审查时已实际看到同 OS worker 的混合 warmup、预先触碰延迟数组页、原始 CPU/wall 双层 brackets、确切角色直方图及最终完整 payload oracle。没有发现阻断这一测量合同的源码问题。最终计划与冻结源码仍须一致，不能把 README 的较早建议面板当作实际执行面板。

## 1. 正式比较到底改变什么

两组使用同一个 root crate、同一个 `StoreEngine<S>`、同一个 worker 源码体。策略差异只位于 `Engine::read_pair`：旧组调用 `transaction([a,b], all Keep)`，新组调用 `read_many([&a,&b], callback)`。两者都在一个公共调用内观察同一键对，检查两个版本相等，并通过同一个 `consume_pair` 消费实际 native payload。

ordinary read、single-key update、writable two-key transaction 的源码没有策略分支。这是比两个不同完整 engine fork 更强的局部对照。不过 source 相同不是最终 ELF 证明；正式二进制仍应确认 runtime mode 未引发整个 worker 的按模式克隆/专门化。即使确认一个 worker，旧 API 和新 API 内的查找、框架工作、锁模式和局部代码布局仍一起改变，不能给锁排斥单独分配收益百分比。

此次没有把两个普通 read 拼成 atomic read_pair，也没有把二键 transaction 计为两次操作。4 个角色各计一个完整公共调用。`write_key_updates` 另计单写一键、写事务两键，避免混淆 API 吞吐和键更新吞吐。

## 2. 负载覆盖与边界

实际状态固定为 65,536 keys：32,768 单键域及 16,384 个二键组。每个 worker 分别拥有单键域和 pair 域中等大的写入区间。ordinary reads 均匀访问整个状态；readonly pair 访问全部 pair；独立写不会破坏 pair 的版本相等不变量。

因此该负载有真实跨线程读写重叠、真实分片碰撞及真实跨分片事务，但没有刻意 shared-key 热点。不同 writer 的逻辑写集互不重叠，保留的是用户要求的独立写入条件。它不检验两个 writer 修改同一个逻辑 pair、部分重叠写事务、删除/重插或 resize；这些属于独立 correctness tests 的范围，不能由最终 oracle 冒充。

只读和可写 pair 由实际哈希映射到分片，没有人为筛选全都跨分片或共享某个分片。这个选择避免将负载重新变成特殊分片热点；因此也不能声称每一个二键调用都跨分片。若需要报告跨分片比例，应从实际 hasher/源输入另行导出，不用假设填入。

root 已接受本审查提出的 RandomState ordinary control 建议：删除 stable/t1 纯写，增加 RandomState/t4 mixed20，仍为 16 条件：

| 面板 | 条件 | 意义 |
| --- | --- | --- |
| stable / 64B / t1 | read、mixed50、mix5ro、mix10ro | 无线程争用时的直接工作开销，以及不执行 readonly API 的控制 |
| stable / 64B / t4 | read、write、mixed20、mixed50、zeroROwriteTX、mix5ro、mix10ro、ro50 | 普通并发、只含可写事务的控制、低/中/高只读事务占比 |
| RandomState / 64B / t4 | mixed20、mix5ro、mix10ro | 生产默认随机哈希下的 ordinary control 和只读事务补充观察 |
| stable / 4096B / t4 | mix5ro | payload 构造、消费和同步旧 owner 析构占比上升后的边界 |

每个条件两策略 × 三重复 × throughput/latency 两 pass，共 192 进程。`mix5ro = [70,20,5,5]`、`mix10ro = [50,30,10,10]`、`zeroROwriteTX = [75,20,0,5]`、`ro50 = [20,20,50,10]`，顺序是普通读、独立写、只读 pair、可写 pair。正式 plan 若改动此表，必须在首次正式执行前冻结，并同步更新本文的面板说明。

这项设计修订在首次正式进程之前确认，不能视为从结果挑选条件。新增 RandomState mixed20 使用 `[80,20,0,0]`。它缩小默认配置缺少普通负控的问题，但不扩大成默认随机配置下所有 workload 都被验证的承诺；这个子集仍只有三项条件，fresh routing 的因果限制仍在。

## 3. 角色计数、warmup 与原生生命周期

每 worker 正式 4,000,000 calls，warmup 100,000 calls。每 100 条请求具有恰好指定的角色数量，顺序确定性洗牌。key 选择、phase salt、seed 和 worker id 构成可重建 trace；输出的 u64 digest 只用于检测请求序列差异，不能当作 SHA-256 完整性保证。

最小非零正式角色比例 5%：t1 有 200,000 该角色样本，t4 合并有 800,000，均超过预声明的 100,000 样本 P99.9 门。零角色保持 null。不是用所有角色的大样本总数给稀少角色补足门槛。

warmup 和正式 phase 在同一批已绑 CPU 的 OS threads 上运行，保留该线程 allocator/thread-local 状态。warmup 使用相同比例的真实四角色动作，不是只读预热。warmup 和正式写入都纳入每键预期版本；warmup 调用不进入正式 count 和直方图。两个 phase 中间只有必要 barrier/计时步骤，没有直方图排序或最终 oracle。

`Payload` 本身没有 Clone。单写构造一份新 Vec，原写事务构造两份；写入通过真实 callback 计算下一版本，保留原原子 API。对旧值的销毁在公共方法返回前完成，计入每次调用的测量窗口。单独的 census ELF 通过 thread-local birth/death delta 验证一写一旧 owner、二写二旧 owner 的同步析构，所有读取无 owner 构造/析构；census 有额外原子和 TLS 开销，必须保持 timing-inadmissible。

最终每个 key 的预期版本来自全部确定 trace 的增量，不依赖 engine 返回值自证。结束后核对全部 keys 的版本、长度和每一个 payload word。此 oracle 可以发现遗漏更新、错误键、最终 payload 破坏；它不是任意并发历史的线性化检查，也不枚举意外多出来的未知键。不过本面板操作不包含创建新逻辑 key 的公开动作。

正常测量中的读取校验 key、依赖版本的首尾两个 word，并实际消费它们；4KiB 条件不会每次扫描完整 4KiB。中间每一个 word 的并发时校验属于 `verify` pass，最终完整状态校验则每次正式运行都有。不能将 normal pass 写成“每次读取验证所有 payload bytes”。

## 4. 延迟窗口及采样污染

throughput 和 latency 分开运行，避免将逐次时钟开销当成最大可完成吞吐。latency 使用每角色独立预定数组，在 worker 被绑 CPU 后、warmup 前用非零 u64 初始化并 `black_box`，从而在计时外触碰 backing pages。计时循环覆盖完整 API 调用及校验消费，随后把样本写入预分配位置，不在该样本窗口内分配或扩容。

样本存储和 trace 顺序读取仍消耗 CPU/cache/bandwidth，latency pass 也仍有两次时钟及 dispatch 工作；不能把这些成本减去或声称完全不扰动引擎。throughput pass 保留同一请求 trace 和实际消费，只有每次计时/样本写入关闭。正式报告应从 throughput pass 报吞吐/CPU，从 latency pass 报对应角色分位，避免混用两个受不同 instrumentation 影响的 CPU 值。

latency 数组在进程测量后合并并排序，输出完整 ns 频数和 exact nearest-rank 分位。无裁剪、无 censored slow operations；低样本经验值另叫 `empirical_p999_ns`，正式 `p999_ns` 低于门槛为 null。三轮短固定工作面板不等于持续开放到达 SLO，直方图样本多也不等于获得三轮之间尾部的总体置信区间。

每个 worker 完成相同固定调用数后结束，较早结束的线程不再继续提供负载；进程 wall 会包含末尾排空。其结果是 fixed-work cohort 完成率，不能包装成整段始终维持四 worker 饱和的稳态吞吐。各 worker 窗口被保留，因此若完成跨度显著应一并披露。

## 5. CPU 与 wall brackets

每个窗口输出的事件顺序是 outer wall before → CPU before → inner wall before → loop → inner wall after → CPU after → outer wall after。worker CPU 不得超过 enclosing outer wall；所有 worker CPU delta 的和不得超过覆盖它们的 process CPU delta；process CPU 不得超过 outer wall ×（worker 数 + coordinator）。

warmup process window 在释放 warmup barrier 前开始，在全 worker 完成 warmup 后结束。measurement process window 在释放 measured barrier 前开始，在完成全部 joins 后结束；各 worker CPU 区间包含于 process 区间。CPU/op 是原始 process delta / 完成公共调用，包含 coordinator 及计时基础设施，不称 engine-only CPU。worker CPU/op 作为范围不同的辅助项另列。

这个 harness 没有服务器或引擎后台线程，因而不能用机器暴露的其他闲置 CPU 放宽同时活跃线程数上界。任何不合资格行都必须保留原始值、标明原因，不修正、不拟合、不重放。context switches 的前后快照也包含窄额外测量范围；不能将 voluntary switches 直接称为锁交接次数或归因为特定 futex。

## 6. 哈希配对、执行环境与因果限制

stable tier 通过公开泛型接口使用 `BuildHasherDefault<DefaultHasher>`，在同一版本/ELF 中固定键 hash 与分片路由。两 API 的请求 trace、key/value 构造及路由可在此严格对齐。它没有替换生产默认 RandomState，因此不能把 stable 的绝对性能直接说成默认生产成绩。

RandomState 每进程生成新状态，没有绑定相同物理路由。相同 repeat id 和 trace seed 不会使两个随机 hash 配对变成相同 shard 碰撞实验；比值只能是该成对运行的观察，不能独立证明全部差异来自 readonly API。两 tier 必须分表，不拼接 ratio，也不从 stable 中挑选最有利的结果代表 random。

源代码的同型 ordinary 控制能检出实验底噪和调度/完成跨度变化。即便某个零 readonly 角色的 actual ELF 路径相同，不利观察也必须保留；不能声称它被代码证明“无效”。相反，也不能把其有利变化当作 readonly API 在未执行路径上的直接提速。

整段 setup → child process exit 应按现有 `/tmp/nazo-state-round5-timing.lock` 协调；编译、重要压缩/分析也不要与正式采集重叠。不要更换 inode。CPU affinity 只固定 guest 可见的执行 CPU，flock 只协调遵守此协议的会话，两者都不证明宿主物理独占或 PMU 因果。raw output、唯一 attempt、参数、plan、实际 ELF 和源码必须一并固定。

## 7. 采用与报告的检查项

- 仅在 source/ELF 冻结、正式 preflight/正确性门禁完成后采集；任何已经执行的唯一正式 attempt 都不为挑选数据而重放。
- 汇报每个角色的 P99/P99.9、每轮绝对值及 candidate/baseline 直接比值，而不是只有 mixed aggregate 或中位数。
- 全部 no-readonly 普通控制与含 write transaction 的控制保留。不能用 ro50 收益覆盖 mixed5/mixed10 写尾部或 CPU 回退。
- 同一 workload 的吞吐、CPU/op 和各角色尾部要一起判断。CPU/op 不足以给每角色分摊 CPU，本 harness 没有这种独立计量。
- 这轮证明边界是显式只读多键意图的原生完整路径。没有新的 Kevy/Redis/Valkey 可比 atomic-native-readonly 矩阵，就不宣称已超过外部三引擎。已继承的旧 F 外部控制仍归旧源/ELF。
- 正常候选、census 资格、失效负控和 correctness suite 使用各自身份；不能把正确性负控时的等待数据当作性能 panel。

本审查接受修订后的 192 进程有限设计作为可证伪的研究面板，保留上述明确限制；不预判其性能结果。
