# Lua 引擎替换的边界核查

会话 D；2026-12-11。Nazo-State 比较对象为 `3207c15d75d926846fde6d3e368d4de81a4dca3d`。
这是源码和上游资料核查，没有替代引擎性能测量，也没有把上游兼容或速度声明当作本服务证据。

## 先确定必须保留的合同

现服务选择 Lua 5.1，暴露的 string/table/math、错误、字节串、环境隔离、注册函数与回调行为都需要保留。
EVAL/EVALSHA 每次建立新 VM，FCALL 的同库 VM/upvalue 则跨调用保留。
替换执行器还必须接回现有原生 scope、ACL/只读/路由、BUSY/KILL、内存上限与 WAL 发布边界。
某个孤立循环更快不能证明完整路径更快；删除调试信息、标准库、预算或持久化不构成候选收益。

## 已核查的纯 Rust 备选

| 对象 | 冻结身份与实际读到的事实 | 对本轮的含义 |
| --- | --- | --- |
| piccolo | `ce709eb1dae5c543cbc78e7e12bb80249d88c55f`；stackless executor、fuel 与 gc-arena 是其公开设计。兼容表明确列出 string.find/format/gmatch/gsub/match、xpcall、部分 traceback/debug 等缺口或差异。 | 可以借鉴调度与 GC 所有权思路；直接替换会改变现有可观察功能。没有以缺失功能的循环速度代替全能力对照。 |
| rilua | `ee39a0fcdbc82c0cdf8079c492ac483cf1fb5941`，包版本 0.1.30；Cargo 无运行时 Rust 依赖，默认 features 为空，语言目标为 Lua 5.1.1。已读 `api.rs`、`lib.rs`、`vm/state.rs`：GC 使用分代索引，内存计数含估计值，公开 `set_alloc_limit`/`check_alloc_limit`，hook 状态按线程保存。 | 语言版本方向较近，值得保留为替换候选。但这些接口并未证明等价于本服务的完整预算、取消、回调及持久化合同；本轮未完成适配，未声称它更快或已满足合同。 |
| 仓库内 omnilua 分支 | 以 Nazo-State 冻结树中七个 Lua crate 为准，服务 features 为 coroutine/debug。当前已有内存预算、作用域回调、5.1 环境及错误恢复改动。 | 不能拿上游 README 的兼容/零开销宣称代替当前分支的实际验证。优先隔离并测量已有引擎的具体成本，保留将来替换空间。 |

## 为什么当前实现分成独立候选

count hook 的普通指令分支、固定 bootstrap 的重复编译、工作线程与完成队列的生命周期，以及同次 FCALL 的重复扫描，是四个不同成本源。
它们分别有小范围源码和共同验证门，可以独立归因。换引擎同时改变编译器、GC、标准库、调用 ABI 和环境初始化，将难以判断收益来自哪一项，也容易遗漏现有服务行为。

这不排除重写：如果真实实验显示 VM 分派仍占主要 CPU，后续可将不可变编译结果与每次执行的环境/闭包分离，再比较 stackless 调度或新的寄存器执行器。
设计时要明确常量字符串和原型中的 GC 引用属于哪个 heap；直接跨 VM 保存现有 LuaProto/Function 指针并不安全。
以可移植字节或自有不可变 IR 共享时，还要计入编码、加载、常驻空间和冷启动，不把这些费用移出计时区便宣称免费。

## 一手来源

- [piccolo README（冻结提交）](https://github.com/kyren/piccolo/blob/ce709eb1dae5c543cbc78e7e12bb80249d88c55f/README.md)
- [piccolo compatibility（冻结提交）](https://github.com/kyren/piccolo/blob/ce709eb1dae5c543cbc78e7e12bb80249d88c55f/COMPATIBILITY.md)
- [rilua Cargo.toml（冻结提交）](https://github.com/wowemulation-dev/rilua/blob/ee39a0fcdbc82c0cdf8079c492ac483cf1fb5941/Cargo.toml)
- [rilua VM state（冻结提交）](https://github.com/wowemulation-dev/rilua/blob/ee39a0fcdbc82c0cdf8079c492ac483cf1fb5941/src/vm/state.rs)
- [Nazo-State 脚本入口（冻结基线）](https://github.com/nazozero/nazo-state/blob/3207c15d75d926846fde6d3e368d4de81a4dca3d/crates/nazo-state-server/src/script.rs)

上游 README/兼容表是上游自述；本文件将其作为初步适配边界，不计入 Nazo-State 的通过测试数。
