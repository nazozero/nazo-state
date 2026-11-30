# U9：mixed20 尾部归因与 checkpoint 的最小持锁范围

## 结论与交付状态

本报告承接 [#51](https://github.com/nazozero/nazo-state/issues/51) 的 U8，使用独立 F8-based 分支 `research/tail-stability-round9-20261130`，审查入口为 [Draft PR #58](https://github.com/nazozero/nazo-state/pull/58)。**保持现有默认，不采用 U9 checkpoint 候选；PR 保留 Draft，main 未合并。** 最小排除删除已被真实 I/O 门控证明，但重复性能存在 CPU 和尾部反例，不满足用户要求。

正式有限计划 **84/84** 完成，**13,860,000** 次测量 API 调用全部完成，含 **1,350,000 noop / 12,510,000 实际引擎调用**；零操作、warmup 或最终 payload 错误。harness 逻辑键计数为14,040,156（含noop的计划逻辑访问）；两键事务导致调用数与逻辑键数不同。12项持久化、30项CP、12项事务、15项正常内存及15项trace均完整。本地两次固定ELF软件profile实际执行但没有采样事件，失败证据完整保留；同源码已有CI的8份memory采样按独立来源审查，不能代替本地CP profile。

目前已经成立的核心判断：原 memory mixed20 的 0.372–44.204 ms 波动并未执行事务、checkpoint、maintenance 或 WAL，因此不能直接归因于这些路径。新逐请求证据证明了某些首发长延迟发生在进入引擎之前，再由每个 worker 的 FIFO 传给后续请求。另一方面，checkpoint 持有所有分片写锁跨越文件 I/O 是独立、真实且可去掉的排除范围；它不是旧 memory mixed20 异常的修复解释。

## 1. 固定继承、源码和职责

| 角色 | 固定来源 | 本轮实际继承的决策 |
| --- | --- | --- |
| U8 | `d97179f6e91dece403cab8a4dd0498abdec0f0fb`；测量源 `224a684d4eb7e19c7e1a13038c6eb4f74d943d16` | 86/93 的历史身份不变，7 个 missing 与旧 2 个未执行 profile 不伪装完成；旧 upgradable checkpoint 因 CPU/尾部反证不采用 |
| F8 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5` | 作为全部新实验的父源码；已有事务退休数组复用、P7 锁外同步拒绝值析构均保留 |
| P8 | `59527a8b240287a2d679ae6d805c5463b75e9806` | 保留正常出口逆序释放的热点收益及 disjoint/普通负载反证；不装入 U9 |
| P9 | `ac4e5e838676e87426e218af969b6d25886b5979`，[PR #59](https://github.com/nazozero/nazo-state/pull/59) | 事务冷路径单次无前缀等待由 P 负责；330 项计划进行中的结果不当成已完成采用依据 |
| S8 | 证据 `fea801e0e62a8936300f9520768d37836c7986ab`；测量源 `64edb1cb2b4b1203873b284272819c745368bd77` | writev/lazy-clock 未获通用采用，不安装进 U9 |
| S9 | `3c2654717879c3f3565288e85cf4969f7d517790`；测量源 `835a35653b9030727714eb058f1da8a579257e26`，[PR #60](https://github.com/nazozero/nazo-state/pull/60) | 最新 152/152 完成，PreparedFrame 仍不晋级；sync/condvar 联合证据仅归其独立 cohort，不平移为 U9 的性能归因 |

U 只改 `src/commit.rs` 和 `src/durable.rs` 的 checkpoint 交接，`src/store.rs`、`src/journal.rs` 与 F8 逐字节相同。P 负责事务准入、交接、退休和原生生命周期；S 负责 WAL/frame/CRC/group commit/sync；F 负责整合。U 的 12 项事务干预实际比较 F8 单键 mixed20 与两键 tx20，没有修改事务实现或安装 P8/P9 patch。已在 [P 协调评论](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7265801621) 更正早期拟采用 P8 patch 的计划表述。

测量输入固定于 `03d81b36cfb2a50a06f1203fb84f7b0faf3116e4`；它与本地编译准备提交 `b5d51f72e94a8eac814edb564441b734d215f22f` 的 tree 同为 `7643a2f8544d35993d8c3ae958a69ac5a4fe2759`。之后的报告、分析脚本和压缩文件没有改变正式 Rust 输入。

| ELF | SHA256 |
| --- | --- |
| F8 parent + U9 harness | `84da695368d0fc3d4ace097d1eb0bebb10c0f11850ac7c071326e996ff49aa1c` |
| checkpoint candidate + 相同 harness | `268493467668f7fc47e4cf33827cae1a79477a83e00f270732f8a736ec4f93d3` |

全部构建输入、Rust 1.100.0/LLVM 23.1.5、thin LTO、codegen-units=1、实际命令与 gate 在 [build receipt](results/build/receipt.json)。源级普通路径没有新增工作不等于不同完整 ELF 的机器码/布局完全相同，F8 已经报告过这项边界；无 CP 对照必须保留。

## 2. 原 44 ms 异常能确定什么

| U8 memory mixed20 | arrival→finish P99，ms | arrival→start P99，ms | API service P99，µs |
| --- | ---: | ---: | ---: |
| r0 | 44.204031 | 44.171263 | 7.211 |
| r1 | 0.371711 | 0.365055 | 10.679 |
| r2 | 19.759103 | 19.759103 | 1.513 |

三行均为普通内存 `read`/`insert`。全分片 checkpoint 写锁、事务多锁协调和 WAL 对这三行的直接贡献为零，因为根本没有调用；这不排除单键 shard lock、分配器或外部调度间接造成其他 service stall。

旧 noop 自己出现 51.806/1.326/0.583 ms 的全程 P99；Kevy 虽全程 P99 为 0.761/0.692/1.037 ms，r2 的单秒窗口 P99 仍达到 43.221 ms。这些是引擎之外扰动的对照线索，不是可从 Nazo 分位数中减去的校正量。旧 Nazo 的 service max 和 warmup backlog 也提示 API stall 能向后传播。**没有同请求时间线的旧记录不能恢复唯一首因。** 不能把“边际 queue P99 很大”直接改写为“全部是调度”。见 [SOURCE_AUDIT.md](SOURCE_AUDIT.md)。

## 3. 用同一请求分开首发延迟与传播

固定绝对到达时刻 A，记录同一 worker 前请求完成 P、进入等待前 B、等待返回 W、API 开始 S、结束 F；每个 worker 的首请求没有前序，分解时令 P=A。每条请求精确分为：

```
inherited = max(P - A, 0)
before_wait = max(B - max(A, P), 0)
wait_return = max(W - max(A, B), 0)
admission = S - W
service = F - S
response = inherited + before_wait + wait_return + admission + service
```

全部 warmup 与 measurement 行均保留到完整审查结束。每条检查计划到达、worker/job 身份、前序链接、计数和上式恒等；没有相减不同分位数。9 项带 CPU-clock trace 与 6 项预注册 timestamp-only 控制共 **2,475,000 行，含 2,250,000 次测量调用**，全部通过；其中 noop 为 900,000 次，实际引擎调用为 1,350,000 次。所有 trace 缓冲在计时前分配并触页，CSV 在 CPU/memory/final oracle 采样后输出。正常模式经 const-specialized 分支没有逐请求 trace 判断。

以下为 timestamp-only Nazo 各自 P99 尾部的联合分解。每轮 1,501 条请求，比例严格为该批请求的 `Σcomponent / Σresponse`，不是逐请求百分比均值，也不跨轮池化：

| 重复 | 继承 FIFO | 等待前新增 | 等待返回新增 | API 准入 | API service |
| --- | ---: | ---: | ---: | ---: | ---: |
| r0 | 83.803% | 0.908% | 13.540% | 0.006% | 1.743% |
| r1 | 82.647% | 0.645% | 15.486% | 0.002% | 1.221% |
| r2 | 83.593% | 0.761% | 14.928% | 0.010% | 0.708% |

### 一条可复核的因果链

Nazo timestamp-only r1，worker 3 的 job 21191：上一 API 已在本次到达前 **146.379 µs** 完成；进入 wait_until 时距到达还有 **146.028 µs**。等待返回却新增 **15.559833 ms**，随后 API 只用 **16.935 µs**。这一区段只有 `Instant`/`thread::sleep`，本线程未持上一请求的 guard，也未进入本次引擎。

| 后续 job | 继承积压，ms | API service，µs |
| --- | ---: | ---: |
| 21195 | 15.310121 | 1.092 |
| 21199 | 15.045549 | 0.872 |

可直接排除“该线程在 Nazo 锁中等待”或“前次 API 未完成”作为这次首发等待的原因。timestamp-only noop r0 的 job 18989 同样无前序积压，等待返回新增 **16.367277 ms**，noop 本体仅 **0.531 µs**；引擎和 CPU-clock 探针都不是产生这类事件的必要条件。

证据到这里仍不能把 timer 合并、guest/host 调度、runqueue、配额、内核等待逐项分摊，也不能排除其他线程经共享资源间接影响本线程。没有 PMU 或完整调度事件的时间戳不能计量 cache/TLB/一致性流量。约 83% 的 FIFO 是放大后的结果，不能说有 83% 的独立“FIFO 根因”。

带 CPU-clock 的诊断也见相同结构；在等待前、API 前后各读一次线程 CPU clock，并保留每次读取的墙钟括号及宣称分辨率，由此保守约束 API 区间的非执行时间。该时间包含锁/I/O/调度，不能自动命名为 scheduler；零下界不证明没有失调度，宣称分辨率也不是独立时钟精度认证。六对 CPU-trace/timestamp-only 的调用线程 cohort CPU/调用数之比均大于一（Nazo 1.0283/1.0693/1.0127；noop 1.0414/1.1151/1.1056），尾部分位比双向变化。这些分时 cohort 不能消除宿主时变干扰；**所有 trace 都不能作性能采用凭据。** [完整联合审查](TRACE_JOINT_REVIEW.md)。

### 新正常内存对照

三轮均为 parent ELF：15k calls/s、10 s、8192 keys、64 B、4 workers，不执行 CP/tx/WAL。

| 引擎 | arrival→finish P99，ms，r0/r1/r2 | P99.9，ms，r0/r1/r2 |
| --- | --- | --- |
| noop | 0.307711 / 0.118399 / 0.113471 | 3.887103 / 2.957311 / 2.392063 |
| Nazo | 0.328191 / 0.146431 / 0.129087 | 3.883007 / 10.125311 / 4.616191 |
| Kevy | 0.163839 / 0.221695 / 0.131967 | 7.688191 / 6.901759 / 8.056831 |
| Redis | 5.308415 / 2.006015 / 1.922047 | 11.984895 / 72.482815 / 8.593407 |
| Valkey | 0.507647 / 1.806335 / 0.598527 | 10.207231 / 15.171583 / 9.355263 |

新 guest 环境/时间 cohort 未复现旧全程 44 ms P99，不代表问题已由改动解决；本组根本未使用候选。Nazo 深尾仍波动，对 Kevy 也不具备逐轮稳定优势。native 与 TCP 部署成本并列解释，不用该表声称跨产品所有合同等价。全计数、per-second/per-worker 尾部、CPU、内存、排空保留在原收据与 [summary.csv](results/summary.csv)。

## 4. 事务的真实范围与职责边界

普通事务只排斥声明键所在的去重分片；checkpoint 才无条件覆盖全分片。新增确定性测试在真实 callback 暂停时直接 probe 每个 shard，选中两个分片被排斥，其他分片的 public read 能在门关闭时完成。反向键序写入、FnOnce、借用、完整 payload、非 Clone 值准确析构一并检查。将事务故意改成锁全分片的负控运行到预期断言后失败，排除了“测试根本没跑到阻塞”的解释。

U9 的两键 tx20 与单键 mixed20 在相同 15k API calls/s、uniform/99%hot、三重复下执行。tx20 的 20% 调用原子改两键，因此比 mixed20 做更多逻辑键工作；不是等逻辑操作吞吐竞品排名。该低负载干预没有出现稳定的事务 P99 放大，不能据此否定 P 对高争用准入的发现，也不能外推到饱和吞吐。完整12行见 [transactions.jsonl.gz](results/transactions.jsonl.gz)。

P9 的“持有前缀等后分片”改动与 U checkpoint 的“已拥有快照 bytes 后仍持全锁做 I/O”分别解决不同区段。U 不修改事务，不增加自旋或公平队列，不把 P8 热点收益外推为通用收益。

## 5. checkpoint 候选：已经证明的最小排除删除

在完整快照编码以前，每个 resident 值仍被借用，必须按原合同稳定它们。在编码得到独立 bytes 后，文件 I/O 不再访问 resident 值；原实现仍持全锁，给无关读取增加了并非数据生命周期要求的等待。

新顺序为：**全分片写锁 → 编码拥有的 bytes → journal ownership → 建立 Leadership unwind guard → 释放 shard guards → 原 snapshot I/O → restore/notify。**

完整取得 shards 证明没有 append 正在执行或排队；如果 journal 已由早一个 checkpoint 占用，复用原 condvar 等待并重新检查健康与 pending。拿到 journal 后再放锁。后到 writer 可以持其 shard 并排队，但其 WAL 尚未获得 journal；它必须等 snapshot 完成，再完成自身 durable ticket，才能发布和 ACK。并发 checkpoint 的安装仍串行，绝对 TTL deadline 和原 WAL 格式不变。

生产非测试 diff **35+/16−**，只在两个文件，含注释/文档/格式。没有新增普通操作字段、锁、线程或策略；append/flush/ticket/health/Leadership.finish 均未改。提供的是 [相同冻结源码 patch](checkpoint-io-release.patch)，其中保留新增单元测试及旧测试签名适配。

### 正确性与实际 I/O 证据

- debug/release、root/bench fmt 与 strict Clippy 均通过，见固定 [build receipt](results/build/receipt.json)。新增 commit 单元测试覆盖 queued append 成功/失败、并发 CP/虚假唤醒、释放闭包 panic、非法 pending admission。
- 新增两个阻塞范围测试，分别证明编码时的全分片写排除和普通事务的选定分片排除。该 integration target 会同时包含旧源码单元测试，不把全部 30 项冒称为 30 个新增测试。
- 两个隔离源变异负控各实际运行一项测试，exit 101 且命中预期断言：upgradable CP 可读 / 全分片事务会挡无关读。[负控原收据](results/lock-negative-controls-01/)。
- 真实 `checkpoint.tmp` fsync/rename gate **10/10 PASS**，独立49项复核：候选5/5在 I/O gate 关闭时完成无关 public read，父版本5/5没有提前完成；确定性 lock probe 补足仅靠超时的不足。
- 候选 writer 在 gate 关闭时可准备 version 2，但无 ACK；CP2 完整 payload、最终 reopen `[2,2,0]` 正确。两个 EIO 场景让 CP/等待写者及未来操作 fail closed，恢复已 ACK 的 `[1,1,0]`。
- 两实现各在 temp fsync 前/后与 rename 后三处 SIGKILL，共6次，均保住 ACK 下界、成对版本和完整 payload。是进程崩溃实验，不是物理掉电。

执行过的 helper 是 v1，原始全部输入已归档并绑定；v2 只补强 baseline 字段断言与清理，未把原执行改名为 v2。独立审查直接对 v1 事件核验了加强后的完整字段。[I/O receipts](results/io-gate-attempt-01/) · [源/语义审查](SOURCE_AUDIT.md)。

**剩余排除不能隐去：** CP2 仍可能持有部分/全部分片等待 CP1 或等待更早写者，重新扩大读暂停；后到写者等待 journal 时也可能持自己的 shard。编码仍在全锁内。此补丁删除一个不必要的 I/O 持锁区段，并不保证全部 checkpoint 或事务场景读无阻塞。

## 6. checkpoint 正常性能及采用门

固定30项全部完成，6,120,000次调用零错误。复用U8的条件形状：8192keys、256B、4workers，read为50k/s×6s、mixed20为10k/s×15s，各含无CP/100ms CP；split为3读1写、8k/s×15s、100ms CP。三个重复轮换parent/candidate顺序。这里的mixed20是durable store，和第3节memory mixed20不同。

以下为同条件、同repeat直接candidate/parent比：

| 条件 | P95，r0/r1/r2 | P99，r0/r1/r2 | P99.9，r0/r1/r2 |
| --- | --- | --- | --- |
| read + CP | 0.13407 / 0.06534 / 0.13097 | 0.42894 / 0.30853 / 0.37844 | 1.21455 / 0.49597 / 0.57148 |
| mixed20 + CP | 0.07064 / 0.61403 / 0.85996 | 0.06911 / 0.48617 / 1.13051 | 0.18266 / 0.54178 / 1.29806 |
| split + CP | 55.83049 / 0.06376 / 0.31554 | 27.44005 / 0.12211 / 0.09173 | 7.10836 / 0.42180 / 0.14894 |

| 条件 | worker+background cohort CPU比，r0/r1/r2 | 包含所有后台排空的完成吞吐比，r0/r1/r2 |
| --- | --- | --- |
| read + CP | 0.97172 / 1.01715 / 1.06372 | 0.999971 / 1.000015 / 0.999971 |
| mixed20 + CP | 1.01278 / 0.99468 / 0.99866 | 0.999977 / 1.000001 / 0.999998 |
| split + CP | 0.95743 / 1.03438 / 0.89403 | 1.002267 / 0.999994 / 0.999992 |

read+CP三轮P99均下降（父4.338/5.546/4.313ms，候选1.861/1.711/1.632ms），但r0 P99.9反向1.21455倍，CPU在r1/r2观察到1.01715/1.06372倍。mixed20 r0/r1有明显正向，r2的P99/P99.9仍为1.13051/1.29806倍。split r0 aggregate P99为 **13.049855→358.088703ms**、write P99为父 **11.9685倍**，即使read P99下降也不能算整体改善。该候选行有 **342.749294ms warmup backlog**；保留这个实际到达队列影响，不能将全部大尾直接归给CP锁实现。

无CP控制也明显时变：mixed20 r0候选P99为31.522815ms、父2.674687ms，比例11.78561；r1/r2比例0.54562/1.39101。无CP read的P99.9三轮比例1.45103/1.16440/1.33495。普通源码未改，但不能凭此证明完整机器码相同，也不能把这些变化全部归环境。无CP结果阻止我们将所有跨ELF差异解释为CP持锁效果。read/mixed20各variant的12个CP/noCP描述性对照均保留，split没有noCP控制，不能估计其CP增量。[全部配对](results/checkpoint-pairs.csv) · [CP/noCP](results/checkpoint-no-cp-pairs.csv)。

**CPU口径限制明确：**30/30 CP原始process CPU窗口资格均false，原因是前台warmup backlog非零；snapshot迟到均低于1ms。cohort是各worker/后台线程从首个测量job/event的wait_until返回后开始采样、直到线程结束的CPU总和；首个job的准备/等待在采样前，group commit也可能跨请求cohort，不是逐请求或逐event的精确CPU归属。process按snapshot窗口计数，两者不能混为相同覆盖。所有84项的原/更严格CPU窗口资格均为23通过，背景warmup CP跨界为0。cohort CPU比可以报告观察值，不能把它写成已排除环境因素的候选因果成本。无临时容差或事后窗口重划。

这30项的aggregate P99.9样本数全部达到100k；read子组24/30达到门槛，split read只有90k，任何write子组都未达到100k。未达门槛的P99.9仍只是观察秩，样本门槛本身也不是置信区间。固定offered-rate及排空完成率不证明饱和容量，约1的吞吐比也不证明容量无损。无需依赖微小吞吐差，明显的尾部反例和未建立的CPU无代价条件已使采用门失败。保留可验证的进展能力，但**不向F推荐默认合入**。

## 7. 完成新的持久化对照

旧7个missing不能跨环境补造；本轮另建完整四引擎、三轮 **12/12** cohort。6k/s、20s、1024keys、64B、4workers，全部 **1,440,000/1,440,000** 测量调用完成，操作/warmup/最终payload零错误；284项独立检查通过。使用 parent，未用 CP 候选。Redis8.12.0 与 Valkey9.2.1 为 AOF always、4 IO线程、关闭自动rewrite及lazy-free。

| 引擎 | arrival→finish P99，ms | 总 CPU，µs/call |
| --- | --- | --- |
| Nazo durable | 7.208959 / 3.643391 / 41.222143 | 26.762 / 24.732 / 34.968 |
| Kevy durable | 2.058239 / 2.127871 / 15.130623 | 25.700 / 26.643 / 26.831 |
| Redis | 6.619135 / 32.145407 / 78.839807 | 76.575 / 77.282 / 76.856（r2窗口不合格） |
| Valkey | 23.248895 / 73.596927 / 66.420735 | 218.203 / 221.359 / 223.473 |

CPU窗口合格11/12，Redis r2 warmup backlog **84.738935ms**；保留原数值，但不用该行作合格CPU排名。其第二秒到达窗口P99 **122.093567ms**，不能把全部大尾推给warmup边界。Valkey r1 有18次截止后完成，request drain **4.299204ms**，all-work drain **4.637544ms**。固定 offered-rate 没有测最大吞吐容量。

成功单键 sync ACK 是此表的对齐范围；跨shard原子性、失败可见性、CRC、compaction和掉电并不自动等价。constant per-key payload 最终核验不能替代版本恢复 oracle；版本和崩溃由独立 I/O gate 实验负责。Redis记录的VmHWM出现下降，无法认证真实lifetime peak；原始内存值完整保留。[独立持久化报告](DURABILITY_RESULTS.md)。

最新 S9 将单线程慢1%的96.50%–97.41%定位于sync区段，4KiB并发慢cohort的68.68%–74.14%位于包含必要持久化等待的condvar；其旧回退唯一首因也未恢复。这些是 S 的独立联合观测，支持“先区分必要sync与可删协调”的研究边界，不是 U 的量化贡献。S9明确不推荐新frame候选，U保持F8 WAL。[S最终交接](https://github.com/nazozero/nazo-state/blob/3c2654717879c3f3565288e85cf4969f7d517790/research/persistence-regression/F_HANDOFF.md)。

## 8. 软件性能剖析

### 两个本地固定ELF：实际执行，零可用采样

parent/candidate各实际完成300,000次读及60个测量期CP，语义检查通过。请求的profile为`task-clock / 199Hz / dwarf,4096`。但两份perf.data均只有4,352B，event attribute区为0B，data区96B，只含THREAD_MAP、CPU_MAP、COMM、FINISHED_INIT各一条，**SAMPLE为0**。原始与独立evlist均为空，report明确报告无样本；这是采集失败，不是正则表达式漏读。

原`no_parsed_samples`及整体exit1保持不变，没有重跑、切换事件或修改环境权限。两个原始空容器完整保留，独立二进制遍历与四个只解码命令一致。由于没有事件属性，不能从其他perf stat移用`:u`、exclude_kernel或频率；无LOST记录也不证明采集没有丢样。样本解析覆盖率、unresolved比例、worker/CP热点比例均无有效分母。

stderr记录CPU数量读取失败、`nr_mmaps 0 vs 1`、无sample_id_all及0.000MB捕获，但不足以唯一确定权限、虚拟化或版本原因。本轮补齐了**实际执行及失败证据**，没有补齐本地固定ELF的热点采样证据。旧U8两个精确ELF的未执行身份不变。[本地profile独立审查](PROFILE_RESULTS.md)。

### 同源码已有CI：8份真实memory采样，独立适用范围

对已有[CI run 46329626956](https://github.com/nazozero/nazo-state/actions/runs/46329626956)的artifact作只读核验，没有重新dispatch或跑负载。实际checkout为PR merge `07fd285d4eb523777f9f6b5bb09caf25dc3c7a8e`，tree与冻结U9源码完全相同；CI ELF为独立frame-pointer/debuginfo构建，声明SHA `e98fb0fe65ac62042ffc8535bc864c1a499c51cb5e31edada00dd9279c0c5be8`。artifact未含ELF，不能冒称已重哈希其字节。

| 内存负载 | Nazo真实样本 | Kevy真实样本 |
| --- | ---: | ---: |
| read | 1,181 | 1,186 |
| write | 1,182 | 1,186 |
| churn | 1,189 | 1,082 |
| txn | 1,183 | 639 |
| 合计 | 4,735 | 4,093 |

独立直接解析八份raw perf，共 **8,828** 个用户态SAMPLE；逐例样本数、叶IP多重集合、多帧调用栈数及period总和与保存的script/report一致。实际属性为`cpu-clock:u / 99Hz`，用户态开启、内核排除。八例report均有`Invalid HEADER_EVENT_DESC`警告，完整保留；原事件属性和样本仍可直接验证，不能写成完全无警告的解码。

该CI为Intel/AWS guest、2worker、65,536keys、64B、1s warmup+5s closed-loop，录制覆盖preload到teardown整个生命周期。没有mixed20、CP或durable，没有同环境F8/U9对照。exclusive report中Nazo write的`cfree`为21.32%，txn的guard-vector Drop为8.03%、exclusive-lock slow为1.27%，只说明这些特定CI负载存在相应on-CPU成本；不能称为本地尾延迟的占比，guard Drop采样也不是锁阻塞wall time。

这批证据用于完整源码路径审查；不替代本地两个空profile，不证明调度/缓存一致性贡献或CP收益。约171KB紧凑包保存原配置、构建日志、benchmark JSON、状态、片段与完整输入SHA；完整artifact原定2026-12-14到期，完整perf/报告未纳入Git，永久小包不能独立重做全部raw-IP复核。[CI profile独立审查](CI_PROFILE_REVIEW.md)。

## 9. 环境与可复算范围

新环境报告为 AMD EPYC9V74 guest、9逻辑CPU、Linux6.18.57、约10GiB RAM，workspace记录为`/dev/vdb ext4 rw,nosuid,nodev,relatime`；timer slack 50,000ns。U8 guest 报告为 Intel Xeon Platinum 8573C，两轮公开的 guest 环境记录不同，底层物理宿主身份未被独立认证。CPU拓扑和cgroup quota接口不可读，不能声称物理独占、无CPU配额或特定NUMA关系。所有构建和每个完整setup→measurement→teardown均持既有公共flock，跨任务排队时间单独保留。合作锁只约束参与者，不证明物理宿主排他。[环境](results/environment.json)。

所有计划和不利结果保留；不重置落后到达、不丢弃积压、不spin、不降rate、不用异步确认替代sync。69项未trace正常组和15项trace诊断分列；短preflight和I/O门控不计入正式性能矩阵。读写/全体/窗口/worker分布、CPU与排空均在原记录。

紧凑trace包保留全部22,515条精确P99-tail记录及直接前序，共33,841行、约1.63MB gzip。可从这些记录重新核算尾部联合贡献及全程response P99/P99.9；全体P95或其他component分布仍须完整CSV。被省略行数/max是完整审查的断言，不是子集可独立证明的事实。全CSV和perf.data未进入Git；各自SHA绑定。不能把有限保留包描述为全部原始trace。

完整复算命令在 [RESUME.md](RESUME.md)，F的最小源码、反例与不采用决策在 [HANDOFF_TO_F.md](HANDOFF_TO_F.md)。本轮没有通过在完整等价语义下稳定胜过所有对手的总体目标；不以额外CPU、较低rate、提前ACK或隐藏queue取得表面改善，也不启动没有新证据支持的更大并发结构改写。
