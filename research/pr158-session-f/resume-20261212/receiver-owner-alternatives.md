# Receiver owner alternatives — F / HOLD

记录时间：2026-12-12 08:50:54 +08:00（Asia/Shanghai）。
范围：静态反证及官方接口核查；未实现、未编译、未运行平台实验。
结论：链式方案否决；其余方向保持研究状态，由 A 协调共享生命周期。

## 固定约束与增长边界

- configure 的调用方可能持有 history/control；不得在该路径等待旧 receiver 退出。
- terminal 必须先关闭准入、撤销接收，再在无工作锁状态真 join 所有仍由服务拥有的代。
- 并发 terminal 不得因另一调用已取走 handles 而提前成功返回。
- `is_finished` 不是 TLS 析构完成证明，不能据此 detach。
- 无限接受 spawn 且无限多代自身永不退出，本来就不能保证常数资源。
- 应避免的新增长：少量停滞代使本来能够退出的后继代或已完成 handles 无限积压。

## 已否决：后继 receiver 在尾部 join 前驱

最小反例：最老代 T0 卡在 TLS 析构；后续各代的实际工作本可结束。
T1 等 T0，T2 等 T1，依此类推；一个停滞代扩散为任意多个阻塞 native threads。
原独立 receiver 在此例中只需保留 T0；链式机制额外造成增长，故不采用。
catch_unwind、spawn 失败回滚及 terminal 串行化均不能消除这个反例。

## 条件性否决：普通 std join / 固定 reaper

- 单 reaper 卡在一个 TLS 析构后，后续已完成代的 join 权利必须积存。
- 固定 k 个 reaper 只把反例改成 k 个停滞代；无限接受新代时仍无元数据上界。
- 动态增加 reaper 将增长转移到线程；丢弃 handle 则失去真实 join 保证。
- 服务 owner 冷轮询若执行 `is_finished -> join`，仍可能无限阻塞该 owner。
- owner 仍允许其他入口 configure，则积存 handles；停止接受工作则成为隐含背压。
- 背压若发生在已持 history/control 的 configure 内，还可能与旧代析构形成锁依赖。
- 仅保留 Vec 到 terminal 正确性更易说明，但随历史完成代增长，不是资源收口方案。
- 有界准入必须在工作锁外设计，明确错误/等待及 EXEC 语义，不能静默作为等价优化。

## 单个可取消 worker：资源及 NOONE 边界

- 一个长期 worker 处理逻辑 epoch，可避免每次切换新增 native thread。
- 必须使连接、握手、读写和重试等待均能被目标更新/终止打断；仅关闭已发表 socket 不够。
- 若新目标必须等旧连接或旧回调结束，会增加切换尾延迟；需对照原独立启动语义验收。
- `REPLICAOF NO ONE` 后 parked worker 仍持有线程、stack、TLS 与可能的 TLS 缓存。
- 每代结束 source/view 借用、使用 Weak，不能证明 parked 线程的 TLS/stack 已释放。
- 若 NOONE 要求实际线程退休，则再次启用、panic 后重启会重新遇到旧 TLS 退出窗口。
- 因此 parked 单 worker 不是零成本替代；须明确 NOONE/恢复/关闭语义并测量资源代价。

## 原生退出观察：文档可行，整体 HOLD

目标是跳过真正未退出代，独立回收已退出代；不增加 receiver 间依赖或独立 reaper。
共同接口应表达一次性的 try-reap，而非假设各平台的完成探测都不消费 join 权利。
现有冷维护点是否保证调度、与 terminal 的唯一所有权交接，仍需 A 接合及验收。

### Linux

