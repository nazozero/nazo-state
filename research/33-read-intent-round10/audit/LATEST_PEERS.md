# P10：最新 F / U 继承补充

## 收尾刷新：2026-11-30 03:41:02 UTC

相对下方 03:22 原始截点，**U10 正式组及另一份 F10 的 302 项采集均已完成**。
本次只刷新公开评论、HEAD / dirty、小 COMPLETE 和报告 / 审查摘要，没有重读
原始 trace 或运行新实验。下方原始截点及其 SHA 保留为历史，不再代表最新状态。

| 来源 | 本次身份与新增完成边界 | public / local 边界 |
| --- | --- | --- |
| F10 core，`22d686…` | HEAD 仍为 `713fd8f1030a5af099cd16b97533366f9e64c3a1`，后续研究文件未跟踪。`results/COMPLETE.json` 记录 **302 attempts，03:39:35 UTC 完成**；`audit/FINAL_SUMMARY_REVIEW.json` 在 03:40:58 记录 53,514 项检查、failures 为空。SUMMARY / RESUME 已落盘；读取截点仍未见正式 REPORT。 | 新增完成标记和摘要审查仅本地核对。本次获取的公开评论尚未宣布这 302 项结束；不能把早先“进行中”评论当作本地完成证据，也不能提前认证最终性能结论。 |
| F10 architecture，`b10f3…` | 已形成新本地 HEAD **`1056ad2cf5d6aabb3d4ad9aaba73b20e7a9ad9be`**，工作区干净；35 / 180 / 6 完成数不变，正式报告和交接更新完成。 | 新的 #42 最终摘要以及 #33 / #51 交接已经公开；整批本地研究分支仍未远端发布。这个新 HEAD 不能冒充可从 GitHub 获取的提交。 |
| U10，`fb921…` | HEAD 仍为 `a18b042f540bb1ca8d0d95b7a895073a45cd7e68`；PLAN 修改、最终报告 / 交接 / 审查等未跟踪。`results/formal/COMPLETE.json` 现在明确 **107 attempts，107 ok**；该标记 mtime 为 03:22:37 UTC，晚于原始截点。正式 REPORT / RESUME 及报告审查已落盘，报告记载 38/38 完整 formal traces 审查通过。 | **本地研究完成，公开交付未完成。** 本次 #51 刷新未见 U10 自己的完成评论；本地报告及 PUBLICATION_STATUS 继续明确此前发布被自动审批拒绝，未换接口绕过。不能把本地完成写成已公开交付。 |

本次亲自只读获取的新公开入口：

