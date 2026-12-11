# F：7b 私有弱绑定与活动 receiver 生命周期边界预审

基准：`7b434a55b2d6718453ed5857234efed7c9eda8cb`。只读设计预审；当次检查时候选尚未写入。本文没有编译、执行反例或改产品，不是候选已通过验收的报告。

## 私有 Binding 形状

既有 Follower 中单个 `OnceLock<Binding>`，Binding 持 `Weak<dyn ReplicaRuntime>`、`Weak<Waiters>`、port；泛型 `E: EngineSource + Send + Sync + 'static` 直接实现私有对象安全接口，可用既有 Arc allocation 的 Weak unsizing，避免为 adapter 再分配 Box/Arc。`start(self: Arc<Self>, …)` 应把 upgrade 得到的强拥有权直接移入原 worker，而不是再 clone 一份。

结构上可消除两个回调 Box、一份重复 backend Weak 和一个 OnceLock 状态槽。Weak trait object 是胖指针，内联 Binding 布局与析构元数据成本仍存在；不能把“少一个槽”换算成未经验证的固定字节数，也不能从源码结构宣布吞吐/P99 零影响。

普通 `active/stale/permits` 路径不应变化。角色操作与启动仍可各保留一层冷路径动态分派；在具体 E 的 start 实现中，`with_engine` 必须像父版一样一次包住整个 receive/reconnect loop，不能移成每批数据的虚调用，不能额外要求借用 `View<'a>` 为 Send/Sync 或让它逃出 source 生命周期。replication-only 构建也必须正确导入 Weak；既有 `follower.service` 保持独立。

## 优先反例与共同 oracle 门

1. **role 与 start 之间源销毁。** role 临时 upgrade 的 Arc 必须在回调结束时释放。令真实源的 set-role 阻塞，外部丢弃最后强引用，再放行：旧源在 role 返回后销毁，start 独立 upgrade 应失败为 `NotConnected`，upstream/active 回滚；因源已死，回滚 set-role 是无操作。跨两阶段缓存一个 Arc 会改变此结果。
2. **仅 Waiters 销毁。** 保留 follower 与 backend，丢弃原 Waiters。不能被初始化 binding 保活；configure(Some) 仍先 role(true)，再因 shared Weak upgrade 失败而 role(false)。service 的 Weak 不能替代初始化捕获的 shared。
3. **弱引用失效不等于未绑定。** 父版 check_target 只检查 start 是否安装；binding 存在但源已死时，check_target(Some) 仍允许，configure 才报告 `NotConnected`。源死后重新 initialize 新源仍应得到原 duplicate 错误，不能清槽重绑。
4. **初始化竞争。** 父版只有 set_role.set 的赢家能继续到 start.set；没有不同 initializer 混装 backend/shared/port 的合法生产结果。并发来源 A/B 的共同 oracle 应验证一个原子赢家及完整三元组一致，失败者维持 `replication role already configured`。非 atomic engine 的初始化在未绑定或已绑定状态均为外层 Ok/no-op。
5. **锁序和回滚。** role setter 在 metadata mutex 外、apply guard 内执行；保持旧 metadata 可读，随后发布新 epoch/upstream/active，再启动 worker。失败保留原 rollback 次序。原 metadata 可达性、已获准写入与 REPLICAOF/EXEC 的顺序断言不可弱化。
6. **真实 worker 的拥有权。** 不走 test transport shortcut 的 oracle 应实际完成握手与重连，确认 source view 只建立一次整循环作用域；显式 configure(None) 后旧 epoch/socket 被撤销，worker 完成，再验证 source/shared 最后拥有权释放。inactive binding 的弱持有和 active worker 的强持有必须分别检验。

若用 `OnceLock::set` 先构造完整 Binding，失败 initializer 会额外增减 shared Weak，而旧失败者尚未到该步骤。promotion agent 已提出 `get_or_init` 内仅赢家构造 Weak、局部 winner 标志返回 duplicate：这避免失败者的该项额外引用操作，但初始化竞争等待/布局仍不是无需实测的帕累托证明。该初始化闭包应无用户回调和额外分配，非 atomic 判断仍放在外层。

