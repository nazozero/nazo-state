# diagnostics owner 凭证设计（只读审计）

审计基线：`d99565f4b2d8b5b09371f5dc658427fe01b2c6f0`。独立工作树：`/workspace/scratch/9b095fa4a08b/diagnostics-ownership-audit`。未修改生产代码或测试，未编译、计时或推送。以下是设计与验收建议，不是已测得收益。

## 结论

先只消除同一命令的重复 Probe 构造；用借用真实 Probe 生命周期的、不可复制的私有凭证授权直接 engine fallback。不要让这份凭证经由 Database、Engine、Session 状态或 TLS 自动传到子命令。

TCP 与 EmbeddedCommands 的外层 Probe 已经承担 timing、cancel/finish、direct reply bytes 和最终错误回复的归属。`execute_with_reply` 的内部 Probe 对同一 `(verb pointer, argc)` 会关闭自身计时，但仍读取 ACTIVE、初始化一个完整 Probe，并调用 location。这里可以显式传递已经存在的归属。

**location 并不是可以整体删除的重复操作。** 外层 TCP/embedded Probe 目前只 start，没有 location；内部 inactive Probe 的 location 正在修改真实 owner 的 ACTIVE.database/script。第一版必须在原直接 fallback 的位置保留唯一一次 location 更新。收益目标是省掉重复 start 的 TLS/状态构造及无效 finish/drop，不能宣称第一版消除了所有 diagnostics TLS。

## 已检查的调用图

| 调用点 | 当前真实 owner | 是否可以使用直接凭证 |
|---|---|---|
| `lib.rs` Connection 执行循环，外层 start 后 `execute_with_reply` | Connection 外层 observation | 是；仅 `group == None && !control` 的直接分支 |
| `embedded.rs::dispatch_inner` 外层 start 后 `execute_version` | EmbeddedCommands 外层 observation | 是；仅 transaction/control 均未处理的直接分支 |
| `pipeline.rs::run` | 每个 `execute_version` | 否；Children::enter 清空 ACTIVE，Session 的外层在 grouped 完成后 cancel |
| `transaction.rs` 的 queued child | 每个 `execute_version` 的 child Probe | 否；外层 EXEC 与各 child 必须各自计时 |
| `transaction/scope.rs` 的 queued child | 每个 `execute_version` 的 child Probe | 否；monitor::Command 另行拥有 EXEC child 的 MONITOR 事件 |
| `script/vm.rs` 两个 execute_version 分支 | 每个 Lua redis.call/pcall 的 child Probe | 否；必须独立 errors、script label、数据库选择与计时 |
| `replication/follower.rs` | MULTI/EXEC/DISCARD/SELECT/PING 的可选外层 Probe；一般 replay data 经 transaction 子命令 | 只有真实外层 Probe 存在且直接 fallback 的 PING 可复用；不能传给 replay/EXEC child |
| `search_cluster.rs` worker | worker 新建诊断 scope + Probe.location | 不经过 engine fallback，不改 |
| `timeseries_cluster.rs` worker | worker 新建诊断 scope + Probe.location | 不经过 engine fallback，不改 |
| engine 的公开执行入口、测试或无诊断 Context 的调用 | engine 自己判断并拥有 Probe | 保留完整默认入口 |

全仓生产 Rust 搜索未发现另一套 Commands dispatcher。对外嵌入式 API 是 `EmbeddedCommands::{memory,write,sync}` 和 `EmbeddedConnection::{command,request}`；它们都汇入同一个 `dispatch_inner`，因此修改一个直接 fallback 就覆盖三种存储模式。Native/ByteStore 直接 API 没有这层 Probe。

## 最小凭证

建议在 diagnostics 内定义私有字段的类型，示意：

```rust
pub(crate) struct DirectDispatch<'owner> {
    owner: std::marker::PhantomData<&'owner mut Probe>,
}

impl Probe {
    pub(crate) fn direct_dispatch(&mut self) -> Option<DirectDispatch<'_>>;
}
```