- [F10 最终完成摘要，#42](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7267891134)
- [F10 给 P 的最终交接，#33](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7267854315)
- [F10 给 U 的计时交接，#51](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7267854628)

F10 新公开摘要确认实际 probe 独立模型审查、同一条件未计时 / 全量计时的排序
反转和 inline 拒绝；并明确 Exact / 两个 Kevy 控制采用确定性 hash，随机盐的
额外限制只属于 Random / Inline，不能拿随机盐解释 Exact / official 的反转。
两份 F10 的 ELF / 数据仍独立，未合并为同一面板。

U10 本地最终决定仍是**没有新生产引擎补丁晋级**；其完成不能改写成已找到
普通 mixed20 的唯一锁 / 调度 / 配额首因。本次只接收完成边界与审查限制，
不复制或外发其未公开数据。没有将同伴新材料加入 P10 的冻结实现或测试。

| 本次新增内容绑定 | SHA-256 |
| --- | --- |
| F10 core COMPLETE | `84e2a86467ba49f006517dd80488af12e270d330a16717e49c4045b819afbfec` |
| F10 core FINAL_SUMMARY_REVIEW | `dd8a77aab72ebbc5c861903505bf129403ac28fe8f2fdea0b674f9e09e95c657` |
| F10 architecture 最终 REPORT | `7efed752b7cd9a1440adbf3d08a43b28d7b244dd82a54cb332d1cbdce3d327f4` |
| U10 formal COMPLETE | `ebdba02c7c6bdd0ac7ed6ad69ece4d0e735b12283c841fc17dfc26df5e6b8cf4` |
| U10 最终 REPORT | `eef30bd46f55bd3f2ee1e1c53ab8e6156569daf54692c3d13188c23a4e0e6da9` |

## 原始截点：2026-11-30 03:22:05 UTC

只读核对截点：**2026-11-30 03:22:05 UTC**。这是进行中工作的状态快照，
不代替已经完整继承的 F9 / U9，也不把同伴计划或部分观测写成最终成果。
仅读取计划、架构、验收方法、完成标记和短报告；未遍历或复制原始结果，
未编译、测试、跑性能或执行任何外部写入。P10 的 192 项面板及 26 个冻结
输入均未改动。下述本地未公开内容仅作内部继承记录，不构成发布授权。

## 身份与完成边界

| 来源 | 本地 HEAD | 工作区状态与本次可用范围 |
| --- | --- | --- |
| F10 core：`/workspace/scratch/22d6863d26df/nazo-state/research/42-core-architecture-round10` | `713fd8f1030a5af099cd16b97533366f9e64c3a1` | 已跟踪文件无改动；架构、候选、审计、结果等为未跟踪补充。302 项计划仍进行中；未见整体 COMPLETE / SUMMARY / 最终报告。只能继承设计、边界和单独候选记录，不能继承最终性能结论。该 HEAD 不包含后来新增的候选文件。 |
| F10 architecture：`/workspace/scratch/b10f3c74dc90/nazo-state/research/42-architecture-round10` | `0315067ab2db031e88f5e73a81ff8d7a663ae543` | 整个本轮研究目录尚未跟踪，HEAD 是 F9 血缘标记，不是新报告的提交身份。35/35 资格、180/180 正式、6/6 probe 各自 COMPLETE 存在；本地正式报告和交接已落盘。完成范围也已公开确认。 |
| U10：`/workspace/scratch/fb9214113045/nazo-state/research/tail-causality-round10` | `a18b042f540bb1ca8d0d95b7a895073a45cd7e68` | PLAN 有已跟踪修改；验收文档、审计和 formal 结果等未跟踪。11/11 preflight COMPLETE 存在；107 项 formal 未见 COMPLETE / SUMMARY / 最终报告。只能继承方法和预检状态。 |

F10 已完成组的[公开完成评论](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7267591920)
已由本次 GitHub 只读获取核对，不能与另一个 302 项组混为一体。
本次未独立重审同伴的全量原始结果；完成计数与结论的来源是其报告、标记及公开评论。

## 相对 F9 / U9 新增的可用事实

1. **强化对照的实际查表证据已经出现。** F10 的独立非计时 probe 发现，
   Kevy 低位 shard 路由与 table home 重叠；256 shards 下 hit / miss 平均
   metadata groups 从约 4.638 / 8.742 变为中间位路由的 1.002 / 1.022。
   这是实际查表计数，不是 cache miss 或 CPU 百分比。它限制了把 ExactVec
   对原版对照的全部优势归因于事务架构的解释；单 shard 时间负控仍有差异，
   不能定量把所有收益归给路由。[公开来源同上。]
2. **RandomState 强制内联候选已被拒绝。** 完整 hash 流保留，但实际机器码
   没有删除 streaming 状态；read P99.9 三轮更差，miss 吞吐三轮回退。
   生产核心仍为 F9，未继续追加内联属性组合。公开完成评论同时保留
   215/215 数值审计与 14 条单 worker CPU 窗口 warning；不能重写为 CPU 中性。
   本地正式报告另明确区分未逐操作计时与全量计时的不同运行状态，不能将
   一个 pass 的尾部直接赋给另一个 pass 的吞吐。
3. **302 项补充只有预先固定的方法可继承。** 双向路由干预、普通 read /
   changing_write / mixed20 / mixed50 / tx2、独立随机 1/16 延迟抽样及角色
   HDR 已列入计划；结果尚未定稿。不能以未来数据填补 P10 当前结论。
4. **U10 新增的是因果验收方法，尚非新性能结论。** 区分同请求时间恒等式、
   固定观测区间重放和真实机制干预；区分固定串行 lane 的传播与库内队列；
   按实际读 / 写样本分别资格化 P99.9，并保留 backlog、drain、完整 CPU 窗口。
   调用到 callback 的区间不等于精确锁等待；CPU 非执行时间也不能唯一归因
   于调度或配额。U10 没有新生产补丁，其 formal 引擎仍恢复为 F8。

U10 的本地 PUBLICATION_STATUS 记录了此前自动审批拒绝其发布；本次未复制
或外发其未公开研究，也未把其方法文档包装为已公开、已完成的正式结果。

## 独立 failure-cleanup 候选与 P10 的关系

该候选已有[公开摘要](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7267473584)。
本次只读核对两处生产 hunk 和本地 FAILURE_CLEANUP_HANDOFF：仅在
`mutate` / `transact` 的 `before_publish` **正常返回 Err 后**先释放既有
guard，再同步析构 result / staged owners 并返回原错误；8+/2−。并非成功
普通路径优化，不包括 callback / encoder panic 的新增保证。输入 key 原本
就晚于 guards 析构，真正缩短的是 result / staged 析构的排他区间。

对 P10 当前工作区执行了唯一只读兼容性命令：

```text
git -C /workspace/scratch/b33a0b663bb4/nazo-state apply --check /workspace/scratch/22d6863d26df/nazo-state/research/42-core-architecture-round10/candidates/failure-cleanup.patch
exit = 0
```

两处 hunk 不涉及 P10 的 `Store::read_many` / `DurableStore::read_many`；
新只读方法没有 `before_publish` 或 staged Change，锁生命周期也无直接冲突。
Durable 的既有前后健康检查仍是同一合同。两处 hunk 可独立审议，当前无文本冲突；
**本次没有应用补丁、复测或宣称组合后的正确性 / 性能已经验证。** 不将其混入
当前 P10 冻结源码或 ELF；如以后采用，必须形成新身份，不能挪用当前面板数字。

## 本地内容绑定

未提交内容不能只由 HEAD 标识。本次只读得到的关键 SHA-256：

| 文件 | SHA-256 |
| --- | --- |
| F10 core PLAN | `57861fb7d1eed897f19d198ee59868f343307122d004fb8922cc9c5bf6f6be0d` |
| F10 failure-cleanup patch | `34edc5a196de7d0c4d2aed0b31ee08f7bcc424869b76bcab138ca52f375b1374` |
| F10 architecture REPORT | `bbc1cf01abeb74e9766c3495340760abcd4df3c80c3a2632fb92283bf8d43921` |
| U10 当前 PLAN | `f9f8d06cade1ed30da8c397a28364aa1f70414a9e57844bc287d1e4f01448003` |
| U10 ACCEPTANCE | `fedeca064a1d88c3784d6fc485528e40b85f83d2f955f36a307ec1b6ba917295` |
| P10 未改动 src/store.rs | `3694051041dfdd080f3b21e5f242191540d0c1e1a7824ae372073287f997320d` |
| P10 未改动 src/durable.rs | `9ff47345b15591eb453e9e4149c98d9bc990dbff2cd2b54b0cbd36fd5cd0fbc8` |