实际构建门至少覆盖完整功能与 replication-only，并使用真实独立 parent/candidate target，保留完整编译身份。test-only allocator（若 root 已授权）只证明固定绑定分配次数，不替代真实服务性能；不得改变生产 allocator。Source 的借用 View 可特意设为 !Send 来防止增加错误约束。

## 新绑定不能消除的旧活动线程关闭边界

在上述基准中，`initialize` 的 receiver worker 强持 db/shared；`backend.with_engine` 包住整个循环，退出条件仅比较 follower epoch。receive 本身没有 `shared.shutdown.stopped()` 判断。[R1]

成功 SHUTDOWN 的链条是 `Shutdown::finish` 设置 STOPPED/stopped，再调用 `clients.shutdown_close`。该函数仅设置 client.closed 并 wake；`Record::wake` 只投递 reactor notification，并不 shutdown socket。receive 没有无条件检查 record.closed 的退出门；若进入 blocked wait，`Session::poll_wait` 确会因 closed 返回错误，但这只结束当前 receive，外层仍按未变 epoch 重试。shutdown 调用的 `failover.abort` 只有已经存在 SWITCHING attempt 才 configure(None)；普通已配置副本不满足该条件。[R2、R3]

`reactor::run` 看到 stopped 即返回；`reactor::serve` 直接返回 with_engine/run 的结果。admission 入口只 join I/O workers，没有显式撤 receiver epoch。`runtime::bind` 在 cluster.start 失败时有 configure(None) 补偿，但正常 serve 返回没有同等调用。[R4]

因此源码允许一个进程内场景：库 run/serve 已返回，调用者却继续运行，已配置的 receiver 仍强保活 source/Waiters。即使 socket 因其他原因失败，外层在相同 epoch 下仍会重连，而不是释放 source。CLI main 紧接着退出整个进程会掩盖这个边界；本文没有把它称作已实测线上泄漏，也没有推断 run 的外部使用承诺。**这是父版已有行为，不是 Weak<dyn> 新引入，更不能宣称私有绑定消灭全部活动资源。**

### 给 A/D 的最小反例设计（未执行）

- 使用自有 loopback upstream；可以只接收 PING 后保持静默，使 receiver 已拥有 socket、尚未注册上游 client。由真实普通连接发 REPLICAOF 启动它，再发 SHUTDOWN NOSAVE NOW，等待真实 reactor/public-run 调用返回；保持宿主进程存活。
- 在内部等价 oracle 中只保留 source/shared Weak 和 drop witness；观察返回后它们仍能升级及 receiver 未退出。另可用拒连端口说明没有任何上游 client 可供 shutdown_close 关闭，outer loop 仍按原 epoch 重试。不要拿测试观察用的临时强引用本身阻止 drop。
- 失败清理应显式 configure(None)，关闭自有 upstream，并等待 worker/source 退出；或在有硬截止的子进程中整体回收。此实验用于旧共享生命周期界限，不应作为本私有绑定必须修复的共同门。

修复若需要 shared runtime close hook、worker 撤销/等待，应交 A/D 协调。不能简单把 configure(None) 塞入 Shutdown.finish：它带有存储角色/expiry 转换、apply 锁和阻塞语义，需要与关闭准入、在途复制、最后持久化边界共同安排。当前私有 Binding 不保存 JoinHandle，沿用原 detached worker 生命周期；本轮不修改该接口或 Shutdown。

## 冻结源码链接

- **R1**：[follower.rs：initialize、configure_inner、receive](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/replication/follower.rs)；[EngineSource/View 生命周期](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/engine.rs)。
- **R2**：[Shutdown::finish/bind](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/shutdown.rs)；[Failover::abort](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/replication/failover.rs)。
- **R3**：[Registry::shutdown_close/admit_replication](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/client/pause.rs)；[Record::wake/kill](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/client.rs)；[Session::poll_wait](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/session.rs)。
- **R4**：[reactor::serve/run](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/reactor.rs)；[admission::serve](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/admission.rs)；[runtime::bind](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/runtime.rs)。
