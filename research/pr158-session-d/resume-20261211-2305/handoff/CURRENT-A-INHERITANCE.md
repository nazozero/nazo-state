# 当前 A 的 Lua 成果继承核对

**结论：精确快照 `e08ec3a` 保留 bootstrap 与 count-only hook 的相应源码机制；本次四对提交中定义的 compact metadata、borrowed arguments 两项 Lua 桥接改动未保留。** 这只确认代码状态，不证明当前组合的性能收益，也不推断未保留的原因。

## 范围与身份

核对对象为 `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`，Git tree 为 `882c9214b327023a414b7ddd898910a3977a2c79`。四组精确父／候选来自 [INHERITED-RESULTS-DRAFT.md](INHERITED-RESULTS-DRAFT.md)，全部身份、路径、Git blob ID、字节数、内容 SHA-256 和定点匹配见 [CURRENT-A-INHERITANCE.json](CURRENT-A-INHERITANCE.json)。本次仅原生 Git 对象与有限调用点读取，核对了 27 个不同内容对象；没有编译、测试、性能运行或读取新研究结果。

| 旧改动（父 → 候选） | `e08ec3a` 状态 | 直接证据 |
|---|---|---|
| bootstrap：`3207c15d` → `1f3b0a9b` | **机制存在** | 旧改动涉及的 8 个 Rust 文件中，5 个与候选整文件相同；其余 3 个服务端文件虽有后续改动，仍传递同一所属实例的 `Bootstrap`。 |
| count-only hook：`3207c15d` → `f4bedd2c` | **机制存在** | 旧改动涉及的 `nazo-lua-vm/src/debug.rs`、`state.rs` 两文件均与候选整文件相同；当前 VM 指令循环仍经 `state.trace_exec` 到达该分支。 |
| compact metadata：`64664203` → `3275445c` | **这项 Lua 桥接改动缺失** | 当前 `script/vm/api.rs` 整文件等同旧父；`script/vm.rs` 对参数个数的判定仍读取 `acl_metadata` 的 JSON 行，未采用该候选的 `metadata::resolve`／结构化 `arity` 路径。 |
| borrowed arguments：`a6fc6a16` → `da4ba03a` | **这项 runtime／桥接改动缺失** | 当前 runtime `lib.rs` 与服务端 `script/vm/api.rs` 均整文件等同旧父；候选的 `LuaString::with_bytes` API、桥接调用及新增 `string_view_tests.rs` 均不存在。 |

## 必要的定点说明

**Bootstrap。** 整文件一致的核心是 runtime `bounded_dump.rs`、`bounded_dump_tests.rs`、`lib.rs`，VM `dump.rs`，以及服务端 `script/vm/protected.rs`。其余三处并非只保留类型名：`script.rs` 的脚本编译与执行仍从 `cache.functions.bootstrap()` 传入；`script/library.rs` 的目录、LOAD、RESTORE 和快照路径仍携带各自的 bootstrap；`script/vm.rs` 的 `new`／`with_config`／`create` 最终把它交给 `protected::install`。该候选至当前 `library.rs` 的差异只涉及共享 function catalog 常量与 RDB 模块路径接合。证据见 [调用点](current-a-inheritance/current-call-sites.txt)、[定义改动](current-a-inheritance/bootstrap-defined-delta.patch) 和 [library 后续调整](current-a-inheritance/bootstrap-current-library-adjustments.patch)。

**Count-only hook。** 当前与候选完全一致的快速分支仅在允许 hook、事件掩码只含 count 且剩余计数大于 1 时，更新 PC、递减计数并返回；其他情况转交完整事件路径。当前 VM 的 trap 分支仍实际调用 `state.trace_exec`，不是未连接的辅助函数。源码存在性证据见 [原改动](current-a-inheritance/count_only_hook-defined-delta.patch)、[调用点](current-a-inheritance/count-call-sites.txt) 和 [执行循环片段](current-a-inheritance/count-execution-wiring.txt)。本次没有重新验证计数语义或性能。

**Compact metadata 与 borrowed arguments。** 前者的否定范围仅是这对提交定义的 Lua 桥接解析路径；不意味着 A 缺少其他原生命令元数据设施。后者的否定范围仅是这对提交新增的借用回调 API 与参数转换路径；不意味着仓库所有位置均无借用或零复制。当前参数转换仍先 `as_budget_bytes()`，再拷入最终参数区。两项原改动分别保存在 [metadata delta](current-a-inheritance/compact_metadata-defined-delta.patch) 和 [arguments delta](current-a-inheritance/borrowed_arguments-defined-delta.patch)，机器证据同时保留父、候选、当前的对象身份和正／负匹配。

## 交给 A 的边界

这次核对补齐的是接管时的 **当前源码机制清单**。旧候选各自的有效实验结论仍只适用于其冻结的父／候选、构建和实验环境；`e08ec3a` 中 bootstrap 与 count-only hook 的合并存在，不等于其组合收益已证。缺失的两项也不能直接按旧补丁无条件合入：A 仍负责与当前命令元数据、执行上下文、内存预算及共享原生架构接合。新按需研究的完整验收继续等待真实结果及独立审计；本页没有填入任何新性能数字或采用结论。
