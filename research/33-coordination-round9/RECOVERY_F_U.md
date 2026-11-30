# P9：F / U 固定成果恢复

独立只读恢复，2026-11-30（Asia/Shanghai）。核对了 Issue 最新区块、评论、PR head、分支列表、固定报告/恢复入口与 F8 生产源码；没有运行旧实验或改动其他研究分支。以下是读取时公开可见的状态，不代表未发布的并行会话状态。

## 1. 精确身份与接收基线

| 来源 | 固定提交 | 状态 |
| --- | --- | --- |
| main / 原始 Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` | 研究改动未合入 |
| F7 | `ac8f72426d1563c524b933df5c50b9980f461033` | F8 与 U 的固定父源码 |
| F8 / #42 / draft #52 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5` | `research/42-complete-engine-round8`；135 native + 564 external 已完成，通用默认不晋级 |
| P8 / #33 / draft #53 | `59527a8b240287a2d679ae6d805c5463b75e9806` | `research/33-full-engine-round8`；正常逆序释放候选不晋级通用默认 |
| U / #51 / draft #56 | `d97179f6e91dece403cab8a4dd0498abdec0f0fb` | `research/tail-stability-20261130`；保存 86/93，保留 F 基线 |
| U 正式被测 source | `224a684d4eb7e19c7e1a13038c6eb4f74d943d16` | 最终报告提交没有更换 ELF；前五条使用已披露的旧锁等待 runner |

F8 已有事务第一次定位复用、原子 TTL 摘要、P7 拒绝值锁外同步 Drop，以及 Change 数组退休复用；只在真正删除时为 retired-record Vec 预留容量。**F8 尚未包含 P8 两个正常出口的逆序释放。** P8 给 F8 的专用补丁是 6+/1−；接收端有独立正确性 gate，没有 F8+P8 性能矩阵。P8 被测 C1/C2 的 `is_empty()` 与 F8 的 `capacity()==0` 也不是同一源字节，不能迁移 ELF 成绩。

