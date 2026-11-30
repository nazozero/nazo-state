# F 交接：U9 最小 checkpoint 研究候选，暂不采用

接收基点：F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`。
冻结测量源码：`03d81b36cfb2a50a06f1203fb84f7b0faf3116e4`。
审查入口：[Draft PR #58](https://github.com/nazozero/nazo-state/pull/58)。

## F 当前的决策

**保持现有生产实现。U9 没有通过“不增加 CPU、不降低吞吐、不削弱正确性且重复改善尾部”的性能采用门。**
交付完整且可复算的原因定位、两文件研究 patch、正确性证明与正反实验；不把减少持锁范围包装成已经解决 memory mixed20 的稳定性。

正式有限计划84/84完成，13,860,000次测量API调用，含1,350,000次noop、12,510,000次真实引擎调用；harness逻辑键计数14,040,156（含noop的计划逻辑访问）。没有操作/warmup/final-payload错误，没有删换慢轮次或降低rate。69项正常面板和15项trace诊断分开；正确性门控与profile不是性能面板。

## 最小源码

[checkpoint-io-release.patch](checkpoint-io-release.patch) 仅改 `src/commit.rs`、`src/durable.rs`，生产非测试差异 **35+/16−**（包含文档/注释）；全patch **208+/18−**，另外的行是4个定向单元测试及既有调用签名适配。它与固定测量源完全一致。

checkpoint 保持全shard写锁完成编码，取得journal所有权，先构造既有Leadership unwind guard，再释放原guards做原文件I/O。后到写者仍须等snapshot、自己的append/sync ticket，再发布和ACK。原WAL格式、CRC、TTL绝对deadline、错误fail-closed与同步义务不变。

`store.rs`、`journal.rs` 与F8逐字节一致；普通read/insert/事务/append/flush/ticket没有新增源级工作，没有新字段、锁、队列、线程或自动模式。完整ELF的布局可能仍不同，因此不能用“源没动”替代性能控制。

**限制：** 编码仍全锁；等待journal的写者仍持其分片；CP2取得部分/全部shards后等CP1可能重新形成全局读暂停。提前先取journal再取shard会与既有写者的锁顺序形成循环，不是可随意交换的两行。补丁没有承诺任意并发checkpoint下读取持续推进。

## 重复实验为何不采用

全部30项CP面板与15个parent/candidate配对保留。以下均为同条件同repeat的candidate/parent比，不相乘中位数，不删反例：

| 条件 | P99，r0/r1/r2 | P99.9，r0/r1/r2 | worker+background cohort CPU，r0/r1/r2 |
| --- | --- | --- | --- |
| read + CP | 0.42894 / 0.30853 / 0.37844 | 1.21455 / 0.49597 / 0.57148 | 0.97172 / 1.01715 / 1.06372 |
| mixed20 + CP | 0.06911 / 0.48617 / 1.13051 | 0.18266 / 0.54178 / 1.29806 | 1.01278 / 0.99468 / 0.99866 |
| split + CP | 27.44005 / 0.12211 / 0.09173 | 7.10836 / 0.42180 / 0.14894 | 0.95743 / 1.03438 / 0.89403 |

read+CP三轮P99确实下降，仍有CPU/P99.9反向。split r0 aggregate P99 **13.049855→358.088703 ms**，write P99为父 **11.9685×**，不能用read改善掩盖；该候选行warmup backlog为342.749294ms，不能把全部尾部反向直接归CP锁实现。无CP mixed20 r0候选P99也达父 **11.7856×**；它没有执行新CP逻辑，所以不能将所有差异归CP代码，也不能假定都由宿主导致。

所有CP行原process CPU窗口资格均false；cohort CPU是各worker/后台线程从首个测量job/event的wait_until返回后到线程结束的区间总和，首次采样前的准备/等待不在其中，group commit可能跨cohort；它与process snapshot窗口覆盖不同，原数字及限制保留。全84项原/严格窗口资格均23项通过，背景warmup跨界为0；不能把观察到的CPU比写成已排除环境干扰的因果增减。CP aggregate P99.9资格30/30、read子组24/30、write子组0/30；split read和所有write分项的P99.9只作观察值。吞吐采用固定到达后连同全部后台排空的完成率，不是饱和容量；小幅比值不构成采用依据。无需依赖这些微小吞吐差，明显尾部反例已经否定通用采用。

## 已通过的正确性与真实故障边界

- 固定Rust1.100.0输入的debug/release、fmt、root/bench strict Clippy通过。
- 两个新增真实锁范围测试及两个隔离源变异负控通过预期行为；不把复用的旧源码测试重复算成新增测试。
- 实际checkpoint.tmp的fsync/rename门控10/10、49项独立复核通过：候选5/5在I/O门关闭时完成无关public read，baseline5/5未提前完成。
- queued writer不得提前ACK、重叠CP完整payload、EIO全部唤醒并fail closed，以及两实现6次SIGKILL的ACK下界/成对状态/reopen均通过。
- 这是实际同步API和进程崩溃验证，没有物理掉电认证。旧helper v1的执行源完整归档；未将结果重标为后来文档/清理增强的v2。

## mixed20 根因结论与不应吸收的改动

旧0.372–44.204ms三行没有CP、事务或WAL；它们的直接贡献为零。新同请求trace里，Nazo timestamp-only的P99-tail总耗时约82.6%–83.8%是前序FIFO传播，约13.5%–15.5%是新增wait-return区段，API占0.7%–1.7%。这不是独立原因的百分比。

一个首发事件在尚未进API时新增15.559833ms等待；随后调用继承约15ms积压但API不足1.1µs。noop无探针对照也有16.367277ms首发等待。可排除这些具体首发区段直接等引擎锁；不能进一步分摊timer、guest/host调度、runqueue、配额或共享资源，更不能恢复旧44ms的唯一首因。

不吸收U8 upgradable候选，不加spin/pacer忙等，不降rate，不隐藏queue，不增加普通路径reader元数据，也不改成更弱的确认或回收合同。

## 与P/S组合时的边界

P9 `ac4e5e838676e87426e218af969b6d25886b5979` 只负责事务准入/交接/生命周期；U没有改Store::transact，也未安装P8逆序释放。S9最新 `3c2654717879c3f3565288e85cf4969f7d517790` 的152项已完成但frame候选仍不采用，U继续F8 WAL。

S和U会同时涉及commit/durable，只按语义hunks审查，不能整文件覆盖。任何F/P/S新组合都有新源码/ELF身份，需重新证明journal和shard顺序、故障/崩溃及普通/CP性能；当前独立结果不能相加或平移。本轮未修改F/P/S分支或main。

## 可复核交付

[完整报告](REPORT.zh_CN.md) · [全部84行](results/summary.csv) · [CP独立审查](CHECKPOINT_RESULTS.md) · [CP配对](results/checkpoint-pairs.csv) · [CP/noCP对照](results/checkpoint-no-cp-pairs.csv) · [联合trace](TRACE_JOINT_REVIEW.md) · [持久化独立审查](DURABILITY_RESULTS.md) · [源码/语义](SOURCE_AUDIT.md) · [本地profile](PROFILE_RESULTS.md) · [CI profile](CI_PROFILE_REVIEW.md) · [恢复与复算](RESUME.md)。

本地两次固定ELF软件profile已执行但没有记录事件/样本，必须保留失败范围；同源码CI的8份独立memory profile已有8,828个真实用户态样本，均带event-header警告，不能替代本地空profile或证明旧mixed20/CP的CPU归因。硬件PMU、物理独占、长期SLO、真实掉电仍不是本轮完成的证明。
