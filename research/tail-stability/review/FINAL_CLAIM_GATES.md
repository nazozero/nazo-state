# 尾延迟研究结论验收门槛

独立复核：2026-11-30（Asia/Shanghai）。本次只核对冻结输入、计量合同和可发表结论；没有构建、运行负载或据正式矩阵的部分结果判断胜负。以下门槛约束结论，不追加实验或改变现有计划。

## 冻结身份

当前计划仍为 **30 个 checkpoint + 51 个 comparator + 12 个 durability = 93 个运行**。三份计划哈希与 [campaign-start.json](../results/campaign-start.json) 一致；当前 harness SHA-256 为 `de4c05062fd252d0f06613a975704fb87d64eca23168b7ef26e79d5c5ca683b6`，加入共享计时锁后的 runner 为 `4d94f463c2efc8e4608a54d36fc19e3623484dedab960b5ecf4f61c32f3cac21`。两个最终 ELF 及各自编译输入见 [build.json](../results/build.json)，不能用旧 C0 smoke 的二进制替代。

**协调身份追加，不改变以下阈值：** 前五个已完成正式运行保留原 `45b2c475...` / 同树发布 `e412862b...` 与上述 `4d94f463...` runner。等待第六个运行时停止 controller 后，只把计时锁获取改为 blocking `flock`；恢复发布提交为 `224a684d4eb7e19c7e1a13038c6eb4f74d943d16`，本地同树提交为 `11aa9a4be395c1e39dc7210be0ea60359baedc65`，tree 为 `edd9370254218942229c8f33c2b8b9eba677c19f`，新 runner SHA-256 为 `60b2e650d20a5c3747ec388e3da6d7e94b42a9c07b4234d01ca9401de8126bb8`。独立审查确认所有 compiled inputs、ELF、CLI、计时和完整运行持锁范围均不变。五行前缀 SHA-256 `16831b1ebd07a2866d9bda31241aacc426b99acac1ffb6d79ee6cf870d26ed05` 已复算一致，不重跑、不改写。后续收据须匹配新发布 head / runner 并含 `acquisition: blocking`。详见 [协调修正收据](../results/lock-acquisition-correction.json) 和 [汇总审查](SUMMARY_REVIEW.md)。

## 面向用户目标的具体验收表

