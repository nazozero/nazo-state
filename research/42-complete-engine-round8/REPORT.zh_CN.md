# 第八轮：最小完整引擎与完整路径对照

本轮继续 Issue #42。生产候选以第七轮的真实源码为基础；第七轮已经包含事务定位复用、原子 TTL 摘要和 P 的锁外同步析构修正。本轮没有重复引入这些改动，也没有增加索引层、分配器、协调协议或自动策略。

**最终判断：省去非必要事务退休分配的成果成立，但完整路径证据不支持把组合候选作为通用默认实现晋级。** 普通读写、强 Kevy 读取对照、尾延迟及大内联值生命周期都有反向结果。Draft PR #52 提供可复核的候选、完整对照与恢复入口；main 没有合并这些研究改动。

本轮固定矩阵已完成：**135 项 native + 564 项外部观察**，另保留 1 项 native ENOSPC 截断。外部观察包括 552 项实际引擎和 12 项 generator 控制，独立复算 276 份 HDR、1,822,681,856 个样本，274/276 份 P99.9 达到预设门槛。最终外部审核于北京时间 **2026-11-30 02:12:13** 完成；全部窗口、分母、低样本项与反向结果见 [联合数值报告](audit/EXTERNAL_RESULTS.md)。源代码相对 F7 的生产改动仅 `store.rs` **18 行新增、10 行删除**。

## 1. 继承哪些成果

| 固定来源 | 本轮处理 |
|---|---|
| Baseline / main `306d40af3cbf2fa591ddc7735064078ce2000903` | 保留原始 store 源码作为同一 native / external 可执行文件里的控制 |
| F7 `ac8f72426d1563c524b933df5c50b9980f461033` | 作为本轮生产候选的父版本；继承已完成的 450 项完整路径及 108 项外部诊断，不重复测量、不移植其成绩到新源码 |
| P7 `8250e7456092ccb880f4ef38478255d44b47d9f5` | 保留已有锁外同步 Drop 修正；不重新采用已被完整事务路径否决的 guard array |
| Q7 `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` | 保留直接 inline HashTable、resident hash、PreparedRead 和仅 missing 时插入；不采用已被混合/事务/尾延迟否决的六种 hash 预过滤默认方案 |
| P8 R2 `1704eff06ff0c0e5034d3de834fe76cc67cfbb3b`；原 C1 源 `68c0777e…` | 退休存储源码未变，与本轮方向等价；原 282 计划的 164 条非独占前缀、1 项 unavailable attempt 和 117 项续段分开记录；新增逆序解锁窄控制不混入本轮 ELF |
| Q8 最新交付 `f9f2b2a97a8af29ed75a9583852884c1eae1808c`；组合被测源仍 `77c844da…` | 已拆开 24 行显式容量 API 与 1 行退休过滤候选；后者已有完整路径反例、不建议默认晋级。容量 API-only 通过独立语义 CI，没有性能测量；原 342 项组合矩阵仍在续收，不混入 F 已测源码 |

F7 的普通 read / mixed 反向证据仍有效。TTL 条件路径的收益并不能抵消普通路径的回退；已有微观或计数优势不构成默认采用理由。最新 P/Q、TTL 与持久化固定交接、逐字节补丁核验及测量协议披露见 [LATEST_HANDOFF_REVIEW.md](audit/LATEST_HANDOFF_REVIEW.md)。较早的 Q8 刷新也原样保留于 [Q8_CHECKPOINT_UPDATE.md](audit/Q8_CHECKPOINT_UPDATE.md)，不把它冒充最终截止状态。

最后一次公开状态切面结束于北京时间 **2026-11-30 02:14:14**，见 [FINAL_CHECKPOINT_REFRESH.json](audit/FINAL_CHECKPOINT_REFRESH.json)。Q 的新 PR #57 比旧 Issue 公告 / RESUME 更新，已按新固定 head 与分开交付文件继承：独立容量 API CI 没有性能测量；181 项成功前缀、第 182 项恢复及未排除的早先无归档尝试，是 Q 新 PR 的公开披露，不是 F 对其原始矩阵做过完整复算。P/Q 尚在收集的独立实验不延长或改名本轮已经完成的 F 结果。

## 2. 最小生产改动：复用已经拥有的 Change 数组

原事务在成功的修改回调之后总是建立两个退休 Vec。两键已有值替换不需要退休 Record，新键插入也不需要保存任何旧值；回调已经交回了拥有所有权的 `[Change<V>; N]`。

本轮只改变退休存储：已有值用 `mem::swap` 留在原 Change 槽位；新插入值从该槽位移出；第一次真正删除 Record 时才为 removed-record Vec 申请 `N` 个位置。全部修改发布后，先释放全部 guard，再同步析构 Change 数组和删除的 Record。原调用仍等待析构完成。

