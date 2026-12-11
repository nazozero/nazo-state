# D：真实 owner 批量 completion 的独立证据闭合

**新增 O3 单门已经实际通过，并由原始 artifact 独立复核。** run `48824654121`、job `150122471378`、remote `4d0983a11b13c712d1c150a6ba04c980fc81a741`，tree `036ed29f46a4a4d7c75726e3bb20e4a0b62bd1e5`；API tree 与本地维护提交 `8384e9e189b1e828e28d33cc0e41c9cae5f49897` 相同。独立审计器 `audit_owner_maintenance.py` 直接读 ZIP 和原生 Git，对 278 项检查给出 `valid=true`，零错误；完整机器收据为 `maintenance-independent-receipt.json`。

## 原始来源、构建和 ELF

artifact `16544687584` 的本地 ZIP 为 13,928,298 B，SHA-256 `36cd04b7460ce872dfbb859142048c54d11defb2ace3f638c08ca77c41093fdf`，与 GitHub API digest/size/head_sha 一致。原包保留实际 ELF 本体，本次可以本地重新计算机器码文件哈希：`owner-oracle.elf` 为 65,133,992 B、SHA-256 `a524d3c19961a6d7a89cdcf3488fbfbe96be24365b0f45042f73fca481a7e29d`，ELF64 little-endian x86_64 头正确，与被执行文件的 runner 收据相同。

全部 11 条命令退出 0、无 timeout；22 份原始 stdout/stderr 与收据哈希一致。原始 Cargo 输出重解析得到 162 个 artifact；实际 lib-test 唯一，profile 是 O3、LTO off、debug 0、CGU 128。实际 rustc 命令和完整 server/core/Lua runtime features 复核一致。所有选定构建/测试源的字节与原生 Git 一致，retained diff 与 `d5d228ee → 8384e9e` 的 native Git diff 逐字相同，构建前后 source-manifest 门通过。

这里的 ELF 是新 `cfg(test)` 正确性门的产物，**不是**原 `e87a0011/d5d228ee` 性能实验 ELF，也不是后续原生 ThinLTO/debug1/CGU1 on-demand 研究 ELF。源码级 cfg 擦除仅证明所选生产源逻辑边界，不被写成机器码相同证明。

## 真实内部状态与实际执行

实际 ELF 的 test list 有 127 项且目标名称唯一；命令实际只运行：

`script::work::owner_tests::pending_count_drains_two_real_completions_after_owner_gap`

原 stdout 是对应唯一 named test `ok`、1 passed、0 failed、0 ignored、126 filtered。成功输出中实际保留了 12 条 owner/worker 事件，独立重算如下：

| 实际顺序 | 观测 |
| --- | --- |
| 第一次 claim | busy=false |
| slot 2 dispatch / worker 接收 | pending=1 / task=1 |
| 第二次真实 claim 前 | busy=true，owner 在真实 CAS 前等待 |
| 第一 worker 发布并 release | slot 2，busy=false |
| slot 3 dispatch / worker 接收 | pending=2 / task=2 |
| 第二 worker 发布并 release | slot 3，busy=false |
| 下一次真实 take | pending=2，实际批次 `[2,3]` |
| 逐个真实完成消费 | slot 2 后 pending=1，slot 3 后 pending=0 |
| 完整 drain | occupied=`[2,3]`、free=`[]`、pending=0 |

两个 TCP peer、真实 Executor/Memory/Assigned reactor、真实 Finished 队列及真实局部 scalar 均沿原路径执行；测试没有创建伪造 Finished，没有复制 pending 模型，也不依赖 poll 一次同时返回两个 readiness。事件顺序确实满足第一发布位于第二次 claim 停点之后、第二次 dispatch 之前，第二发布先于 take；不是仅凭两个客户端“并发”推断 batch2。

同一测试还实际断言了两次 EVAL 回复、原连接上的 PING、跨连接 SET/GET、QUIT/EOF、Permit active 回零，以及 reactor/worker 生命周期结束后真实 Arc owner 归还。**这些公开对话是冻结测试中的真实运行断言；成功输出没有逐回复 `reply_hex` transcript，因此本审计不把源码里的期望字节当作另行保存的原始对话日志。**

覆盖范围是一个 Memory、两个真实 peer、确定性批量调度门。未新增 panic/rejection、Write/Sync、crash 或断电覆盖；没有性能结论，不能外推为所有异常场景已通过。

## 首次失败与普通 CI 均保留

首次 owner run `48821253991`（bf7a181）保留 failure。其 build 已成功产生 O3 unit-test，但旧工具把 Cargo `-vv` 的 182 行 build-script 前缀当 JSON，导致后置证据解析失败；该 run 未执行 list/exact，未复制 test ELF。原 ZIP `completion-owner-48821253991.zip` 的 SHA-256 为 `07a4166e5c7b39300234307d979a11b2942bba70f610fd56a605467196d7d202`，首次 failure receipt、日志、库存和定位原样保留。

追加维护没有改变 Rust fixture（SHA-256 仍为 `b89d566f2bc25853149417389ef85e59dfaababac717155c69b670fcfe93e9c2`），只修复 Cargo 混合输出识别并加严格终态/损坏 JSON 控制，32 条轻量反证通过。它不是重跑或掩盖首次失败，而是新工具源版本的独立运行。

另外，原 bf7a ordinary run `48821253931` 最终 success；原 job 日志在 `2026-12-11T16:11:58.0799721Z` 实际有上述目标 `... ok`，对应 workspace all-features 的 unoptimized+debuginfo profile。该记录单独保存在 `ordinary-named-test-proof.json`，没有用它代替后来真正完成的 O3 exact。

完整证据入口：原 ZIP、`maintenance-artifact-provenance.json`、`maintenance-commit-provenance.json`、`maintenance-independent-receipt.json`、`audit_owner_maintenance.py`。原 completion performance run `48813408572` 未取消、未改 pair、未重复启动。
