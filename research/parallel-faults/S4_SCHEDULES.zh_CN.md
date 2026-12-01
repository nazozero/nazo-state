# S4 合批准入的故障调度

这些模式只用于正确性验证。测试 actor、真实文件与 LD_PRELOAD 控制器延续 S3；S3 的 `reverse`、`error-race` 以及五种通用 I/O 故障模式继续保留，默认模式列表不变。S4 必须显式传入新增模式，不能把 S3 两调用者的独立进展能力换名成另一项通过结果。

## 新增的四个模式

| 模式 | A 的返回 | A 被扣住时的 B/C | 释放后与恢复 oracle |
|---|---|---|---|
| `s4-singleton-release` | 真实同步成功后暂扣，最后返回成功 | 只有 B；B 不能启动第二次同步或 ACK | 不再添加请求，A 返回后 B 必须自行完成；重开 A/B 均为新值 |
| `s4-singleton-error` | 真实同步成功后暂扣，最后注入 EIO | 只有 B；B 不能启动第二次同步或 ACK | A/B 均返回错误，后续 API fail-stop；重开 A 为新值、B 仍为旧值 |
| `s4-batch-reverse` | 真实同步成功后暂扣，最后返回成功 | 先确认 B 等待，再加入独立的 C；B/C 必须共用一次同步并各自 ACK | 只在观察到两个 ACK 后释放 A；重开 A/B/C 均为新值 |
| `s4-batch-error` | 真实同步成功后暂扣，最后注入 EIO | 同上；B/C 均须先 ACK | A 报错后 fail-stop，已 ACK 的 B/C 不被追溯否定；重开 A/B/C 均为新值 |

A、B、C 的路由不是根据键名推测。actor 先持有 A（以及选 C 时的 A/B）对应的实际写分片，再证明候选键的读取能在这些写锁释放前完成。超时只能导致重试候选，不能将同分片误判为独立。

B 的 callback 向一个初始为空且容量为 1 的通道发送线程 ID，然后立即返回，actor 在 `/proc/self/task/<tid>/wchan` 观察其 futex 等待，并检查没有第二次同步、B 的 API 结果或 A 的 release。该文件保留为 `b-pending-futex.txt`。这是受控调度中的内核等待见证，不是生产 pending 队列的直接读取；它不识别某个 Rust Condvar 地址。没有可用 Linux procfs/wchan 时测试不能被认定通过，也没有固定 sleep 的替代路径。static admission 条件与端到端同步/ACK marker 共同约束结论。

所有同步 marker 都在真实 `fdatasync` 成功之后产生。`second-sync-before-release` 与 `second-sync-after-release` 记录相对于控制器释放 A 的先后；`extra-sync-complete` 会使 S4 模式失败，避免两个独立同步被误称为一次 B/C 合批。A 本身的真实同步已经完成，暂扣的是返回。因此这些模式验证错误发布、完成区间、准入和 ACK/recovery 关系；不模拟设备缓存丢失、物理 EIO 或断电。

## 允许运行后的命令

本说明与测试代码准备时尚未执行编译或测试；先服从 root 的测量调度。运行器本身会取得 `/tmp/nazo-state-round5-timing.lock`，再编译 interposer 和启动各模式。不要在外部再次持有同一把锁启动运行器。

在 S4 worktree 中构建测试二进制：

```sh
env CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo \
    RUSTUP_HOME=/workspace/scratch/f24e11454917/toolchain/rustup \
    CARGO_TARGET_DIR=/workspace/scratch/5c0e8ea9238d/target-s4-correctness \
    flock /tmp/nazo-state-round5-timing.lock \
    /workspace/scratch/f24e11454917/toolchain/cargo/bin/cargo +1.100.0 \
    test --all-features --test parallel_durability --no-run --message-format=json
```

将 `compiler-artifact` 中 target 名称为 `parallel_durability` 的 `executable` 绝对路径赋给 `S4_ACTOR`，使用新的输出目录：

```sh
python3 research/parallel-faults/run.py \
    --binary "$S4_ACTOR" \
    --out /workspace/scratch/5c0e8ea9238d/results/s4-admission-faults \
    --modes s4-singleton-release,s4-singleton-error,s4-batch-reverse,s4-batch-error,write-short,write-eintr,write-zero,write-eio,sync-eio
```

新 receipt 保留 release 的原因、独立 ACK 参与者、futex 见证以及第二次同步相对 release 的位置。二进制、actor 源码、C 控制器、Python 运行器和编译后的 preload 各自有 SHA-256。保留 S3 原结果及源码身份；S4 的独立 ACK 结论应明确包含「至少两个独立 pending」这个准入前提。

control rollback 负控测试 `older_valid_control_is_rejected_after_newer_lane_cleanup` 已位于 root 的 `nazo-state/tests/parallel_checkpoint_edges.rs`，也随 worktree 进入 S4 的同名文件；不只存在于审查者的私有目录。
