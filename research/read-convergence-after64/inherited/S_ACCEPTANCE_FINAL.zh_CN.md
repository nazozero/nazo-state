# S 最终研究接收：保留固定生产实现

独立核对完成于 **2026-12-01 04:34:57（Asia/Shanghai）**。
固定生产基线为 PR #63 `af3f425c13d345e168eddb91dec60ee53baee237`。

**接收 S 的研究证据、故障恢复 oracle、方法修正与负结果；不采用 S1 或 S2
的生产改动。** S 的新 `F_HANDOFF.zh_CN.md` 和 README 已明确给出相同决定。
本轮等待的24进程合格长尾计划现已全部完成，并经独立只读审计；完整性更新
不改变此前的性能接收结论。

S 已正式冻结并发布，身份对齐完成：

- 固定提交 [`83c20d4ec35ec9aa86bb55a57e8fddd558936b3b`](https://github.com/nazozero/nazo-state/commit/83c20d4ec35ec9aa86bb55a57e8fddd558936b3b)，唯一parent为af3。
- 远端分支 `research/49-sync-concurrency-20261201` 与本地HEAD一致；[Draft PR #65](https://github.com/nazozero/nazo-state/pull/65) 的head为83c20、base为af3，未合并。
- tree为 `cfee5e0a5fa4d8316325bbe70c6a622f33ed42c7`；工作树clean，238项source manifest检查通过。
- 三个持久化生产文件与此前实测S1哈希相同；store/lib、根依赖、工具链和原acceptance未变。
- [固定F交接](https://github.com/nazozero/nazo-state/blob/83c20d4ec35ec9aa86bb55a57e8fddd558936b3b/research/persistence-sync-concurrency/F_HANDOFF.zh_CN.md)、[完整研究报告](https://github.com/nazozero/nazo-state/blob/83c20d4ec35ec9aa86bb55a57e8fddd558936b3b/research/persistence-sync-concurrency/README.md)、[长尾结果](https://github.com/nazozero/nazo-state/blob/83c20d4ec35ec9aa86bb55a57e8fddd558936b3b/research/persistence-sync-concurrency/TAIL_RESULTS.zh_CN.md)均保留“不采用S1/S2、生产保持af3”的决定。

最终发布核对记录在 `S_PUBLICATION.json`。这是已发布的独立研究交付；接收其
有效成果不意味着合并研究分支的生产patch。

## 1. S1 与 S2 的停止依据

S1 保留单 WAL、完整事务帧和原恢复格式，只将写入与同步阶段拆开，并用
draining epoch 收齐已准入批次的结果后才确认。短追加临界区不授权任何调用者
在共享 writeback 错误尚未分类时提前 ACK。当前候选源身份与先前实测三文件一致；
核心内存表、默认 RandomState、事务声明键与分片保护、TTL和根依赖未改变。

S1 的原3秒定时闭环主目标（四调用者、4 KiB）相对固定基线吞吐中位
**0.978158×**、CPU/op **1.167689×**；CPU三轮均增加。192进程固定工作量矩阵
完整，但四线程基线的退出drain中位34.773%，不能把其局部吞吐改善当作恒定
四调用者的稳态确认。多线程CPU和部分混合写P99反例仍然存在。

S2只做一次预登记批次调整，不扫描阈值。36个原acceptance筛查和8个同ELF
同步诊断全部完成、身份和完整值oracle有效，但三项事前门失败：

| S2 / 固定基线 | 结果 | 事前门 |
|---|---|---|
| 四调用者、4 KiB吞吐 | 0.895178×，三轮0.731244—0.931738，0/3有利 | 三轮均提高且中位≥1.10，失败 |
| 同格CPU/op | 1.616073×，三轮1.240036—1.832076，3/3退化 | 中位≤1.05，失败 |
| 同格sync/op | 0.559283，范围0.550611—0.569307 | 中位≤0.50，失败 |

单调用者保护门和“平均在途sync>1”通过，不能抵消三项失败。S自己的
`s2-decision-v1.json` 明确拒绝且停止阈值迭代/大矩阵，与本独立重算逐项相同。
这些材料见 `S2_AUDIT.json` 和 `s2-checked/`。

## 2. 新长尾已经24/24完整，但每格只有一轮

原 fixed-work 长尾计划未执行，新 v2 是另一个冻结测量合同。达到个人最低
请求数的worker继续发真实请求，直到所有worker均达标才共同停止；额外请求
全部计入CPU分母、角色计数、HDR和恢复oracle。不同引擎最终总操作数可以不同。
结果属于**请求加权**闭环人群，更快调用者贡献更多样本，不是调用者等权分布。

本次审计由 `audit_tail_final.py` 完成，仅读取已经完成的原件，不编译、不执行
任何引擎或新故障实验，也没有修改S的证据。审计结果：

| 检查 | 结果 |
|---|---|
| 计划过程 | 24/24；6组×两payload×baseline/S1，全部成功；父进程complete=true、exit0 |
| 实际请求 | 5,771,202，包含各worker达标后的额外请求；逐worker角色和逻辑修改数一致 |
| 活跃角色P99.9人口 | **96/96**个request/API人群，每个单独进程100,000—222,583样本；P95/P99/P99.9均从HDR桶复算 |
| 非活跃人口 | 48个，样本为0、分位数保持null，未拼接补值 |
| 配对复算 | 12个单轮配对、276项吞吐/CPU/内存/角色分位数指标逐项一致 |
| CPU与时间窗 | 单进程38.319—229.917秒；process/worker差额、请求分母、完成时间和共同停止链一致 |
| 最大共同停止drain | 0.004845%；与旧“第一个worker退出到最后退出”的字段分开保留 |
| 内存 | 113,315个RSS/PSS采样原值和时界复核，逐点峰值一致；最大实际间隔45.535ms，仍不是连续峰值采样 |
| 输入身份 | 两个实际执行ELF、两方共22个源码输入全部在本次核对时可用且SHA一致；baseline根输入匹配af3 Git对象 |
| 测量代码 | 两方同一main/Cargo/lock，Rust 1.100.0；计划、每组runner快照、参数及build receipt一致；读前后输入无变化 |

完整结果见 `tail-final/TAIL_FINAL_AUDIT.json`、`TAIL_FINAL_PAIRS.csv`。
与旧v1固定工作、原acceptance三秒screen及#64均分开解释。以下全部来自这个
**独立latency pass**，每格只有一个配对，没有重复稳定性声明；吞吐也不是
未逐请求计时的throughput pass。

| 工作 | 调用者 | payload | 吞吐比 | CPU/op比 | 读request P99.9比 | 写request P99.9比 | 事务request P99.9比 |
|---|---:|---:|---:|---:|---:|---:|---:|
| changing_write | 1 | 64 B | 1.002522 | 1.027153 | — | 1.253820 | — |
| changing_write | 1 | 4 KiB | 1.082060 | 0.913507 | — | 1.093700 | — |
| changing_write | 4 | 64 B | 0.895293 | 1.650846 | — | 1.059014 | — |
| changing_write | 4 | 4 KiB | 1.183105 | 1.258844 | — | 0.692727 | — |
| mixed50 | 1 | 64 B | 1.069715 | 0.858366 | 0.455635 | 0.941901 | — |
| mixed50 | 1 | 4 KiB | 1.013081 | 0.983026 | 2.143086 | 0.769581 | — |
| mixed50 | 4 | 64 B | 0.964515 | 1.463891 | 1.076598 | 0.954344 | — |
| mixed50 | 4 | 4 KiB | 0.938749 | 1.344023 | 1.014286 | 1.129243 | — |
| mixed_tx | 1 | 64 B | 1.002899 | 1.047895 | 1.881350 | 1.150821 | 1.012922 |
| mixed_tx | 1 | 4 KiB | 0.863644 | 1.034540 | 0.952157 | 1.279925 | 1.378910 |
| mixed_tx | 4 | 64 B | 1.003376 | 1.342433 | 0.955261 | 1.208291 | 1.210268 |
| mixed_tx | 4 | 4 KiB | 0.983046 | 1.407492 | 1.090520 | 1.108879 | 1.146067 |

四调用者六格CPU比全部大于1，范围1.258844—1.650846。纯写4 KiB有单轮吞吐
和P99.9正向结果，应保留，但仍增加CPU；mixed_tx两种payload的写与事务P99.9
均反向。不能因所有人口取得样本资格，就把局部正例升级成可重复、通用净收益。

## 3. 接收范围与交付边界

S总证据包已按每个成员独立验证：**1,025个文件、4,528,544 bytes**，SHA-256
`f3396c9cda0c4d3ffbb1150b08cd1f8cf5dbb20382590b3b6fc8c85dda121b3d`。
本次长尾审计的64个evidence输入与包内原件逐字节绑定，验证记录在
`S_ARCHIVE_VALIDATION.json`。两个主长尾ELF的原字节**不在该包内**；包保留原
构建与实际ELF摘要，本审查在工作区仍可用时核验了原ELF。后续重编译不能冒充
原执行文件。这与根读取研究另行完整归档其三份实际ELF是不同保留范围。

S1的13类故障、5个并发SIGKILL ledger与提前ACK负控，以及10个常规正确性门，
继续沿用先前已核对的独立收据，不重复执行。实际为554个完整ACK全部恢复，
561个恢复事务中的额外7个来自真实在途调用，33次竞争checkpoint完成。
无新增物理掉电或真实介质writeback错误证明；本轮长尾的clean reopen也不是
新SIGKILL实验。当前ext4虚拟设备、未知物理独占/隐藏配额等环境限制继续保留。

值得吸收的是并发恢复START/ACK oracle、依赖闭包和双见证、错误/负控方法、
同inode设备控制和严格区分人口/时间窗的方法。依赖S1私有active/sealed状态
的测试不能直接搬进冻结基线，公共API oracle也需在未来明确任务中按目标提交
适配。当前不提出生产patch，不回收安全屏障，不扩展第三个候选。

由此结束本轮接收：**保留af3，保留原持久化实现，接收全部有效正反研究证据。**
新长尾补足了单轮人口资格，没有改变S1/S2不采用的结论，也没有修复或覆盖#64
原本Nazo/官方Kevy 0.652×的同步写反例。
