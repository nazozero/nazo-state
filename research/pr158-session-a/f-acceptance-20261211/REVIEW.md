# A 独立接收复核：F 第二轮正确性修复

审查时间：2026-12-11 11:17–11:20 UTC（北京时间 19:17–19:20）。

## 接收结论

**新增四项可以作为各自独立的正确性修复接收，仍需在 A 合流后的精确 SHA 上运行对应 oracle 和全量门禁。没有发现需要拒收四项修复的生产语义问题。不得把共同 O0 实验、被跳过的作业或四个中间提交各自未编译的状态记为性能/逐提交验证通过。**

F 发布 head 为 `4b416d3c74691510a3a2bec69d119de93d9d2979`，第二轮 base 为 `d8260af048dfd801becb3e0546abaf9bea29afc6`。GitHub ref 与本地 Git 对象一致。合流预览固定于 A `45ad77bb`，没有修改 A 或 F 工作树，没有构建、执行测试、占用 heavy.lock 或写 GitHub。

**旧首轮 d826 不夹带 healthy 性能优化。** 从 `3207c15d` 到 d826 的 `cluster.rs` 只有 save 失败 fencing 生产改动；三个 SHA（3207、d826、4b416）的 `State::healthy` 650 字节完全相同，SHA256 均为 `e18fa3d93a115515813a80b6a46dc43d1ccfd5ebe9fdccdd8c7cab8043c8e5e0`。旧 F 工作树仍在 3207 且有未提交优化，不能把该工作树当作发布分支接收。此前 A 的首轮独立审查明确包含 dirty healthy 候选；该结论不适用于已净化的 d826 提交链。

## 证据核验

