# 会话 B：TTL 提前短路候选的静态否定记录

核查时间：2026-12-11 20:00:04，Asia/Shanghai（实际 clock 返回 2026-12-11 12:00:04 UTC）。

## 决定与范围

停止本轮同时调整 `read_routed` 和 `snapshot_value` 的两处短路候选。`read_routed` 的调整会跳过 `lazy_expiry_enabled()` 中清除到期暂停状态的写操作，不能证明与原实现保持全部 TTL／并发语义。这里记录的是**源码可达调用链和确定状态转换推演，尚未做产品运行复现**。

`snapshot_value` 单独把局部 `requested` 提前至 hint load 之前，看起来可交换，静态审查未发现同类副作用；本轮不据此新开研究、不修改这一处。

没有创建 `nazo-state-b-expiry-early` 工作树或新分支，没有修改产品源码、测试、manifest，没有编译、运行产品测试、运行性能实验、提交、推送或发表评论。原 `6ddee` 保持独立候选状态；本记录不改变其既有性能证据，也不主张解决了 RSS 问题。

## 冻结来源

- 远端候选：`6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf`。
- 对应本地提交：`7414a8b79539940ca964f4a645cef8aa2a99e7cd`。
- 完全相同的源码树：`e0bb422153085b7fe16f3daf103a7b6a64ab8051`。
- 本地核查目录：`/workspace/scratch/651d6a022ed6/nazo-state-b-expiry-read`；核查结束时 HEAD 和 tree 与上述相同，`git status --porcelain` 为空。

源代码入口：

| 来源 | 相关位置及事实 |
|---|---|
| [byte_memory/read.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/byte_memory/read.rs) | `observed_clock` 从局部 false 置 true；`read_routed` 在共享 guard 下先查找，再按 value、hint、lazy、requested 顺序短路；`snapshot_value` 为每个 key 重置见证。 |
| [byte_memory/mod.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/byte_memory/mod.rs) | `Shard::deadline_hint`（第 75 行）只按 key 长度选择短／长 key 的原子字段；公开 `ByteStore::read`（第 367 行）进入 routed read。 |
| [byte_memory/table.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/byte_memory/table.rs) | `Rows::lookup`（第 344 行）和 `Table::read_at`（第 1551 行）覆盖 heap、long 及 mixed compact→heap 查找。 |
| [byte_memory/table/compact.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/byte_memory/table/compact.rs) | `Item::entry`（第 231 行）、`Bank::lookup`（第 649 行）及 `Compact::lookup`（第 939 行）决定 compact 的物理命中及到期可见性。 |
| [native/field_expiry.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/native/field_expiry.rs) | `Scheduler::paused`（第 73 行）含 CAS 清零；`lazy_expiry_enabled`（第 309 行）可调用该方法；`set_expiry_pause`（第 316 行）保存非零暂停期限。 |
| [native/mod.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/native/mod.rs) | `NativeBackend::native_time_millis` 默认实现（第 236 行）读取 `SystemTime::now()`；`impl NativeBackend for ByteStore`（第 680 行开始）没有覆盖它。公开 trait 的暂停 setter／lazy getter 在 ByteStore 实现中转发至上述具体方法。 |

## 局部见证成立，但不等于可以跳过策略检查

在原源码中，`requested == false && value == None` 能证明此次查找是物理 miss：

1. 每个物理 bank 的查询先寻找目标行。永久行返回 `Some`，零长值返回 `Some(&[])`。
2. dated 行只有执行 `now()` 后才能按到期条件返回 `None`；`observed_clock` 会先将局部见证置 true。
3. mixed compact→heap fallback 共享同一个见证，其值不会在两个查询之间重置。即使 compact 中的行到期后 fallback 到 heap miss，见证仍为 true。
4. 共享表锁仍持有，条件判定前目标行不会被其他 writer 插入、移除或搬迁。access bookkeeping 的原查询也没有被调整。

该证明支持“目标 key 无需回收”。它没有证明后续函数调用无副作用。

## `lazy_expiry_enabled` 的实际副作用

在非 replica 情况下，getter 会读取 `pause_until`。若它非零，getter 采样 native wall clock 并调用 `Scheduler::paused(now)`。后者在 `until <= now && until != 0` 时执行：

```rust
self.pause_until
    .compare_exchange(until, 0, Ordering::AcqRel, Ordering::Acquire);
```

因此，这里除了 Acquire load 和时间读取，还存在一次条件性状态清零写入。共享 table guard 不保护也不消除 Scheduler 中这一独立状态变化。

拟议改法是在 `value.is_some()` 后立即判断 `!requested`。它会让“物理 miss 且 hint 非 NEVER”的调用提前返回，从而省略原实现可能执行的清零。对 `requested == true && value == None` 的真实 dated-expired 路径，原 hint→lazy 的相对顺序确实不变；问题来自另一条路径对共享 pause 状态的影响。

## 可达状态转换反例：尚未产品复现

构造两个实现起点相同的状态：

