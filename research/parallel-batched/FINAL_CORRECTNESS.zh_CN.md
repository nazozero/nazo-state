# S3 / S4 最终正确性验证

日期：2026-12-01。所有预定的六个阶段均已实际执行，首次执行均退出 0；没有失败后重跑，没有额外性能实验。S3 的单请求独立 ACK 与 S4 的合批准入限制分别保留，不合并成同一种能力结论。

原始证据位于工作区 `results/final-correctness/`，故障结果分别位于 `results/faults-final-s3/` 和 `results/faults-final-s4/`。`final-correctness/summary.json` 由仅读取既有结果的 `summarize.py` 生成，核对 receipt、日志摘要、源码快照与冻结 ELF；该审计不启动引擎或重跑测试。

## 1. 已完成的门

| 阶段 | 实际执行内容 | 结果 |
|---|---|---|
| `01-s3-all` | S3 `cargo test --locked --offline --all-features --message-format=json` | 101 passed，0 failed，7 ignored |
| `02-s3-no-default` | S3 `cargo test --locked --offline --no-default-features --message-format=json` | 42 passed，0 failed，0 ignored |
| `03-s3-clippy` | S3 `cargo clippy --locked --offline --all-targets --all-features -- -D warnings` | 退出 0，无 warning |
| `04-s3-faults` | S3 原定七种真实文件故障调度 | 7 / 7 通过 |
| `05-s4-all` | S4 `cargo test --locked --offline --all-features --message-format=json` | 101 passed，0 failed，7 ignored |
| `06-s4-faults` | S4 四种准入调度及五种写入/同步故障调度 | 9 / 9 通过 |

两次 all-features 的 101 项由 99 项库/集成测试及 2 项 doctest 构成，每次产出 15 个测试可执行文件。无默认 features 的 42 项包含 2 项 doctest。计数来自每次实际 Cargo stdout 的 17 个 harness 汇总，而非把故障模式额外计入 Cargo 的通过数。

七个 ignored 均为专用子进程入口：`crash_group_writer`、`crash_writer_subprocess`、`crash_writer`、`retry_open_after_parent_sync_failure`、`parallel_crash_writer`、`parallel_fault_actor`、`deadline_ack_writer`。相关 process-kill 入口由外层测试调用；`parallel_fault_actor` 在本轮另以七种或九种模式显式调用。`retry_open_after_parent_sync_failure` 属于既有 `tools/acceptance/check_directory_sync.py` 控制器，本轮六阶段没有追加该控制器；其 ignored 状态如实保留，不计为通过。

`parallel_checkpoint_edges` 的六项在 S3 与 S4 均通过，包含最后加入的 `older_valid_control_is_rejected_after_newer_lane_cleanup`。缺失 control、control 退回空头、旧但有效 control 覆盖较新 lane 基准、初始化发布失败、control checkpoint 失败及分步 lane 清理失败均保持原 oracle。测试不只存在于审查者的私有 worktree。

## 2. S3 的七种故障语义

| 模式 | 本次观察与恢复结果 |
|---|---|
| `reverse` | A 的真实同步已完成但暂扣返回；独立 B 成功 ACK 后控制器才释放 A；重开 A/B 都是完整新值 |
| `error-race` | B 已成功 ACK，A 随后收到注入 EIO；后续 API 失败封闭；重开保留 A/B 完整新值，不追溯撤销 B |
| `write-short` | 短写由 `write_all` 完成剩余字节，跨两个实际独立 shard 的整笔事务 ACK；重开两键新值 |
| `write-eintr` | 首次写入 EINTR 后正常重试，整笔事务 ACK；重开两键新值 |
| `write-zero` | 写入返回零导致错误，未 ACK，后续 API 失败封闭；重开两键旧值 |
| `write-eio` | 首次写入只写半段 header，随后注入 EIO；重开修复不完整尾部，两键仍为旧值 |
| `sync-eio` | 完整事务的真实同步成功后注入 EIO，API 返回错误；重开两键均为新值，符合失败结果可能已持久的合同 |

