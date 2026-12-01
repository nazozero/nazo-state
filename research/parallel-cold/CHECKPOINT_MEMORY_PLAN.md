# 有界追加：checkpoint 的临时内存

状态：独立预注册；准备阶段不启动测量。仅在既有 ordinary-memory/cold-final 回执审计完成，并取得共享 timing flock 后执行。

## 具体问题与授权范围

静态检查已经确认 S3 在 `durable.rs:326` 的完整 snapshot Vec 仍活着时，`parallel_journal.rs:245–252` 又为 control header + snapshot 分配并复制一份完整 Vec；Store live values 同时保留。当前 144 过程 cold-final 只测了 open/memory，无法排除 checkpoint 的这份临时成本。

追加仅量化这个具体剩余风险，不产生新的持久化候选，不改 Rust、生产代码或主实验，不作为热路径性能获胜依据。

| 项目 | 预注册约束 |
|---|---|
| 输入 | cold-final 已准备的 `p64-n4096-snapshot`、`p4096-n4096-snapshot` |
| 版本 | 同一 cold-final serial / parallel ELF 与原 build receipts |
| 配置 | 复用输入 configuration：1024 live keys、4096 已 ACK 更新、4 callers、256 shards；不另造版本或历史 |
| 观察 | `phase=checkpoint`，memory sampling；每种 payload × 两版本 × 3 新进程，共 **12 次** |
| 输入隔离 | 每次在新 results/checkpoint-memory 子目录复制对应 prepared image；复制与 prerequisite open 不属于 checkpoint 计时 |
| cache | 原 helper 的 warm 文件预读；不清系统缓存 |
| 并发 | 整个有界 12 进程窗口独占 `/tmp/nazo-state-round5-timing.lock`，复制、预读、相邻 base/S3 配对及验证均在锁内；不与其它 benchmark 并行 |
| 顺序 | 六个 `(rep,payload)` block 用固定 order seed 490171 打乱；rep 0/2 serial→parallel，rep 1 parallel→serial |
| 完整性 | 精确 full-value oracle、相同 ACK 数、相同 live key 数、同 prepared 最终摘要；失败保留目录，不自动重跑 |

机器可核对的 `checkpoint-memory-plan.json` 在任何测量开始前固定：实际 ELF/build receipt、prepared receipt、原 cold plan/audit、helper 和新增 runner 的 SHA-256，精确配置、顺序和输出路径。默认调用只保存计划；执行需要 `--execute` 且计划完全相同。第一次尝试以独占创建的 marker 固定，拒绝覆盖已有尝试。

## 内存解释

保留所有 `smaps_rollup`/`status` 原始样本、实际采样间隔、VmHWM before/after、PSS before/peak/after。沿用 nominal 1 ms sampler，不声称得到精确瞬时 PSS 峰值。

helper 中原名 `rss_resident_after_open_kib` / `pss_resident_after_open_kib` 仅为历史字段名；本追加的 ready/done phase 均为 checkpoint。派生结果明确命名为 `*_resident_after_phase_kib`，不将其解释成 open 观测。

VmHWM 已包含启动和 prerequisite open。`after - before` 只是该阶段超过既往高水位的增量，并非阶段独占内存或精确额外分配。PSS peak−before 同样受采样、分配器复用和此前 open 保留页影响。源码证明存在完整复制；RSS/PSS 未升高不能反证这份复制不存在。

报告每个 rep 的原始值、serial/parallel 配对峰值比、绝对 KiB 差及 before/after。checkpoint 的 memory-pass wall time只保留为采样干扰诊断，不替代 cold-final 的无 sampler checkpoint 时间。不会增加 payload、keys、版本、history 或重复已有 144 个进程。
