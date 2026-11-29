# 测量后收敛：仅吸收 P 最终拒绝候选的锁外同步 Drop

## 两个源码身份必须分开

450 个完整路径进程与 108 个外部诊断的全部数据、报告和审查，已经先固定于 [`57f07a0233ef3ec043e037e61b1ef75a1b6c2e6b`](https://github.com/nazozero/nazo-state/commit/57f07a0233ef3ec043e037e61b1ef75a1b6c2e6b)。其生产源码仍为 `b1a529b`，same-ELF 编译来源为 `0c3f24e`；相关 receipt 与原始记录不变。

在这个证据提交之后，当前引擎吸收 P 第七轮最终 [`8250e7456092ccb880f4ef38478255d44b47d9f5`](https://github.com/nazozero/nazo-state/commit/8250e7456092ccb880f4ef38478255d44b47d9f5) 推荐的唯一补丁：`adoption/rejected-candidate-drop.patch`。补丁 SHA-256 是 `ba6d2eaa5b5feb7759dd0030bb2d522154a5686ab7d78480d017f6c7b94aa810`，Git blob 是 `69cb5d272be579cf3adfa0138445a4f9d5dd2c07`。

**没有将 450/108 的性能结果转移给新源码。** 本节提供当前组合源码的定向正确性与进展证据，不提供新的吞吐、CPU、内存或尾延迟结论。原维护候选的不晋级决策继续有效，main 未合并。

## 实际改动

只有 `Store::insert_if_absent` 与 `DurableStore::insert_if_absent` 两个生产方法，合计 **8 行新增、4 行删除**。未接受候选时，回调返回 `(Change::Keep, Some(value))`；接受时返回 `(Change::Put { value, expires_at }, None)`。用现成泛型返回值 R 把未采用的 V 带出 `update/mutate`，再执行 `.is_none()`，durable 通过 `Result::map`。

因此，占用键上被拒绝的 V 在分片 guard 已释放后同步析构。原调用仍等待它真正析构才返回 `false` / `Ok(false)`，同分片的其他操作不再被迫等待这段额外临界区工作。没有增加回收队列、引用计数、锁模式或分配策略。V 的表示移动仍可能有编译器和物理成本，没有承诺任意大内联 V 都零搬运。

本轮的事务位置复用、TTL gate、WAL 编码、append/sync 和发布次序均未在这个跟进中改变。P 的初始 guard-array/外层 Option 实验 bundle 没有被合入；P 最终数据已经否决 guard-array 默认采用。Q 的六谓词 full-hash prefilter 同样没有通过默认采用门，也没有被合入。

## 准确的合同边界

- 这是**占用键上未接受候选**的锁外同步析构保证。成功更新后退休的旧 owner 原本就在锁外析构；两者不可混称。
- 已接受并进入 staged Change、随后编码或 commit 失败的值，以及用户回调内部任意局部值，不在这个新保证内。
- 没有放宽 Hash/Eq/Drop 的不 panic、不重入合同，没有改变线性化点、回调次数或逻辑 TTL 判断。
- DurableStore 原有最后一次 `healthy()` 现在先于 rejected V 的 Drop。锁外析构期间另一个并发写可能失败；既有最后一次健康检查至响应之间的窗口会变宽。现有合同没有承诺整个响应前区间都不会出现并发 I/O 失败，本补丁没有移除检查或成功确认未 sync 的写入。若将来要求响应时健康的更强合同，必须另行设计和审查，不能默认为已满足。

详细来源是 [P 的最终采用审查](https://github.com/nazozero/nazo-state/blob/8250e7456092ccb880f4ef38478255d44b47d9f5/research/minimum-coordination/adoption/REVIEW.md)。当前组合实现的非作者复核见 [POST_ADOPTION_REVIEW.md](audit/POST_ADOPTION_REVIEW.md)。

## 已在当前组合源码完成的验证

逐字节复用 P 的最终两个测试文件，共四个测试，没有新建实验引擎或另一套框架：

| 文件 | SHA-256 | 验证 |
|---|---|---|
| `tests/round7_rejected_candidate_drop.rs` | `20aeb2778688c71c03f3afdc897e2a5d0a9b380e5333fa016582e2565ca836c8` | 拒绝值慢 Drop 时同分片写入前进且原调用仍等待；接受/过期的原生所有权与恰好一次 Drop；owned removal 等待最后借用、无关分片前进 |
| `tests/round7_durable_rejected_drop.rs` | `3f18637931695337fed11efb2d2138c2f428c16fa7787234f100ca052487fc8e` | 慢 rejected Drop 期间同分片读取/同步写入前进；拒绝不增长 WAL；reopen 恢复原值和成功写入 |

Rust 1.100.0 下，四个测试在 **debug 与 release 全部通过**；`cargo fmt --all -- --check` 和 `cargo clippy --offline --locked --all-targets --all-features -- -D warnings` 通过。这不是把 debug/release 重复执行计为八个不同测试，也不是性能计时。现有完整 CI 在发布新源码后另行运行。

实际当前源摘要：

| 文件 | SHA-256 |
|---|---|
| `src/store.rs` | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| `src/durable.rs` | `c8b6599b0ef9a7fcc3e88e37b1888ab412e4ec213b18ba54095d438b148a4c83` |

完整命令、源码 before/after、日志摘要和结果在 [POST_ADOPTION_VALIDATION.json](audit/POST_ADOPTION_VALIDATION.json) 与 [原日志](audit/POST_ADOPTION_VALIDATION.log)。测试使用独立 `/tmp` 编译目录，保留两份原测量 ELF 未改变；持久化测试目录在 workspace 文件系统，测试重开不是断电介质证明。

## 当前可接受的结论

本次在实际引擎中删除了一段可避免的锁占用，并验证了非 Clone 所有权、同分片进展和同步确认的原有次序。它没有证明新源码已全面胜过 Baseline 或外部引擎。后续若评估性能，必须以这个新源码另立身份、完整计费，不回填已经固定的 558 项旧观测。
