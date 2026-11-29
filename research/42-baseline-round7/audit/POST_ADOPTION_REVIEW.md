# P 最终 rejected-candidate Drop 补丁：当前组合源码独立审查

## 结论与范围

**在现有合同及本节列出的边界内，未发现阻止采用这两个方法改动的源码问题。** 未接受的占用键候选通过已有返回值 R 离开 `mutate/update`，在 shard guard 释放后同步析构；调用仍等待析构完成才正常返回 `false` / `Ok(false)`。没有引入第二次回调、重试、回收队列或新的同步步骤。

这是非作者的只读源码、测试与既有验证记录审查。审查者未运行测试、编译、性能实验或修改生产源码。原测量证据已固定于 [`57f07a0233ef3ec043e037e61b1ef75a1b6c2e6b`](https://github.com/nazozero/nazo-state/commit/57f07a0233ef3ec043e037e61b1ef75a1b6c2e6b)。本审查针对其后的组合源码，不把 450 + 108 个进程的性能结果转移给此次改动。

上游来源为 P 最终 [`8250e7456092ccb880f4ef38478255d44b47d9f5`](https://github.com/nazozero/nazo-state/commit/8250e7456092ccb880f4ef38478255d44b47d9f5) 的 [`adoption/rejected-candidate-drop.patch`](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/adoption/rejected-candidate-drop.patch)，固定 patch SHA-256 为 `ba6d2eaa5b5feb7759dd0030bb2d522154a5686ab7d78480d017f6c7b94aa810`。实际 `git diff 57f07a0 -- src` 只有 `store.rs` 与 `durable.rs`，各 4 行新增、2 行删除，合计 **8+/4−**。没有 guard-array 或 Q 六谓词 prefilter 的混入。

## 审查的实际文件身份

以下为审查时重新计算的 SHA-256，而非仅复制上游的名称：

| 文件 | SHA-256 |
|---|---|
| [`src/store.rs`](../../../src/store.rs) | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| [`src/durable.rs`](../../../src/durable.rs) | `c8b6599b0ef9a7fcc3e88e37b1888ab412e4ec213b18ba54095d438b148a4c83` |
| [`src/commit.rs`](../../../src/commit.rs) | `f2bfb453b4814b47f85c7d0e4a1f2be35b0ea432eaa49484abde9ab798a280f6` |
| [`src/journal.rs`](../../../src/journal.rs) | `24b4544f0ef929ca688fe9eb210716809c1e836a78d1a7de12f3f4968a311a45` |
| [`docs/semantics.md`](../../../docs/semantics.md) | `072dd53ac36b3152321c8f7eca04c77dcc7b0727582f1da20ce4ac87defa81fc` |
| [`tests/round7_rejected_candidate_drop.rs`](../../../tests/round7_rejected_candidate_drop.rs) | `20aeb2778688c71c03f3afdc897e2a5d0a9b380e5333fa016582e2565ca836c8` |
| [`tests/round7_durable_rejected_drop.rs`](../../../tests/round7_durable_rejected_drop.rs) | `3f18637931695337fed11efb2d2138c2f428c16fa7787234f100ca052487fc8e` |

`commit.rs` 与 `journal.rs` 已逐字节对照 `57f07a0`，完全不变。`docs/semantics.md` 在此次跟进中增加三行：占用键未接受候选在锁外析构、原调用等待其完成、没有延迟回收队列。原 persistence / health / no-panic / no-reentry 条款未改。两个测试文件与 P 最终固定摘要一致。

## 所有权与执行路径

`Store::insert_if_absent` 和 `DurableStore::insert_if_absent` 仍分别调用一次既有 `update`。内部 FnOnce 仍只运行一次；没有额外查找或第二次用户回调。唯一变化是 R 从 `bool` 改为内部的 `Option<V>`：

| 情况 | 通过既有路径的行为 | 退出与析构边界 |
|---|---|---|
| 键在保护内仍存活 | 返回 `(Change::Keep, Some(candidate))`；`mutate` 的 Keep 分支在 `before_publish` 前返回 | R 移到返回位置后，局部写 guard 在 `mutate` 退出时释放；候选在外层 `.is_none()` 或 `Result::map` 中同步析构。 |
| 键缺失 | 候选移入 `Change::Put`，R 为 None | 继续既有编码/提交/发布路径；候选成为唯一存储 owner。 |
| 保护内判断已过期 | 与缺失相同，替换过期 record | 继续既有退休旧值的锁外 Drop；新候选不需要 Clone。 |
| Durable 初始 `healthy()` 已失败 | 不进入 `inner.mutate`，不调用更新闭包 | 捕获的候选随参数清理销毁；这条路径未获取 shard guard。 |
| Durable 拒绝后，原有末次 `healthy()` 发现失败 | `inner.mutate` 已返回，R 仍持有候选 | 返回 Err 时 R 的清理在 shard guard 释放之后发生；不增加 WAL。 |
| 已接受候选的编码或 commit 失败 | 仍由既有 `before_publish(...)?` 退出 | staged `Change::Put` 的 owner 可能在保护内析构；**不属于本补丁保证**。 |

`Option::is_none()` 不消费或克隆其 payload；返回的临时 `Some(V)` 在该调用返回前析构。Durable 的 `Result::map` 闭包拥有这个 Option，闭包完成之前析构它，因此没有把候选寿命延长到调用者之后。`false` / `Ok(false)` 不会先于候选 Drop 正常完成交给调用者。

这里的 Zero-Copy 只支持“不克隆 native payload、保持其已有分配的所有权”。R 的表示改为 `Option<V>` 仍可能引入寄存器或栈上的表示移动；不能据此声称任意大型 inline V 零搬运或无机器码成本。

## Durable 健康检查的精确边界

`DurableStore::change` 的控制顺序仍是：初始 `healthy()`，`inner.mutate(...)`，末次 `healthy()`，返回结果。`mutate` 对 Keep 在调用 `before_publish` 之前返回，拒绝候选不序列化、不 append、不 sync。接受路径仍在持有相关 shard guard 时完成 `before_publish`，再修改内存记录；提交、journal 的 `sync_data` 与发布代码均未改变。

**候选 Drop 相对末次健康检查的顺序确实改变。** 旧表达式在内部闭包中销毁未采用的候选，因此先 Drop、后末次 `healthy()`；新表达式让候选随 R 返回，正常拒绝时先末次 `healthy()`、后锁外 Drop。若另一写者的 I/O 失败发生在这个阻塞 Drop 期间，本调用可以根据此前的检查返回 `Ok(false)`。不存在 Drop 完成后的又一次健康检查。

这与当前文档合同兼容：被拒绝的调用没有确认任何新 mutation，在线性化点观察到占用键即可返回 false；并发失败可以与它重叠。现有 durable read 也在进入用户读取闭包前检查健康，不保证任意长闭包结束时重新检查。文档没有承诺从最后检查到响应的整个区间均无并发失败。新三行 Drop 保证没有增加这种承诺。

因此此次结论只包括“没有删除既有检查、没有提前确认未 sync 的写入”，**不包括响应瞬间仍健康**。需要“析构完成后再检查”的更强规则时，必须独立定义和审查；不能把这 8+/4− 改动描述为已提供该规则。

## 与本轮 TTL gate、事务和原生生命周期的组合

占用键的 Keep 提前返回在 TTL gate 更新之前，因而拒绝不触碰 gate，也不改变已存值和截止时间。被接受的 Put 仍经同一个 `before_publish`，之后在既有写锁内调用 `note_expiry`。期限在获取保护之后检查，等待或锁外 Drop 不改变此前已作出的线性化决定。过期值随后被其他操作回收，也不使已线性化的拒绝变成错误。

事务位置复用、结构改变后使 bucket index 失效的逻辑、锁顺序和退休 owner 的释放次序均无改动；这里没有换成 guard 数组。借用读与 owned remove 继续使用相同 shard 保护。现有成功更新时退休旧 owner 的锁外 Drop 保证与此次未接受新候选的保证是两件事：旧文档没有承诺所有候选都在锁外析构，不能把原行为追认成违反既有旧-owner 合同。

用户 callback 内部局部值、callback unwind、已接受后失败的 staged owner，以及 Hash/Eq/Drop 不得 panic 或重入的原合同仍保持原范围。此次改动不提供“任何 Drop 都不持锁”的保证。

## 四个定向测试覆盖了什么

逐项读取了两份实际测试。它们使用含 `Vec<u8>` / `String` 的非 Clone 原生值、payload 内容检查和恰好一次 Drop 计数；不是 byte engine 的替代模型。

| 测试 | 可观察证据 | 保留的限制 |
|---|---|---|
| `owned_remove_follows_last_borrow_and_another_shard_progresses` | 读闭包保持最后借用时，另一 shard 的写完成；取出的 owner 观察到最后一次借用已结束，原 Vec buffer 身份保留。 | “remover started” 信号不是到达内部锁指令的证明。 |
| `rejected_candidate_drop_does_not_keep_its_shard_locked` | 明确收到候选进入 Drop 的信号后，在不释放 Drop gate 的情况下，同 shard 的替换写完成；原调用返回时 finished 标记已设置。 | 五秒 timeout 是正向进展的失败界，不是调度延迟或性能估计。 |
| `accepted_and_expired_candidates_keep_native_ownership_without_cloning` | 缺失接受、存活拒绝、owned remove、过期后接受均检查内容、buffer 身份和恰好一次 Drop。 | 不覆盖全部 generic K/V、所有 deadline 或 panic 行为。 |
| `rejected_durable_candidate_drops_after_shard_release_and_never_enters_wal` | 强制单 shard；候选 Drop 阻塞时、尚无其他 mutation 前检查 WAL 长度不变；同 shard 读及同步写完成；原调用等待 Drop；reopen 恢复预期原值和成功写。 | 正常 host 文件系统重开，不是 power-loss、介质保证、I/O 故障注入或上述 health 交错的动态证明。 |

memory 测试的 RouteHasher 与当前 `shard_for` 对应：0/2 同 shard、0/1 不同 shard；durable 测试显式使用一个 shard，避免把跨 shard 进展误当成释放本 shard 的证据。每个 blocking gate 配合失败清理，在断言退出时释放被保留线程。

主代理的 [`POST_ADOPTION_VALIDATION.json`](POST_ADOPTION_VALIDATION.json) 记录 Rust 1.100.0 下四个目标测试在 debug/release 均通过，fmt 与严格 Clippy 通过，且源码 before/after 摘要与上表一致。审查者读取了该记录，没有复跑或把它写成独立第二次执行；它提供定向准入，不替代完整 CI 或故障测试。

## 性能身份和采用结论

审查时原 `nazo-round7-bench` ELF SHA-256 仍为 `6ed35c576e97cf6ebf1fb423a3c3922f23085e733baea50539f90c402bfce17e`。本次没有重编译、改变旧测量 ELF 或重新计时。此前普通 read 的静态代码生成审查也只属于那个旧 ELF。

可以采用这个范围清楚的生命周期改进，并把新的文档保证与实际源码一起固定。没有依据给新源码填入旧 558 项性能值，也没有依据撤销本轮完整引擎仍保持 draft 的结论。下一次若评价性能，需要单独绑定当前新源码与实际产物；此次审查不要求扩大实验架构。