guard Vec、完整有序锁集、FnOnce 回调、重复键检查、单次 TTL 观察、结构变化后的 bucket 失效规则和持久化 before-publication 顺序均保留。这里没有后台退休线程或延迟 Drop 所有权协议。现有 callback-owned / staged-error 析构边界也没有被扩写成更强承诺。

### 真实分配计数

以下为 release / thin-LTO 两键事务，每个场景运行 256 次，表中真实 System allocator 请求数与请求字节数均按**每次事务**归一；容量预留在计数区间外，因此不是增长成本或 RSS。

| 事务 | F7 | 本轮候选 |
|---|---:|---:|
| 替换两个已有值 | 3 次 / 128 B | 1 次 / 32 B |
| 插入两个新值 | 3 次 / 128 B | 1 次 / 32 B |
| 删除两个已有值 | 3 次 / 128 B | 2 次 / 112 B |
| 替换一个、删除一个 | 3 次 / 128 B | 2 次 / 112 B |
| Keep | 1 次 / 32 B | 1 次 / 32 B |
| 删除两个不存在的键 | 3 次 / 128 B | 1 次 / 32 B |

分配与释放配平，零 realloc。12 个慢析构场景检查了 same/distinct shard 与 replace/delete/mixed：另一个线程在析构等待期间能够取得整个声明锁集并看到完整发布；原调用仍未返回，每个 native owner 恰好析构一次。见 [census](census/README.md) 和 [独立所有权审查](audit/RETIREMENT_REVIEW.md)。

首版懒 Vec 直接 `push` 的最小容量为 4，删除路径实际达到 **192 B/事务，反而比 F7 多 50%**。该源码和原始反向计数保留；最终改为只在首次真实删除时 `reserve_exact(N)`。这说明“少一个 Vec”不能替代实际分配测量。

## 3. Native 完整路径的收益与回退

原生控制保留非 Clone 所有权、真实构造/复制/析构、TTL 和完整事务。三个控制在同一 release ELF 内，使用相同确定性 native hasher。135 个完整进程包含 108 个普通路径与 27 个生命周期场景，三轮顺序预先打乱。

独立复算确认 77,760,000 次 native 操作、54 份精确直方图 / 5,400,000 个延迟样本、442,368 个 native 对象、110,592 次生命周期替换事务。一次 ENOSPC 中断留下 46 个完整行与第 47 个截断行；46 行逐字节保留，只补跑了不完整项。不是无失败的 135 次计划。详见 [全部数表](audit/NATIVE_RESULTS.md)、[复算 JSON](audit/NATIVE_NUMERIC_REVIEW.json) 和 [审查](audit/NATIVE_REVIEW.md)。

| 完整路径指标 | 本轮 / 对照，同轮比率的中位数 | 三轮信息 |
|---|---:|---|
| scalar tx2 CPU / F7 | **0.9070** | 三轮都降低 |
| tx2 P99.9 / F7 | **1.6721** | 1.6721 / 0.7167 / 14.4685 |
| read P99.9 / Baseline | **1.2379** | 三轮都回退 |
| sparse-expire CPU / F7 | **1.1159** | 三轮都回退 |
| inline4096 替换事务 CPU / F7 | **1.0680** | 只有一轮降低 |
| inline4096 五阶段总 CPU / Baseline | **1.1688** | 1.7255 / 1.0651 / 1.1688，全部回退 |
| inline4096 五阶段总 CPU / F7 | **1.3817** | 1.7673 / 0.4468 / 1.3817 |

每轮先做比值，再取三轮中位数。分别取两个总体中位数后相除会掩盖某些大值场景的实际配对回退，本文不这样处理。没有从某一轮最快结果挑选结论。

生命周期覆盖 scalar、拥有 64 B 堆内容的值以及 4096 B 内联值，包含 insert、grow、成对 transaction replacement、逐键 remove 和 store Drop。replacement 把新值构造、完整事务、旧值同步析构全部计时，逐 id 及每个 payload byte 验证两代对象。大内联值的反向时间主要出现在 insert/grow；只有 transaction 源码发生变化，不能据此把其他路径的反向观测删掉，也不能直接断言原因就是某个 swap 或某条机器指令。

## 4. 四引擎强对照的合同

外部矩阵实际编译 Baseline、F7、本轮 Nazo、Kevy Embedded 7.0.0，并管理独立 Redis 8.12.0 / Valkey 9.2.1 进程。Rust 固定为 1.100.0、edition 2024；源文件、Cargo.lock、编译器、ELF 与服务器 ELF 全部绑定。正式观察使用相同 5 个逻辑 CPU 的总预算，默认 256 shards、16 B keys、64 B payload、65,536 个 memory keys；Sync 场景为 1,024 keys。

