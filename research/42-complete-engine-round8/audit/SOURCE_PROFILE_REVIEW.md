# Round 8：CI 指令邻域与源码路径独立审查

这组证据把 Nazo 与 Kevy 的读、覆盖写、短 TTL churn、双键事务进一步定位到了**键查找、实际值消费、锁状态字、释放旧值及事务状态维护**。它没有给出每条指令的精确 cycles，也不能单独解释本机吞吐或 P99 尾部。最直接的新候选是 Nazo 无 TTL 事务仍无条件读取公共时间；最清楚的强参考限制是 Kevy 的所选多分片事务 API 锁住全部 256 个分片。两者都已经能指出具体源码路径，不需要开放式算法搜索。

## 1. 身份、核查与适用范围

本审查只使用新 [CI receipt](ci-instructions/RECEIPT.json)、[环境](ci-instructions/environment.txt) 和八组 `sudo/report.txt`、`sudo/annotate.txt`。机器是 **AMD EPYC 7763，虚拟机暴露 4 个 vCPU**；旧 `audit/ci-profiles` 的 Xeon 数据完全不参与下面的比例、排序或推断。

| 项目 | 本组固定身份 |
| --- | --- |
| Workflow / artifact | `46286540070` / `15320485540` |
| PR head | `86af0abc1c2a31c30321f6c6fc988980e452bdbf` |
| 实际 CI checkout | `192ab53dad1b3f000c0c7a291e7b9e6bd4b87b20` |
| 两者共同 tree | `afd508d6b35975ada11f53b6b00e49dfa43e239f` |
| CI ELF SHA-256 | `2a7a7fc0528a003ab89e94bbfec3ba8c87813e2231bc1fd62e91e526dc15575f` |
| CI ELF build ID | `022cc693df3c7abc83fc96dea942ab717593faf9` |
| `src/store.rs` SHA-256 | `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae` |
| 工具 | rustc 1.100.0；release、debug info、frame pointers；perf 7.0.14 |
| 事件 | `cpu-clock:u`，99 Hz，frame-pointer caller stacks |

Root 已通过 GitHub commit API 核对 synthetic merge 与 head 的 tree 相同，并把结果写入 receipt。本审查另外逐一验证了 receipt 中 **141 份保留文本的 SHA-256**，没有差异；当前读取的 Nazo store、旧 benchmark backend/runner/config/Kevy adapter/Cargo.lock 均与 head 的 Git 对象逐字节相同。使用到的十份 Kevy 7.0.0 源文件也逐字节匹配其 `.crate`，五个 crate 包的 SHA-256 匹配锁文件；这些包记录的发布源码 VCS 是 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。具体哈希与机器可读数值在 [SOURCE_PROFILE_SUMMARY.json](SOURCE_PROFILE_SUMMARY.json)。

这不是本轮 formal external ELF。CI 使用的是 [`benchmarks/nazo-state-bench`](../../../benchmarks/src/backend.rs)，每项 2 workers、256 shards、65,536 keys、16 B key、64 B payload、1 秒 warmup、5 秒观测、一次重复、harness latency 每 64 次抽样。Perf 覆盖整个进程，包含预填充、warmup、维护和收尾，无法从保留文本重新切分这些阶段。尤其需要保持两处区别：

- CI write 重复固定 payload；formal 主矩阵有真实 `changing_write`。CI `inspect` 读取长度、首字节、尾字节，formal 借用读消费键标识与版本端点，不能假定 codegen 或比例相同。
- CI churn 的 `live_ttl()` 返回 **20 ms**，维护间隔 100 ms，确实会走过期路径；formal 主 churn 是 safely-live TTL。CI 的过期回收比例不能直接解释 formal churn 差值。CI txn 的终态检查仅为总和守恒，也不能替代新 harness 的逐键 Oracle。

### 采样可说明什么

