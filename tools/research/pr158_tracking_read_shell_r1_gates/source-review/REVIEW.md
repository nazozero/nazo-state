# tracking read 小入口：3cc 独立源候选

## 当前结果

已准备一个单生产文件候选和两个共同正常协议 oracle。生产 patch 791B；唯一变化是给原 `read` 加 `#[inline]`，保留原 `eligible` 和 None 返回，把之后原主体逐字移入 `#[inline(never)] read_active`。没有 `#[cold]`，不主动把 tracking-enabled 主体作为罕用代码降优化。

这是 source-only packet：两臂已实际用本机 Rust1.100 rustfmt 格式化，补丁应用及机械逆变换成功；**没有编译、libtest、产品、正常构建或性能执行，没有发布 ref。** Rustfmt 成功不是类型检查或门禁通过。

## 身份与范围

基底是实际 `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`，tree `240513d39ad668c7f80ec7def70b89b473224e58`，sole parent c776。当前包不叠加 Native3213、Bridge、TS、Lua Sourcefail9208 或其他研究候选，也不能继承它们的运行结果。

生产仅改 `crates/nazo-state-server/src/client/tracking.rs`。共同 oracle 在同文件末尾增加 cfg(test) 模块声明，并新增 `tracking/read_tests.rs`。已有 completion_tests、client_tracking、所有 CI 和其他基线文件不改。完整基底正文、每臂正文、准确 patch 和 SHA 在包中保留。

## 可证伪的动机

此前 Bridge 两个真实 full Commands ELF 中，`tracking::read` 都为6361B、1286条反汇编指令；在判断未启用之前已有六个保存寄存器和456B栈帧。两臂相同，不能拿它解释 Bridge GET 回退。源码显示未启用分支本来就不提取 key、不分配追踪资源；问题是较大主体可能把自身入口/栈成本带入每条普通 command。

本候选只尝试让原现有判断在调用点内联，避免未启用时进入活跃主体；不增加“已启用”缓存、TLS 位、全局字段或分支语义。当前只有这个假设，没有实际新机器码。需要正常编译证明：入口是否真内联、调用者栈和 text 是否反而膨胀、active 主体是否变大或多一次调用、普通和活跃性能是否有净改善。metadata r2 已出现私有主体 text 增长的实际反例，不能只检查薄包装就判成功。

## 保留的协议

普通命令资格仍取当前 record 的 `tracking` flag；staged 命令仍取当前 atomic history 是否存在。两者不能合并成只看 record flag，因为 CLIENT TRACKING ON 可能尚在未发布事务中。外层 `CURRENT` 不存在时仍立即返回 None。活跃主体的 command metadata、arity、readonly/pubsub/script 排除、key 提取/排序去重、Lua budget、第二次 CURRENT 借用、Pending ticket 建立全部逐字不变。

`Read::finish`、`Read::drop`、Hub、Record、Scope 和 atomic publication 均不改。锁、原子 memory ordering、生命周期、错误 completion、配置事务顺序和持久化合同不弱化。不会保留 Activity 跨下一帧解析，也没有 SC 同步变更。

## 两个新增共同 oracle

- `pending_reads_keep_ticket_and_publication_order_through_finish_and_drop`：无 CURRENT、另一 active Hub 中未启用的 record、MGET 去重、真实 pending ticket、另一个 writer 的正常 native publication、被失效 ticket 不注册、有效 ticket 在完成后注册、正常 finish(false)/drop 清退，以及精确 RESP3 invalidation 队列。无新线程、网络或故障注入。
- `staged_reads_use_atomic_context_before_configuration_is_published`：record flag 尚 false 时 staged 配置/读取仍记入原有有序 history；普通读取仍跳过；无 atomic 时 staged 跳过；未完成/失败 read 不发布；正常 Atomic drop 丢弃未发布 history，随后普通已发布配置可注册。这个直接 tracking 单元 oracle 不冒充持锁的真实存储 publication；实际 EXEC/Memory/Write/Sync/reopen 由已有集成 oracle 验证。

这两个测试是共享正常协议的成功 oracle，没有新增 mutation、panic 注入或预期失败门槛。`panic!` 只用于应满足合同却失败的断言分支，不主动触发故障。

## 最小后续门禁计划

`gate-plan.json` 列出准确名单：每臂 full 为2新增+4已有 libtest+2已有 integration，共8；no-Lua 为2新增+3已有 libtest+2 integration，共7，合计计划30个成功 case。配置采用 actual full server 和空 server feature 的 no-default 构建；后者 core 仍含 fixed-clock/key-watch/persistence，必须按实际 Cargo/rustc 验证闭包。

已有测试覆盖普通命令及错误的一次性 caching、相邻读、EXEC 中 staged ON/OFF、Lua nested read，以及 Memory、Write、Sync、reopen、native host write 和 TTL。旧 `tools/redis_compat/client_tracking.py` 原文已取证，可在正常 full ELF 阶段沿原 launcher/reference 合同覆盖真实 TCP RESP2/3 与三种持久化模式；它不支持将 no-Lua 结果冒充同一 suite。源阶段没有执行它，也没有修改原测试或原 CI。

正常构建必须原 O3/CGU1/ThinLTO/debug1、原五 driver/六 ELF。普通 TCP135、Commands81、Request81 原参数与 p0/c0/p1 继续保留所有负项。未使用 tracking 的改善不能抵消未计入的活跃成本；活跃工作、push drain、最终 registrations、CPU/latency/memory 必须另行冻结等价合同后验证。若 Native driver 正文相同，明确它没有本次产品差异，不以它作为性能收益证据。

当前两臂未成为实际 source commit，完整 source manifest 和后续 helper 的最终身份由主控审核后绑定。现有单独脚本、formatter 回执、补丁应用回执和逐文件 pins 均可供审核；不把过去任何组合测试套到本候选。
