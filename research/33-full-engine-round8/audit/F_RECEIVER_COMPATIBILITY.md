# F 接收端静态兼容性：F8 增量只含两个正常出口的逆序释放

## 结论与固定范围

本次直接读取 [#42 当前正文](https://github.com/nazozero/nazo-state/issues/42)，其 `updated_at` 为 **2026-11-29 18:23:53 UTC**。正文已把 F 第八轮完成检查点固定为 **`cb6b816923bd6f074599e7eda7afed3dea2df7d5`**，commit 时间 18:20:57 UTC，tree `592c505a20a4ff45bd94f7f8f7e02e27ef0937fc`。因此，D 先前交接中引用的 `07b1222ac2105819efd50929e14a01e288ea2a23` 已不是最新公开检查点。本审查没有把 D 的陈述当成最新文件内容的替代；重新取得了 issue、固定 commit、未截断 recursive trees 和固定原始源码。[原始身份与当前正文节选](f-receiver/source-identities.json)

**F8 已包含事务退休数组复用。F7 的组合补丁不能原样应用到 F8；F8 可独立移植的增量只有两个正常出口的逆序解锁，6 行新增、1 行删除。** F8 和 P C1/C2 的退休容器实现存在一个语义等价的表达式差异，不能称为相同生产字节或相同 ELF。原 F7 组合补丁完整保留，作为本轮 C2 正式构建的直接源码对应物；接收端新补丁没有重新计时，也不接收 C2 的性能数字。

本项静态检查仅做取源、字节/表达式对照、独立临时目录中的 `git apply` 正反向检查，以及集成正确性快照准备。**静态检查器没有编译、运行测试或 benchmark，没有修改 F 活跃目录。** 完整命令和 stdout/stderr 见 [静态回执](F_RECEIVER_COMPATIBILITY.json) 与 [原样 patch 检查日志](f-receiver/patch-checks.json)。随后独立审查者在公共锁下完成了接收端正确性 gate：fmt、61 普通 + 2 doctest、strict Clippy，以及新增 P8 的 4 项 release 测试均通过；其独立执行身份和边界见末节，不能记为 F8 性能测量。

## 八项生产/构建输入

以下 F8 Git blob 均由实际取得的文件重新计算 `SHA1("blob " + length + NUL + bytes)`，并同时记录 SHA-256、文件长度。最新 F8 与早先 `07b1222` 的这 **8 项全部相同**。除 `src/store.rs` 外，另外 7 项也与 F7 `ac8f72426d1563c524b933df5c50b9980f461033` 及 P C1 `68c0777e523d7790cf0be2b379184b6be9d8baa6` 相同。[逐文件证据](F_RECEIVER_COMPATIBILITY.json)

| 文件 | F8 Git blob | 与 F7 / P C1 |
|---|---|---|
| Cargo.lock | `699ca52447da51e0388acac090adc21f30d8156b` | 字节相同 |
| Cargo.toml | `b78435914d88c07a5ef641b4165fa141928717d5` | 字节相同 |
| rust-toolchain.toml | `87cd0e8bf775c8a63f40ba57bba6088064a387fc` | 字节相同 |
| src/commit.rs | `242109784d2474a6f8b00353d10b589bf5a75ba2` | 字节相同 |
| src/durable.rs | `21ae6f32c63eff1c2f94c38756ce0ab13194dc57` | 字节相同 |
| src/journal.rs | `914e2c5134e2fa54d4c441e158555abe688b8085` | 字节相同 |
| src/lib.rs | `14fd08c659c9e408152fa2e2f889d0990c2bdec4` | 字节相同 |
| src/store.rs | `0e1bf8c1ba2c61c128541f034e55c4ee5c0cc3f7` | 见下面的精确差异 |

完整 F8 store 为 23,620 字节，SHA-256 `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`；F7 store 为 23,277 字节，SHA-256 `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`。F8 生产变化仍限于退休复用；上表不能推断整个研究 tree、测试集合或正式 ELF 与 F7 相同。

## F8 与 P C1/C2：生产语句、注释与测试分开

[F8–C1 完整文本 diff](f-receiver/f8-vs-c1.diff) 仅包含下列三类变化。检查器对 `#[cfg(test)]` 之前的完整源文本应用**两项明确替换**，随后逐字节比较，而不是宽泛删除所有 token 或忽略任意差异。

### 1. 一个生产表达式不同

- F8：`if retired_records.capacity() == 0 {`，固定源码第 480 行。
- P C1 与 C2：`if retired_records.is_empty() {`。

这两项仅在当前控制流下等价。`retired_records` 在函数内从 `Vec::new()` 开始；在退休结束前只在真实找到 Delete 记录后 `push`，没有 `clear`、`pop` 或移除；第一次真实 Delete 意味着 `N > 0`。`Record<K,V>` 有 `u64 hash` 字段，因此不是 ZST。第一次找到 Delete 前，len 与 capacity 都为零，两个版本都调用一次 `reserve_exact(N)`；第一次 push 后，len 与 capacity 都大于零，后续实际 Delete 都不再 reserve。若没有实际 Delete，两个版本都不 reserve。分配失败/恐慌前所选分支也相同。[Record 与完整事务源码](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/src/store.rs#L69)

这不是关于任意 Vec 的通用等价关系；一旦将来加入预留、清空或其他容器演化，需要重新核对。len 与 capacity 的机器码载入/分支、寄存器布局或整个 worker 的 codegen 是否相同也没有由此证明。**不能把 P 正式 C2 的 ELF 或时间/CPU/尾延迟身份转给 F8。**

### 2. 一处生产注释不同

P C1/C2 用两行注释说明复用 staged Put 槽位与实际 Delete 才保存 Record；F8 用三行说明同样的退出时机。除这段注释和上述条件外，F8 与 P C1 的整个非测试 `store.rs` 前缀逐字节相同。对 F8 应用本次两出口补丁后，与 P C2 非测试前缀的剩余差异也只有同样两项。这个关系是源码关系，不是编译结果关系。[可重现检查器](check_f_receiver.py)

### 3. 测试内容不同

F8 `store.rs` 内部测试块与 F7 字节相同；P C1/C2 多一个 private `failed_transaction_drops_staged_native_owners_without_publication` 单测，检查提交失败时原值不发布、staged V 和返回 R 的 native owner 精确析构。这一差别没有隐藏在生产哈希里。

F8 自有 `tests/round8_transaction_retirement.rs` 是另一组独立测试，原始 blob 为 `d09f8bf0667b197af8c1d3ebc4bd2a921430cd95`，包含 **3 项**：跨 shard 的锁外且返回前完成析构；碰撞、增长、混合修改与 native owner 保留；persistence 编码失败时 staged 值析构且 WAL/状态未发布。完整固定测试另存于 [F8 测试副本](f-receiver/f8-retirement-test.rs)，本次没有修改它，也没有把它记作已经新跑通过。[远端固定原件](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/tests/round8_transaction_retirement.rs)

隔离集成目录另新增 `tests/p8_round8_retirement.rs`，逐字复制 P C2 固定 `1704eff06ff0c0e5034d3de834fe76cc67cfbb3b` 的 `tests/round8_retirement.rs`，SHA-256 `cde12b3dcd937774b51782820f018deef49a21ee048fbe44d062573747105924`。它含 **4 项**：碰撞/增长/删除/替换精确 owner；跨 shard 慢 Drop 下的正向进展及原调用等待；反向键顺序事务不发布破碎状态；Keep/panic/duplicate/expired 所有权路径。F8 原有 7 个外部测试文件全部保留。

## 原样补丁检查与接收端增量

| 输入/动作 | 结果 | 可得结论 |
|---|---|---|
| F7 + 原 `combined-retirement-reverse.patch` | check 与实际应用成功；反向应用恢复原始 F7 store 字节 | 原组合补丁仍保留正确 F7 preimage |
| 原组合补丁直接 check F8 | exit 1，首个 hunk 在原第 445 行无法匹配 | F8 已含退休复用，不可重贴整个组合补丁 |
| 原组合补丁 reverse-check F8 | exit 1 | F8 也不是完整 C2 postimage，不能把它视为已经吸收逆序释放 |
| 原 `normal-reverse-release.patch` check/apply F8 | 成功；第二 hunk offset +1 行 | 两个正常出口可独立移植 |
| F8 精确 delta check/apply/reverse/reapply | 全部成功，反向逐字节恢复 F8，重新应用与第一次结果一致 | 新移植补丁的前后像与其他文件不变得到验证 |

新交付是 [f8-normal-reverse-release.patch](../candidates/f8-normal-reverse-release.patch)，只触及 `Store::transact` 的 all-Keep 正常返回和完整发布后的正常返回。两个出口都显式以 `locked.into_iter().rev()` 依次 drop guard。成功发布后仍先释放全部 guard，再同步 drop `changes` 和 `retired_records`，最后返回结果。取锁顺序、完整锁集、回调次数、TTL 观察、bucket 定位和 before-publication 持久化顺序不变。异常退出保留既有 RAII 路径；本补丁没有宣称改写 error/panic 的解锁顺序。

| 交付身份 | SHA-256 |
|---|---|
| 原 F7 combined patch（保留） | `75637e1a3d15b0dcd13a3f4b190e2122aa169431e84a2d157940d558f652b16c` |
| F8 两出口移植 patch | `b431dde9641ff46c6c1339f9dd7a31198d115797cdd1f9d0ec4d48fbefa11945` |
| F8 应用后完整 store.rs | `14feab68b899a60bfd8957aabb74bf7449ba0f9cc700644035849028212b8a93` |

F7 原组合应用后的非测试源码与 P C2 对照 engine 的非测试源码逐字节相同；完整文件仍因测试块而不同。F8 应用后完整文件也不等于 C2 文件。这里只传递已核验的最小源码关系，所有 F8 集成正确性和性能身份分别记录。

## P7 被拒值 Drop 修正仍在

F8 的 `Store::insert_if_absent` 与 `DurableStore::insert_if_absent` 两个完整方法均与 F7 字节相同，应用 F8 两出口 patch 后也保持相同。占用分支继续通过 `Change::Keep` 加 `Some(value)` 把 unused V 作为泛型结果带出 update，之后 `.is_none()` / `.map(|unused| unused.is_none())` 在锁外同步析构。调用返回前仍等该 Drop 完成。[native 方法](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/src/store.rs#L295) · [durable 方法](https://github.com/nazozero/nazo-state/blob/cb6b816923bd6f074599e7eda7afed3dea2df7d5/src/durable.rs#L167)

完整 `durable.rs` 与 F7 字节相同，所以 P7 已披露的边界也原样保留：末次 `healthy()` 先于 rejected V 的 Drop，慢 Drop 期间其他 writer 仍可能随后发生错误。没有新增返回瞬间的并发健康保证。编码/提交失败的既有 staged-value 析构边界也没有被这次正常出口 patch 扩大为“所有异常路径都锁外”。

## 接收端独立集成验证与复现

隔离 gate 目录是 `/tmp/nazo-p8-f8-integration-9a14c82de1a3`。其中 **15 个** F8 原始 source/config/tests 文件首先逐一匹配远端固定 Git blob，然后只应用新 store delta，再添加上述一个 P 测试副本，共 **16 个**清点文件。原 F8 快照保留于 `/tmp/nazo-p8-f8-compat-9a14c82de1a3/f8`。两者都不是 F 活跃工作区；[回执](F_RECEIVER_COMPATIBILITY.json) 列出了每个文件的长度、Git blob 与 SHA-256。

独立审查者已对这份快照执行一次 fmt、完整 all-features 测试、strict Clippy 和新增 P8 的定向 release，均通过。完整 all-features 汇总为 **61 普通 + 2 doctest**；3 个 crash 子入口按原设计 ignored，父进程杀停测试实际通过；新增 P8 定向 release 为 **4/4**。公共锁覆盖整个源核对/构建/测试/产物绑定窗口，于 **2026-11-29 18:37:47.513744 UTC** 释放；16 项快照源码和 48 项受保护的冻结输入前后不变。回执绑定本静态 JSON 的 SHA-256 `e952a7bfaed5bd5c740dcb0fa325ece7c26be8fcfc30a5da5c8acc3dd6374786`，保留每个 Cargo artifact/ELF、features、命令和原始日志。[独立 gate 回执](f-receiver/integration-validation/attempt-01/BUILD_TEST_RECEIPT.json)，SHA-256 `f2cce2b7b1e7237e86a1f5b45862486443f86c20c394e06c7819f5063ec2dba4`。

正确性覆盖的实际增量是 all-Keep 出口与成功混合发布出口的 guard 生命周期；同时继承 F8/P8 已有的跨 shard Drop 进展、FnOnce/所有权、碰撞定位失效、TTL、duplicate/panic、durable 编码失败/WAL 与 P7 rejected Drop 检查。这里没有新增性能矩阵。由于生产表达式和构建上下文不完全相同，正确性 gate 通过不自动证明 F8 的吞吐/CPU/P99/P99.9 与 P C2 相同。

若 F 在此固定 SHA 之后又集成 Q 容量、TTL 或 D 持久化等改动，本回执不覆盖那些组合；应对实际接收头重新做最小冲突/合同核对。无需重跑已完成的 P 性能矩阵来产生看起来更好的接收端数字。

静态检查器可以对同一 15 文件原始快照复现，但要求使用一个新的 `--integration` 目录，避免更改正在验证的目录：

```sh
taskset -c 0 python3 research/33-full-engine-round8/audit/check_f_receiver.py \
  --snapshot /tmp/nazo-p8-f8-compat-9a14c82de1a3/f8 \
  --integration /tmp/nazo-p8-f8-static-recheck
```

命令只使用固定 Git 对象、已保存源文件与补丁，不构建、不运行测试、不访问性能归档。当前原始 F8 store、F8 测试和远端身份摘要均作为小型审查证据保留在 `audit/f-receiver/`；其他 F8 文件可由固定 commit 或已匹配的 F7 blob 复原。