`cpu-clock:u` 是用户态 CPU 时间采样。所谓 instruction annotation 是把采样 IP 放到反汇编，并不是退休指令、硬件 cycles、IPC、cache miss 或内存带宽测量。表中 self/调用分支百分比使用整个 profile 的 sample-period 为分母；annotation 的百分比只使用**该符号内部**的 sample-period 为分母。父子调用分支重叠，不能相加；不同引擎的百分比也没有共同的每操作分母。

所有八项 record/script/report/annotate exit 均为 0，report 声明 lost samples 为 0，status 中每个样本都有至少两层 frame。普通用户尝试被 perf 权限阻止，不计入观测。所有成功 report 的 stderr 仍有同一条 `Invalid HEADER_EVENT_DESC: nre=1 sz=144 (min 64)` 警告；原始警告、非空 report 和 annotation 都保留。退出成功不意味着可以忽略这个工具兼容性限制。

| Profile | 样本数 | 主要 exclusive 符号及全 profile 比例 |
| --- | ---: | --- |
| Nazo read | 1,185 | borrowed `Bytes::read` 80.34%；两个 hash 符号合计 14.35% |
| Kevy read | 1,184 | map `get` 45.61%；`get_shared_with` 34.04%；内联 wrapper 15.88% |
| Nazo write | 1,184 | `mutate(insert)` 52.79%；`cfree` 22.97%；worker apply 7.26% |
| Kevy write | 1,185 | `set_value` 41.35%；`cfree` 21.86%；embedded `set` 12.83% |
| Nazo churn | 1,195 | `remove` 34.81%；worker apply 12.89%；主 vDSO IP 12.22% |
| Kevy churn | 1,053 | map `find_by_borrow` 14.91%；`cfree` 9.40%；主 vDSO IP 7.12% |
| Nazo txn | 1,187 | worker apply 53.83%；主 vDSO IP 11.71%；两个 hash 符号合计 18.70% |
| Kevy txn | 627 | 内联 wrapper 26.79%；guard Vec drop 22.49%；map find 11.00%；commit group 9.25% |

这些样本数只有约 600–1,200，且每项仅一次采样；保留两位小数是忠实转录 perf 输出，不代表统计置信精度。Kevy txn 样本较少不等于每操作 CPU 更少；事件不会记录线程睡眠期间的 off-CPU 等待，而且这里没有可比较的等量完成工作分母。

## 2. Read：probe、键与值消费都必须区分

Nazo 的 caller 路径是 worker → borrowed read → `PreparedRead::read` → HashTable find → 调用方 `inspect`。报告在 borrowed-read 符号内部进一步定位到：table find **33.67%**，其中键相等判断 **26.75%**；实际 payload 端点消费 **30.89%**；共享锁获取 **11.90%**；live 判断 **2.87%**。两个独立 hash 符号的 exclusive 比例是 8.86% 与 5.49%，合计 14.35%。find 与其中的 equality 不能再相加。[Nazo read report](ci-instructions/nazo-read/sudo/report.txt)

对应的反汇编包含控制字节加载、SIMD tag 匹配、bucket 地址计算、两个 8 B 键字的读取与比较，再读取 Vec 指针、长度、payload 首尾。采样最热的 `0x195aae xor` 紧跟 bucket 键加载；`0x195b27 add` 紧跟 payload 首字节加载；`0x195a1f mov` 紧跟锁状态字读取。这支持把样本定位到这些**指令邻域**，不能说 XOR、ADD 或寄存器 MOV 本身分别耗掉其旁边百分比的精确 cycles，也不能在没有 miss 计数时断言是某级 cache miss。[Nazo read annotation](ci-instructions/nazo-read/sudo/annotate.txt)

Kevy 的 map get 占 45.61%，其中 `SmallBytes::as_slice`/borrow 键路径为 **30.57%**，SIMD tag match 为 5.57%；借用值 callback 的 `inspect` 分支为 **29.31%**。共享锁获取 6.84% 与释放 3.55% 被内联进 `__rust_begin_short_backtrace` 所在符号。该 wrapper 的 15.88% 因此不能全部归类成 harness 开销。[Kevy read report](ci-instructions/kevy-read/sudo/report.txt)

