# U9 最终报告独立复核

## 第一阶段：非 checkpoint/profile 的测量与归因章节

复核范围为 `REPORT.zh_CN.md` 的历史 memory 排除、trace 方法、尾部占比、具体请求时间线、新正常 memory 表及环境/可复算边界。未修改结论待填部分、第 6 节或第 8 节；本复核不构成 checkpoint 性能采用决定。

本阶段仅阅读已保存的 source、memory 运行收据、`TRACE_JOINT_REVIEW.md`、`results/trace-joint-review/` 与 compact 证据；没有重新扫描完整 trace CSV、构建或计时。

### 数值与语义核验

- U8 三行 Nazo memory 的 response/queue/service P99 共 9 个值与固定 `SOURCE_AUDIT.md` 及此前独立提取一致。对应源码只执行普通 `Store::read/insert`，无 CP、事务、maintenance、WAL；排除只限这些路径的直接动态贡献，不排除普通单键锁或外部资源影响。
- 新正常 memory 表五引擎、三轮、P99/P99.9 共 30 个值逐项与运行收据一致。15 行均为 parent，错误计数均为零；Redis/Valkey 的 appendonly 均为 no。没有把新环境的改善归功于候选。
- timestamp-only Nazo 三轮的 15 个联合百分比与 compact 审查结果一致。定义为每轮 1,501 条满足 response≥精确 P99 的请求中 `Σcomponent/Σresponse`，不是逐请求百分比平均，也没有跨轮池化。报告已经明确约 83% FIFO 是传播结果，未当作独立根因。
- job 21191 的前序已完成提前量 146.379µs、进入等待提前量 146.028µs、新增等待 15.559833ms、API 16.935µs，以及 21195/21199 的积压/服务值均与保留时间线一致。排除的是该线程在这一首发区段直接等待引擎锁；报告保留其他线程/宿主的间接影响。
- noop job 18989 的新增等待 16.367277ms、服务 0.531µs 与原字段一致。它证明引擎及 CPU-clock probes 并非该类观测的必要条件，不证明旧 U8 异常的唯一首因。
- 六个 CPU-trace/timestamp-only 比率与 `mode-ratios.csv` 一致。它们是调用线程 cohort CPU/调用数的分时比较，不能推导孤立 probe 成本或性能优化。
- 全 trace 2,475,000 行、2,250,000 次测量调用；完整 P99-tail 22,515 条，含必要前序共 33,841 条、1,626,526 gzip bytes，与已完成审查一致。已明确被省略总体的计数/max 是完整审查断言，compact 不能独立证明所有省略行；未把小包称为完整原始 trace。

### 已直接修正的明确表述

1. 将“前请求”明确为同一 worker 的前请求，补上每个 worker 首请求的 P=A 约定。
2. 在 2,250,000 次测量调用中分开说明 noop 900,000 次、实际引擎 1,350,000 次，避免把校准算成引擎操作。
3. 明确三次线程 CPU-clock 采样的位置、墙钟括号及分辨率边界，补充零下界不证明无失调度，并将 CPU 比明确为 cohort CPU/调用数。
4. 将“与 U8 不是相同宿主”的过强表述改为两轮 guest 报告的 CPU 型号/环境不同；底层物理宿主身份未经独立认证。新 cohort 仍不构成候选修复旧异常的证据。

本范围未发现剩余数值错误或因果夸大。checkpoint 正常性能、软件 profile、最终采用结论待相应固定证据完成后另行复核。

## 第二阶段：CP 原始结果与采用资格

已新增独立 [audit_checkpoint.py](audit_checkpoint.py)；在 CPU 8、共享计时锁下读取 30 条原始 CP receipt、冻结 git source、两份 ELF 与构建日志，无重新构建或性能运行。结果见 [CHECKPOINT_RESULTS.md](CHECKPOINT_RESULTS.md) 与 [机器审计](results/checkpoint-independent-review/audit.json)。本阶段尚未编辑根报告的第 6/8 节和结论。