| 比较层 | 保持的公共合同 | 需要分别解释的边界 |
|---|---|---|
| 进程内 bytes | Nazo scoped read 与 Kevy `get_with` 都借用；写入都新拥有并复制完整输入 | Nazo 与 Kevy 内部 hasher、锁内/锁外分配位置不同，是实际实现差异 |
| TCP | Redis/Valkey 自有服务，完整 RESP 编码、传输、执行、解析、验证 | 网络和协议成本计入整体；不由此推断存储算法优劣 |
| tx2 | 同一成功隔离操作：两个既有整数 +1/-1，逐键增量 oracle | Nazo 锁声明键涉及的 shards；Kevy 多分片 public API 锁全部 shards；服务器使用预加载 Lua。任意失败/回滚合同不等同 |
| changing_write | 每次成功写都在 v0/v1 间改变完整值，warmup 累计状态延续 | 每个 key 只有一个 writer；保持 shard 争用，不代表同 key 多 writer 热点 |
| mixed50 / churn | 按实际完成类别计数；churn 为 GETDEL 后 TTL SET 的完整两步 pair | repeated overwrite 是幂等 SET；churn 不是原子 pair |
| TTL | safely-live 公共子集；embedded 维护停止/join 尾部计入阶段 CPU/wall，服务器计测量区间内 cron CPU | 服务器后续 cron 不在边界 join；不同产品的过期边界、主动回收和时钟语义不等同 |
| Sync durable | 成功同步 byte write，实际 readback 配置，逐键 clean reopen | 统一为 append-only、不自动 compact；不等同全部 I/O 失败发布或断电保证 |

为避免弱对照，另外预设 Kevy / native 的 1、16 shard 事务和 64 shard 读控制，以及 Redis/Valkey pipeline=32、I/O threads=1/4 控制。流水线尾延迟是整个批次完成时间，不能除以 32 变成单请求 P99。pipeline 的幂等写与主矩阵的 changing_write 分开列出。

每个实际引擎进程（不含 generator）都进行全量终态字节检查；事务不是仅检查总和。吞吐阶段没有逐操作 latency clock；延迟阶段记录每个完整操作，保存三位有效数字 HDR 的非空桶上界和计数。P99.9 的最低样本数是 100,000，低于门槛保留原始值但不形成合格 P99.9。CPU 包含驱动、记账、采样及维护；TCP 加客户端和服务器 CPU，不扣除 generator 来制造“纯引擎”成绩。RSS/PSS 包含同进程驱动数据，不能称为单条记录净堆字节。

正式计划为 **360 primary + 36 maintenance/generator + 72 tuning + 48 pipeline + 48 durable = 564** 个进程，三个预先声明的打乱块，无按速度择优重跑。全部资格门槛和对照边界见 [bench/README.md](bench/README.md)、[语义审核](audit/EXTERNAL_SEMANTIC_REVIEW.md) 与 [独立 runner 审核](audit/EXTERNAL_RUNNER_REVIEW.md)。

### 4.1 主矩阵：局部事务计数优势没有转化为普遍收益

360 项主矩阵全部完成并独立复算，包含 3,023,884,480 次计时逻辑操作、180 份 HDR 和 1,250,763,264 个延迟样本。179/180 份延迟观察达到 P99.9 门槛；Redis 单 worker churn 的一轮只有 78,208 样本，其 raw P99.9 保留，但整个三轮配置标为“不合格（2/3）”，不以剩余两轮冒充完整结果。10 条 VmHWM 下降记录原样保留。

以下为默认 256 shards、4 worker 的候选 / F7 **逐轮比值中位数**。吞吐、CPU/op 来自 throughput pass，尾分位数来自另一次 latency pass；后续强控制表也使用这一口径。吞吐越高越好，CPU 和尾分位数越低越好。完整三轮范围、绝对值和进程内存见 [PRIMARY_RESULTS.md](audit/PRIMARY_RESULTS.md)。

| 路径 | 吞吐比 | CPU/op 比 | P95 比 | P99 比 | P99.9 比 |
|---|---:|---:|---:|---:|---:|
| read | 1.157 | 0.866 | 0.997 | 0.990 | 0.989 |
| changing_write | 0.950 | 1.067 | 1.041 | 1.171 | **7.178** |
| mixed50 | 0.899 | 1.046 | 1.074 | 1.081 | **2.502** |
| churn | 0.827 | 1.141 | 0.982 | 0.999 | 0.947 |
| tx2 | 0.798 | 1.044 | 0.968 | 0.966 | **1.073** |

changing_write 的 CPU 比 1.041–1.167、P99.9 比 5.374–12.459，均为三轮一致不利；mixed50 的 CPU 比 1.014–1.437、P99.9 比 1.423–5.006，同样三轮一致不利。四 worker tx2 的 P95/P99 有改善，但 P99.9 三轮都更高。单 worker tx2 的 P99.9 三轮降低，配对中位比 0.808，仍不能代替其他路径的证据。