在 Kevy map annotation 中，`0x14fe08 mov` 的局部比例 65.93% 紧跟 key slot 的 tag byte 读取，然后检查 inline/heap 形式、长度，再比较 16 B key。64 B value 的两个端点消费则出现在 `get_shared_with` 的 `0x14eaf0`、`0x14eaf8` 附近。源码中 `BULK_THRESHOLD=64`，只有 **大于**阈值才选 ArcBulk；这里的非整数 64 B payload 使用堆上的 `SmallBytes`，16 B key 内联。`get_with` 直接借用该切片，**这条读路径没有 Arc clone，也没有 Vec payload clone**。[Kevy read annotation](ci-instructions/kevy-read/sudo/annotate.txt)

两者都必须真正消费 value；把 endpoint 消费从 profile 中删掉后只比较 table lookup，会改变被测完整路径。Nazo 的 randomized hash 与 Kevy routing/table hash 的形状也不同；Kevy table hash 有内联部分，不能把独立 `shard_for` 的 3.72% 当成 Kevy 全部 hashing 成本。当前证据支持检查键/值访问与锁路径，不支持仅凭百分比裁定 hash 算法胜负。

## 3. Write：释放旧值是完整成本，key copy 不等于 value copy

Nazo overwrite 的 `mutate(insert)` 占 52.79%，其 caller 子树中 bucket find 为 **32.52%**、键比较 25.84%、写锁获取 **10.81%**、`mem::replace<Vec<u8>>` 为 3.38%。`0x1509e2` 的热点在 locked compare-exchange 后的分支，`0x150a5f` 在 bucket 键加载后的比较；它们不能被直接解释为分支失误率或比较指令 cycles。[Nazo write report](ci-instructions/nazo-write/sudo/report.txt) / [annotation](ci-instructions/nazo-write/sudo/annotate.txt)

另外，worker apply 的 `0x1964f9` 是从 `job.key` 读取 16 B 后存到栈上，局部 80.23%。它是 API 传入 owned key 的物化区域，**不是 64 B payload 拷贝**。源码还确实执行 `job.payload.to_vec()`；annotation 没有把它单独给出一个可以可靠命名的完整成本桶，所以本报告不虚构 memcpy 或 allocation 的精确比例。

Nazo 的 `cfree` 为 **272 样本 / 22.97%**。源码确认 `mutate` 先释放 table guard 再把旧 owned value 交还，adapter 在完整操作内丢弃返回值。把析构移出锁没有让它消失。`malloc` 的可见 self 样本只有 6 / 0.51%，也不能据此宣称没有分配；采样时间与分配次数是不同量。[Nazo mutation source](../../../src/store.rs)

Kevy 的 `set_value` 为 41.35%，其中 raw-entry probe **28.86%**、内嵌的 SmallBytes key borrow **18.65%**。embedded `set` 中写锁获取分支 **9.11%**，热 IP `0xa6324` 同样紧跟 locked compare-exchange；`0xf1fc2` 紧跟 key tag byte 读取。`cfree` 为 **259 样本 / 21.86%**，另有 value enum drop glue 2.36%。这两个释放比例只能说明各自 profile 都不能忽略旧值释放，不能证明一次 free 的绝对成本相同。[Kevy write report](ci-instructions/kevy-write/sudo/report.txt) / [annotation](ci-instructions/kevy-write/sudo/annotate.txt)

Pinned `kevy-embedded/src/ops.rs::set` 在获取 shard guard 后调用 `value.to_vec()`；`kevy-store/src/string_set.rs` 接收 owned Vec，64 B 的分配被 `SmallBytes::from_vec` 接收，overwrite 使用 `mem::replace`，然后维护 weight/TTL 计数、处理旧值。它没有拿一个预制 Arc 来替代 Nazo 的复制。Nazo 分配在进入 store 调用之前，Kevy 分配在 guard 内，是公共实现路径的真实差异。两个引擎都必须付出新 payload 的所有权成本和旧 payload 的退出成本；这组采样并不提供每操作 allocator 调用计数。

## 4. Churn：真实过期与额外记录路径必须显式计入