- Rust `into_pthread_t` 明确转移唯一 pthread 所有权；之后不得再调用原 std.join。
- `pthread_tryjoin_np`：未终止返回 EBUSY；成功完成 native join；其余错误不得当作完成。
- pthread 的 retval 不是 Rust Result。转移 native handle 后没有标准接口取出原 result packet。
- 要保留完整 panic 结果，需独立 outcome 所有权，覆盖 receiver、source/shared Drop 的 unwind。
- outcome 只能在 native join 后取得；panic payload 析构也必须位于无工作锁路径。
- 仅保存 sticky failure 不能宣称保留 panic payload；错误路径仍须保留未回收权利。
- GNU 扩展不能直接推广到所有 Unix/libc；现有目标矩阵与真实 TLS/panic 回收均未验收。

来源：

- [Rust JoinHandleExt](https://doc.rust-lang.org/std/os/unix/thread/trait.JoinHandleExt.html)
- [Linux pthread_tryjoin_np](https://man7.org/linux/man-pages/man3/pthread_tryjoin_np.3.html)
- [Linux pthread_join](https://man7.org/linux/man-pages/man3/pthread_join.3.html)
- [POSIX pthread_exit](https://www.man7.org/linux/man-pages/man3/pthread_exit.3p.html)

### Windows

- 可借用原 JoinHandle 的 native handle，使用 WaitForSingleObject(handle, 0)。
- WAIT_OBJECT_0 后再消费 std.join，可保留标准库 panic packet，无须 IntoRawHandle。
- WAIT_TIMEOUT 保留句柄；WAIT_FAILED 是错误，不是退出；不得提前 CloseHandle。
- 官方契约支持此方向；尚未执行 Windows 编译或真实 TLS/并发终止验收。

来源：[WaitForSingleObject](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject)、[线程终止](https://learn.microsoft.com/en-us/windows/desktop/ProcThread/terminating-a-thread)。

### macOS

当前公开 pthread.h 未发现等价公开 try-join；下述是正常退出路径的源码推断。

- libpthread `_pthread_exit` 先做 TSD cleanup，再进入 `_pthread_terminate`。
- `_pthread_terminate` 发表 exit gate 后进入不可返回的 bsdthread_terminate 路径。
- XNU thread_deallocate_complete 断言 TH_TERMINATE2 后才销毁 thread control port。
- 独立拥有的 mach_thread_self send right 可保留端口名字；thread port 不保活 native thread。
- 成功查询到 DEAD_NAME 后再 std.join 是可研究方向；不是“查询失败即退出”。
- 借来的 pthread_mach_thread_np 数字不等于拥有 send right，不能忽略退出中的名字复用。
- thread_self_trap 明确可能返回 NULL；NULL、setup 失败、查询错误均不得当作已退出。
- **未关闭的失败边界**：spawn 已成功而端口 setup 失败时，谁持有 join 权利、如何无工作锁收尾。
- 若继续无限接受无法探测的新代并留待 terminal，仍会积存 handles；不得用 is_finished 兜底。
- 尚未验收启动发表窗口、失败协议、支持版本/架构及实际 TLS；不得直接写 unsafe 候选。

官方来源及本次读取版本信息（main 为可变引用，不冒充固定发布版本）：

- [libpthread pthread.c](https://github.com/apple-oss-distributions/libpthread/blob/main/src/pthread.c)：blob `d2eed0fbd39b506607a694630cf19633aaca7ebe`，文件更新 2024-09-24。
- [libpthread kern_support.c](https://github.com/apple-oss-distributions/libpthread/blob/main/kern/kern_support.c)：文件更新 2024-09-24。
- [XNU thread.c](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/thread.c)、[ipc_tt.c](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/ipc_tt.c)：文件更新 2025-10-16。
- [公开 pthread.h](https://github.com/apple-oss-distributions/libpthread/blob/main/include/pthread/pthread.h)、[Apple pthread_join 文档](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man3/pthread_join.3.html)。
- [mach_thread_self](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/man/mach_thread_self.html)、[mach_port_type](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/man/mach_port_type.html)、[mach_port_deallocate](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/man/mach_port_deallocate.html)。

## 版本与采纳限制

- 项目冻结工具链为 Rust 1.100.0；本次未用在线文档代替该工具链的实测。
- 所读 Rust API 页面显示 1.99.0（b940084d7，2026-09-28）；公开扩展接口自 1.9.0 稳定。
- [Rust 在线 lifecycle 源码](https://doc.rust-lang.org/src/std/thread/lifecycle.rs.html) 的 is_finished 检查 packet Arc 计数，native join 另行执行。
- Linux 手册将 tryjoin 标为 GNU 扩展，历史起点 glibc 2.3.3；这不是其他 libc 的支持证明。
- Apple 记录是公开源文件版本，未映射为已验收的 macOS 发布版本。
- 原生方向保持 HOLD：不据此采用产品改动、修改资源门或宣称生命周期已收口。

## 补充直接反证：两个 macOS 简化判据均不采用

本节仅只读核对 Apple 官方单文件及其 blob 标识；未编译、未复现、未运行流量或平台测试。

### signal 0 的 ESRCH 早于 TLS 完成

- `pthread.c::_pthread_exit` 先调用 `__disable_threadsignal(1)`，之后才调用 `_pthread_tsd_cleanup`。
- `kern_sig.c::__disable_threadsignal` 设置 `UT_NO_SIGMASK | UT_CANCELDISABLE`。
- `kern_sig.c::__pthread_kill` 发现 `UT_NO_SIGMASK` 就返回 ESRCH，发生在 `if (signum)` 之前。
- 因而正常退出可依次发生：禁用信号 → TLS 析构停滞 → signal 0 返回 ESRCH → std.join 仍阻塞。
- 原 std JoinHandle 有效且未消费也不改变反例；同时要求 is_finished 也不能修复。
- [Apple pthread_kill 手册](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/pthread_kill.2.html) 只保证 signal 0 做错误检查，不承诺 TLS 完成。

### fresh pthread_mach_thread_np 的 NULL 不是退出证据

- `inline_internal.h::_pthread_is_valid` 在 list 找到 pthread_t 后读缓存 MACH_THREAD_SELF 槽，不读 tl_exit_gate，也不查询 native 退出状态。
- 正常 joinable 线程退出后仍被保留在 list，等待 joiner 清理；普通 TSD cleanup 不清保留的 MACH_THREAD_SELF 槽。
- `_pthread_terminate` 将缓存 kport 交给终止 syscall，没有把该槽置 NULL；fresh 调用仍可得到已退出线程的旧非零 kport。
- 只等待 NULL 会让实际已退出代积存至 terminal。所有权前提成立时的意外 NULL 也无 TLS 完成契约，不能提升为完成证据。

本次读取的固定源码对象（以下 SHA 为 Git blob，不是 release/commit SHA）：

| 官方文件 | Blob SHA | 相关定义 |
| --- | --- | --- |
| [libpthread pthread.c](https://github.com/apple-oss-distributions/libpthread/blob/main/src/pthread.c) | `d2eed0fbd39b506607a694630cf19633aaca7ebe` | `_pthread_exit`、`_pthread_terminate`、`pthread_mach_thread_np`、`pthread_kill` |
| [libpthread inline_internal.h](https://github.com/apple-oss-distributions/libpthread/blob/main/src/inline_internal.h) | `49608070139c138682ddfc2ef72f0498307e20aa` | `_pthread_is_valid`、`_pthread_validate_thread_and_list_lock` |
| [libpthread pthread_tsd.c](https://github.com/apple-oss-distributions/libpthread/blob/main/src/pthread_tsd.c) | `563edee390d7b749d50f0b884d52a59820adadb3` | `_pthread_tsd_cleanup_new`、保留槽后的清理范围 |
| [XNU kern_sig.c](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_sig.c) | `93d9d7c614763d99b3b55e26af6db2030e4c79fc` | `__disable_threadsignal`、`__pthread_kill` |

版本范围：inline_internal 更新于 2023-09-22，pthread.c 于 2024-09-24，kern_sig.c 于 2025-10-16；未映射或宣称任何 macOS 发布版本通过验收。以上直接反证维持 HOLD。