进程峰值内存没有显示退休分配计数下降所对应的普遍 RSS/PSS 降低。例如 4 worker changing_write 的 PSS 三轮中位数分别为 F7 28.334 MiB、候选 28.330 MiB；这点差异不构成布局节省证明。已有内存主要包括活跃表、输入/记账数组、运行时和 allocator 保留。一次事务少申请 96 B，与整个进程长期少占用 96 B，是两个不同命题。

主矩阵还暴露了汇总陷阱：4 worker read 的候选 CPU/op 独立中位数 221.348 ns 低于 Kevy 的 229.781 ns，但逐轮候选 / Kevy 比值的中位数为 **1.196**，其中两轮候选更高。本文采用后者进行配对判断，不用独立中位数商掩盖它。

### 4.2 预设强控制：Kevy 的读取优势与事务劣势同时保留

72 项分片控制全部完成，36 份 HDR / 427,467,072 样本全部达到 P99.9 门槛，零 VmHWM 下降记录。没有根据结果再搜索“最好配置”。详见 [TUNING_RESULTS.md](audit/TUNING_RESULTS.md)。

| 候选 / Kevy，4 worker | 吞吐配对比 | CPU/op 配对比 | P95 配对比 | P99 配对比 | P99.9 配对比 |
|---|---:|---:|---:|---:|---:|
| read，64 shards | **0.713** | **1.403** | 1.139 | 1.122 | 1.320 |
| tx2，1 shard | **3.958** | **0.402** | 0.160 | 0.259 | 0.265 |
| tx2，16 shards | 13.604 | 0.180 | 0.021 | 0.016 | 0.146 |

64-shard read 的候选吞吐三轮都低、CPU/op 三轮都高；P95/P99 也三轮都高，P99.9 为两轮高、一轮低。其绝对吞吐中位数为候选 18.457 Mops/s、Kevy 26.514 Mops/s，PSS 峰值中位数为 26.896 / 29.252 MiB。这是明确的内存、CPU、延迟取舍，不能宣称候选全面胜出。

单 shard tx2 使用 Kevy 较便宜的公共 `atomic`，候选吞吐、CPU/op、P99.9 仍各自三轮一致更好，因此事务差距并非全由 256-shard all-shards 弱配置造成。但它只证明这个成功两键整数事务的实际公共路径；不证明一般失败回滚或持久化事务语义相等。

相对 F7，候选在 16-shard tx2 的 CPU/op 与 P99.9 三轮均更低，配对中位比 0.958 / 0.980，吞吐却有一轮更低；单 shard tx2 的 P99.9 也有一轮不利。不得把读取最好的分片数与事务最好的分片数拼成一个从未运行的万能配置。

### 4.3 TTL 维护与驱动成本

36 项 maintenance/generator 控制全部完成。实际引擎 TTL read 为 323,238,144 次；另外 5,370,454,016 次是 generator 迭代，单独列出，不算作引擎吞吐。12 份延迟 HDR 共 136,468,736 样本，全部 P99.9 合格；6 条 VmHWM 下降记录保留。

每个 embedded 测量阶段调用维护 19 次，并把维护线程退出与 join 尾部计入总 wall/CPU。候选 / Kevy 的 safely-live TTL read 吞吐配对比为 0.843、CPU/op 为 1.187，三轮都不利；P95/P99/P99.9 配对比为 0.971 / 0.917 / 0.713，三轮都较低。该取舍不能外推成过期回收更快或稳定性更强。generator 仅提供驱动工作量下界，没有从结果中相减来生成“纯引擎”数字。见 [MAINTENANCE_RESULTS.md](audit/MAINTENANCE_RESULTS.md)。

### 4.4 Redis / Valkey 的流水线与 I/O 线程强控制

48 项 pipeline 控制全部完成，两种 pass 共 172,023,808 条命令，即 5,375,744 个完整批次。latency pass 的 4,360,064 个**批次**样本全部保留，24/24 份 P99.9 达到门槛。门槛没有错误地乘上每批 32 条命令；分位数没有除以 32。

以下给出 I/O threads=1、4 worker、pipeline=32 的三轮绝对中位数。CPU 为 throughput pass 的 client+server 总 CPU，尾分位数为另一 pass 的**整批**完成时间；全部范围和 I/O threads=4 的绝对值见 [PIPELINE_RESULTS.md](audit/PIPELINE_RESULTS.md)。

