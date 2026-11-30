# #49：完整持久化路径回退定位与最小候选验收

日期：2026-11-30（Asia/Shanghai）。继承固定成果
[`fea801e`](https://github.com/nazozero/nazo-state/commit/fea801e0e62a8936300f9520768d37836c7986ab)，
新测量源固定为
[`835a356`](https://github.com/nazozero/nazo-state/commit/835a35653b9030727714eb058f1da8a579257e26)。
本报告保留上一轮 75 条正式观察，不重写其负结果。

## 结论与交付决策

**本轮完成了全部预声明实验，但没有得到可以晋级的通用生产优化。**
新候选在原序列化缓冲中直接形成完整 WAL frame，把 CRC 移到入队前，
减少部分扩容及提交工作；正确性与故障验证通过。然而它相对上一轮候选：

- 默认路径单线程 64 B 吞吐三轮均下降，逐轮比值中位 **0.983427**；
  P99.9 中位比 **1.129102**，三轮中两轮更差。
- 固定映射的 4 KiB / 四线程面板，吞吐、CPU/调用、P95、P99 各有
  **3/4** 轮更差。吞吐中位比 **0.988679**，CPU 中位比 **1.006660**。
- mixed50 的 P99.9 三轮均更差，中位比 **1.023353**。

因此向 F 交付的是**可复现的最小研究 patch、完整反证和明确的不采用结论**。
F 的生产默认继续保留既有基线；上一轮 writev/lazy-clock 组合也没有因为本轮
而自动获得采用资格。不增加大小阈值、自动切换、凑批等待或后台提交线程。
完整矩阵通过指数据完整且正确性通过，**不表示性能采用门通过**。

此前两项回退的唯一根因仍未闭合。新证据定位了当前慢调用的时间区间，
排除了若干解释，也发现原实验遗漏的争用拓扑控制；缺失的旧事件不能事后
补造。本报告不把“可能是哈希/调度/设备”写成已证明的根因。

依据：[逐条结果与全部比率](evidence/analysis/summary.md)、
[机器校验](evidence/analysis/validation.json)、
[独立数值审核](audit/FINAL_NUMERICAL_REVIEW.md)、
[F 交接](F_HANDOFF.md)。

## 1. 固定输入和实验范围

| 标识 | 固定内容 |
|---|---|
| baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| lazy | baseline，仅使用 prior 的 lazy-clock `durable.rs` |
| writev | baseline，仅使用 prior 的四帧 `journal.rs` |
| prior | `fea801e0e62a8936300f9520768d37836c7986ab` 的生产文件 |
| candidate | `835a35653b9030727714eb058f1da8a579257e26` 的生产文件 |
| 补充计数工具 | `2f34ae14e57cdabd6905a75f909dd6c3336fb8c0`；生产/被测 bench 输入与 835 相同 |
| F 接收基点 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5`，F8 |

每个面板的所有实现装入同一 release ELF；普通、固定哈希和插桩面板分别构建。
所有 Nazo 默认路径保留 `RandomState`，记录测量前和 reopen 后完整键到 shard
映射。固定拓扑只修改生成的 benchmark 副本，使用相同 `DefaultHasher`；
生产哈希不变。源码、生成转换、编译输入、ELF 身份和执行计划均有收据。

| 面板 | 组成 | 每条测量调用 | 完成 |
|---|---|---:|---:|
| 正常主矩阵 | baseline/prior/candidate/Kevy/Redis/Valkey × 五负载 × 三轮 | 100,000 | **90/90** |
| 固定拓扑消融 | 五个 Nazo 变体 × 两项回退负载 × 四轮 | 100,000 | **40/40** |
| 独立联合阶段诊断 | 五个 Nazo 变体 × 两负载 | 12,000 | **10/10** |
| checkpoint/reopen | 三个 Nazo 版本 × 两值大小 × 两轮 | 16,384 | **12/12** |

正常性能面板共 **13,000,000** 次调用；另有 120,000 次诊断调用和 196,608 次
lifecycle 调用。总计 152 条、13,316,608 次调用，全部执行成功，304 次测量后及
恢复后的完整值/精确基数核验成功。130 条普通性能观察各有 100,000 个完整调用
样本；诊断和 lifecycle 不充当 P99.9 正式验收。

五负载为 64 B 单线程写、64 B 四线程写、4 KiB 四线程写、64 B 四线程两键原子
替换、64 B 四线程 50:50 读写。一般 256 键/256 shards，worker 键集不重叠；
Kevy tx2 明确使用一个 shard。采用预声明顺序轮换、整段共享锁、固定 CPU
affinity，不重跑挑好结果。服务延迟为闭环完整调用；负载生成和 HDR 记录在
服务计时之外、吞吐及 CPU 之内。它不证明开放到达率 SLO。

正式运行：[完整面板与正确性](https://github.com/nazozero/nazo-state/actions/runs/46328869692)、
[独立 syscall 诊断](https://github.com/nazozero/nazo-state/actions/runs/46329831353)。
计划在测量前固定于 [PLAN.md](PLAN.md)，源转换和执行入口见
[bench/README.md](bench/README.md)、[run.py](run.py)。

## 2. 环境边界必须先于性能结论

| 项目 | main / lifecycle | ablation / diagnostic |
|---|---|---|
| CPU | Intel Xeon 6975P-C | AMD EPYC 7763 |
| guest | AWS / KVM | Azure / Microsoft |
| 暴露拓扑 | 4 logical CPUs、2 cores、SMT2 | 4 logical CPUs、2 cores、SMT2 |
| Linux | 7.0.0-1018-aws | 7.0.0-1020-azure |
| 文件系统 | ext4，`/dev/mapper/cow-root` | ext4，`/dev/sda1` |
| Rust | 1.100.0，LLVM 23.1.5 | 相同 |

两种 host 的实际 `findmnt` 均包含：

```text
rw,relatime,discard,journal_async_commit,nobarrier,errors=remount-ro,commit=30,data=writeback
```

**本轮没有证明物理掉电持久性。** 实验执行了真实 guest 文件系统的写入与同步
调用，验证了 sync-before-publication、失败状态机及声明范围的恢复；它依赖底层
正确兑现 stable-storage 操作。上述挂载、虚拟存储及未验证的设备缓存使其不能
被表述为断电等价实测。`commit=30` 也不能被解读为显式 fdatasync 必然延后
30 秒。进程 kill、注入 EIO、重开验证与掉电验证分开报告。

固定哈希是 **ablation 面板内部**的控制。它与 main 同时更换了 host、CPU 和
存储路径，不能把两面板方向翻转归因于固定哈希，不能混合绝对值或样本。
本地 EPYC 9V74/ext4 的预检、分配计数和正确性也不并入正式性能面板。
完整环境收据及解释见 [独立审核](audit/FINAL_NUMERICAL_REVIEW.md)。

## 3. 从完整持久化路径看真实工作

完整路径是：键哈希与 shard 获取 → 调用者更新 → 借用原生值构造 Operation →
一次 Postcard 序列化 → 提交入队 → leader 写完整 WAL prefix → 成功 sync →
票据完成/唤醒 → 内存发布 → 返回与旧值释放。受影响 shard 在必要范围内继续
持锁；组提交只摊销一次同步，不合并原子恢复边界。

原基线头/payload 分两次 write；上一轮以最多四个已就绪 frame、八个栈上
iovec 提交。**原来就没有为了合批复制全部 payload**，不能宣称删除了不存在
的拼接复制。Postcard 的通用 `Vec<u8>` 编码、必要 CRC 扫描、队列所有权和
成功同步义务也不能仅凭局部计数变少而视为已消除。

本轮只改 `journal.rs`、`commit.rs`、`durable.rs`：

1. 在原 Postcard `AllocVec` 开头预留 20 B，用户 `Serialize` 只执行一次。
2. 编码完成后单独扫描 payload 算原 CRC，并回填原长度/反长度/header。
3. 私有 `PreparedFrame` 进入既有队列；单帧 `write_all`，多帧每帧一个 iovec，
   仍最多四帧一块，整组写完后仍执行一次 `sync_data`。

没有二次序列化求长度，没有另建 payload→frame 拷贝。CRC 移出了唯一 journal
所有者区间，但**没有融合进编码、没有少一次扫描**。单线程没有可利用的 CRC
并行度。`NZSTATE1`、payload 字节、每事务 CRC/frame、poison、完成票据、
发布、checkpoint/rename/directory-sync 和恢复器全部按既有合同保留。

源码仍有每组队列容量重建；通用 Serde 仍逐元素编码 `Vec<u8>`。目前没有完整
负载证据支持引入队列池、第二种 codec 或容量猜测策略，故没有继续扩大实现。
细节见 [MECHANISM.zh_CN.md](MECHANISM.zh_CN.md)、
[语义审核](audit/FINAL_SEMANTIC_REVIEW.md)。

### 分配确实少了什么，也多了什么

独立计数运行覆盖调用者 value 分配、持久化 insert 和旧值析构。每条件 128 次
已存在键 replacement 的计数完全相同；计数插桩不参与性能判断。

| 大小 | baseline/prior alloc | realloc | 请求字节/调用 | candidate alloc | realloc | 请求字节/调用 |
|---|---:|---:|---:|---:|---:|---:|
| 64 B | 3 | 4 | 408 | 3 | 3 | **460** |
| 4 KiB | 3 | 10 | 20,568 | 3 | 8 | **14,412** |

20 B 前缀改变了 Vec 增长轨迹。64 B 的最终 dealloc layout 合计由 288 增到
320 B；4 KiB 由 12,384 降到 9,312 B。一次 tx2 控制也保留了小值请求字节
1,000→1,116 的反向。这些是 allocator 请求/布局，**不是 RSS、存活峰值或
实际搬运字节**；realloc 可以原地完成。不能宣称全尺寸内存改善。

### WAL descriptor 限定的系统调用

每条独立 strace 诊断只取 measurement marker 之间、准确 WAL fd 的调用。

| 512 次调用 | baseline | prior | candidate |
|---|---|---|---|
| 单线程 64 B | 1,024 write / 512 sync | 512 writev / 512 sync | 512 write / 512 sync |
| 四线程 4 KiB | 1,024 write / 243 sync | 233 writev / 233 sync | 35 write + 205 writev / **240 sync** |

三版本每条 small trace 都写 53,248 B，大值都写 2,118,144 B，即各 512 个完整
frame。没有短写/错误/unfinished 匹配遗漏。strace 改变调度，243/233/240
不能替代普通性能运行的分组统计，更不能以减少 write 推导尾延迟改善。
本地 ptrace 拒绝原样保留；成功 trace 在允许的 CI 环境完成，未修改权限政策。
见 [工作删除量审核](audit/WORK_REMOVAL_REVIEW.md)。

## 4. 回退定位：已证明、排除与未决

### 单线程小值：当前慢调用集中在同步区间

五个诊断版本各 12,000 调用，全部为 leader、每组一帧、零 condvar 等待。
逐调用先按完整 service 选最慢 1%（每版 120 条），再看同一批调用的阶段：
**96.50%–97.41% 的总 service wall time 落在本地 sync span。**

| 诊断平均阶段，μs/调用 | prior | candidate |
|---|---:|---:|
| 完整 service | 186.233 | 186.761 |
| 编码区间 | 0.777 | 1.098 |
| frame 准备 + write | 6.662 | 6.419 |
| sync | 177.513 | 177.852 |

candidate 的 CRC 记在编码区间，prior 记在 frame 区间；不能只看其中一列。
这里排除了 follower 争用/组大小解释单线程尾部，也未显示准备工作有实质
净收益。sync span 包含内核、等待和抢占，并非纯设备延迟；这一次插桩运行
不能事后解释旧三轮尾部的全部变化。

### 4 KiB 并发：组提交和等待路径占主导，不能把全部等待删除

五版本最慢 1% 调用中，condvar wait 占总 service wall 的 **68.68%–74.14%**；
precommit 占 7.34%–16.32%。mean frames/leader 为 2.0233–2.1571，表明即使
键→shard 完全相同，组形成仍不是常量。prior/candidate 的具体值为：

precommit 包含 hashing、shard 获取和 callback，不是纯锁等待时间。

| 诊断指标 | prior | candidate |
|---|---:|---:|
| leader 数 / 12,000 frames | 5,607 | 5,565 |
| frames/leader | 2.1402 | 2.1563 |
| leader sync 平均 μs | 259.259 | 256.447 |
| 最慢 1% 的 condvar wait 占比 | 68.679% | 71.817% |

wait 包含等候覆盖自身 ticket 的必要持久化、唤醒、排队运行及重取 mutex。
follower 的本地 sync 字段为零，它依赖别人的同步完成。没有逐线程 CPU 和
scheduler/device 关联事件，就不能精确切出“可删除协调”占比；也不能相加
独立 P99，或把 inclusive committer_total 再加到其子阶段。

### 原回退为何仍不能唯一归因

旧独立进程的 `RandomState` 不同，worker 键集不相交不等于 shard 锁不相交。
旧键到 shard 映射没有保存。这个变量确实未控制，但它**不是已经证明的根因**，
尤其不能解释单 worker 的锁争用。旧 4 KiB 六次执行首末 worker 完成差都小于
整段时间的 0.9%；第三轮所有 worker 约一起变慢 0.35 s，不能仅归因于最后
worker 的排空拖尾。旧 CPU profile 包含恢复，也不能把 deserialize 占比当成
普通写序列化成本。[旧证据逐项审查](audit/prior-evidence.md)

新固定映射 writev-only 在两项目标负载各四轮 CPU 都下降，吞吐也各四轮上升；
对应吞吐比中位 1.014708 / 1.025522、CPU 比中位 0.936645 / 0.966447。
但小值 P99/P99.9 仍各两轮更差，而且该变体没有五负载完整验收。
这否定“writev 必然导致原回退”的简单结论，不证明它应替换默认。
lazy-only 的 4 KiB P99.9 四轮更差，也不能由此反推删除时钟必然制造尾部。

## 5. 全负载采用结果：正向与反向一起保留

下表为 **同一声明轮次 candidate/prior 比值的中位数**，不是两组中位数相除。
括号是不利轮数；吞吐越高越好，CPU/尾延迟越低越好。
这里的 CPU 使用高精度 `CLOCK_PROCESS_CPUTIME_ID`，包含本进程所有引擎线程。

| 默认路径负载 | 吞吐 | CPU/调用 | P99 | P99.9 |
|---|---:|---:|---:|---:|
| 64 B / 1 worker | **0.983427 (3/3)** | 0.969557 (1/3) | 1.009540 (2/3) | **1.129102 (2/3)** |
| 64 B / 4 workers | 1.012138 (1/3) | **1.014576 (3/3)** | 0.989875 (1/3) | 0.992729 (1/3) |
| 4 KiB / 4 workers | 1.146221 (1/3) | 1.004097 (2/3) | 0.866048 (1/3) | 0.806896 (1/3) |
| tx2 / 64 B / 4 workers | 0.995778 (2/3) | **1.015122 (3/3)** | 1.013393 (2/3) | 1.001778 (2/3) |
| mixed50 / 64 B / 4 workers | 0.999093 (2/3) | 1.021770 (2/3) | 1.004647 (2/3) | **1.023353 (3/3)** |

默认 4 KiB 的中位改善是真实保留结果，但其中一轮吞吐比 0.959672，CPU 两轮
更差，其他负载也阻止通用采用。固定映射 4 KiB 的四轮完整直接比值是：

| 轮次 | 吞吐 | CPU/调用 | P95 | P99 | P99.9 |
|---:|---:|---:|---:|---:|---:|
| 0 | 1.171808 | 1.007427 | 0.865584 | 0.812556 | 0.870612 |
| 1 | 0.974985 | 0.978077 | 1.034073 | 1.033294 | 0.958459 |
| 2 | 0.983315 | 1.008693 | 1.021611 | 1.050388 | 1.014632 |
| 3 | 0.994044 | 1.005893 | 1.003203 | 1.007729 | 0.958506 |
| 中位 | **0.988679** | **1.006660** | **1.012407** | **1.020511** | 0.958482 |

这些重复数量只支持描述性判断，不是显著性或 SLO 证明。没有删除一轮来改变
中位数，没有重跑直到获胜。[全部每轮数值](evidence/analysis/metrics.csv)

## 6. 竞品强对照的实际合同与结果

固定 Kevy Embedded 7.0.0、Redis 8.12.0、Valkey 9.2.1，来源和配置继承
[合同审计](../persistence-minimum-cost/COMPARABILITY.md)。
Kevy 使用 `Always`；Redis/Valkey 使用 AOF `always`、禁止不必要 rewrite，
不以 everysec、纯内存模式或非原子 client batch 换成绩。初始化 namespace
在计时外同步。tx2 是两次盲替换：Nazo 单事务 frame、Kevy 单 shard `atomic`、
RESP 单条 `MSET`。所有结果都核验全部值字节、基数和重开状态。

强度最高的是 Nazo 自身同合同 baseline/prior/candidate 对照。跨产品只在
**成功同步确认、所选原子操作和既有 namespace 的有界追加阶段**公平比较：
Kevy 已有 sync error 后新值可读、跨 shard 事务部分恢复的反例；因此不用
`atomic_all_shards` 冒充同等恢复单元。Redis/Valkey 增量 AOF 的完整性和
恢复政策也不同。没有降低 Nazo CRC/类型校验来追平数字，没有声称全故障
合同或真实掉电保证已经等价。

以下为三轮各自指标的**绝对值中位数**。速率单位调用/s，tx2 为事务/s；
CPU 是包含 RESP client+server 的总 tick CPU，尾延迟为 μs。完整范围在分析表。

| 负载 | 实现 | 速率 | 总 CPU μs/调用 | P99.9 μs |
|---|---|---:|---:|---:|
| 单线程 64 B | candidate | 9,698 | 14.1 | 214.271 |
| | Kevy | 9,888 | 14.5 | 235.391 |
| | Redis | 7,556 | 43.2 | 250.367 |
| | Valkey | 7,568 | 43.3 | 242.431 |
| 四线程 64 B | candidate | 21,506 | 18.1 | 451.071 |
| | Kevy | 26,061 | 15.2 | 524.799 |
| | Redis | 17,257 | 25.6 | 381.951 |
| | Valkey | 17,344 | 25.3 | 417.279 |
| 四线程 4 KiB | candidate | 12,841 | 32.3 | 658.943 |
| | Kevy | 7,304 | 39.2 | 1,157.119 |
| | Redis | 12,690 | 34.5 | 498.175 |
| | Valkey | 12,626 | 34.7 | 486.655 |
| tx2 / 四线程 64 B | candidate | 19,385 | 20.0 | 577.023 |
| | Kevy | 9,339 | 25.8 | 234.367 |
| | Redis | 17,243 | 25.9 | 372.479 |
| | Valkey | 16,519 | 27.0 | 418.559 |
| mixed50 / 四线程 64 B | candidate | 41,431 | 9.4 | 411.903 |
| | Kevy | 71,839 | 7.9 | 251.903 |
| | Redis | 19,977 | 23.8 | 355.583 |
| | Valkey | 20,159 | 23.8 | 408.831 |

没有全指标、全负载胜出。特别是 Kevy mixed50 的速率、CPU 和尾部均有优势；
4 KiB 中 Nazo 与 Redis/Valkey 速率接近，P99.9 更高。另一方面，Kevy tx2
三轮严格超过 100 ms 的次数为 32/22/32，超过 1 s 为 8/8/12，最大 HDR 上界
为 2.816/5.637/3.020 s；不能只拿它漂亮的 P99.9 掩盖稀少长停顿，原因未被
此实验定位。跨产品比率含网络、调度、哈希、编码和架构差异，不是纯 WAL 成本。

精细 `CLOCK_PROCESS_CPUTIME_ID` 对 Nazo 包含全部引擎线程，对 RESP 只包含
client，所以跨产品表使用总 tick CPU；不能拿 client CPU 冒充总成本。
RSS/PSS 为端点、排除 page cache 和瞬时峰值。candidate/prior 的 4 KiB 主矩阵
PSS 中位只差约一页（4 KiB），不支持实质内存收益。六次 server VmHWM 下降
警告完整保留，不把它解释成可靠的单调峰值。

## 7. 正确性、恢复与 F 接收验证

冻结候选通过 fmt、strict Clippy、no-default、all-features debug/release；本地
完整测试为 **45 ordinary + 2 doctests**。实际系统调用故障集 **23/23** 本地和
CI 均通过，覆盖 single write 与 multi writev 的短写、EINTR、零进展、EIO、
部分写后 EIO、sync/fsync、rename、directory sync，以及四帧 writev 后第五帧
write 的失败。新增单次 Serialize 和旧新 frame 逐字节兼容控制。
普通测试输出另列三个按设计 ignored 的 subprocess 入口，它们由对应父测试驱动。

12 次 lifecycle 全部完成，checkpoint 后和 reopen 后状态精确。8,192 个键的
snapshot 大小各版本一致：64 B 为 **679,966 B**，4 KiB 为 **33,718,302 B**。
这是静止 checkpoint、暖缓存恢复、各两轮；没有把短阶段或 coarse CPU 的零值
写成恢复提速，也没有完整跨产品 compaction 周期比较。

F8 隔离快照实际应用 [baseline→candidate patch](adoption/from-baseline.patch)，
**59 ordinary + 2 doctests 通过**。F 的 `store.rs`、`lib.rs`、原测试、构建输入
保持原字节；拒绝候选值锁外 Drop 保留。P8 正常释放 patch 与本 patch 两种顺序
均能应用且结果逐字节一致，此事只证明兼容，不替 P8 或新组合证明性能。

**F 接收端没有本轮完整性能矩阵。** S 的性能不能平移到 F8。该 patch 仅作
研究复现/审查，当前不建议应用；从已含 prior 的接收端才可使用
[prior→candidate 增量](adoption/from-prior.patch)。
见 [F 源码兼容审查](audit/F_RECEIVER_SOURCE.md)、
[实际接收测试](adoption/f-receiver-tests.txt)、[故障检查](faults/README.md)。

## 8. 可持续证据与后续边界

`evidence/analysis` 保留全部每轮指标、联合阶段汇总及正式校验；
`evidence/retained` 通过简单可读 gzip JSON 保存所有正常观察的完整聚合/HDR/
worker/resource/topology、源收据、诊断最慢 1% 同调用样本和归档身份。
不将庞大、可再生成的编译产物和逐次诊断全集重复加入仓库。
具体保留及复核界限以 [retained/README.md](evidence/retained/README.md) 为准：
压缩包不是全部原始诊断联合样本的无损替代；未保留部分明确列出，完整原始
Actions artifact 身份有 SHA256，CI 有保留期限，不保证永远可下载。
本轮全量分析是在原始 152 条全部下载并逐 SHA 验证后完成，随后才缩减交付包。

正式 analyzer 共 **17,040 checks / 0 errors / 6 warnings**。所有执行/负结果
都进入分析，没有迟到失败被省略。ELF 未随 artifact 保存，验证的是记录一致性
和固定 Git/生成源码身份，而非下载后重新计算 ELF 文件 hash；这一限制保留。

此次最小决定是**停止新增生产策略，保留基线**。尚待闭合的问题具体是：在
同 host、相同争用拓扑下，把同步区间变化和组提交/唤醒时序与足够的 off-CPU、
设备事件关联，才能进一步讨论旧回退的因果。现有证据不支持用新状态机掩盖
这个缺口，也不支持为了得到正向结果重跑已结束的矩阵。