`reverse` 与 `error-race` 均保留 `independent_ack_observed_ns` 先于 `first_sync_released_ns` 的 receipt，以及对应 `first-sync-held` / `release-first` marker。所有值都按完整的非零 4 KiB payload 比较，跨键事务不以仅检查版本前缀代替值核验。

## 3. S4 的九种故障语义

| 模式 | A 被扣住时 | 释放/失败后的实际结果 |
|---|---|---|
| `s4-singleton-release` | B 已进入独立 shard callback 并出现 futex 等待；没有第二次同步，也没有 B ACK | A 返回后，不再加入 C，B 自行完成；第二次同步 marker 只在 release 之后；恢复 A/B 新值 |
| `s4-singleton-error` | 同样没有第二次同步或 B ACK | A 注入 EIO，B 未获准写入即返回错误，没有第二次同步；失败封闭；恢复 A 新值、B 旧值 |
| `s4-batch-reverse` | 先观察单独 B 等待，再加入与 A/B 均实际独立的 C；B/C 共用一次第二 lane 同步并分别 ACK | 控制器观察到两个 ACK 后才释放 A；A 成功；恢复 A/B/C 新值 |
| `s4-batch-error` | 同上，两个 ACK 均发生在 A release 之前 | A 随后 EIO，失败封闭；重开保留 A/B/C 新值，B/C 的 ACK 不受追溯撤销 |
| `write-short` | 单笔跨两个实际独立 shard 的完整事务 | 短写重试成功并 ACK；恢复两键新值 |
| `write-eintr` | 同上 | EINTR 重试成功并 ACK；恢复两键新值 |
| `write-zero` | 同上 | API 错误、失败封闭；恢复两键旧值 |
| `write-eio` | 同上 | 半段 header 后 EIO，失败封闭；修复尾部后两键旧值 |
| `sync-eio` | 同上 | 真实同步后注入错误，失败封闭；恢复两键新值 |

四个 S4 准入模式的 `b-pending-futex.txt` 均实际记录 `wchan=__futex_wait`，没有采用固定 sleep 作为 B 已等待的替代证明。B-only 的 receipt 明确记录零个独立 ACK 参与者；B/C 模式记录 `independent_ack_participants = ["B", "C"]`。B/C 模式均有 `second-sync-before-release`，没有 `second-sync-after-release` 或 `extra-sync-complete`；这约束了一次同步覆盖两个请求，避免把两个额外同步误记成一次合批。

这个内核等待见证不是读取生产 pending 队列，也不直接识别某个 Rust Condvar 地址。结论同时依赖受控调度、实际 shard 独立性探测、静态准入条件和端到端同步/ACK marker。四模式的原始 stdout、wchan、release 原因与恢复结果均在各模式目录保留。

因此 S4 保留的是**满足合批准入之后的独立 ACK**。恰好两个闭环调用者、每人最多一请求在途时，第二 lane 不能启用；B-only 测试正面记录了这个能力损失。没有对 S4 运行旧的双 actor `reverse` / `error-race`，也没有把它们悄悄改成更弱的 oracle。

## 4. 工具链、源码与冻结 ELF

实际工具链为：

- `rustc 1.100.0 (0ef1bc386 2026-11-09)`，完整 commit `0ef1bc386059596dada8fb65b50425aab2ea637a`；
- `cargo 1.100.0 (3acc79c0c 2026-11-05)`；
- host `x86_64-unknown-linux-gnu`，LLVM 23.1.5；
- C interposer 使用 Debian GCC 14.2.0，`-std=c11 -O2 -shared -fPIC -Wall -Wextra -Werror`。

Cargo tests 使用实际日志所示的默认 test profile（unoptimized + debuginfo）。没有把这些正确性执行当作正式吞吐、CPU 或尾延迟数据。

| 固定输入 | 字节数 | SHA-256 |
|---|---:|---|
| `01-s3-all/actor.bin` | 16544288 | `d8b8fa186636e60428e5bcd2d742d0fd03f58b21633128285135ab1d8d9a9b67` |
| `05-s4-all/actor.bin` | 17773480 | `412098233c87a83eb9e31a9506b1a3661b321b22e4edc11d14a4279452c143ba` |