| 路径 | 引擎 | M commands/s | CPU µs/command | 峰值 PSS MiB | 整批 P95 µs | 整批 P99 µs | 整批 P99.9 µs |
|---|---|---:|---:|---:|---:|---:|---:|
| read | Redis | 0.9980 | 1.515 | 31.429 | 224.383 | 441.599 | 2211.839 |
| read | Valkey | 0.7624 | 1.759 | 28.418 | 255.231 | 686.591 | 3031.039 |
| write | Redis | 0.6756 | 2.213 | 31.347 | 285.951 | 630.271 | 2516.991 |
| write | Valkey | 0.6616 | 2.163 | 28.371 | 289.279 | 530.943 | 1905.663 |

增加到 4 个 I/O threads 并未带来普遍收益。在相同总 5 CPU 预算内，Redis read 的 4/1 逐轮吞吐比中位数为 0.560，CPU/command 为 2.020，三轮都更差；Valkey write 对应为 0.759 / 2.177，同样三轮都更差。Valkey read 的 CPU 三轮上升，但吞吐有一轮上升；Redis write 则在吞吐和 CPU 各有一轮反向。全部保留，不挑选某一轮宣布更多线程更快。

流水线 write 是幂等 version-one SET，与 primary 的 changing_write 分开。服务器结果包含完整 TCP/RESP、调度、命令执行、应答解析和验证。它是部署路径对照，不是网络免费后的内核指令比较；较低峰值 PSS、较低 CPU/command 或较高吞吐也分别受配置和工作负载约束。

### 4.5 成功 Sync 写：吞吐和 CPU 改善仍不能替代长尾

最后 48 项 durable 对照全部完成，两种 pass 共 3,802,880 次写；每项完整终态 payload 与同目录 clean reopen 校验均通过。24 份 HDR 有 3,622,720 样本，23 份达到 P99.9 门槛；16 条 VmHWM 下降记录保留。throughput pass 预设 3 秒；latency pass 的 1 worker 窗口预设 90 秒，4 worker 为 50 秒；没有按结果延长。四引擎均按固定配置运行 append-only Sync 成功写：Redis/Valkey AOF 参数通过 CONFIG GET 读回断言，Nazo/Kevy 的构造与同步顺序按绑定源码核验。自动 compaction 不在这组计时内。

以下是 **4 worker 的三轮绝对中位数**；CPU、RSS/PSS 来自 throughput pass，尾部来自独立 latency pass。吞吐为千次写/秒，CPU 为 µs/write，内存为 MiB，尾分位数为 ms。完整范围和单 worker 结果见 [DURABLE_RESULTS.md](audit/DURABLE_RESULTS.md)。

| 引擎 | 千写/秒 | CPU µs/write | 峰值 RSS | 峰值 PSS | P95 ms | P99 ms | P99.9 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| Nazo | 4.009 | 41.423 | 2.809 | 2.106 | 2.085 | 3.676 | 9.363 |
| Kevy | 3.443 | 56.054 | 5.094 | 4.388 | 1.681 | 2.966 | 6.570 |
| Redis | 3.133 | 67.329 | 10.445 | 8.770 | 2.652 | 4.923 | 9.921 |
| Valkey | 2.999 | 70.538 | 9.578 | 7.891 | 2.011 | 3.629 | 8.651 |

同轮配对中，4 worker 的 Nazo / Kevy、Redis、Valkey 吞吐比分别为 **1.1445 / 1.3600 / 1.4209**，CPU 比为 **0.7846 / 0.6087 / 0.5810**；这两项各自对三个对手都是三轮有利。P99.9 却不是普遍优势：对 Kevy 为 **1.5698**、对 Valkey 为 **1.0715**，各两轮更高；对 Redis 为 **0.6685**，三轮都较低。

单 worker 时，Nazo / Kevy 的吞吐配对中位比为 **0.9045**、CPU 为 **1.1660**，各有两轮不利。Kevy 的一轮只完成 **91,776** 个延迟样本，其 raw P99.9 为 **94.765 ms**，原分布保留但不构成合格 P99.9；该配置不能用剩余两轮报一个完整三轮尾部中位数。

这组没有 Baseline/F7 durable 控制，因而跨产品排名不能单独识别退休补丁的收益。吞吐包含编码、复制、同步等待和公共写返回；初始化、终态扫描、最终 sync/干净关闭及 reopen 在计时之外。clean reopen 成功不等于每个 ACK 之前已 sync，后者还需要源码顺序和独立 SIGKILL 证据。进程 RSS/PSS 不包含文件系统页缓存、设备缓存或长期 AOF 治理的总代价。

### 4.6 联合计数与完整保留

| Suite | 完整观察 | HDR | 合格 / 全部 P99.9 |
|---|---:|---:|---:|
| primary | 360 | 180 | 179 / 180 |
| maintenance / generator | 36 | 12 | 12 / 12 |
| tuning | 72 | 36 | 36 / 36 |
| pipeline | 48 | 24 | 24 / 24 |
| durable | 48 | 24 | 23 / 24 |
| 合计 | **564** | **276** | **274 / 276** |