factory 只检查当前 Probe 的 `start.is_some()`，不查询 ACTIVE 或 CONTEXT。真实 owner 返回凭证；inactive Probe 返回 None，调用方继续现有普通入口。凭证不实现 Copy/Clone，没有 Drop、堆分配或运行时成员。PhantomData 借用保证 owner 不能在直接调用完成前 finish/drop；Probe 的 Rc PhantomData 也让凭证保持线程约束。可变借用使同一时刻不能从 owner 再借出第二份凭证。

这个小凭证证明 owner 的生命周期和线程归属，不静态证明传入 Args 的指针恒等，也不能证明调用者没有另开一个未结束的 child。要保持最小表示，就必须把构造/消费限制在已审计的几个词法直接分支，传原分支的同一 Args 变量，不能暴露为一般 Engine 能力。给它增加运行时 TLS 验证会重新引入要移除的成本；给 Probe 永久增加 Args/key 字段则扩大所有 Probe，均不属于首个候选。

## engine 分层

保留普通 `execute_with_reply` / `execute_version` 的语义。增加 crate 内部的 observed/owned 入口，必须消费 DirectDispatch 凭证；保持它在完整调用期间存活。普通入口仍构造并结束自己的 Probe；owned 入口只在原位置设置一次 database/script，然后执行相同的内部 body，不 start/finish 一个替身 Probe。

将现有 effects、tracking、execute_inner、effects.finish、RESP3 NIL 转换这段 body 提取为一个私有共同 helper；不能复制两份大 match，也不要用新的 const-owned 泛型把大分发器再次实例化。普通 wrapper 读取 reply 起点并在 body 返回后 finish；这个纯 out.len 读取提前不影响任何 guard，因为这些 guard 不持有 out。body 内原本用于 effect coverage 和 RESP3 的 reply 起点保留。

`execute_version` 的 owned 变体仍执行 command_clock::ensure，并使用相同的回复编码闭包。不要顺便省掉 clock、effect 或 tracking guard。实际内联/代码体积是否变好必须通过本轮发布构建与实测确认。

第一版可只接 TCP 与 EmbeddedCommands 两个高频直接分支；follower 的条件 PING owner 是已识别的第三个边界，可在相同语义门下接入。任何 fallback 的 owner 资格为 None 时必须调用普通入口，不能用全局 enabled 布尔值去压制计时。

## 不能改变的生命周期和位置

1. **SELECT：** Session 的 SELECT 控制逻辑修改 session.db 后同步 record，外层 Probe 的 database=None 使 MONITOR 在 finish 时读取最新 record.db。不能把所有外层 Probe 在 start 时固定到旧 database。现有 monitor oracle 明确要求 SELECT 2、其后的 SET、SELECT 0 显示数据库 2、2、0。
2. **直接 native fallback：** 按实际 Database/Engine 的 replication_database 和 script_mode 设置位置，保持在 effects/tracking 构造之前。第一版不把这个查询提前到未知 control/group 结果之前。
3. **pipeline：** Session 的 Probe 覆盖试批阶段，成功 grouped 后 cancel；Children guard 恢复它。每个 batch command 的 Probe 是真实 owner，不继承 Session 凭证。试批返回 None 后，Children 已析构，才可以从 Session Probe 借直接凭证。
4. **Lua/EXEC：** 子命令仍走普通入口并建立独立 ACTIVE，再恢复父 ACTIVE。hot 的规则仍是根命令或 EXEC child；Lua child 不应突然进入顶层 hotkey 计数。reply_errors/rejected 不得清零或转移到父命令。
5. **MONITOR：** 维持 monitor::owned(args) 的既有去重机制。EXEC 的 monitor::Command 与 Lua 的 early event 是独立机制，不应与 diagnostics 的生命周期凭证合并。
6. **TCP I/O 错误与 direct reply：** 外层在 storage error 后生成 MISCONF 并结束 observation；direct reply 使用 extra_bytes。owned engine 不能提前记录空 out 或 partial out。
7. **Embedded I/O 错误：** dispatch_inner 的 result? 在 observation.finish 前返回，依靠 Drop 归还 ACTIVE；第一版保留该合同，不能把新 owned helper 的错误自动记录成一次成功完成的命令。
8. **RAII：** owner 继续负责 previous ACTIVE 的恢复；凭证自身不能 restore、cancel 或 finish。异常发生时 body 内 read/effects 的析构顺序以及外层 Probe 的 Drop 保持原样。

