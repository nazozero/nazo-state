# Lua 正常任务收尾：实际对照与修复

## 结论

`c7218b734c300c207c6f69959338aad2eb4e9fb3` 修复了 `9208a473f10795ac6298f92698366687f83a1f9e` 在处理正常 Lua 任务后，仍把当前任务的强引用保留到下一次阻塞接收的问题。修复只把单个任务处理正文放进内层作用域，使其在下一次 `recv` 之前析构；没有新增生产状态、分配、锁、原子或运行时开关。

真实全功能测试构建完成了 **9 项通过、1 项精确旧版失败**。旧版失败仍保留为失败，不能写成“10 项全通过”。这项结果证明特定任务生命周期修复，不表示普通性能或整个 PR 已验收。

## 为什么先前四项测试不足

此前 Source 初始化失败修复已在两臂执行原四项任务清理测试，并保留 Source 前置失败的旧版反例。继续检查正常执行路径后发现：将首个已接收 Task 移到循环外，虽能覆盖 Source 进入前的失败，却扩大了正常任务局部变量的生命周期。`Waiters`、`Delivery` 和已部分移出的 `Task` 尾部会跨越下一次 `receiver.recv()`；其中强引用还能使发送端保持存活。

本次修复在每次处理任务时重新建立局部作用域。Source 前置保护、接收端先关闭再释放 claim 的次序、回复交付、permit 收尾与唤醒协议保持原样。原四项测试正文的 15,973 字节前缀保持不变，两臂增加同一个正常任务 oracle。

## 实际观察

共同测试执行正常 `EVAL return 23`，读取真实 `:23\r\n` 回复，确认 permit、busy 和连接收尾，然后在确定的下一次接收边界检查所有权。观察器只持 Weak，不制造被测强引用。

| 观察位置 | 旧版共同测试叶 | 修复叶 |
| --- | --- | --- |
| 下一次接收前 Waiters / Completions / Wake 强引用 | 2 / 2 / 4 | 1 / 1 / 2 |
| 外部持有者销毁后 | 1 / 1 / 2 | 0 / 0 / 0 |
| 实际终态 Source / runtime / completions / wake | 1 / 0 / 0 / 0 | 1 / 0 / 0 / 0 |
| 退出方式 | 测试钩子在记录错误后强制清理 | 真实 `recv` 因发送端销毁而返回 |
| 该测试实际结果 | exit 101，0.02 秒 | exit 0，0.01 秒 |

旧版的终态清理不构成自然退出证据。它在清理后仍于 `work_tests.rs:598:5` 因 `(2, 2, 4) != (1, 1, 2)` 精确失败，断言消息为 `healthy task owners must retire before the next receive`。修复臂没有执行该强制退出路径。

修复臂的边界观察、真实接收返回、Weak 终态和 Source 所有权共同约束工作循环收尾。该测试没有额外提供线程 JoinHandle；外层实际 libtest 进程另由监督器 wait/reap，并确认其进程组消失。没有把 watchdog 超时或其他失败算成目标反例。

两臂原四项测试均通过，包括 Source 进入前失败的收尾：`finished=1 busy=false active=1 ready=[2, 19] callback_dropped=true source_owners=1 waiters_owners=1`。正常任务目标的完整 stderr 也单独核验：旧臂恰一条指定断言 panic，修复臂零条。其余四项保留原有有意失败清理测试合同。

## 可复核来源

- 共同旧叶：`d3624652b37ea22b634ff557a07d25eed8632b2c`，tree `c90348665c3874fa99e3f5decff2cbf9658ee93d`。
- 修复叶：`c7218b734c300c207c6f69959338aad2eb4e9fb3`，tree `080fec200f737e4b37a514b3742de488670668e4`。
- 两叶唯一父提交均为 `9208a473f10795ac6298f92698366687f83a1f9e`；共同测试正文完全相同。
- 门禁 helper：`a8d60e724d81d7c52aaa393f491f05def72a76de`，tree `e0c5f8d41c46ab6695924cc7fe27a654a45a3149`。
- [实际执行 run 48962615406](https://github.com/nazozero/nazo-state/actions/runs/48962615406)：parent、fixed、compare 均完成。

独立读取五份实际 ZIP，逐成员读到 EOF 并核验 CRC、公开摘要、内部清单及两份完整 ELF 正文；随后重新核对原始 Cargo/rustc、测试 stdout/stderr、source manifest 和所有阶段退出，不调用生产者的测试解析函数来代替独立判断。

两侧均为 Rust 1.100.0、全默认能力、fresh O0、CGU256、LTO off、无 debuginfo、开启断言及 overflow checks；每臂 162 个 Cargo producer 均为 fresh=false。实际核心与服务 rustc feature 集合相同。每臂完整 source manifest 为 2,730 项，18 个 helper 正文也已直接从实际 Git 对象核对。独立 reader 实际读取 2,699 个不同源码对象，共 234,784,860 字节。

24 个受监督阶段中，23 个 exit 0，1 个为上述预期且精确匹配的 exit 101；全部实际 waited、quiescent，没有 timeout、外部信号或未收尾的进程组。两份真实测试 ELF 分别为 202,205,288 和 202,203,608 字节，完整 SHA-256 见同目录 `source-pins.json`。

## 门禁自身的修订与范围

独立静态审阅曾发现早期 helper 会接受正常任务目标之外的额外 worker panic。该问题只在离线解析输入中发现，不表示产品实际发生了额外 panic。最终 helper 只对这个正常任务目标增加完整 panic header 约束，并保留修订前输入和结果。发布前 17 组 parser、7 组 pair 输入验证只是解析器检查；上面的 9+1 才是实际 Rust 执行结果。

这次没有采用尚未通过全链路比较的 Lua Arc、callback、event、worker 按需初始化、EVALSHA 名称复用或其他性能候选。工作线程和通道仍按当前生产机制创建。完整普通 O3 性能、首次使用成本、各模块启用/未启用资源隔离，以及 TCP/嵌入式持久化的最终组合复核仍是 PR #158 的后续验收内容。