552 项引擎观察完成 **4,553,901,440** 次各自合同定义的逻辑操作，12 项 generator 完成 **5,370,454,016** 次迭代，两者不混算。tx2、churn、pipeline command 的操作单位不同，这个计数不构成一个综合吞吐分数。32 条外部 VmHWM 异常、两项低样本 P99.9、全部三轮宽范围均保留；没有 pooled CDF、结果依赖重跑或择优配置拼接。原始观察逐 suite 存于 `results/`，完整机器报告见 [EXTERNAL_NUMERIC_REVIEW.json](audit/EXTERNAL_NUMERIC_REVIEW.json)。

## 5. 成功应答后的进程崩溃恢复

四引擎以 17、257、4097 个完整 ACK 为请求切点，各做一次强制杀拥有者进程的试验。最终 helper 的 **12/12 通过**；4 个有真实反例的 oracle tests 通过。没有用正常关闭或额外 final sync 代替 SIGKILL。

最终 ACK 流共 **17,487 条**；384 个逐键位置全部检查，329 个恢复值验证全部 256 B payload。Kevy 请求 cut 17 / 4097 时另有 1 / 2 条完整 ACK 已缓冲，全部纳入最终 ledger，没有截短义务来通过验证。全部场景合法恢复了尚未 ACK 的完整后继值；要求恢复状态必须恰好等于 ACK 前缀反而会误判它们。检查采用逐键已 ACK 下界，允许完整未 ACK 提交。

首次远端严格 Clippy 拒绝了 helper 启动 LOADING 分支的冗余 `{ () }`，最终仅改成等价空 block `{}`。修正后的源码与 ELF 各自重新绑定，重新通过 fmt、all-target strict Clippy、oracle、release build 和上述 12 项崩溃验证。旧 helper 的另一组 12 项、17,484 ACK、旧源码和旧 ELF 身份均独立保留；没有将旧结果重新归属于新源码。

数据库实际位于 workspace 的 ext4 `/dev/vdb`，所有被杀 owning PID 都返回 -9。该证据覆盖指定切点的进程崩溃；内核 page cache 在 SIGKILL 后继续存在，因此它不构成物理断电或设备缓存掉电保证，也不证明任意并发历史、所有 I/O 错误或 durable transaction 原子性。新旧完整收据与对应范围见 [crash/LINT_REBIND.md](crash/LINT_REBIND.md) 和 [crash/RESULTS.md](crash/RESULTS.md)。

## 6. 源码级性能剖析

本机硬件 PMU 不可用，software perf 的局部探针没有取得有效采样。没有伪造 cycles、IPC 或 cache-miss 数字。独立 GitHub CI 主机完成真实 CPU callstack 与 instruction annotation，提供同一生产源码的另一类诊断证据；其时间不并入本机吞吐表。

新剖析使用旧 benchmark driver，2 workers、256 shards、65,536 keys、64 B values，cpu-clock:u / 99 Hz，包含 preload、1 秒 warmup 和 5 秒观测。旧一组主机为 Xeon，新一组为 AMD EPYC；两组独立保留。新剖析的 churn 使用 20 ms TTL，会实际过期，与本轮 safely-live churn 不能互换。

独立审查验证了 141 份保留文本的摘要、同一 Git tree 的六份本仓库源码，以及与锁文件 crate 包对应的十份 Kevy 源文件。八项成功剖析都有非空调用栈与反汇编；每项只有 627–1,195 个样本，且 perf 留有 `HEADER_EVENT_DESC` 兼容性警告，原文没有删除。

| 路径 | 本次实际采样与源码定位 | 对最小实现的含义 |
|---|---|---|
| Nazo read | 全 profile 中 table find 33.67%（其中 equality 26.75%）、实际 payload 消费 30.89%、共享锁获取 11.90% | 键比较、真实值消费、借用期间的保护都在完整路径中；不能只计 table lookup |
| Kevy read | key SmallBytes tag/borrow 路径 30.57%，payload 消费 29.31% | 64 B value 在本配置没有 Arc clone；不能用不匹配的返回合同制造优势 |
| overwrite | Nazo `cfree` 22.97%，Kevy `cfree` 21.86% | 锁外析构改善临界区，但旧值释放仍由调用承担，必须留在计时中 |
| Nazo tx2 | 主 vDSO 项 11.71%，其中 11.20% 的 caller 分支进入 transaction；源码无 TTL 也取 `Instant::now()` | 成本位置真实可见；#50 的 clock/transaction/sweep 组合已因完整路径反例不采用，不能凭这项采样再整体移植；11.20% 不是承诺加速幅度 |
| Kevy 256-shard tx2 | guards 收集 26.00%、guard drop 21.05%、另有 write-contended self 6.54%；commit-group self 9.25% | 两键公共事务确实涉及全部 shards 和 undo/touched/log 维护；必须同时看预设 1/16 shard 强控制 |

