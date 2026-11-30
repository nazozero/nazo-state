# S2：一次有停止规则的最小批次实验

本计划在创建 S2 worktree、构建或查看任何 S2 性能结果之前登记。

## 动机与唯一变量

S1 已释放单 WAL 的同步并发，但原 acceptance 三轮 4 callers / 4 KiB 的
candidate/base 吞吐中位比约 0.978，CPU/op 中位比约 1.168。同 ELF 的独立
instrumented pass 显示平均在途 sync 约 0.92 → 2.07、sync/op 约 0.413 → 0.658。
这些证据支持“并发已经发生，批次摊销损失值得单独检验”，不支持继续无上限拆分批次。
原始来源保留在 `evidence/screen-epoch-v1` 与 `evidence/sync-diagnostic-v1`。

S2 只做这一个候选，不扫描阈值：

```rust
!state.sealed
    && !state.pending.is_empty()
    && (state.active == 0 || (state.active == 1 && state.pending.len() >= 2))
    && let Some(journal) = state.journal.take()
```

`release_writer` 只 `notify_one` 下一位可能的 writer；完成、失败和 unwind 仍
`notify_all`。没有新增状态、计时器、线程、帧格式、分区或事务协议。首个 batch 不等
凑数；只有额外并行 batch 至少包含两个 pending 请求。在途 batch 最多两个。

所有 ACK 仍等待该 epoch 已准入成员全部报告成功；first result 关闭准入，错误或
panic 全局 fail-stop。不能用“本线程 sync 成功”代替共享 errseq 结果收齐。已准入
write 阶段成员仍须完成，完成前缀只到 written_through，pending 不提前完成。

这个门**不保证** sync/op ≤ 0.50：可能出现首批一个、次批两个请求的 epoch。
因此批次改善必须以实际诊断证据证实，不能由 active 上限直接推断。单个 pending
在 active 归零后立即有资格推进，不需要未来请求到来。

## 隔离与身份

基于固定 `af3f425c13d345e168eddb91dec60ee53baee237` 创建独立 worktree
`/workspace/scratch/3dd28f6bb068/nazo-state-epoch-two`。从冻结的 S1 根 worktree
复制 `src/{commit,journal,durable}.rs` 和 `tests/concurrent_durability.rs`，仅做
上述两项生产修改，并加入针对新准入条件活性的有限测试。不改根 worktree 的生产
源码，不改基准载荷、参数或 S1 原始证据。

使用原 PR #63 acceptance closed harness，Rust 1.100.0、release、locked、offline。
独立 target 与 ELF；记录所有生产及 harness 输入哈希、完整源码快照、相对 S1 与
固定 baseline 的 patch、编译参数/环境/编译器、stdout/stderr、返回码和 ELF 哈希。

构建与有限测试持 `/tmp/nazo-state-round5-timing.lock`；screen/observe 使用已有
脚本内部相同锁，不在父进程嵌套该锁。新运行目录分别为：

- `evidence/screen-epoch-two-v1`：36 个原 acceptance 筛选进程。
- `evidence/sync-epoch-two-v1`：8 个同 ELF 诊断进程。
- `evidence/build-epoch-two-v1`：构建、测试、源码与身份收据。

## 预注册判据

主比较均为同 repetition 的 S2 / 固定 baseline，先逐重复求比值再求中位数；
throughput pass 与 latency pass 不合并。instrumented 吞吐不替换正式性能结果。

| 门 | 判据 |
| --- | --- |
| 完整性与正确性 | 构建及新准入活性测试成功；36 screen 与 8 diagnostic 进程全部完成，原 harness live/reopen oracle 全部通过；所有身份一致。 |
| 4 callers / 4 KiB 吞吐 | throughput pass 三轮全部比 baseline 快，配对比值中位数 ≥ 1.10。 |
| 4 callers / 4 KiB CPU | throughput pass 配对 process CPU/op 比值中位数 ≤ 1.05。 |
| 1 caller / 64 B 保护 | throughput pass 配对吞吐比值中位数 ≥ 0.95，process CPU/op 比值中位数 ≤ 1.05。 |
| 批次机制 | 三轮诊断 S2 的 sync/op 中位数 ≤ 0.50，并且平均在途 sync 的三轮中位数 > 1.0。 |

延迟 pass 的 P95/P99、RSS/PSS 与每轮原始值全部报告，不用不合格的 P99.9 代替。
筛选过门仅表示值得后续完整验证，不能直接称为可吸收性能改进；它不是完整 P99.9
或故障恢复验收。

**任何一门不满足，就拒绝 S2 并停止此轮批次调参。** 不将阈值改为 3/4，不改计时
长度，不挑选最好重复，不重试或覆盖失败 ID，不为 S2 启动大矩阵。普通失败或超时
保留原目录、父进程输出与已完成收据；历史脚本 timeout 的收据缺口明确注明。预估
约八分钟；锁等待或设备慢可能更久，以实际完成和原始失败为准，不截断后伪称通过。
