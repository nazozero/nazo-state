# 第八轮恢复入口

本目录属于 Issue #42，分支 `research/42-complete-engine-round8`，Draft PR #52。**135 项 native 与 564 项 external 固定观察均已完成**，两类原始证据独立保留。结论与逐项边界以 [REPORT.zh_CN.md](REPORT.zh_CN.md) 和 [DECISIONS.md](DECISIONS.md) 为准。生产候选没有合入 main；不应把“研究包完整”解读为通用默认采用通过。

## 身份优先

- Baseline/main 控制：`306d40af3cbf2fa591ddc7735064078ce2000903`。
- 本轮父源码 F7：`ac8f72426d1563c524b933df5c50b9980f461033`。已完成的 F7 450+108 观察保持原身份，不重跑或迁移成绩。
- 当前 `src/store.rs` SHA-256：`7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`。
- 正式 external ELF：`eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4`，包含 Baseline / F7 / 候选 / Kevy 公共路径及 RESP clients。
- Native ELF：`3d71f4edf0541d5d1a3c071d55894af775bc6455fc7dac7852b77a46db267160`。
- 最终 crash helper ELF：`4ffb6d5c655bb9457622c9726ae53703416547c5e549fdc897621312460eb822`。旧 helper 及其结果另有身份，不替换。
- 编译器固定 Rust **1.100.0**，edition **2024**。具体 source/Cargo.lock/flags/ELF 关系以各 build receipt 为准；重新编译得到的文件不能自动当作本次原件。

## 已固定的实验边界

| 证据 | 入口 | 完成与异常的处理 |
|---|---|---|
| 真实分配 / Drop census | [census/README.md](census/README.md) | 初版 lazy-min4 删除字节回退保留；最终 reserve_exact 的 24 行及 12 个慢 Drop 检查独立保留 |
| Native 完整路径与生命周期 | [native/README.md](native/README.md) | 135 项完整、1 个 ENOSPC 截断；前 46 项未重跑，只恢复未完成项与原剩余计划 |
| External 最终资格 | [bench/qualification-final.json](bench/qualification-final.json) | 64 项通过；LOADING 缺陷、旧资格源码和旧 ELF 身份另存，不混作正式结果 |
| External 固定计划 | [bench/RUNNER_REVIEW.md](bench/RUNNER_REVIEW.md) | 360 primary、36 maintenance、72 tuning、48 pipeline、48 durable；只读取各 suite 完成收据判断完成数 |
| 崩溃 ACK 下界 | [crash/LINT_REBIND.md](crash/LINT_REBIND.md) | 最终 12/12、17,487 ACK；旧 12/12 与 lint 修正分别保留，不声称物理断电保证 |
| CPU 与指令证据 | [SOURCE_PROFILE_REVIEW.md](audit/SOURCE_PROFILE_REVIEW.md) · [FORMAL_ELF_REVIEW.md](audit/FORMAL_ELF_REVIEW.md) | 不同主机/driver/ELF 分开，保留零样本探针与 perf 警告；硬件 PMU、off-CPU 因果未证明 |
| 最新 P/Q 等交接 | [LATEST_HANDOFF_REVIEW.md](audit/LATEST_HANDOFF_REVIEW.md) | 采用固定截止时点与逐字节源；计划、作者声明、独立复算和 F 已测源码明确分开 |

## 只读复核

以下命令读取已保存的观察，不运行引擎；输出放到临时路径，不覆盖历史数字审查。当前保存原二进制的环境可使用 `--require-binaries`。其他环境可先省略该参数进行 source/receipt/arithmetic 审查；实际 ELF 是否可读取，会分别写进结果，不能将缺失原件说成已核验。

```bash
taskset -c 8 python3 research/42-complete-engine-round8/audit/verify_external.py --output /tmp/nazo-round8-recheck.json --require-binaries
```

该命令默认核对五个 suite，若任何一个仍不完整或输入身份不匹配会失败。只有 `complete_five_suite_campaign=true` 且 564 项完整时，才能把它称作完整固定矩阵。各 suite 的 JSONL.gz 是原始记录；Markdown 是可读派生物，不能替代原始直方图、样本门槛和每轮比值。

原始 ELF 与原始 CI artifact 的归档身份见 [最终完整性清单](audit/FINAL_INTEGRITY.json) 及其所列归档收据。对下载原件先核验 SHA-256；不得重新编译后将新文件放进旧身份。

最终 external 复算快照为 `2026-11-29T18:12:13Z`，`accepted=true`、`complete_five_suite_campaign=true`，276 个 HDR 中274个P99.9合格。最新公开交接的最终切面为 `2026-11-29T18:14:14Z`：P `1704eff…`、Q `f9f2b2a…`（其组合测量源仍77c844d）、TTL `e22c170…`、D `fea801e…`，详见 [最终刷新](audit/FINAL_CHECKPOINT_REFRESH.json)。不要用旧 Issue 公告替代更新的固定 PR/补丁身份。

## 如需开发新的已定位修正

建立独立 worktree 或分支，保留当前 source/ELF 和所有正反结果。使用 `cargo +1.100.0`；所有构建和测量都接入同一 `/tmp/nazo-state-round5-timing.lock`，不删除或替换锁 inode。同步数据库放在真实 workspace ext4，不能使用 tmpfs `/tmp` 冒充持久化设备。先完成具体正确性/失败语义与源绑定，再声明新的有限完整路径计划。

不得再次启动已完成的 native `run.py` / `resume.py` 或任何已完成 external suite 来替换其慢值。一次不完整或 unavailable attempt 保留原状态；P 的旧非独占前缀不能与后续持锁结果混成采用统计。保持全部不利行、低样本 P99.9 与 VmHWM 异常。

本研究没有无期限运行的监控或后台研究任务。读取本恢复入口不应自动触发新算法搜索、重编译或重复测量；先检查最后完成收据和截止后的新固定交接。
