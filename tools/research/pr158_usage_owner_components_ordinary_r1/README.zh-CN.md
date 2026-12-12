# Owner + R2 components：普通 64 CI 源码包

## 身份与范围

这是可发布参数和 helper 源码准备包，当前没有远端 API mutation、source commit、CI run、编译或产品执行。源基底固定 `2885836d1f424d83d5b5a7922aa1bdfbfb35ba53`，sole parent `5c5fc64819cfcbcec74200dd003ffad7c47ffb64`。

| 角色 | 应用共同 fixture / 生产 patch 并更新 manifest 后的完整树 |
|---|---|
| common | `ef87e5851e5eafa6298b046b1c3c086e6e795433` |
| candidate | `b4c02ce6fcd6cc4d6aa55d6ee3dd09cdcda6d4bc` |

两个 source leaf 均准备为以 R2 为 sole parent 的提交参数，**不为它们申请新 ref**。唯一拟新建研究分支是 `research/pr158-usage-owner-components-ordinary-r1`，用于普通 CI helper；发布者必须先确认该 ref 不存在，发现意外存在就停止，不 force/update-ref。不得更新 PR/main、另开 PR 或 merge。

`publication-common/`、`publication-candidate/` 保存精确 create_tree payload、期望树、create_commit 参数。`publication-request.json` 包含 helper 的唯一新分支请求和远端逐步回读要求。参数中未填伪造 actual commit SHA；helper 通过固定 base + 精确 patches + 完整树验证工作，不依赖尚未创建的 source commit ID。

## 保留的实际流程

模板为已经真实核验的 R2 ordinary helper `22436436df31c5df81404b09c56be398451fe263`。`owned.py`、`cargo_messages.py` 正文与原 Git blob 完全相同。run.py / verify.py 的差异有逐项逆变验证，移除所列身份、布局和计数改动即可恢复原模板正文。

每个配置一个有界外层 owner，拥有同一个子进程组；子进程不再创建新 session/group。两臂各自独立 checkout 与 fresh target，顺序执行。4800 秒 owner deadline、原回收顺序及 95 分钟 job 上限不变。只在确认 owned group quiescent 后清理自己创建且 marker 匹配的目标目录。

安全上传流程完整保留：outer finally 之后才生成 safe evidence 目录；quiescent 已证实时保留全部 raw，不确定时只复制 supervisor 自己拥有的 execution.json，不枚举可能仍变化的子进程输出。workflow 只上传这个完成后的安全目录。失败原样记录；任何布局或测试失败都不能变成成功。

## 测试次数和进程数

两配置 × 两臂 × 16 个 exact 测试 = **64 次测试执行**。这不是 64 个进程。

| 范围 | 实际计划 |
|---|---:|
| 配置 owner | 2 |
| fresh Cargo/libtest build | 4 |
| `--list` 进程 | 4，单独记录，不计作测试执行 |
| layout libtest 进程 | 4，每个执行 1 个 exact 测试 |
| ordinary libtest 进程 | 4，每个执行其余 15 个 exact 测试 |
| libtest 测试进程总数 | 8 |
| 测试执行总数 | 4 + 60 = 64 |

每个配置必须先完成 common layout，再完成 candidate layout，比较并接受两臂所有布局记录后，才启动 common ordinary 与 candidate ordinary。保持原 R2 两阶段合同，没有把每条测试拆成新进程。两个配置可各自在远端并行；没有全局跨 job 四布局屏障的主张。

原 12 个普通 exact 全部保留；追加的 4 个均是固定基底已存在的正常 checkpoint、snapshot read guards、SharedSlot 共享所有权和多键 publication guard 测试。所有实际名称、状态、计数、命令退出码逐条从 raw stdout 重读。详细名单在 packet/gate-plan.json；没有新增异常、注入、被停止场景或负控。

## 源码、编译与产物证明

两臂先精确 checkout 固定 R2 base，验证 header/tree/sole parent、clean status 和原完整 2730 条 manifest。common 应用共同 fixture；candidate 应用相同 fixture 再应用 5 文件生产 patch。按固定 changed-file pins 更新 manifest 后，验证各自完整 index tree 与完整 staged diff；编译前、layout 后、普通测试后重复 source snapshot。

实际 Rust 1.100.0 / x86_64-unknown-linux-gnu、原 O0 libtest 配方、debug 0、debug assertions/overflow checks、fresh producer/dependency 合同不变。full_core 和仅减 search/key-watch 的第二配置保持原 feature 列表。Cargo fetch/metadata、固定锁文件及原 source-manifest 检查不放松。解析 rustc 行仍先用精确 core crate token 筛选再 shlex，保留既有依赖输出修复。

raw verifier 仍读取实际 rustc/cargo -Vv stdout 并比较两臂 compiler 身份；重读 Cargo producer/profile/features、全部选择测试名/计数/退出、整个四份 ELF 解压正文、原始源码与依赖合同、owner wait/quiescence 和安全上传清单。新增输出明确区分 actual_passed_tests、actual_libtest_processes、actual_list_processes、actual_configuration_owners。

## 布局规则的真实变化

这次不是纯身份替换。使用根已全文审阅的 layout_gate.py / layout-policy.json，除原 COMPONENT_LAYOUT 外增加 PUBLICATION_LAYOUT、SHARED_OWNER_LAYOUT。runner 与 verifier 分别重读实际 stdout；verifier 对 runner 保存值做原始数据回对，再独立重算整份 comparison。

原 R2 的三项允许预期增长现在已经成为本次 common 的既有表示，不能继续沿用旧增长例外。本次：

- 原 15 个 component 绝对字段全部要求无增长，且各臂必须精确匹配事前值。
- 私有当前贡献预期 32 → 24 B，write/exclusive guard 48 → 8 B；读/checkpoint 与其 Option 不增长，公开 MemoryUsage 保持 32 B。
- Table、TableLock、Shard、ByteStore 和全部 R2 组件/Bank 预期不变。
- `Table<SharedSlot>` 与 MemoryShard 的实际 size/alignment 两臂必须相等，不编造未知绝对值。
- 原 Rust PreviousTableLock/PreviousShard bounds 未改。
- 先保存所有实际增长再判定；不把有增长的结果标作 no_growth，不允许任意增长或仅依据函数大小采纳。

## 准备与发布边界

本地只进行 CPU8 小源码/私有 index/manifest/AST 验证，没有 Cargo、产品或大产物 I/O。源 leaf 请求和 helper 请求均尚未执行。新 helper tree 只增加独立 workflow、独立 tools/research 目录及更新 source manifest；不改已有完整 CI，也不改编译时使用的生产叶子。

64 是针对性普通子集，不是完整正确性、持久化错误路径或性能验收。停止过的异常复现继续停止；原完整 CI 与已有测试正文不被删除或放宽。旧 ledger、R1、R2 以及普通/驻留/GROW-CHURN 的正负结果按各自真实身份保留，不能把本次未来 CI 通过换算成性能采用。
