# Completion count：所有权不变量与异常路径审查

**未发现 `e87a0011 → d5d228ee` 三处计数修改新增的漏减、重复减或可观察的漏完成路径。**
这是冻结源码的只读审查，不是新测试通过证明。原专项仍未观察 pending>1/batch>1；
下面给出最小补证方案，未实现、未运行。

## 1. 不变量应限定在 reactor 的观察点

对某一个仍在运行的 `reactor::run`，令 S 为该 owner 已成功返回的 dispatch 次数，
C 为该 owner 已开始处理的 Finished 次数。在顶部决定是否 take、以及每次完整处理
Finished 后，`script_pending = S − C`；它计入 worker 中、channel 中和完成队列中
尚未由该 reactor 处理的连接。它不是全局 executor.busy 的镜像。

必须保留一个时序细节：**worker 可以在 try_send 成功返回、reactor 执行 `+=1`
之前完成并入队，因此任意时刻的“队列非空 ⇒ count>0”并不成立。** 此时同一 owner
仍在 dispatch 调用链，不能并发到达顶部零值判断；成功返回后的唯一继续路径先加一。
真正需要的条件是：在顶部 zero-skip 的观察点，count=0 时不能有该 owner 的未消费
成功交接。该条件由当前控制流成立，不需要额外原子顺序。

源码依据：`reactor.rs:77–91,267–294`；`work.rs:66–101,110–158`。

## 2. 一次成功交接与一次完成的对应关系

- 每次 `run` 私有创建一个 `Arc<Completions>`；生产中的唯一 `take` 在这个 owner。
  dispatch 将它克隆进唯一 Task。`work.rs` 唯一的生产 push 发生在一次 `recv`
  的任务处理尾部，值是一个 Finished，不存在复制 Task 或第二个完成发布入口。
- Connection 被从 `peers[index]` take 后移入 Task；该 slot 不进 free。worker 期间
  peers 为 None；新连接不能复用它。完成被处理后，才返回 peers 或 free。因此每个
  owner 的未处理交接受其未归还 slot 数约束，不能由合法执行让 usize 计数溢出。
- reactor 只在 dispatch 的 Ok 分支加一；每个 Finished 的第一条语句减一，早于
  result、注册、deadline 和重新排队分支。任何重复 wake 只增加 ready token，
  不制造 Finished，不能重复减计数。
- worker 在 push 完成后 release busy；所以虽然同一时刻只有一个执行 owner，
  **同一 reactor 可以积累多个已完成而未 take 的任务**。使用 usize 有依据，不能
  把它缩成 bool 或直接以 executor.busy 决定是否 take。

## 3. 异常和退出路径逐项核查

| 路径 | 实际源码及计数后果 |
|---|---|
| 未配置、channel 已断、try_send 拒绝 | `work.rs:82–100` drop Task/rejected，再 release claim，返回 Err；没有 push Finished。`reactor.rs:287–292` 归还 slot 且不加一。 |
| 脚本/Engine 在 step 内 panic | `work.rs:119–137` catch_unwind 后仍发布唯一 Err Finished；`140–151` 先 drop receiver，再 release/wake/resume_unwind。因此不能在已 release 的窗口接受随后会被 receiver 析构丢掉的新任务。消费端先减一再丢失败 peer。 |
| completion 的 Ok(false)/Err | `reactor.rs:90–98` 已减一，再归还 slot；Finished 的连接和 permit 正常析构。 |
| completion 重新注册失败 | `reactor.rs:99–105` 仍在减一后。资源压力归还 slot 并继续；其它错误返回，结束整个 owner。没有继续运行却漏减的分支。 |
| offload 之前 poller.delete 失败 | `reactor.rs:269–272` release claim 后退出；尚无成功 dispatch，也未加一。 |
| notifier 获取 | 已准入连接在 `reactor.rs:338–340` 成功取得同一 Delivery notifier。`session.rs:179–195` 在 pipe 已有时只克隆 Arc，offload 的 `notifier()?` 不是新的 descriptor 初始化点。 |
| 对端断开、CLIENT KILL、脚本取消/普通错误 | 交接后只有 worker 使用 Connection；`lib.rs:365–390` closed/flush 错误仍返回到唯一完成发布点。reactor 的 stale ready 遇到 peers=None 就 continue，不释放该 offloaded slot。取消不另造完成。 |
| 网络/idle deadline | 交接前已 unregister wait deadline（`267–268`）。维护只访问 Some peer（`134–145`），不能对 worker 所有连接提前归还 slot。无限或未结束脚本会保持 pending，计数正确性不等于终止性保证。 |
| reactor Shutdown/EOF/I/O error/unwind | `81–82,191–195,319` 结束 owner 生命周期。局部计数随栈销毁，不要求退出前人为清零。已取出的 Vec 未处理项由迭代器析构；未完成 Task 持有队列 Arc，后续完成/Task 析构释放它。Finished 不反持 Completions，不形成此处引用环。 |
| worker 的 Weak<Waiters> upgrade 失败 | `work.rs:112–114` 可直接放弃 Task，但活着的生产 reactor 正在借用同一个 Waiters，其调用者持有 strong owner；该失败属于 owner 已结束的清理路径，不能与仍活着的该 reactor 共存。 |