| 门槛 | 必须核对的证据与允许的结论 |
| --- | --- |
| 完整矩阵与可复核性 | 对齐全部 93 个计划 ID、冻结输入、实际配置及共享 `/tmp/nazo-state-round5-timing.lock` 收据；失败、超时和不利运行全部保留。8 个 smoke 与 6 个缺少共享锁的完整运行单独保存，后者按事先明确的协议问题排除，不能择优混入。未完成的矩阵不能支撑全组结论。 |
| 正确性与改动因果 | 每次完整 key-specific payload 检查、最终表检查、计数与错误门均通过；同值覆盖的 benchmark oracle 不能代替写入正确性、线性化或恢复测试。checkpoint 的读进展、写排除、双 checkpoint 串行和恢复证据，以及旧 write 锁/普通 read 锁两个负控制，支持的是锁准入机制；性能仍需配对实测。见 [语义审查](SEMANTIC_REVIEW.md)。 |
| 同负载与吞吐 | 相同 offered rate、键数、值大小、读写比例、线程和 checkpoint 周期下比较。`expected_offered`、实际执行、完成和错误必须闭合；以 intended arrival→completion 为主，同时列实际调用延迟。报告窗口内完成量、前台 drain、包含后台 join 的 drain 和相应吞吐；不能删除迟到请求、以较低负载换尾延迟，或把给定负载下完成率称为饱和吞吐。 |
| 不转移 checkpoint 代价 | 同时审读、写、全部请求尾部和每次 checkpoint 耗时。新 reader 可跨过 checkpoint 结束而延迟后续 writer；CPU/内存带宽竞争也可能延长快照。只证明读更快，不能写成混合负载全面改进；写尾、检查点积压或总工作 drain 的退化必须进入结论。 |
| CPU 成本 | native calling-thread CPU 必须含前台和显式后台；RESP 的对应量只是 client CPU，部署成本还必须含非空 server CPU。共同报告 raw process/server、线程区间、采样 brackets、warmup spillover 与量化误差；跨暖机边界的 group commit 不能冒充逐请求精确归属。CPU 差异可由误差界解释时写“无法判断”，不把 conservative qualification=false 的运行删掉。无预设数值容忍界时报告开销比例和界，不补造统计非劣效结论。边界推导见 [计量审查](HARNESS_REVIEW.md)。 |
| 最强的已测竞品与边界 | 内存 read/mixed20 的 Redis、Valkey io1/io4 都必须保留。12 对已重新核验：所有负载字段相同、相邻运行、奇偶重复反序，且可用 server CPU 都为 4–7；不能只挑较差配置或最快单次。durability 只有 io4，不能声称搜索过最优配置。Nazo/ Kevy 原生借用 API 与 RESP/TCP 结果分清部署边界；TCP 胜负不单独证明存储算法优劣。 |
| 同步确认与失败语义 | durability 只能表述为“本配置下成功单键 sync-on-ack 路径的性能”。[#49 的独立故障复现](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7258850076) 报告 Kevy Always 的 set 同步失败后新值仍可读，且跨 shard 分别同步后的中止恢复可混合新旧值；因此不能宣称失败后可见性或跨 shard 崩溃原子性等价。fsync 成功也不是物理掉电验证。完整等价语义的用户目标在该边界仍未验收。 |
| 尾部样本与稳定性 | P95/P99/P99.9 分别列读、写、aggregate 和逐次运行范围；保留坏的到达时间窗口，不池化掩盖波动。每个分布须至少 100,000 样本才使用本 harness 的 qualified P99.9；这只是报告门槛。三次重复不建立独立样本、平稳性、显著性或专用物理机上的长期稳定性。 |
| 调度与未覆盖机制 | spin=0 的 sleep 唤醒会产生实际调用突发；保留 noop，不能相减分位数。noop 只有 15k/30k/50k 三档，50k 的比例/值大小不等同 checkpoint read，6k/8k/10k 无对应 noop。若调度噪声或重复范围足以解释差值，应判不确定。本矩阵没有集中到期、扩缩容、任意析构函数或全部后台任务的性能证据；PMU 不可用，不能把推测写成缓存一致性硬件事件实证。 |

## P99.9 的实际可用范围

- checkpoint read 每次 300k；checkpoint mixed20 每次 150k，约 120k read / 30k write。
- comparator read/mixed20 每次 150k；mixed20 的 write 约 30k。
- checkpoint split 每次 120k，其中 90k read / 30k write。
- 热点 mixed50 每次 180k，约各 90k；durability 每次 120k，约 96k read / 24k write。

因此，split 的两个操作组、热点的两个操作组、所有 mixed20 write 及 durability read 的 P99.9 都仅是描述性观测；以实际计数为准。所有 1 秒分窗也低于 100k 门槛。aggregate 达标不能替代某个操作组达标，跨重复合并不能补成本研究的单次稳定性证据。

## 可公开表述的结论层级

源码和受控进展测试可以支持：“原 checkpoint 独占锁把快照编码/同步期间的读一并阻塞；最小 upgradable guard 改动允许读进展，并保留既有写排除和 checkpoint 串行合同。”这不依赖某个 benchmark 胜负。

完整矩阵完成并通过上述门槛后，可以报告指定版本、配置、负载和 guest 上的配对延迟、吞吐、CPU 及波动，逐项标明改善、退化或无法判断。当前设计不能单独支撑“在完整等价语义下，P95/P99/P99.9 显著且稳定优于三个竞品，并已证明不增加 CPU”的总体目标；失败语义、若干操作组 P99.9 样本量、长期及独占硬件验证仍有明确缺口。竞品合同详见 [COMPARATORS.md](../COMPARATORS.md)。
