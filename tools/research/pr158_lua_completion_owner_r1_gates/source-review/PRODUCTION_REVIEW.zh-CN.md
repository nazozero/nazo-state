# Lua completion owner：独立小范围源码复核

**结论：当前一文件候选未发现计数、所有权或唤醒方面的源码阻断，可进入既定实际门禁；本次没有编译、运行产品、读取 ELF 或注入故障，不是性能采纳。**

## 身份与范围

复核目录为 `lua-completion-owner-r1`，候选真实本地 tree 为 `f0021043a5dfd5d254e40b44f2a3663a218ce230`，基底 tree 为 `3237d38a1789f707b073560f19214d5aa4c5699f`。逐字核对冻结 source-index 全部 9 份正文，以及两树的 reactor、work、work_tests、session 和 runtime。唯一生产变化是 reactor.rs，另一变更是源清单。3974 B patch SHA256 为 `3371d180915f35c505668bb06eca8f067e10c14b8800c424acf421c5d94e6bc6`。

本地直接用 e055 commit:path 的首次读取失败，包装进程 exit 1，原输出保留在工具记录；未重试网络或制造 Git 对象。随后使用主控给定的实际本地基底 tree 读取，核对正文与冻结 base 一致。这里不宣称本地 e055 raw commit header 已可读。

## 计数不变量

`outstanding` 表示本 reactor 已成功 dispatch、尚未被它从 completion queue 取回的任务数，包含执行中和已完成待取的任务；它不是 executor.busy，也不是队列当前长度。只有 reactor::run 持有计数与消费端。唯一两个生产 Finished 发布点都在既有 work.rs 中，且都使用 Task 随身携带的 completion Arc；其他 reactor 各有自己的 Arc。

成功 dispatch 后立即 `+= 1`；其间没有另一个 reactor-loop 入口或挂起点。worker 即使在 try_send 返回之前就完成发布和 wake，同一个 owner 也不可能先运行下一轮 take，因此不会出现先消费后递增。拒绝派发路径会退回/销毁原 Task、释放 claim，并返回 Err，不发布 Finished；该分支不递增。

取回 Vec 后先扣除完整 len，再运行原来的 slot、socket、permit 处理。即使某项 result 非 Ok(true)、poller.add 遇资源压力或致命错误，计数都已包含此次取走的全部完成项；原迭代器与函数退出析构仍负责未继续处理项。每个尚未取回的已接受任务占一个尚未归还的 peer slot，正常所有权协议下计数不会累加无界。

## 空队列、发布与 wake

若 take 返回空 Vec，outstanding 不变；在途任务仍大于零，下轮仍按旧方式 take。若 worker 恰在 take 的锁释放后入队，它对应的任务仍在计数中，不会错误进入零分支。反之，计数已为零意味着所有成功接受的任务均已取回，当前没有合法生产者还能向此 Arc 发布未计入项。

本改动没有改变原先的“入队 → release → wake.ready”顺序。Wake 仍在 slots 锁下合并槽位并写通知；take_ready 仍在同一锁下读管道并取集合。首个通知 FD 的创建与循环尾注册、完成发生在注册前、先消费 completion 再处理旧 wake、资源压力下维护周期重试等原路径均未变。没有用计数替代通知或增加新的跨线程读写。

## Source、退出与首次使用边界

已接受首任务但 Source 未借出 view 的既有完成发布路径未改；正常 worker 任务内层作用域和健康收尾保持逐字一致。reactor 活跃期间其 Waiters 借用由原运行时 owner 保持；运行时退出后不再有下一轮计数消费要求。shutdown、poller 错误退出时 Option/Arc 的析构与原队列 Arc 生命周期一致，不改变 worker 的 Task/permit/wake 所有权。

队列延后到首次尝试 dispatch 初始化；即便该次 dispatch 被拒绝，已建立的 Arc 会保留到 reactor 退出，这属于已经尝试使用 Lua 的实例。任务完成归零后保留队列对象，但后续普通轮次跳过队列锁。未首次 dispatch 的 reactor 不分配这个 completion Arc。worker 线程与其安装、Source 租约等没有改变，不能据此宣称未使用 Lua 的所有成本都消失。

## 实际验证仍需保留

原 5 个 worker 测试直接调用 Executor::dispatch 并自行创建 Completions，无法独自执行新增 reactor-local Option/usize 机制。后续实际门禁须保留真实 TCP 的首次 Lua、完成回收后再次派发、普通命令穿插、连接结束/运行时结束，以及原 BUSY/KILL/Source 生命周期合同；不需要为本次源码审查新增故障注入。普通 O3、活跃 Lua 和冷态包含首次初始化的公平测量仍由主控调度。此候选只针对 reactor 未使用 completion queue 的固定分配与逐轮锁，不覆盖 embedded 直接执行，也不能解释或抵消 TimeSeries 的普通路径负项。