表内有嵌套子树，不能把父子比例再相加；不同引擎也没有相同的每操作采样分母。热 IP 紧跟锁状态、bucket key 或 payload 加载，只支持定位到指令邻域。没有硬件 miss 计数，就不能进一步宣称某级缓存失效，更不能把采样落在 XOR/ADD 后面解释成这些寄存器计算本身的精确 cycles。

详见 [SOURCE_PROFILE_REVIEW.md](audit/SOURCE_PROFILE_REVIEW.md)、[数值与源码摘要](audit/SOURCE_PROFILE_SUMMARY.json) 及 [CI 指令级原始文本](audit/ci-instructions/RECEIPT.json)。这里没有 Baseline/F7 对应 profile、四引擎 durable profile 或 off-CPU 等待分布，因此它提供瓶颈定位线索，无法单独解释本机 P99.9 的全部反向结果。

### 6.1 回退对应的正式 ELF 审查

针对 primary 的普通读写回退，额外只读检查了实际正式 ELF `eecf462b…`，没有编译或再跑工作负载。它与上述 CI profile 的 `2a7a7fc0…` 是不同 ELF / driver，不能借用 CI 的采样比例计算本机回退。

F7 / 候选的独立 `insert`→`mutate` 各有 384 条静态指令。保留寄存器、偏移、立即数和真实外部目标，只解析 PC 相对位置后，379 条相同，另外 5 条是同一行列、不同源文件路径的 panic Location 引用。正常 overwrite 核心没有多出 hash、table probe、分配或锁操作；原始机器码仍有 27 条字节不同，不能说整个函数字节相同。

完整 worker 包装却不同：普通 read、实际 mixed50 read 分支、overwrite 的寄存器分配、栈位置和分支布局都有变化。read 的候选控制字组循环出现了栈 reload，但 F7 在随后消费值前也读取同一指针；单组命中不能把它孤立计成整个操作净增加一次访存。候选解读锁出口另有寄存器恢复和 taken/fall-through 布局变化。write 包装仍调用相同的 malloc/memcpy/free，却使用不同栈槽及长短跳转。

因此，“只改事务源码，所以普通读写执行机器码一定没变”与实际 ELF 不符。但也没有动态 probe 长度、stall、锁等待或分支预测证据，无法把 CPU/op、P99.9 回退定量归因于某条 reload、模块实例化或布局。该审查收窄了归因范围，没有消除采用限制。原字节、真实地址、重定位和独立复核见 [FORMAL_ELF_REVIEW.md](audit/FORMAL_ELF_REVIEW.md)。

### 6.2 持久化与失败发布不能由内存路径推断

Nazo 的完整成功 Sync 路径包含 shard guard、真实编码、CRC、journal admission、批次写入与同步、完成 ticket 发布、waiter 唤醒、最后内存发布及同步析构。leader 执行 I/O 时会释放 commit mutex；其他调用可排队组成 group commit，但保留自己的受影响 shard guard，并须等自己的 ticket 已同步才能返回。不是每个写都必然单独 fsync，也不是入队即应答。

退休 Vec 的删除没有删除编码 buffer、CRC 扫描、WAL header/payload 写、共享 journal 或同步等待。当前无 TTL durable Put 仍捕获 wall/monotonic 两个时钟；该成本和帧写系统调用由既有 #49 的固定证据单独审查。健康状态和 waiter 发布承担失败封闭义务，不能仅因分支多就直接删除。

源码还确认四引擎的完整错误合同不相同：Nazo 在 `before_publish` 成功后发布内存；Kevy 的普通 AOF 写路径先改内存、后 append/sync；Redis/Valkey 的 Always 路径在 `beforeSleep` 中 flush AOF，再处理 pending reply。这里比较的是指定配置下的**成功同步写**与实际 ACK 恢复，不声称任意 I/O 错误、回滚、checkpoint 或物理掉电语义等价。详见 [COMPLETE_ENGINE_REVIEW.md](audit/COMPLETE_ENGINE_REVIEW.md) 与其 40 份源码绑定。

### 6.3 已固定持久化专项的独立复核

既有 #49 的最终交付 `fea801e0…` 已经完成，不再记为待执行。其实际被测源码仍为 `64edb1cb…`。本轮只读复核了 75 项主矩阵、8 项生命周期、166 份 HDR、7,762,144 次计时公共操作、两份原始 ZIP，以及对应 58+22 个 Git 源对象。原分析器 7,558 项检查通过，另一个独立实现复算通过；没有重跑引擎。完整范围见 [DURABLE_HANDOFF_ARTIFACT_REVIEW.md](audit/DURABLE_HANDOFF_ARTIFACT_REVIEW.md)。