根代理的 command Identity 复用候选可以独立叠加：Identity 留在原 owner 的栈变量并传给它自己的 finish_identified，凭证不携带或复制 Identity。Lua/EXEC/batch 的独立 owner 仍使用其自身身份或 UNKNOWN fallback。

## 最小 oracle 与当前可运行门

以下两条已有命令在父版和未来候选上可直接运行，没有新增 Engine fixture：

```sh
cargo test --locked --release -p nazo-state-server --test diagnostics_families
cargo test --locked --release -p nazo-state-server --lib client::monitor::tests::monitor_observes_nested_commands_and_leaves_on_reset -- --exact
```

前者覆盖顶层计数、大小写、family、错误 arity 与 ERRORSTATS；后者已覆盖 RESP2/3、SELECT 更新后位置、queued 命令不提前发布、EXEC child 的顺序、Lua child 的 lua 标签以及 MONITOR 去重。不要为了本次局部变更重写这两个 oracle。

建议只再增加两个独立反例组，父版与候选使用完全相同的测试源码：

- **公开 EmbeddedCommands 的 owner/child 计数：** 每种 RESP 版本从 RESETSTAT 开始，执行直接 SET/GET、一次错误 arity、一次 GET wrongtype、MULTI 中 queued SET/GET 后 EXEC、EVAL 中 SET/GET。断言 SET/GET 每次真正执行仅计一次，queued 阶段不计，EXEC/EVAL 各有自己的 calls，错误只记给应有身份；错误脚本另可检查 reply_errors 不把已经记过的 ERRORSTATS 重复累计。复用 diagnostics_families 的 counters helper 即可。
- **真实 owner 活着时的嵌套/RAII：** 在 diagnostics 的内部测试中使用真实 Memory 和普通执行入口，不新增 Engine。Probe owner 下执行不同 Args 的 child，并用 reply 回调注入 panic；在 catch_unwind 后直接检查 ACTIVE 的 key/database/script/rejected/reply_errors 回到外层快照，再执行一个 child 并结束父命令。认证直接 fallback 的测试适配层应在父版调用旧完整入口、在候选调用新的持凭证入口，测试断言源码保持相同。只在两次 EmbeddedConnection::command 之间检查无污染不够，因为每次 enter 会自行重置 ACTIVE，可能掩盖归还顺序错误。

TCP 还必须用实际 service 的普通 fallback、成功 grouped pipeline、pipeline 试批回退、较大 direct reply 和错误回复复核命令计数及 MONITOR 归属。不能只凭 embedded oracle 就接受 TCP 端的 Probe 省略。

## 成本与接受条件

首个候选不增加 Session/Engine/TLS 状态、不缓存 command identity、不扩大 Probe、不引入堆对象。新增成本只有 owner 资格的栈上检查与凭证分支；预期省掉重复 ACTIVE.get、Probe 状态构造和无效 finish/drop。唯一必需的 location 更新仍存在，因此收益必须如实归因，不能称为零 TLS。

在当前无编译的阶段，尚不能证明 LLVM 没有把父版这些操作已经消除，也不能证明新 helper 和凭证分支值得其代码体积。应在当前 d995 父版上独立构建、比对汇编和真实 TCP/Commands 性能，并与 A2、Dispatch、Identity 各自隔离后才决定组合。