两个 actor 都是从实际 all-features 构建产物按原字节冻结的 ELF，保留执行权限。S3 在后续 no-default 构建前已冻结，S4 在 all-features 阶段结束时自动冻结。后续故障调度直接运行这些副本。`actor-copy.json` 记录原路径、副本路径、大小、权限与哈希；`executables.json` 的历史字段没有被改写为新路径。归档应采用这些副本，避免构建目标同路径被后续编译覆盖。

每阶段均保留：

- `receipt.json`：完整 argv、cwd、相关环境、协调锁、开始/结束时间、退出状态、源码集合摘要与日志摘要；
- `source-identity.json`、`source/`、`source.patch`：逐文件 SHA-256、实际字节与相对 Git HEAD 的变更；
- `toolchain.stdout.txt` / `toolchain.stderr.txt`、`stdout.txt` / `stderr.txt`：完整输出；
- all-features/no-default 的 `executables.json`：实际测试可执行文件路径、features、大小与 SHA-256；
- 使用过的记录器脚本副本，保留参数扩展前后的身份。

故障目录另外保留 interposer 源码身份、实际 `interpose.so` 哈希、编译命令、每个 actor 的合并 stdout/stderr、marker 和 receipt。最终元数据审计确认：所有阶段记录中的生产源文件仍与当前对应 worktree 相同；S3 与 S4 的 `src/`、Cargo 文件及 toolchain 文件之间，唯一不同的是 `src/parallel_commit.rs`。最终验证阶段没有修改生产代码或主 benchmark harness；S4分支随后由主研究流程提交。

## 5. 执行命令与协调锁

原始阶段入口如下；实际展开后的 Cargo / Python argv 和完整环境以各阶段 receipt 为准。输出目录按首次创建保留，没有覆盖重跑。

```sh
python3 results/final-correctness/run_stage.py --source s3 --kind all --label 01-s3-all
python3 results/final-correctness/run_stage.py --source s3 --kind no-default --label 02-s3-no-default
python3 results/final-correctness/run_stage.py --source s3 --kind clippy --label 03-s3-clippy
python3 results/final-correctness/run_stage.py --source s3 --kind faults --label 04-s3-faults \
    --actor-stage 01-s3-all --fault-out /workspace/scratch/5c0e8ea9238d/results/faults-final-s3 \
    --lock /tmp/nazo-state-round5-finalization.lock
python3 results/final-correctness/run_stage.py --source s4 --kind all --label 05-s4-all \
    --lock /tmp/nazo-state-round5-finalization.lock
python3 results/final-correctness/run_stage.py --source s4 --kind faults --label 06-s4-faults \
    --actor-stage 05-s4-all --fault-out /workspace/scratch/5c0e8ea9238d/results/faults-final-s4 \
    --lock /tmp/nazo-state-round5-finalization.lock
```

阶段 01/02/03 使用原 `/tmp/nazo-state-round5-timing.lock`。03 曾长时间等待；尝试取消等待时，工具已返回其真实执行完成且退出 0，因此保留原成功 receipt，没有取消标记，也没有重复创建 03b。

在所有正式性能窗口及专项过程确认结束之后，阶段 04/05/06 改用 `/tmp/nazo-state-round5-finalization.lock` 串行收尾。新增 `--lock` 只改变 correctness runner 的协调参数，默认值仍是原 timing 锁；故障模式、oracle、生产候选和 benchmark 均不变。fault runner 自行取得该锁，外层记录器在启动它之前先释放准备阶段所持的锁，避免嵌套锁死。没有删除旧锁文件或盲杀不可见持有者。锁等待不计入任何已结束性能窗口或引擎指标。

## 6. 证据边界

本轮验证真实文件写入、同步返回、进程终止恢复、完整事务值、checkpoint 边界、准入与独立 ACK。注入 EIO 明确是合成 errno；暂扣发生在真实同步成功之后。因此这些记录不冒充物理 writeback 故障、设备缓存丢失或机器断电实验，也不将一个 API 错误解释为必须回滚到旧状态。

正确性门全部通过，提供的是冻结 S3/S4 候选的合同与行为证据。吞吐、CPU/op、RSS/PSS 与分角色尾延迟的采用判断继续引用各自已经完成的独立性能证据；本报告没有新增性能候选或测量。