- `replica == false`，`pause_until == P`，且 `P > 0`。可由公开 `NativeBackend::native_set_expiry_pause(P)` 设置。
- 被读取的 key 物理不存在；同 shard、同短／长 key 类别的另一个有效 TTL 行使 hint 非 `NEVER`。
- 读取该 miss 时当前墙钟为 `t >= P`，且没有并发暂停更新干扰此次 CAS。

| 步骤 | 原 `6ddee` | 提前 `!requested` 的提案 |
|---|---|---|
| 查找 missing key | `value=None`、`requested=false` | 相同 |
| 条件检查 | 读到非 NEVER hint，再进入 lazy getter | 在 `!requested` 处提前返回 |
| 暂停状态 | `paused(t)` 将 `P` CAS 清为 `0` | 保留 `P` |
| 此次读取返回值 | `None` | `None` |

随后，在两者都没有再次执行 policy 检查、也没有新的暂停设置的期间，墙钟回退至 `t' < P`。再调用公开 trait 的 `native_lazy_expiry_enabled()`：

- 原实现的 `pause_until == 0`，返回 `true`。
- 提案的 `pause_until == P`，`paused(t')` 判定仍在暂停期限内，lazy getter 返回 `false`。

因此，已经存在公开 getter 返回值的可观察差异；下一次真实 expired 行的回收资格也可能不同。这不是把 `Instant` 假设成可回退：ByteStore 的这条策略调用实际继承 `SystemTime::now()`，不是单调 `Instant`。也没有声称已通过 fixed-clock 测试接口注入并复现该过程。

上述推演只需一个允许的墙钟回退及明确列出的中间状态。没有运行系统时钟调整、产品程序、单元测试或模拟器，也没有保存虚构的运行输出。

## `snapshot_value` 的区别

它原有条件为 `value.is_none() && hint != NEVER && requested`。该处没有 lazy getter。把局部 `requested` 放到 hint 前，只可能在已证明物理 miss 时省略 `deadline_hint(...).load(Relaxed)`。字段选择与 Relaxed load 没有清零或回收副作用，表数据的同步来自已持有的共享 guard。真实 expired 行仍读取 hint，并设置同一个 `expired` 标志。

所以 snapshot-only 调整看起来可交换；这只是局部静态结论，不含收益、RSS 或产品验证结论。本轮保留原代码，不为这一个条件重新启动研究。

## 已有测试及其覆盖边界

既有候选 CI：run [48769806696](https://github.com/nazozero/nazo-state/actions/runs/48769806696)，correctness job [149930724389](https://github.com/nazozero/nazo-state/actions/runs/48769806696/job/149930724389)。已保存的原日志：`ci-final-b/ttl-candidate-48769806696-correctness-149930724389.log`；逐 gate 摘要：`ci-final-b/audit.json`。此次只读取这些既有证据，没有重跑。

- `byte_memory::read_tests::live_deadline_before_missing_keeps_a_shared_snapshot`：live TTL 后的 missing key、多键共享快照。
- `byte_memory::read_tests::empty_values_and_expired_reads_preserve_all_physical_layouts`：compact、heap、long 的零长值、过期和访问模式。
- `byte_memory::read_tests::mixed_compact_and_heap_reads_reclaim_only_the_observed_key`：mixed banks 与局部回收。

这三项在原 `6ddee` 的无默认特性、持久化和全特性三组配置中分别通过；全特性原日志第 3014、3015、3016 行明确记录 `ok`。

`native::tests::client_pause_preserves_expired_fields_until_resume_without_changing_controls` 位于 [native/tests.rs](https://github.com/nazozero/nazo-state/blob/6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf/src/native/tests.rs) 第 265 行。它验证未来暂停期限、显式 `pause(0)` 恢复、active-disabled 与 replica 控制。原日志第 1994、2442、3232 行分别记录三个配置通过。

该暂停测试不覆盖“missing read 自动清除已到期的非零 pause，随后墙钟回退”。以上既有通过记录不能证明新提案等价，更不能替代尚未执行的产品反例复现。

## 交接

本轮产物仅为此拒绝记录。所有 cold reclaim、writer recheck、E 的通知／回收相关源码均未改动，原 common 三测试与完整 manifest 也未改动。没有新 branch、local commit、tree 或产品 patch 可交付。root 可将此记录作为停止本次新 harness 的反证依据，并保留原 `6ddee` 的独立候选状态。

## 根会话流程补充

上述“未创建分支/工作树”指该生产改动审查。另一研究准备代理仅创建了干净的本地 `nazo-state-b-expiry-early-study` 工作树及 `research/pr158-session-b-expiry-early-benchmark-20261211` 分支，仍指向原 TTL 研究的 local `3e2c0d7ce65943edfa2bbe9961d88fcdd6ec8375` / tree `f335c161afb817a3906de84a550c922ab00f4727`。没有创建新 harness、修改文件、提交或推送，也没有 plan-only、编译或性能运行。原计划 660+22 cells 不能计入已执行结果。
