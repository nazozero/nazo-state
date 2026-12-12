# A / F 实际合流源码独立复核

日期：2026-12-11；精确 UTC 审查时点见 `receipt.json` 的 `observed_utc`。

**结论：当前未提交合流的静态完整性检查通过，未发现需要阻止该合流提交的源码丢失、错误冲突解决或新的隐式导入问题。此结论不是组合编译、运行或性能通过声明。**

审查期间 HEAD 一直为 `45ad77bbdb77b0b3b79e744987445d602021b22c`，MERGE_HEAD 一直为 `4b416d3c74691510a3a2bec69d119de93d9d2979`；Git index 的 SHA256 前后相同，没有 unresolved entries、unstaged path 或额外产品源码改动。所有检查只读，输出仅写到本审查目录；未修改工作树、index、HEAD，未构建或取得性能锁。

## 合流字节核验

对 3207→F 最终链修改的全部 **16 个 Rust 源文件**，逐一核对实际工作树与 index。二者全部相同。

其中 **13 个文件**与上一轮独立构造的两阶段三方合流结果逐字节相同，覆盖 Cluster save / election、完整 pending tests、primary registration ownership / tests、follower tests、Sentinel 两轮修复和测试、Session 与 EXEC admission 两个 caller。没有遗漏 F 生产或测试变化。其余 3 个文件按原始 A / F 对象重建预期适配，并与实际源码逐字节比较：

| 文件 | 独立重建与实际结果 |
|---|---|
| `replication.rs` | 精确等于 A 的中立模块拆分加 F `changes_role` helper；没有恢复 WAIT、replay、RDB 所有权 |
| `replication/failover.rs` | 精确等于 A `EngineSource` / `with_engine` 实现，加 F 原版 `begin_switch` 与内部 borrowed `db` 调用；没有额外变更 |
| `replication/failover/lock_tests.rs` | 精确等于 F 测试，仅将 import 扩为 `engine::{Engine, Memory}` |

FAILOVER 的 `begin_switch` 在 active mutex 之前 capture history，再在锁内检查同一 `Arc<Attempt>`，之后才变更 phase、role、断开下游。调用位于 `db.with_engine` 内，使用 `failover_cursor(db)`，没有把 owner 再当作 Engine，也没有让 borrowed view 逃逸。错误处理、active identity 复核、fallback role、`coordinating(false)` 与 `failover_resume(db, generation)` 的整个 cleanup 后缀与 A parent **逐字节相同**。

`State::healthy` 在 A、F 和当前合流中均为 SHA256 `e18fa3d93a115515813a80b6a46dc43d1ccfd5ebe9fdccdd8c7cab8043c8e5e0`，没有混入未验性能优化。`research/pr158-session-f` 的已 staged 内容相对 F 发布对象没有任何变化，原始日志与实验材料完整保留。

## 隐式导入和所有权检查

- 新 lock tests 已显式导入 `Engine`，上一轮指出的组合编译缺口已解决。
- follower tests 的 `use super::*` 仍能从实际父模块得到 `engine::{Engine, EngineSource, execute_version}`；没有同类 Engine 丢失。
- primary tests 的父模块仍导入 `Engine`，并将中立 `crate::resp::command` 作为 `wire` 导入，原测试无需重新恢复旧 primary-owned wire。
- Cluster 子测试使用的 `super::slot` 仍可见父模块中导入的中立 `hash_slot::slot`，无兄弟模块私有性越界。
- `PersistedView::borrowed` 与 follower test 的 `crate::rdb::snapshot` 适配完整保留；A 的其他中立模块与 owner/view 产品文件没有被 F 合流覆写。

这些是实际源码与名称作用域的静态检查，未用编译代替或确认类型推断结果。

## source-manifest 与格式

实际执行只读 `python tools/source_manifest.py check`：**passed=true，2526 files，failures=[]**。manifest 工作树与 index 相同，SHA256：

`c778dc74f13f5235c1ccf6ef3774d625c1795812c6d9a8a0e8973e9b348e9cfc`

产品范围 `git diff --cached --check -- src crates Cargo.toml Cargo.lock` 成功。全仓 `--check` 返回 2，来源是原封保留的 F 原始测试日志中的尾空格和 EOF 空行；与产品格式无关，不能为消除提示而改写原始证据。机器 receipt 保留了这些输出。

## 提交后门禁

可以继续提交该精确合流结果，并在提交 SHA 上运行 F 两轮 oracle、组合 clippy / workspace tests / 持久化门禁。本文不把独立 F 的既有 CI 复用成 A/F 组合 CI 通过；也不替 G Native TS fenced caller 或 D no-Lua 最终组合做验证。若在提交前继续改变源码或研究记录，应重新生成并检查 source-manifest。

文件：`receipt.json` 为逐文件 SHA、人工适配的机器比较、manifest 结果与 Git 状态稳定性记录；`check_composition.py` 为本次只读检查脚本。