Nazo GETDEL/SET-with-TTL pair 的 `remove` 为 34.81%，其中 find **23.85%**、键比较 19.33%、写锁获取 5.77%；返回值的 payload 消费在 worker 中占 **11.05%**。`0x151018` 紧邻 bucket 键加载，`0x196610` 紧邻返回 payload 首字节加载。两个 hash 符号合计 15.65%，主 vDSO 项 12.22%，`insert_until` mutation 7.78%，`cfree` 5.19%。vDSO 的 caller 同时出现 deadline 建立和 remove 的 live 判断，不能把整个 clock 项都算作 harness 截止时间检查。[Nazo churn report](ci-instructions/nazo-churn/sudo/report.txt) / [annotation](ci-instructions/nazo-churn/sudo/annotate.txt)

Nazo `remove` 的顺序是查找/移除、在 guard 内判断 live、释放 guard、返回或丢弃旧值。`sweep` self 只有 6 样本 / 0.50%，这不足以断言维护成本在任意 key 数、过期密度或运行时长下都很小，更不能用它证明新的 TTL 索引有必要或没有必要。

Kevy 的成本分散在多个路径：map find **14.91%**，`set_value` 4.75%，map insert 4.46%，`take_entry_keepalive` 3.51%，getdel 3.13%，insert-entry 2.09%，`deadline_frame` 1.80%，`commit_write` 1.14%。`cfree` 9.40%、`realloc` 1.33%、`malloc` 1.04% 是已命名 allocator 的 self 项；未解析的 libc 地址和 allocator 内部工作不能随意并入或忽略。cfree 中 **2.85%** 的 caller 子树来自维护线程，其余有工作线程 getdel/TTL-set 路径。[Kevy churn report](ci-instructions/kevy-churn/sudo/report.txt)

这条 memory 路径仍执行具体的记录准备：`ops_bonus.rs::set_with_ttl` 格式化毫秒数，调用 `commit_write`，再无条件进入 `store_glue.rs::commit_deadline`；后者构造 `deadline_frame` 和临时 refs Vec，最后 AOF 是否存在才决定实际追加。`deadline_frame` 又查当前绝对期限、格式化并构造 argv。vDSO 主项中 **3.13%** 的 caller 分支就处于这种 deadline 转换。源码与栈共同证明这些操作在本配置存在；但 1.80% 的函数 self 不能被误报成整条额外路径的总成本，也不能据此预测删掉它的吞吐增益。[Kevy churn annotation](ci-instructions/kevy-churn/sudo/annotate.txt)

这里使用 20 ms TTL，过期通知、过期值释放、物理回收都是真实执行路径。formal safely-live churn 的业务语义不同；应把这组证据保留为短 TTL 过期路径解释，不搬运其百分比。

## 5. Txn：必须沿着内联 wrapper 看锁集与状态维护

### Nazo

worker apply 的 53.83% 主要包含内联 transaction。其索引查找数组子树 **20.13%**（key equality 16.43%）、受影响分片的写锁获取 **14.57%**、值交换 3.29%。`0x1962ad` 与 `0x1966b9` 分别处于两个 lock CAS 之后；`0x1967bc` 位于键加载/比较邻域。调用方先物化两个 16 B key，`0x195f17` 的局部 12.36% 属于这一阶段，不能归类为 value 拷贝。[Nazo txn report](ci-instructions/nazo-txn/sudo/report.txt) / [annotation](ci-instructions/nazo-txn/sudo/annotate.txt)

主 vDSO 项是 **139 样本 / 11.71%**，其中 **11.20%** 的 caller 分支明确进入 transaction。源码 `transact` 在获得锁后无条件执行 `let now = Instant::now()`，即便这次两个整数都没有 TTL，也保留同一时间快照。这个事实使“无 TTL 事务的时间读取是否必要”成为具体而有限的检查对象；任何改动仍须保持有 TTL 情形的统一时间语义，并通过完整路径验证。profile 不证明消除调用一定获益，更不是 11.20% 的预计加速承诺。