原始 ZIP 从 4b416 Git 对象读取（F 旧工作目录下未检出该文件），共 179726 字节、77 成员，SHA256 `fc8e3724e42a82822d1b87d3d901c9e6a20d3168acd0b0f6cead815d74e8390f`。真实 [run 48764510112 / job 149912655443](https://github.com/nazozero/nazo-state/actions/runs/48764510112/job/149912655443) 上传日志同时记录相同 SHA、字节数和 artifact 16512398528。

- 逐份核验 46 个单测原始日志的哈希、退出码、预期结果、指定反例标记；全部一致，没有外部 timeout 或任意 crash 被当成有效反例。
- 两个 FAILOVER 旧实现反例确实同时到达 `history_owned=true active_available=false`，然后由测试内部子进程安全期限终止；不能仅从 10 秒耗时推断死锁。
- 四个共同测试文件在 parent/candidate manifests 与 4b416 发布源文件中逐字节相同。
- 已逐个比较 candidate manifest 的 **519 个受记录源文件**与 4b416：全部 SHA256 相同。parent 对发布 head 仅四个预期生产文件不同。
- 真实 build manifest 为 Rust 1.100.0，`opt_level=0`；两臂同命令、同 feature 集，candidate 单测 23/23，完整 default lib 164/164。保留 ZIP **没有 ELF 本体**；两份 binary SHA 是构建/运行记录中的值，本次没有重新散列 ELF。
- common.patch 的生产 adapter 只增加测试 hook、模块声明，并将旧 FAILOVER 原代码提取为 `begin_switch`（仍保留旧 active→history 顺序）；没有把修复偷偷塞进 parent。初次 fixture 编译错误不属于这 12 个有效反例。

| 独立生产提交 | 共同 parent | 共同 candidate | 接收依据 |
|---|---:|---:|---|
| `df68302f` SAVECONFIG | 6 pass / 2 规定 fail | 8 pass | unchanged direct save 错误保留服务；EXEC prepare/commit/publish 和已有 fence 保持 |
| `8a31e9e9` election | 3 pass / 6 规定 fail | 9 pass | 锁内核对同一 epoch、当前 epoch、当前有槽 primary voter 和 quorum |
| `9192acd4` FAILOVER | 2 pass / 2 规定 fail | 4 pass | history capture 移至 active mutex 前，锁内仍核对 Arc identity |
| `4b416d3c` Sentinel | 0 pass / 2 规定 fail | 2 pass | 生产 monitor loop 下身份、认证、rename、复用及删除 EOF 独立 |

四组分别在同一对组合 ELF 上执行，不等价于四个 publication 中间 SHA 各自构建通过。

完整 [CI 48768623181](https://github.com/nazozero/nazo-state/actions/runs/48768623181) 已完成。11:17:12 UTC 独立 API 核查：correctness `149926984595` success；release-correctness `149926985062` success；optimized-correctness 与 native-service skipped。两成功 job 的原始日志已读取并保留。correctness 对应 4b416，workspace all-features server lib **164 pass / 1 ignored**，TCP **63 pass**，新四组 oracle 确实出现在通过日志；能力关闭和组合缩减门禁通过。release 实际完成默认 ThinLTO 构建及 admission/WAL/Write/directory-sync/bounded batch 故障检查。该 CI 尚未含 A 的 owner/view 改造、D Lua 拆分和 G Native TS。

## 生产语义与实际覆盖边界

1. **SAVECONFIG。** `cluster.rs:737–759` 将纯重写从可能已修改共享路由的 `save(&mut State)` 分离；`save_current` 仍先拒绝既有 fence，仍通过 `defer_save` 标记 EXEC 的私有 draft 为 dirty。`pending.rs:104–142` 的 prepare→native commit→publish 次序、失败后的 conservative fence 完全保留。8 条测试真实走 Session/RESP2/RESP3、GET/Search 和本地 shard handler，检查旧 reply 前缀、失败不回 OK、重试、临时文件清理。新增测试覆盖准备/rename 失败，没有单独强制 direct save 的 rename 后目录 fsync 失败；其不改路由的静态依据成立，但不能宣称每个配置持久化阶段均已实验覆盖。

2. **Election。** `cluster/failover.rs:92–140,198–212` 在最终修改路由的同一锁内重核授权，不消费替换 election。BTreeSet 防止重复 voter；资格谓词与 slot-owning primary quorum 一致。TAKEOVER 的显式例外仍绑定精确 epoch。9 条真实状态/持久化测试包含决策后替换 FORCE、新有效 election、降级 voter、移除槽、提高 quorum、推进 global epoch，以及正常/FORCE/TAKEOVER 成功 controls。结论限定为该本地授权竞争，不是动态 membership 的联合共识或任意网络分区证明。

3. **FAILOVER。** `replication/failover.rs:54–75` capture 先于 active 锁，但 phase/role/断开下游仍在 Arc identity 复核之后执行。现存 quiesce/resume generation 保留。测试有真实 history mutex、真实 direct/EXEC ABORT handler、replacement attempt 和新的 native history tail；测试没有启动完整远端 PSYNC，也没有证明任意嵌入式 host writer 在 capture 与 role switch 之间的 cutover 语义。这个边界不是本次调整新引入的完整性证明。

4. **Sentinel。** `sentinel/monitor.rs:66–117` peer/timer 归属变为 monitor name→address，避免同地址身份互相窃取 INFO/health/auth/rename 上下文。两测试启动实际 monitor loop 和 loopback RESP peer，验证连接总量、重复探测复用、独立认证替换、REMOVE 后旧连接 EOF、另一 monitor 持续存活、重新添加后复用。README 已正确保留 REMOVE/re-add 完全发生在两个快照之间的 ABA 边界。新 group key 还会每轮 clone name；未做 Sentinel 大 monitor 集合 CPU/内存性能测量，不应把此提交计作性能优化。

## A 的具体合流路线

临时副本上真实 `git merge-file -p` 预览（未编译）结果：

- **3207→d826 首轮**：唯一文本冲突为 `replication.rs`。保留 A 的中立模块拆分，只引入 F 的 `changes_role` helper，以及 Session/direct 和 transaction/EXEC 的调用；不要恢复旧 WAIT/replay/RDB 实现。
- **d826→4b416 第二轮**：唯一文本冲突为 `replication/failover.rs`。保留 A 的 `EngineSource` bound 与整个 `db.with_engine(|db| { ... })` 生命周期，在内部调用 F 的 `begin_switch(..., || shared.primary.failover_cursor(db))`。不能选 F 整段旧 `&*db` owner 代码，也不能留下 A 旧 active→history 区段。
- **明确的编译适配缺口**：新 `replication/failover/lock_tests.rs` 只借 `use super::*` 获得旧父模块的 `Engine`。A 父模块已改为 `EngineSource`；必须让新测试显式导入 `engine::{Engine, Memory}`。文本 merge 不会提示这个错误。
- 其他生产/测试文件文本干净。继续保留 A 的 `PersistedView::borrowed`、`crate::rdb`、`crate::identity`、`crate::resp::command`、`crate::topology`、`crate::replay`、`crate::acknowledgement`；不要恢复旧 primary snapshot/wire 或 cluster/topology ownership。旧 d826 的 checked TS handoff 是研究 patch，实际调用者由 G Native TS 接入，不能当作已经覆盖。
- F 的 source-manifest 来自其旧架构树，合流时应按 A 最终产品树重生成，不能直接用 F 的 manifest 宣称 A 源身份正确。

建议按原四项首轮修复、四项本轮修复保留独立提交；四组 oracle 与首轮 16 条在 A 精确合流 SHA 重跑，之后跑 A 的全能力/缩减能力/持久化门禁。与 G 汇合时再实测 Native TS 的三个真实 fenced caller，特别区分共享变更失败应拒绝与 direct SAVECONFIG 未变更失败应可继续服务；D no-Lua 与 A PersistedView 组合仍须由最终合流 CI 验证。没有证据支持提前结束全局验收或宣称性能帕累托改进。

机器可读核查与冲突上下文见 `verification.json`；完整原始 CI 解码日志、remote ref 和 jobs 快照一并保存在此目录。