该证明不把任意宿主锁中毒、OOM/进程 abort 或 catch_unwind 范围外的任意 panic
称为可恢复。`Completions::take` 只在锁内 mem::take；push 在锁内 Vec::push，
无用户回调。若人为注入这些更低层故障，需另定义恢复合同。其源码在父子间完全
相同，目前没有据此确认 d5 新错误，也不提供未经证明的修复。

Permit 的 Drop 只减少 Arc 原子计数（`admission.rs:38–44`）；计数 scalar 不持有
socket/Permit/Task，退出时少做一次 scalar 减法不会转成资源泄漏。

## 4. 建议一个确定性的 cfg(test) 批量门

复用 `work_tests.rs` 的真实 `Source::Assigned` reactor 和 TCP fixture；observer/
barrier 必须全部 `#[cfg(test)]`，使用每 fixture 私有 Arc/通道和 thread-local
注册，避免全局并行测试串扰。普通编译不保留字段、分支、原子或计时调用。

建议测试名 `pending_count_drains_two_real_completions_after_owner_gap`：

1. 两个普通 TCP peer 先准入同一个 reactor。第一条真实 EVAL 交接成功后，test-only
   worker gate 暂停在执行前。让 reactor 下一轮以 pending=1 取得空完成队列。
2. 在此次“take 已完成、尚未 poll”的 test-only gate 暂停 reactor。向第二个
   peer 写完整 EVAL；释放第一任务，并由 worker 在 **push+release 之后**发回
   私有确认。此时不人为更改 pending 或跳过生产 take。
3. 放行 reactor；它在同一轮处理第二 peer 的真实请求，完成第二次成功 dispatch。
   在 `+=1` 之后的 observer 真实记录 pending=2，并短暂停住 owner，等第二任务
   push+release 的确认。第一任务的完成仍在原队列。
4. 放行下一轮；在真实 `take()` 后记录 **before=2 / batch.len()=2**，处理完整批次后
   记录 **after=0**。校验每个 slot 恰一次归还、两个真实回复、普通 PING/GET 继续
   成功、QUIT/EOF、Permit 回到预期，并正常关闭。不要以“两个连接重叠”作为通过条件。

这个调度只在真实操作之间暂停线程，不伪造 Finished，不跳过 drain，不向计数赋值；
也不依赖 OS 必须一次返回两个 readiness event。全部协调有失败退出/超时清理；
不用 sleep 猜测完成时刻，不把测试耗时写为性能。

可以在同一门增加一个小型瞬态控制：成功 dispatch 返回到 `+=1` 之前暂挂 owner，
让 worker 完成，确认零值只存在于非观察点；放行后仍正常增一、drain、归零。
它验证前述时序资格，不要求给生产添加同步。

## 5. 异常补证应复用已有门

`work_tests.rs` 已有三个有意义用例：`panicking_worker_disconnects_before_releasing_its_claim`、
`failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`、
`failed_dispatch_keeps_reactor_connections_alive`。前两项直接测试 Executor，不观察
reactor 局部计数；第三项可在新 test-only observer 上补“拒绝前后 pending=0”，
无需重写已有 socket/Permit 断言。

再补一个把现有 worker-panic 调度接到真实 reactor 的用例：成功交接后唯一 Err
Finished 被消费，observer 记录 1→0，普通连接继续成功，后续 Lua 交接被拒绝且
不制造假完成。注册压力/致命注册失败如需补证，应复用已有故障注入机制或仅
test 编译的精准注册失败点，分别核继续/退出和资源归还；不能以现有两个普通
exact pass 充当这些异常分支已经执行。

本审查没有改生产代码、测试或 Git 分支，没有执行任何负载。结论与原始正例
审计相互补充，仍不把静态证明升级成新实跑验收。