该补丁删除的系统调用工作真实存在：单线程诊断中，事务 header/payload 的两个 write 变成一个 writev；含 setup 的整进程 trace 从 2,190 次 write 变为 14 次 write 加 1,088 次 writev，**1,088 次 fdatasync 保持不变**。最多四个已经就绪的 frame 用栈上八个 iovec 聚集，没有新增等待或 payload 拼接。22 项短写、EINTR、WriteZero、EIO、sync/rename 等故障注入收据全部通过；CRC、frame、ticket、恢复边界和同步后发布保留。

然而，其 4 KiB / 4 worker write 的吞吐相对自身 Baseline 三轮都降低，配对中位比 0.9767；64 B / 1 worker 的 P95/P99/P99.9 三轮都升高，分别为 1.0125 / 1.1180 / 1.0698。mixed50 有三轮一致的综合改善，也不能覆盖这些反例。这里的 Baseline 是 main `306d40af…`；D 的混合写每次使用新 sequence，tx2 是同步成对盲写/MSET，计时同时包含 per-op clock。它与 F 的独立 throughput pass、固定 v1 mixed、整数读改写/Lua 及本轮仅单写 durable 合同不同，数据不合并。

D 正式矩阵在 AWS Intel 主机，后续 181/202/88 个用户态样本在另一 Azure AMD 主机，包含 setup、warmup、写入和 reopen。反序列化热点属于恢复阶段；该 profile 没有 off-CPU 等待，也不能量化 fsync/futex 阻塞。候选可见表只有 178/202 个样本，另 24 个低于显示阈值，保持原分母，没有把可见行重新归一化。原工件没有实际 ELF 或后续 raw perf stream，不能从已保留 ZIP 补造这些缺失原件。

因此该交接保留为具体、可复核的源码候选及瓶颈证据。本次源绑定的 F 引擎没有在测量后悄然吸收它，也没有将其收益移给本轮 ELF。

## 7. 接受标准与环境边界

保持所有权、锁集、成功同步写和同一 workload 合同后，才比较 throughput、CPU、内存和 P95/P99/P99.9。任何一个局部计数或 sparse TTL 场景的优势都不能抹去普通读写、事务或大值路径的不利结果。

本轮在共享 guest 上运行。公共 timing lock 串行化已接入的研究与构建，但没有证明物理主机独占、稳定的物理拓扑或 PMU 校准。P 随后披露原前缀没有接入该锁，其约 16:34–16:56 UTC 范围仅来自文件 mtime；#51 另有已知未持锁窗口及更早未持锁编译/preflight。native 原始行没有绝对起止 UTC，无法精确排除交叠。external primary 的 17:01:37–17:22:35 UTC 窗口与已知窄窗口不同，但不能据此推导所有未协调活动都已停止。全部保持共享 host、可能受外部工作影响的观察边界，不择优删行或补跑，也不升级为无干扰因果采用证据。24 个 native VmHWM 下降观测同样保留，不虚构单调曲线。外部结果保存了实际每行 wall 起点、完整阶段时长和资源端点。

closed-loop service latency 不包含固定到达过程的排队，因此不能称为生产到达率下的 P99.9 SLO。物理主机和开放到达稳定性分别继续由既有 #35 / #51 的证据门槛约束。本轮不另开无瓶颈的算法方向。

## 8. 验证、固定制品与恢复

真实非 Clone 所有权、完整声明锁集释放后同步 Drop、碰撞/增长/TTL，以及持久化编码失败不发布并可重开的定向测试均通过。最终 benchmark 的 64 项资格和 4 项 oracle 通过；crash helper 的新旧结果分别保留。修正 helper 的 Clippy 后，固定源码 `9e9b16ff…` 的核心 CI、第七轮路径 CI、第八轮完整引擎正确性 CI 和 CPU diagnostic workflow 全部成功，见 [CI 修正收据](audit/CI_REPAIR_SUCCESS.json)。诊断工作流成功与性能采用是不同门槛。

实际测量的 native / external / 最终 crash / census、历史资格与 crash ELF、Redis / Valkey 共八个二进制，均按原始 SHA-256 归档并逐字节回验；不会用重新编译的文件替代原件。四份使用过的 CI 原始 ZIP 也已核对和保留。CI ELF 或 raw stream 若原工件没有包含，报告明确标为缺失，不以文本报告补造。归档身份见 [二进制清单](audit/BINARY_ARCHIVE_LOCAL_RECEIPT.json) 与 [CI 原始制品清单](audit/CI_RAW_ARCHIVE_LOCAL_RECEIPT.json)。

完整交付文件与摘要见 [FINAL_INTEGRITY.json](audit/FINAL_INTEGRITY.json)。恢复时先读 [RESUME.md](RESUME.md)，只读复核已有结果；不要重跑已经完成的矩阵。采用决策及允许推进的有限成本边界见 [DECISIONS.md](DECISIONS.md)。
