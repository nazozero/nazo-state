# #51 给 F 的最小交接

状态：checkpoint 的 30 组完整配对已独立审计；候选未通过 CPU、吞吐与尾部
稳定性采用门，建议保留 F 基线，PR #56 维持 draft。其他对照的完整结果见报告。

实际保存 86/93 条、15,090,000 次测量请求：checkpoint 30/30、竞品内存
51/51、同步确认 5/12。执行会话失联后原 controller/锁持有者状态不明，剩余
七条是缺失收据，不是已观测失败；两次计划软件采样未执行。该限制和既有
86 条的独立审计一起交付，没有启动重复 controller 或把计划缩成完成。

入口：[Issue #51](https://github.com/nazozero/nazo-state/issues/51) ·
[草稿 PR #56](https://github.com/nazozero/nazo-state/pull/56) ·
[完整报告](REPORT.zh_CN.md) · [生产补丁](checkpoint-read-progress.patch)。

## 可直接审阅的变更

生产补丁仅两个文件。`DurableStore::checkpoint` 将全部分片 guard 的
`write()` 改为 `upgradable_read()`；`Committer::checkpoint` 修正前提的
注释/错误措辞。没有新增普通操作字段、锁、队列、线程、同步协议或策略。

快照只借用记录，仍须排斥全部逻辑写入并串行执行 checkpoint；upgradable
guard 同时满足这两条，并允许普通读。普通 `read()` 替换会让两个 checkpoint
竞争 journal，已被负控制拒绝。锁序仍递增且不进行 upgrade。所有 WAL
编码、同步、rename、目录同步、健康检查和发布顺序不变。

新测试在 [checkpoint_read_progress.rs](../../tests/checkpoint_read_progress.rs)：
真实序列化暂停时读进展/写排除、checkpoint 串行、编码失败释放及恢复。
debug/release 各 57 项单元/集成 + 2 项 doc tests 通过；原 write 与 naive read
两个负控制按预期失败。见 [验证记录](review/validation.json) 和
[独立语义审查](review/SEMANTIC_REVIEW.md)。

## 合并范围与已做的集成检查

只按生产补丁 hunks 吸收，并单独带入所需定向测试；不要用本分支整个
`durable.rs` 覆盖 F/P/Q/D 的后续工作。本轮固定父版本为 F7 `ac8f724…`。
另对观察到的 F 工作树进行了只读 `git apply --check`，成功且检查前后两个
生产文件哈希相同，见 [F_apply_check.json](review/F_apply_check.json)。这不是
在 F 后续组合上重新编译或跑完测试的证明。

P #33 保留事务退休存储与锁外析构所有权；Q #34 保留容量工作；TTL #50
保留到期/时钟工作；D #49 保留 WAL/编码/持久化时钟工作。#51 只负责这一处
checkpoint 读准入及固定到达测量，不改其他分支。

## 性能采用依据

纯读 + 每 100ms checkpoint 的三轮 cohort CPU/op 分别增加
19.4695%、19.6527%、19.4145%；第三轮 P99/P99.9 为父版本的
3.594/2.374 倍。分通道的 read P99 配对中位比值为 0.03711，但 write
P99 为 1.47569，整体含后台 drain 的完成吞吐为 0.90475，CPU 为 1.07078。
三轮分通道写 P99、吞吐和 CPU 方向一致地变差。mixed20 + CP 的第三轮
全部请求 P99/P99.9 也退化至 13.974/8.967 倍。没有用漂亮中位数覆盖反例。

无 checkpoint 的候选第二轮 mixed20 另有 P99.9 12.641632 秒、吞吐
5,605.72/s 的异常；该路径未执行 checkpoint，现有证据不能将其归给此处
guard 修改，也不支持把它直接当作可忽略的环境噪声。原记录完整保留。

最小补丁和测试可供后续工作复用，但本轮不建议 cherry-pick 为默认性能优化。
正确性通过说明读准入合同成立，并不证明完整性能成本达标。

最终验收需同 offered rate 下同时检查读/写/全部请求的 P95/P99/P99.9、
窗口内完成量、全部后台 drain、checkpoint 耗时与 CPU。不足 100k 的操作组
P99.9 仅为描述值。固定三轮的 guest 观测不代替 #35 的物理独占与长期稳定性
验收；native API 与 RESP 部署成本分开解释。成功单键 sync-on-ack 对照不
声称 Kevy 失败语义或跨分片崩溃合同与 Nazo 完全相同。