当前源码只获取去重后的受影响分片，保存 bucket indices，existing Put 直接复用 indices 并把旧值交换到 staged changes；Delete 才会申请独立 retired-record storage。因此本 profile 已是退休存储复用后的路径。仍有 `Vec::with_capacity(N)` 的 guard 容器：guard Vec drop self 2.95%、malloc 1.68%、cfree 0.59%。这些比例不提供分配次数，也不能证明本轮修改相对 F7 的增益；那需要独立 census 与配对完整路径证据。[Nazo transaction source](../../../src/store.rs)

### Kevy

Kevy 的 worker wrapper self 26.79% 中，**26.00%** 属于收集全部 shard guards，内部写锁获取为 **24.24%**；guard Vec drop self **22.49%**，其中 guard drop 为 **21.05%**；`write_contended` 另有 **6.54%**。这三个来源分布在不同 exclusive 符号中，但内部层级仍不能重复相加。热 IP `0x16b922` 位于 lock CAS 后，`0x164452` 位于 unlock 的 `lock xadd` 后，明确说明大符号名里的“线程 wrapper”和“Vec drop”并非单纯框架或容器成本。[Kevy txn report](ci-instructions/kevy-txn/sudo/report.txt) / [annotation](ci-instructions/kevy-txn/sudo/annotate.txt)

Pinned `ops_atomic_all.rs` 的公开 `atomic_all_shards` 按序锁全部 **256** 个分片。即使只变更两个键，`snap` 仍维护 touched HashSet、复制 undo keys/旧状态，`incr_by` 格式化 delta 并复制命令 parts。`commit_group_all` 在启用 persist feature 的二进制中前后各遍历全部 guards，检查可选 AOF；当前是 memory mode，没有实际 AOF。该函数 self **58 样本 / 9.25%**，`Option<Aof>::as_mut` caller 子树为 5.42%；annotation `0xab14a` 与 `0xab529` 正在两段可选 AOF 检查/跳过循环。其他可见成本包括 map find 11.00%、malloc 2.55%、cfree 1.59%、raw Vec reserve 0.80%、touched HashMap insert 0.80%。

这些语句与采样共同解释了该 API 的当前路径。Undo 状态服务于不同的事务实现和失败合同，不能在强对照里擅自删掉然后继续声称同一公开 API；也不能仅使用 256 分片结果宣称已经达到 Kevy 的最佳事务配置。formal runner 的 1/16 分片控制正是所需的同配置边界检查。CPU-time profile 没有 off-CPU 锁等待或排队时间，故此处仍不能推导 P95/P99/P99.9。

## 6. 可以推进的有限动作与不能据此宣称的结果

1. **保持真实值消费及所有权退出的计费。** read 的实际 payload 消费与 write 的旧值释放都有大量样本。删掉消费者、把释放移到不计费线程，或把 Vec clone 和 Arc clone 混为同一合同，会改变问题。
2. **优先核查已经指到源码的重复工作。** Nazo 无 TTL txn 的公共时间读取是具体候选；guard 容器是否仍必要应结合本轮 census。任何候选都必须用相同正确性、TTL、panic、析构与持久化保证验证，性能最终由完整路径决定。
3. **不从 hot IP 发明 cache 或算法结论。** bucket key、SmallBytes tag、payload、allocator metadata、锁状态字附近的样本支持定位；它们没有 cache 层级、miss 数、分支失误或精确 cycles 证据。不能把 skid 落到 XOR/ADD/MOV 后的百分比直接当作计算本身的浪费。
4. **不把 source profile 当作前后收益或尾部因果。** 这里没有 Baseline/F7 profile、重复采样、durable 路径或 Redis/Valkey profile；也不是新 external harness。它不能单独证明退休存储复用带来多少收益，不能证实 RSS/PSS 或 P99.9 改善，更不能与另一台 Xeon 或本机 TPS 混合计算。

本审查没有启动本地 benchmark、perf 或构建，也没有修改 engine、benchmark、runner 或原始 CI 证据。它提供的是下一次最小改动应观察哪个完整路径的可追溯依据。
