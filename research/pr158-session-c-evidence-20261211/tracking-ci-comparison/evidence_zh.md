# 会话 C：tracking completion 新共同 oracle 的 CI 对照核验

核验时间：2026-12-11T18:32:20+08:00。本次仅审查精确 Git blob 与原始 CI 日志，未构建、重跑测试、启动服务或取得实验锁。

## 结论及来源

**新增 14 项：父版 13 过、1 失败；候选 14 过。** 父版唯一失败是 `previously_tracking=false` 的真实 Hub mutex 等待断言。helper 释放锁、join 工作线程后才触发普通断言；Cargo 退出 101。两边 source manifest 都通过，失败原因并非源码哈希不匹配。

| 对象 | 精确提交 | correctness run / job | 原始日志 |
|---|---|---|---|
| 共同父版 | `4089708b5a3a114181e3151c6bb307414c7e2b89` | [48761290929 / 149901601613](https://github.com/nazozero/nazo-state/actions/runs/48761290929/job/149901601613) | `../tracking-ci-parent-4089708/correctness.log` |
| 候选 | `9e426c48db70d85ffaf9a74dccb7d412cedb6b8c` | [48758088897 / 149890620363](https://github.com/nazozero/nazo-state/actions/runs/48758088897/job/149890620363) | `../tracking-ci-candidate-9e426c48/correctness.log` |

候选直接父提交即上述父版。双方原日志 L110 各自打印完整 SHA，依赖审计 artifact 名也印证 run 编号；job ID 来自根会话提供的 CI 身份，不单独编码在原日志正文中。

共同文件 [`crates/nazo-state-server/src/client/tracking/completion_tests.rs`](https://github.com/nazozero/nazo-state/blob/9e426c48db70d85ffaf9a74dccb7d412cedb6b8c/crates/nazo-state-server/src/client/tracking/completion_tests.rs) 共 495 行、14 项，从两个精确提交读取的字节完全相同。Git blob：`e8bc9bc1140aa5551aebd2d289ebf3399181550a`；SHA-256：**`78ef084e4d7a477e2874d17f1c1d68b8ca47c5e4259f4a81ef0f65091186e3bc`**。双方 workflow 也逐字节相同，实际命令是 `cargo +1.100.0 test --workspace --all-features --locked`（workflow L45、双方日志 L2730），运行真实 service libtest，未替换 Hub/Record。

## 14 项逐名核对

命名空间均为 `client::tracking::completion_tests`。源码行号来自上述固定文件；L 为原始 `correctness.log` 的一基行号。

| 测试函数 | 源码行 | 父版状态 / 日志行 | 候选状态 / 日志行 |
|---|---:|---|---|
| `completion_inactive_record_skips_another_clients_locked_hub` | 61 | FAILED / L3658 | ok / L3533 |
| `completion_inactive_hub_missing_and_expired_trackers_are_noops` | 96 | ok / L3532 | ok / L3532 |
| `completion_client_and_multi_contexts_preserve_the_choice_without_locking` | 107 | ok / L3525 | ok / L3525 |
| `completion_eligible_record_uses_the_hub_lock_and_consumes_the_choice` | 122 | ok / L3657 | ok / L3581 |
| `completion_closed_flag_does_not_replace_registration_eligibility` | 131 | ok / L3527 | ok / L3527 |
| `completion_observes_only_published_atomic_configuration` | 145 | ok / L3534 | ok / L3534 |
| `completion_client_commands_and_client_errors_preserve_one_shot_choice` | 254 | ok / L3526 | ok / L3526 |
| `completion_ordinary_commands_and_errors_consume_one_shot_choice` | 283 | ok / L3535 | ok / L3535 |
| `completion_consecutive_reads_have_exactly_one_choice_override` | 309 | ok / L3528 | ok / L3528 |
| `completion_exec_applies_choice_to_all_children_and_consumes_it_once` | 327 | ok / L3530 | ok / L3530 |
| `completion_exec_publishes_staged_on_off_and_mode_changes_before_finishing` | 360 | ok / L3531 | ok / L3531 |
| `completion_watch_abort_poisoned_exec_and_discard_consume_prior_choice` | 400 | ok / L3538 | ok / L3538 |
| `completion_script_consumes_choice_after_nested_reads_before_next_command` | 438 | ok / L3537 | ok / L3545 |
| `completion_reset_and_connection_close_remove_tracking_state` | 464 | ok / L3536 | ok / L3537 |

完整 service libtest：父日志 L3671 为 **136 passed / 1 failed / 1 ignored**；候选 L3660 为 **137 passed / 0 failed / 1 ignored**。唯一 ignored 是既有 `native_io::linux::ring::tests::readiness_rearm_cancel_and_slot_reuse`，依赖可用 io_uring 内核；新增 14 项无 ignored。

## 失败因果与观测边界

父日志 L3664 定位 `completion_tests.rs:88:9`；L3665 原文：

```text
inactive record waited for another client's Hub mutex; previously_tracking=false
```

helper 源码 L33 持有真实 Hub mutex，L36–39 启动线程调用生产 completion，L41–43 用 ready channel 与一秒 `recv_timeout` 作有界观测。**L47 先 `drop(guard)`、L48 再 `worker.join()`，随后才返回到 L88 的失败断言**。日志 L3671 正常输出 libtest 汇总，L3674 明确退出 101。这是测试内的有界锁等待观测，不是 CI 进程超时，也未因持锁 panic 泄漏工作线程。观测窗不用于推断吞吐或线程调度时延。

L62 按 `[false, true]` 循环；父版在首轮 false 失败，**未执行**曾开启 tracking 再 OFF、仍有旧 key slot 的 true 分支。候选通过表示两轮均完成。源码 L122–127 的 eligible 正控制双方均通过：真正需要 completion 的连接仍等待 Hub 锁，释放后消耗 CACHING。其余 13 项的 CLIENT/MULTI 保留、普通错误消耗、OPTIN/OPTOUT、EXEC 发布/拒绝及 RESET/关闭语义，双方均过。

双方日志 L387 开始 source manifest 检查，L398 为 `"passed": true`，L400 为 `"failures": []`。本组是新 4089708 / 9e426c48 证据，与无法恢复的旧“父 7 + Timeout / 候选 8”实验独立。

## 五行生产变更与并发复核

生产 diff 仅在 [`tracking.rs` L1235–1239](https://github.com/nazozero/nazo-state/blob/9e426c48db70d85ffaf9a74dccb7d412cedb6b8c/crates/nazo-state-server/src/client/tracking.rs#L1235) 增加 5 行，另更新 `docs/convergence/source-manifest.json`；oracle 不变。静态审查未发现新增语义阻塞点，依据如下：

- 入口在 L1240 Weak upgrade 之前排除 CLIENT、MULTI 或本连接未 tracking。eligible 调用继续走 `Hub::complete` L627–633 的 mutex 与 CACHING 消耗；没有加入 closed 快退。
- 普通配置 L547 持锁，L548 Release 写标志，L549 修改状态，同一 owner 等 configure 返回才完成命令。原子配置 L540–541 仅写日志；拒绝时 L114–123 丢弃，发布时 L130–139 replay，在 L724 锁内回放 Configure（L774），L794–796 写最终 membership。TCP `lib.rs` L934 结束 tracking scope，L959 才 finish；`session.rs` L418–424 执行 completion。Relaxed 本身不发布 Client 状态，正确性依赖 owner 顺序及仍保留的 Hub 锁。
- `session.rs` L629 保留外层 CLIENT 分类，EXEC/DISCARD L980 取走 transaction，外层完成一次。RESET L644、关闭 L338、replica detach L608 调用 forget；`tracking.rs` L1229 先清标志再移除配置。旧 key slot 可能让全局 enabled 仍 true，所以本连接 eligibility 必须独立判断。`replication/primary.rs` L151–155 的并发退役清理作用于已 detach 的记录，不产生可继续命令的第二个配置 owner。
- [`reactor.rs` L267](https://github.com/nazozero/nazo-state/blob/9e426c48db70d85ffaf9a74dccb7d412cedb6b8c/crates/nazo-state-server/src/reactor.rs#L267) 移走整个 Connection；[`script/work.rs` L43、84、96–101](https://github.com/nazozero/nazo-state/blob/9e426c48db70d85ffaf9a74dccb7d412cedb6b8c/crates/nazo-state-server/src/script/work.rs#L43) 通过 mpsc 交给 Lua worker。worker L110 执行，L120–125 持 Completions mutex 归还整个连接；reactor L84 经该锁的 take（work.rs L38）回收，L87 检查原槽为空。交接建立 happens-before，下一 owner 可安全使用 Relaxed eligibility。此处是源码级并发论证；新增 EVAL_RO oracle 使用 EmbeddedCommands，不能单独当作真实 worker 往返实测。

以上源码行全部绑定候选精确提交；`summary.json` 保存完整路径与锚点。

## 父版失败后未运行的门

父版 workspace Cargo 命令在 service libtest 处退出，后续 service main、集成测试（包括 `client_tracking`、`lua_runtime`、`tcp` 等）及 workspace doc-tests 本次未执行。候选随后执行它们，不把候选覆盖算作父版覆盖。

父版也未运行之后五道 capability 门（禁 Sentinel、Vector、TimeSeries、Probabilistic、合并 reduced）及 acceptance tools。候选对应 group 行为 L3915、3937、3966、4031、4060、4136；acceptance Python L4323 记 11 tests、L4325 为 OK。父版 L3675 的 artifact upload 由 `if: always()` 执行，不代表后续门已过。

对照只覆盖这两份 correctness job 日志，不代表独立 optimized-correctness、release-correctness、native-service job 已核验，也不证明性能或完整持久化故障矩阵。两次 harness 的 1.06s / 1.21s 含有意锁等待，不能用于吞吐/P99 比较。

## 原始文件指纹

- 父日志 SHA-256：`0f3194c749b43e96eadb6456f99173df3feb72b7c0d1ec1659d42320cb7648fe`；3769 行。
- 候选日志 SHA-256：`9b81a625eb45c9b5aadddcc44a82f14162e324af96a737cfca12bfdff7c90abc`；4420 行。
- 共同 workflow SHA-256：`534ba7af7ec96c7e7c6d4da9cd873eaf49336f92f0a7c822a968c0f18ea7ec23`。