- 30/30 CP 行全部成功，6,120,000 次测量 API 调用。24 项源输入 hash、runner/plan、两 ELF 的 before/after/build/现存文件 hash 及构建日志一致；仅 `src/commit.rs`、`src/durable.rs` 生产源变化。
- 从冻结随机函数和全局 job 序号重建每 worker read/write 数，核验每秒窗口及总计；完整 CP 预定时间表、事件起止/时长/错误、请求与 background 排空吞吐均一致。15 对 candidate/parent 和 12 对 CP/no-CP 的主汇总比率全部相符，没有遗漏反向轮次。
- CP CPU accounting **0/30 合格**，strict 同为 0/30；全部因请求 warmup 跨界，backlog 0.037012–342.749294ms。快照迟到 0.020945–0.851499ms，均不超过既定 1ms；background warmup overhang 全为零。独立复算全矩阵资格是 **23/84**，API calls 13,860,000、logical keys 14,040,156。
- CP aggregate P99.9 资格 30/30，read 子组 24/30，write 子组 0/30。split read 90,000、write 30,000 均不能把 observed P99.9 写成已合格分位；门槛不是置信区间。
- 无新增容差采用结论为 **不采用**。read+CP r0 合格 P99.9 恶化；mixed20+CP r2 aggregate P99/P99.9 及 read/write P99 恶化；split+CP r0 aggregate/write 尾部严重恶化，不能用三轮 read P99 改善覆盖。cohort CPU 增加及完整排空吞吐下降的观察均保留；不能据不合格 process 窗口认证 CPU 中性。

分位原值来自保存的 HDR 结果；本审查验证其计数、报告资格、顺序与主表一致，未从不存在的 CP 每请求原始数据重新计算直方图。CP=0 的大幅 paired 差异也保留，不能将分时 cohort 的全部变化归给候选路径。

## 第三阶段：仅发布包的 trace 复算

`review_trace_modes.py` 增加 `.jsonl` 不存在时读取 `.jsonl.gz` 的 fallback，结果算法不变。在隔离 scratch 目录仅放两份分析脚本、memory/trace/trace-control 三个 gzip ledger 和 15 个 compact run 目录，使用 CPU 8 与共享锁成功执行。

产生的 `TRACE_JOINT_REVIEW.md`、`review.json`、`runs.csv`、`mode-ratios.csv` 四份输出均与原审查 **逐字节相同**；未复制或扫描完整 trace CSV，也未修改原 ledger。仍核验 15 个 compact 包、22,515 条 P99 tail、33,841 条含前序记录。完整输入清单、命令及输出 hash 保存在 [trace-release-package-recheck.json](results/trace-release-package-recheck.json)。

## 最终稿：第 6 节及 F 交接复核，文件冻结

最终只读对照 `REPORT.zh_CN.md` 第 6 节与 `HANDOFF_TO_F.md`，以已经完成的独立审计、CP pair CSV 和全矩阵 summary 为证据，没有新实验、全 trace 扫描或数据修改。

- 两文三轮表的 **72 个数值**逐项与独立配对结果按显示精度精确一致，包括 P95/P99/P99.9、cohort CPU 和完整后台排空吞吐；未使用额外接受容差。
- split r0 的 aggregate P99 **13.049855→358.088703ms**、候选 warmup backlog **342.749294ms** 与 receipt 一致。文案保留 warmup 到达队列影响，既没有把 358ms 全归 CP 锁，也没有把全部尾部归 warmup 或宿主；无 CP mixed20 的反向结果仍明确保留。
- CP 原/严格 CPU 资格 **0/30**、全矩阵 **23/84**、背景 warmup overhang **0** 均一致。仅将原来含混的“按测量事件计数”明确为从首个测量 job/event 的 `wait_until` 返回后到线程结束的区间总和；首次准备/等待不在其中，group commit 可跨 cohort，不能解释成逐请求/逐 event 精确归属。
- 明确 CP aggregate P99.9 资格 **30/30**、read 子组 **24/30**、write 子组 **0/30**；split read 为 90k，未达门槛分项仍只作 observed。样本门槛并非置信区间。
- 总计 **13,860,000 API calls = 1,350,000 noop + 12,510,000 实际引擎调用**，logical keys **14,040,156** 与全 84 行一致。另一个不同范围是 15 项 trace 内 **2,250,000 = 900,000 noop + 1,350,000 实际引擎调用**，报告已分开表述，未混淆这两个 1.35M。

最终审查范围内未发现剩余数字错误、资格夸大或将新环境改善归功于候选的表述；“不采用、不默认合入”与全部重复结果及用户约束一致。本审查负责的分析代码、结果、报告修订和交接修订已冻结，可执行最终 manifest、commit 及发布。