来源：[F issue](https://github.com/nazozero/nazo-state/issues/42) · [F PR](https://github.com/nazozero/nazo-state/pull/52) · [F RESUME](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/research/42-complete-engine-round8/RESUME.md) · [F decisions](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/research/42-complete-engine-round8/DECISIONS.md) · [P8 最终交接](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7261368404)。

## 2. 锁作用范围：不得混淆三种路径

- **Nazo 声明键事务**：F8 `Store::transact` 根据声明键 hash 得到 shard ids，递增排序、去重，只锁受影响分片；不是每笔事务都锁全部分片。全部 guard 取得后才读取统一时间、查找、调用一次 callback、执行 before-publication 并发布。正常发布后全部解锁，再同步销毁退休值。
- **Nazo checkpoint**：`DurableStore::checkpoint` 确实取得全部 shard 写锁，然后借用记录、构造快照操作、编码、写入/同步/替换 WAL。它不修改 resident table，却在整个过程中排斥普通读。
- **Kevy 公共跨分片事务**：`atomic_all_shards` 确实收集全部 shard guards。F8 已另有 1/16 shard 强控制，不能只用 256-shard 配置制造优势。

Nazo 递增获取会产生“已经持有低编号前缀、等待更高编号分片”的条件，可能把相关等待传到此前取得的分片。其发生频率、普通读取阻塞贡献和最小修正的净效果仍须本轮验证。声明集覆盖全部分片是一个明确负载，不能写成普通事务默认行为。

源码：[F8 store.rs](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/src/store.rs) · [F8 durable.rs](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/src/durable.rs)。

## 3. 不晋级的反例继续有效

F8 删除退休分配确有计数依据，但默认四线程 changing-write / mixed50 对 F7 的 CPU/op 与 P99.9 都三轮不利。Kevy 64-shard read 强控制同样给出 F8 吞吐和 CPU 反例。P8 逆序释放有显著热点收益，仍保留 disjoint、uniform、churn 的吞吐/CPU/尾部反向，不能以热点覆盖普通混合路径。

F 的实际 ELF 审查表明：事务源码改动可能改变完整 worker 的寄存器、访存和分支布局；“point 方法源码没改”不证明其完整二进制或性能没变。CI profile 定位到 shared-lock admission、查找/比较、payload 消费和真实析构，但它来自另一主机、旧 driver，缺少 F7 同条件 profile 与 off-CPU 分布。不能将样本比例直接视为收益，也不能据此完成本机尾延迟因果归因。

来源：[F 完整报告](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/research/42-complete-engine-round8/REPORT.zh_CN.md) · [F 正式 ELF 审查](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/research/42-complete-engine-round8/audit/FORMAL_ELF_REVIEW.md) · [P8 正反完整结果](https://github.com/nazozero/nazo-state/blob/59527a8b240287a2d679ae6d805c5463b75e9806/research/33-full-engine-round8/results/processed-c2/SUMMARY.md)。

## 4. U 的可继承证据与归因边界

U 将 checkpoint guard 改为 `upgradable_read()`，保留 writer exclusion 与 checkpoint 串行，同时允许普通/prepare 读取；真实 Serialize 暂停测试和原 write / naive read 两个负控制支持该准入合同。但完整 30 条配对没有通过采用门：纯读+CP 的 cohort CPU 三轮约 +19.5%，split 写 P99、CPU 和总 drain 吞吐三轮都退化。最小 16+/5− 补丁仅作机制/正确性控制，**不默认吸收**。

固定依赖为 `parking_lot 0.13.0` / `lock_api 0.5.0`。U 源码审查确认：upgradable guard 存在时 writer 不能先占 WRITER_BIT，普通 reader 仍可进入；0.13.0 已删除 automatic eventual fairness。不得套用 0.12 的公平周期或普通 reader 的 writer-preference 说明。

**U 内存 mixed20 的 P99 44.204 / 0.372 / 19.759 ms 来自单键 read/write，没有多键 transaction，也没有 checkpoint。** 它是本轮独立普通混合回归控制，不能当成全分片事务或 CP 已造成波动的证据。该 harness 是固定每-worker FIFO 到达通道，保留计划到达→调用、调用→完成和完整响应延迟；被阻塞的前一调用会延迟同通道后续请求。noop 自身有明显到达尾部，不能相减分位数，不能把所有引擎差异都归给环境。

U 全部 86 条原始 process/server CPU qualification 为 85 false / 1 true；线程 cohort 与 raw process/server CPU 范围不同。原始记录保存逐进程 stdout/窗口/HDR 摘要，不是逐操作时间戳或完整 HDR 桶。两次固定 ELF 软件 profile 未执行；成功的既有远端 CPU workflow 不能替代它们。

来源：[U REPORT](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/REPORT.zh_CN.md) · [U HANDOFF](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/HANDOFF_TO_F.md) · [U SOURCE_AUDIT](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/SOURCE_AUDIT.md) · [U HARNESS](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/HARNESS.md)。

## 5. 测量协议、恢复与职责边界

- 共同锁为 `/tmp/nazo-state-round5-timing.lock`。F 要求新构建与测量均接入；运行覆盖完整 setup→measurement→teardown，不删或替换 inode。协作锁只协调采用它的任务，不证明物理独占。
- U 旧 guest 报告 Xeon Platinum 8573C / CPU 0–8；worker 0–3、CP 4、服务器 4–7；WAL 为 `/workspace` 的 `/dev/vdb` ext4。新环境须重新记录事实，不继承这些硬件身份或假定旧进程存在。同步持久化不能用 tmpfs 冒充真实设备。
- U 旧会话于北京时间 2026-11-30 02:51 左右失联；新 PID namespace 只知共享锁 held，不能识别持有者或证明旧 controller 死亡。七条 durability 是 missing receipts，非已观测失败。不得直接重启旧计划、删除共享锁或将未知尝试当首次执行。
- P 负责事务准入/交接/退休与原生生命周期；U 负责开放到达归因和 checkpoint 准入；S/#49 负责 WAL/编码/group commit/sync；Q/#34 负责容量，T/#50 负责 TTL。按 hunks 交付，不整文件覆盖对方的新 Store/DurableStore。
- P9 的新候选仅处理事务 held-prefix；point 方法源码保持原样仍需独立 read/mixed20/mixed50 回归测量。F/U/P8 的旧结果保留身份，不重放以替换慢值，也不给新 ELF 继承成绩。

恢复依据：[F RESUME](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/research/42-complete-engine-round8/RESUME.md) · [U RESUME](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/RESUME.md)。
