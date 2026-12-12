# Completion owner：新增普通 TCP oracle 独立复核

**R2 未发现源码阻断，可进入实际编译和真实门禁。此次 0 编译、0 产品运行，未将源码推演计作测试通过。**

原 prototype 的计数/通知源审见 `lua-completion-owner-r1-independent-review`。本次只审共同追加的普通 reactor 用例；两叶完整 work_tests.rs 逐字相同，原 21,884 B 文件前缀一字未变。当前 R2 源清单逐项实际 hash 匹配，Git 两叶正文实际读取匹配。

R1 的即时 `Arc::strong_count(&waiters)==1` 存在普通调度竞态：worker 在 Finished 入队、release 和 wake 之后，仍可能尚未退出任务内层作用域；reactor 已能消费完成并退出。`reactor.join()` 不是 worker scope Drop 的同步点。该反例是纯源码时序分析，没有实施抢占、故障注入或产品复现。R2 唯一修正为删除新增用例中的该即时断言，旧 R1 冻结包和原五测试均保留。

R2 仍先 drop 原 runtime Waiters，再有界等待 db Source 强引用自然回到 1，最后验证 Weak<Waiters> 无法升级。它验证健康任务作用域退出后 sender 的自然关闭、worker recv 断开与 Source 退役；没有通过 hook 代替自然退出。5 秒 watchdog 超时仍是测试失败，不得计成目标满足。

两请求线程 × 两轮，每线程每轮 4 个正常 EVAL、1 个普通 RESP 错误 EVAL，再加新连接的 1 个 EVAL，共 21 个 Lua 回复（17 个 :13、4 个 -ERR ordinary），每个都跟随 PING，期望字节正确。原 request helper 有 3 秒读写 deadline。Source::Assigned 使用真实 loopback TCP，三个已接纳连接与 initial peer slots 相符。两个脚本连接 QUIT、收到 EOF 后，再经 ordinary PING/GET 往返，才读取 active permit 数；这后续 reactor 轮能排除“仅观察 EOF、permit 还未析构”的竞态。随后新连接重复 EVAL/PING/QUIT，覆盖队列曾归零后的 slot 复用。

计量边界必须如实表达：两个脚本线程允许并行请求，但没有强制同时在途数 ≥2 或 take.len()>1；ordinary SET/GET 在每轮脚本线程 join 以后执行，不是确定与 Lua 重叠的公平性测试。用例检查正常服务可持续和完成归还，不能代替 BUSY/KILL、完整活跃性能或零次 Lua 的分配/锁计数。

成功路径显式 join reactor，并以 Source/Weak 的自然退休条件闭合 worker 生命周期。前序请求异常时可能提前 unwind，必须沿外层真实 libtest/owned 超时框架保留失败，不能将异常或 watchdog 作为通过。没有发现正常协议下新的循环等待：脚本工作者释放 claim 后发 completion 通知，reactor 取回连接才能处理下一 PING；通知协议沿用原实现。
